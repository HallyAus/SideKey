use super::controls::Lease;
use crate::model::{self, Binding, GESTURE};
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

impl Buttons {
    #[cfg(test)]
    pub fn process(
        &mut self,
        lease: &Lease,
        frame: [u8; 20],
        gestures: model::Buttons,
        focus: usize,
        now: Instant,
    ) -> Option<(Binding, usize)> {
        self.process_with_direction(lease, frame, gestures, focus, now)
            .map(|(binding, target, _)| (binding, target))
    }

    /// Carry the physical direction to the UI for the completed action only.
    /// No process lookup is needed to accumulate motion reports.
    pub fn process_with_direction(
        &mut self,
        lease: &Lease,
        frame: [u8; 20],
        gestures: model::Buttons,
        focus: usize,
        now: Instant,
    ) -> Option<(Binding, usize, Option<usize>)> {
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
                let direction = (binding.action == GESTURE).then(|| model::gesture_direction(x, y));
                let action = direction.map_or(binding, |i| model::gesture_action(&gestures, i));
                return Some((action, target, direction));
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
    use crate::model::DIRECTIONS;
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
                    buttons.process_with_direction(
                        &lease,
                        state(0),
                        gestures,
                        42,
                        now + Duration::from_millis(30)
                    ),
                    Some((expected, 42, Some(i)))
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
    fn thumb_direction_survives_duplicate_actions_and_never_follows_lost_focus() {
        let mut cfg = model::Config::default();
        cfg.special.thumb = Binding::preset(GESTURE);
        cfg.gestures = [Binding::preset(5); 5];
        let i = cfg.add_app(r"C:\Apps\Demo.exe".into()).unwrap();
        cfg.set_gesture(i, 1, Binding::preset(6));
        let lease = Lease::fixture(&cfg.special, 0);
        let now = Instant::now();
        let mut buttons = Buttons::default();
        for (dx, focus, expected) in [(-60, 9, Some(6)), (60, 9, Some(5)), (-60, 10, None)] {
            let mut report = |frame, target, ms| {
                buttons.process_with_direction(
                    &lease,
                    frame,
                    cfg.gestures,
                    target,
                    now + Duration::from_millis(ms),
                )
            };
            assert!(report(state(0xc3), 9, 0).is_none());
            assert!(report(delta(dx, 0), focus, 14).is_none());
            let action = report(state(0), 9, 20).and_then(|(b, hwnd, direction)| {
                assert_eq!(hwnd, 9);
                crate::profiles::gesture_for_target(&cfg, direction, b, || {
                    Some(r"C:\Apps\Demo.exe".into())
                })
            });
            assert_eq!(action, expected.map(Binding::preset));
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
                buttons.process_with_direction(&lease, up, Default::default(), 9, now),
                Some((cfg.keys[i], 9, None))
            );
        }
    }
}
