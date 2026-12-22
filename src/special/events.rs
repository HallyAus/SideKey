use super::controls::Lease;
use crate::model::{self, Binding, DIRECTIONS, GESTURE};
use std::time::{Duration, Instant};

#[derive(Default)]
enum Press {
    #[default]
    Idle,
    Cancelled,
    Held {
        cid: u16,
        binding: Binding,
        first_motion: bool,
        target: usize,
        started: Instant,
        x: i32,
        y: i32,
    },
}

#[derive(Default)]
pub(super) struct Buttons {
    // The mouse and keyboard have independent event streams. Keys never
    // share a held state with a mouse control bearing the same position.
    devices: [Press; 2],
}

fn gesture(gestures: model::Buttons, x: i32, y: i32) -> Binding {
    let (ax, ay) = (x.unsigned_abs(), y.unsigned_abs());
    let direction = if ax.max(ay) < 48 {
        0
    } else if ax > ay {
        if x < 0 {
            1
        } else {
            2
        }
    } else if y < 0 {
        3
    } else {
        4
    };
    let custom = gestures[direction];
    if custom.action == 0 {
        Binding::preset(DIRECTIONS[direction])
    } else {
        custom
    }
}

impl Buttons {
    pub fn process(
        &mut self,
        lease: &Lease,
        frame: [u8; 20],
        gestures: model::Buttons,
        focus: usize,
        now: Instant,
    ) -> Option<(Binding, usize)> {
        if !lease.address().matches(&frame) || !matches!(frame[3], 0 | 0x10) {
            return None;
        }
        let held = &mut self.devices[lease.device()];
        if let Press::Held {
            target, started, ..
        } = held
        {
            if focus != *target || now.saturating_duration_since(*started) > Duration::from_secs(30)
            {
                *held = Press::Cancelled;
            }
        }
        if frame[3] == 0x10 {
            if lease.device() == 0 {
                if let Press::Held {
                    binding,
                    first_motion,
                    started,
                    x,
                    y,
                    ..
                } = held
                {
                    if binding.action != GESTURE {
                        return None;
                    }
                    // Some 3S firmware emits an old movement sample immediately
                    // after a press. Ignore only that initial burst sample.
                    let first = std::mem::replace(first_motion, false);
                    if first && now.saturating_duration_since(*started) < Duration::from_millis(8) {
                        return None;
                    }
                    *x = x.saturating_add(i16::from_be_bytes([frame[4], frame[5]]) as i32);
                    *y = y.saturating_add(i16::from_be_bytes([frame[6], frame[7]]) as i32);
                }
            }
            return None;
        }

        // Event 0 is a complete snapshot of up to four pressed controls.
        // Reject ambiguous chords instead of assigning motion to the wrong one.
        let cid = u16::from_be_bytes([frame[4], frame[5]]);
        if frame[6..12].iter().any(|&n| n != 0) {
            *held = Press::Cancelled;
            return None;
        }
        if cid == 0 {
            let previous = std::mem::take(held);
            if let Press::Held {
                binding,
                x,
                y,
                target,
                ..
            } = previous
            {
                return Some((
                    if binding.action == GESTURE {
                        gesture(gestures, x, y)
                    } else {
                        binding
                    },
                    target,
                ));
            }
            return None;
        }
        match held {
            Press::Idle => {
                *held = if let Some(binding) = lease.binding(cid).filter(|_| focus != 0) {
                    Press::Held {
                        cid,
                        binding,
                        target: focus,
                        started: now,
                        first_motion: true,
                        x: 0,
                        y: 0,
                    }
                } else {
                    Press::Cancelled
                };
            }
            Press::Held { cid: old, .. } if *old != cid => *held = Press::Cancelled,
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::special::Special;

    fn state(cid: u16) -> [u8; 20] {
        let mut report = [0u8; 20];
        report[..4].copy_from_slice(&[0x11, 1, 9, 0]);
        report[4..6].copy_from_slice(&cid.to_be_bytes());
        report
    }
    fn delta(x: i16, y: i16) -> [u8; 20] {
        let mut report = state(0);
        report[3] = 0x10;
        report[4..6].copy_from_slice(&x.to_be_bytes());
        report[6..8].copy_from_slice(&y.to_be_bytes());
        report
    }
    #[test]
    fn thumb_tap_raw_directions_and_custom_actions() {
        let cfg = Special {
            thumb: Binding::preset(GESTURE),
            ..Default::default()
        };
        let lease = Lease::fixture(&cfg, 0);
        let now = Instant::now();
        let mut buttons = Buttons::default();
        let mut gestures = model::Buttons::default();
        for pass in 0..2 {
            for (i, (dx, dy)) in [(2, 6), (-24, 0), (25, -1), (5, -35), (0, 25)]
                .into_iter()
                .enumerate()
            {
                for (ms, frame) in [
                    (0, state(0xc3)),
                    (1, delta(-900, 100)),
                    (12, delta(dx, dy)),
                    (20, delta(dx, dy)),
                    (22, state(0xc3)),
                ] {
                    assert!(buttons
                        .process(&lease, frame, gestures, 42, now + Duration::from_millis(ms))
                        .is_none());
                }
                let expected = if pass == 0 {
                    Binding::preset(DIRECTIONS[i])
                } else {
                    gestures[i]
                };
                assert_eq!(
                    buttons.process(
                        &lease,
                        state(0),
                        gestures,
                        42,
                        now + Duration::from_millis(30)
                    ),
                    Some((expected, 42))
                );
                assert!(buttons
                    .process(
                        &lease,
                        state(0),
                        gestures,
                        42,
                        now + Duration::from_millis(40)
                    )
                    .is_none());
            }
            gestures = std::array::from_fn(|i| Binding::preset(i as u8 + 4));
        }
    }
    #[test]
    fn wrong_headers_focus_chords_and_expired_holds_are_ignored() {
        let cfg = Special {
            thumb: Binding::preset(4),
            top: Binding::preset(5),
            ..Default::default()
        };
        let lease = Lease::fixture(&cfg, 0);
        let now = Instant::now();
        let mut buttons = Buttons::default();
        let defaults = model::Buttons::default();
        for (offset, value) in [
            (0, 0x10),
            (1, 2),
            (2, 12),
            (3, 0x01),
            (3, 0x20),
            (4, 0x01),
            (7, 0xc4),
        ] {
            let mut frame = state(0xc3);
            frame[offset] = value;
            assert!(buttons.process(&lease, frame, defaults, 1, now).is_none());
            assert!(buttons
                .process(&lease, state(0), defaults, 1, now)
                .is_none());
        }
        for (start, end, delay) in [(1, 2, 0), (0, 0, 0), (1, 1, 35)] {
            assert!(buttons
                .process(&lease, state(0xc4), defaults, start, now)
                .is_none());
            assert!(buttons
                .process(
                    &lease,
                    state(0),
                    defaults,
                    end,
                    now + Duration::from_secs(delay)
                )
                .is_none());
        }
        assert!(buttons
            .process(&lease, state(0xc4), defaults, 9, now)
            .is_none());
        assert_eq!(
            buttons.process(&lease, state(0), defaults, 9, now),
            Some((cfg.top, 9))
        );
    }
    #[test]
    fn keyboard_special_ids_are_device_specific() {
        let cfg = Special {
            keys: std::array::from_fn(|i| Binding::preset(i as u8 + 3)),
            ..Default::default()
        };
        let lease = Lease::fixture(&cfg, 1);
        let now = Instant::now();
        let mut buttons = Buttons::default();
        for (i, cid) in crate::special::KEY_IDS.into_iter().enumerate() {
            let mut held = state(cid);
            let mut up = state(0);
            held[1] = 2;
            up[1] = 2;
            assert!(buttons
                .process(&lease, held, Default::default(), 9, now)
                .is_none());
            assert_eq!(
                buttons.process(&lease, up, Default::default(), 9, now),
                Some((cfg.keys[i], 9))
            );
        }
    }
}
