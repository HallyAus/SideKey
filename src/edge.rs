//! One-shot Easy-Switch trigger. The caller supplies the desktop bounds and
//! input state and remains responsible for validating the destination channel.
use std::time::{Duration, Instant};

const LIFETIME: Duration = Duration::from_secs(5 * 60);
const DWELL: Duration = Duration::from_millis(800);
const RELEASE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Wait,
    Cancel,
    Switch,
}

#[derive(Clone, Copy, Debug)]
enum Phase {
    NeedInterior,
    Ready,
    Holding(Instant),
    AwaitRelease(Instant),
    Finished,
}

#[derive(Debug)]
pub struct Edge {
    pub right: bool,
    pub channel: u8,
    pub both: bool,
    created: Instant,
    phase: Phase,
}

impl Edge {
    pub fn new(right: bool, channel: u8, both: bool) -> Self {
        Self {
            right,
            channel,
            both,
            created: Instant::now(),
            phase: Phase::NeedInterior,
        }
    }

    pub fn tick(
        &mut self,
        x: i32,
        left: i32,
        right_inclusive: i32,
        ctrl: bool,
        cancel: bool,
    ) -> Outcome {
        self.tick_at(Instant::now(), x, left, right_inclusive, ctrl, cancel)
    }

    fn tick_at(
        &mut self,
        now: Instant,
        x: i32,
        left: i32,
        right_inclusive: i32,
        ctrl: bool,
        cancel: bool,
    ) -> Outcome {
        if cancel
            || matches!(self.phase, Phase::Finished)
            || now.saturating_duration_since(self.created) >= LIFETIME
            || right_inclusive
                .checked_sub(left)
                .is_none_or(|span| span < 32)
            || !(left..=right_inclusive).contains(&x)
        {
            self.phase = Phase::Finished;
            return Outcome::Cancel;
        }
        // Both desktop coordinates are inclusive. Distances 0 and 1 are the
        // two outer pixels, including on a monitor with a negative origin.
        let distance = if self.right {
            right_inclusive - x
        } else {
            x - left
        };
        if matches!(self.phase, Phase::NeedInterior) {
            if distance >= 32 {
                self.phase = Phase::Ready;
            }
            return Outcome::Wait;
        }
        if distance >= 2 {
            self.phase = Phase::Ready;
            return Outcome::Wait;
        }
        match self.phase {
            // Bound release from the actual dwell deadline. A delayed timer
            // must never extend this window or infer an unseen Ctrl hold.
            Phase::Holding(start) | Phase::AwaitRelease(start)
                if now.saturating_duration_since(start) > DWELL + RELEASE =>
            {
                self.phase = Phase::Finished;
                return Outcome::Cancel;
            }
            Phase::AwaitRelease(_) if !ctrl => {
                self.phase = Phase::Finished;
                return Outcome::Switch;
            }
            _ if !ctrl => self.phase = Phase::Ready,
            Phase::Ready => self.phase = Phase::Holding(now),
            Phase::Holding(start) if now.saturating_duration_since(start) >= DWELL => {
                self.phase = Phase::AwaitRelease(start);
            }
            _ => {}
        }
        Outcome::Wait
    }
}

#[cfg(test)]
mod tests {
    use super::{Edge, Outcome::*};
    use std::time::Duration;

    fn at(edge: &mut Edge, ms: u64, x: i32, ctrl: bool) -> super::Outcome {
        edge.tick_at(
            edge.created + Duration::from_millis(ms),
            x,
            -100,
            99,
            ctrl,
            false,
        )
    }

    #[test]
    fn needs_interior_then_sustained_hold_and_release_on_either_side() {
        for (right, border, direction) in [(true, 99, -1), (false, -100, 1)] {
            let mut edge = Edge::new(right, 2, true);
            assert_eq!((edge.right, edge.channel, edge.both), (right, 2, true));
            assert_eq!(at(&mut edge, 0, border, true), Wait);
            assert_eq!(at(&mut edge, 1000, border + direction * 31, false), Wait);
            assert_eq!(at(&mut edge, 1100, border, true), Wait);
            assert_eq!(at(&mut edge, 2000, border, true), Wait);
            assert_eq!(at(&mut edge, 2010, border, false), Wait);
            assert_eq!(at(&mut edge, 2100, border + direction * 32, false), Wait);
            assert_eq!(at(&mut edge, 2200, border + direction, true), Wait);
            assert_eq!(at(&mut edge, 2999, border, true), Wait);
            assert_eq!(at(&mut edge, 3000, border + direction, true), Wait);
            assert_eq!(at(&mut edge, 5000, border, false), Switch);
            assert_eq!(at(&mut edge, 5010, border, false), Cancel);
        }
    }

    #[test]
    fn dropping_ctrl_or_leaving_the_strip_resets_dwell() {
        let mut edge = Edge::new(true, 0, false);
        for (ms, x, ctrl) in [
            (0, 0, false),
            (100, 99, true),
            (899, 99, false),
            (900, 99, true),
            (1200, 97, true),
            (1300, 98, true),
            (2099, 99, true),
            (2100, 99, false),
            (2200, 99, true),
            (3000, 99, true),
            (3050, 97, true),
            (3100, 99, false),
            (3200, 99, true),
            (4000, 99, true),
        ] {
            assert_eq!(at(&mut edge, ms, x, ctrl), Wait);
        }
        assert_eq!(at(&mut edge, 4001, 98, false), Switch);
    }

    #[test]
    fn stale_release_or_cancel_cannot_fire() {
        for (ms, ctrl, cancel) in [
            (1000, false, true),
            (2901, false, false),
            (2901, true, false),
            (300_000, false, false),
        ] {
            let mut edge = Edge::new(false, 1, true);
            assert_eq!(at(&mut edge, 0, 0, false), Wait);
            assert_eq!(at(&mut edge, 100, -100, true), Wait);
            assert_eq!(at(&mut edge, 900, -100, true), Wait);
            let now = edge.created + Duration::from_millis(ms);
            assert_eq!(edge.tick_at(now, -100, -100, 99, ctrl, cancel), Cancel);
            assert_eq!(at(&mut edge, ms + 1, -100, false), Cancel);
        }
        let mut edge = Edge::new(false, 1, false);
        assert_eq!(at(&mut edge, 299_999, 0, false), Wait);
        assert_eq!(at(&mut edge, 300_000, 0, false), Cancel);
    }

    #[test]
    fn malformed_desktop_bounds_fail_closed() {
        for (left, right, x) in [
            (3, 2, 2),
            (1, 1, 1),
            (0, 31, 0),
            (i32::MIN, i32::MAX, 0),
            (-95, 99, -96),
            (-95, 99, 100),
        ] {
            let mut edge = Edge::new(false, 1, false);
            assert_eq!(edge.tick(x, left, right, false, false), Cancel);
        }
    }
}
