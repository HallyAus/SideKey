//! Read only the Windows toggle bits. No keyboard hook, text input or
//! per-keystroke collection is needed for lock notifications.
use super::*;

pub(super) const LOCK_TIMER: usize = 45;
const CHECK_MS: u32 = 75;

unsafe fn toggle_bits() -> [bool; 3] {
    [VK_CAPITAL, VK_NUMLOCK, VK_SCROLL].map(|vk| GetKeyState(vk as i32) & 1 != 0)
}

fn lock_changes(before: [bool; 3], now: [bool; 3], enabled: [bool; 3]) -> Vec<(usize, bool)> {
    now.into_iter()
        .enumerate()
        .filter(|&(i, on)| enabled[i] && before[i] != on)
        .collect()
}

// Missing samples are not evidence of a recharge. Leave a small gap
// between the low threshold and a new alert to suppress sensor jitter.
pub(super) fn low_changes(
    latched: &mut [bool; 2],
    levels: [Option<u8>; 2],
    enabled: bool,
) -> [bool; 2] {
    std::array::from_fn(|i| match levels[i] {
        Some(0..=15) if enabled && !latched[i] => {
            latched[i] = true;
            true
        }
        Some(20..=100) => {
            latched[i] = false;
            false
        }
        _ => false,
    })
}

impl App {
    fn watch_locks(&self, cfg: &Config) -> bool {
        cfg.lock_alerts()
            && !self.paused.get()
            && !self.insights.suspending.get()
            && !self.insights.ending_session.get()
    }

    pub(super) unsafe fn stop_locks(&self) {
        KillTimer(self.h, LOCK_TIMER);
    }

    pub(super) unsafe fn start_locks(&self, cfg: &Config) {
        self.stop_locks();
        if self.watch_locks(cfg) {
            self.locks.set(toggle_bits());
            if SetTimer(self.h, LOCK_TIMER, CHECK_MS, None) == 0 {
                self.notify(
                    "Windows could not start lock key alerts. Pause and resume to try again.",
                );
            }
        }
    }

    pub(super) unsafe fn check_locks(&self) {
        let cfg = self.saved.borrow();
        if !self.watch_locks(&cfg) {
            return;
        }
        let now = toggle_bits();
        let old = self.locks.replace(now);
        if old == now {
            return;
        }
        let changes = lock_changes(old, now, cfg.alerts.locks);
        drop(cfg);
        if !changes.is_empty() && !self.show_locks(&changes) {
            // Retain a fallback for displays that cannot use layered windows.
            let text = changes
                .into_iter()
                .map(|(i, on)| {
                    format!(
                        "{} {}",
                        ["Caps Lock", "Num Lock", "Scroll Lock"][i],
                        if on { "on" } else { "off" }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            self.notify(&text);
        }
    }

    pub(super) unsafe fn alert_choice(&self, id: u32) {
        if id == PREVIEW_LOCK {
            let on = !self.preview_on.get();
            self.preview_on.set(on);
            if !self.preview_locks(&[(0, on)]) && !cfg!(test) {
                self.status.set("Preview unavailable");
            } else if self.status.get() == "Preview unavailable" {
                self.status.set("");
            }
        } else {
            let mut cfg = self.edit.borrow_mut();
            if !cfg.notifications {
                cfg.alerts = Alerts {
                    locks: [false; 3],
                    low_battery: false,
                };
            }
            let choice = match id {
                LOCK_CAPS..=LOCK_SCROLL => &mut cfg.alerts.locks[(id - LOCK_CAPS) as usize],
                LOW_BATTERY => &mut cfg.alerts.low_battery,
                _ => return,
            };
            *choice = !*choice;
            if *choice {
                cfg.notifications = true;
            }
            if !cfg.alerts.locks.contains(&true) && !cfg.alerts.low_battery {
                cfg.notifications = false;
            }
        }
        self.invalidate();
    }
    pub(super) unsafe fn launch_failed(&self, action: u8) {
        let name = match action {
            OPEN_CODEX => "Could not open Codex. Check the desktop app and its registration.",
            OPEN_CHATGPT => "Could not open ChatGPT. Check your default browser or desktop app.",
            _ => return,
        };
        self.status.set("Shortcut unavailable");
        self.notify(name);
        self.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chosen_keys_report_on_and_off_and_combine_changes() {
        let all = [true; 3];
        let off = [false; 3];
        let caps = [true, false, false];
        assert!(lock_changes(caps, caps, all).is_empty());
        assert_eq!(lock_changes(off, caps, all), [(0, true)]);
        assert_eq!(lock_changes(caps, off, all), [(0, false)]);
        assert_eq!(
            lock_changes(caps, [false, true, true], [true, false, true]),
            [(0, false), (2, true)]
        );
        assert!(lock_changes(off, caps, [false, true, true]).is_empty());
    }
    #[test]
    fn warn_once_per_charge_even_if_reads_drop_or_estimates_bounce() {
        let mut low = [false; 2];
        let quiet = [false; 2];
        assert_eq!(low_changes(&mut low, [Some(14), Some(70)], false), quiet);
        assert_eq!(
            low_changes(&mut low, [Some(15), Some(70)], true),
            [true, false]
        );
        for level in [None, Some(15), Some(16), Some(14)] {
            assert_eq!(low_changes(&mut low, [level, None], true), quiet);
        }
        assert_eq!(
            low_changes(&mut low, [Some(20), Some(0)], true),
            [false, true]
        );
        assert_eq!(
            low_changes(&mut low, [Some(15), Some(0)], true),
            [true, false]
        );
    }
    #[test]
    fn legacy_notifications_stay_opt_in_and_separate_from_extra_indicators() {
        for enabled in [false, true] {
            let mut data = serde_json::to_value(Config::default()).unwrap();
            data.as_object_mut().unwrap().remove("alerts");
            data["notifications"] = enabled.into();
            let before: Config = serde_json::from_value(data).unwrap();
            assert_eq!(before.lock_alerts(), enabled);
            assert_eq!(before.battery_alerts(), enabled);
            let mut cfg = before.clone();
            cfg.alerts.locks = [false; 3];
            cfg.indicators = true;
            assert!(!cfg.lock_alerts());
            assert_eq!(cfg.battery_alerts(), enabled);
            assert!(cfg.same_input_settings(&before));
            cfg.special.thumb = Binding::preset(GESTURE);
            assert!(!cfg.same_input_settings(&before));
        }
    }
}
