//! Read only the Windows toggle bits. No keyboard hook, text input or
//! per-keystroke collection is needed for lock notifications.
use super::*;
use serde::{Deserialize, Serialize};

pub(super) const LOCK_TIMER: usize = 45;
const CHECK_MS: u32 = 75;
const LAST_PREVIEW: u32 = PREVIEW_LOCK + 2;
pub(super) const PRESENTATION: u32 = 224;
pub(super) const ANIMATE: u32 = 225;
pub(super) const RESET_STYLE: u32 = 226;
pub(super) const POSITION: u32 = 227;
pub(super) const SIZE_DOWN: u32 = 228;
pub(super) const SIZE_UP: u32 = 229;
pub(super) const OPACITY_DOWN: u32 = 230;
pub(super) const OPACITY_UP: u32 = 231;
pub(super) const SHORTER: u32 = 232;
pub(super) const LONGER: u32 = 233;
pub(super) const LAST_SETTING: u32 = LONGER;

pub(super) const POSITIONS: [&str; 9] = [
    "Top left",
    "Top centre",
    "Top right",
    "Middle left",
    "Centre",
    "Middle right",
    "Bottom left",
    "Bottom centre",
    "Bottom right",
];
// Zero preserves SideKey's original, different timings for locks and status.
const DURATIONS: [u16; 15] = [
    0, 600, 800, 1000, 1200, 1400, 1600, 1800, 2000, 2200, 2500, 3000, 4000, 5000, 8000,
];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub(crate) struct Appearance {
    pub presentation: bool,
    pub(super) animate: bool,
    // Reading order, from top left to bottom right in the monitor work area.
    pub(super) position: u8,
    pub(super) size: u16,
    pub(super) opacity: u8,
    pub(super) duration_ms: u16,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            presentation: false,
            animate: true,
            position: 7,
            size: 100,
            opacity: 100,
            duration_ms: 0,
        }
    }
}

impl Appearance {
    // Bound values from hand edited profiles before indexing or allocating a bitmap.
    pub(super) fn bounded(mut self) -> Self {
        if self.position as usize >= POSITIONS.len() {
            self.position = Self::default().position;
        }
        self.size = self.size.clamp(80, 150);
        self.opacity = self.opacity.clamp(50, 100);
        if !DURATIONS.contains(&self.duration_ms) {
            self.duration_ms = 0;
        }
        self
    }

    pub(super) fn timeout_ms(self, lock: bool) -> u32 {
        match self.duration_ms {
            0 if lock => 1400,
            0 => 2200,
            ms => ms.into(),
        }
    }

    pub(super) fn alpha(self) -> u8 {
        ((u16::from(self.opacity) * 255 + 50) / 100) as u8
    }

    pub(super) fn scaled_dpi(self, dpi: i32) -> i32 {
        ((dpi * i32::from(self.size) + 50) / 100).clamp(64, 768)
    }

    pub(super) fn adjusted(self, id: u32) -> Self {
        let mut style = self.bounded();
        match id {
            PRESENTATION => style.presentation = !style.presentation,
            ANIMATE => style.animate = !style.animate,
            RESET_STYLE => {
                style = Self {
                    presentation: style.presentation,
                    ..Self::default()
                }
            }
            SIZE_DOWN => style.size -= 10,
            SIZE_UP => style.size += 10,
            OPACITY_DOWN => style.opacity -= 5,
            OPACITY_UP => style.opacity += 5,
            SHORTER | LONGER => {
                let i = DURATIONS
                    .iter()
                    .position(|&ms| ms == style.duration_ms)
                    .unwrap_or(0);
                let next = if id == LONGER {
                    (i + 1).min(DURATIONS.len() - 1)
                } else {
                    i.saturating_sub(1)
                };
                style.duration_ms = DURATIONS[next];
            }
            _ => {}
        }
        style.bounded()
    }
}

unsafe fn toggle_bits() -> [bool; 3] {
    [VK_CAPITAL, VK_NUMLOCK, VK_SCROLL].map(|vk| GetKeyState(vk as i32) & 1 != 0)
}

fn lock_changes(before: [bool; 3], now: [bool; 3], enabled: [bool; 3]) -> Vec<(usize, bool)> {
    now.into_iter()
        .enumerate()
        .filter(|&(i, on)| enabled[i] && before[i] != on)
        .collect()
}

// Show the on state first when switching keys. Repeating the same preview
// alternates the two states without consulting or changing the keyboard.
pub(super) fn next_preview(current: usize, on: bool, selected: usize) -> bool {
    selected != current || !on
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

    unsafe fn choose_position(&self) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let active = self.edit.borrow().appearance.bounded().position;
        for (i, name) in POSITIONS.iter().enumerate() {
            AppendMenuW(
                menu,
                MF_STRING
                    | if i == usize::from(active) {
                        MF_CHECKED
                    } else {
                        0
                    },
                i + 1,
                wide(name).as_ptr(),
            );
        }
        let mut point = POINT::default();
        let button = self
            .targets
            .borrow()
            .iter()
            .find(|t| t.0 == POSITION)
            .map(|t| t.1);
        if let Some(r) = button {
            point = POINT {
                x: r.left,
                y: r.bottom,
            };
            ClientToScreen(self.h, &mut point);
        } else {
            GetCursorPos(&mut point);
        }
        // Windows dispatches messages while the menu is open. No RefCell borrow
        // may span that call, including the borrow of the list of hit targets.
        let choice = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            point.x,
            point.y,
            0,
            self.h,
            null(),
        );
        DestroyMenu(menu);
        if (1..=POSITIONS.len() as i32).contains(&choice) && self.page.get() == ALERTS {
            self.edit.borrow_mut().appearance.position = (choice - 1) as u8;
        }
    }

    pub(super) unsafe fn alert_choice(&self, id: u32) {
        if (PREVIEW_LOCK..=LAST_PREVIEW).contains(&id) {
            let key = (id - PREVIEW_LOCK) as usize;
            let on = next_preview(
                self.indicator.preview_key.replace(key),
                self.preview_on.get(),
                key,
            );
            self.preview_on.set(on);
            if !self.preview_locks(&[(key, on)]) && !cfg!(test) {
                self.status.set("Preview unavailable");
            } else if self.status.get() == "Preview unavailable" {
                self.status.set("");
            }
        } else if id == POSITION {
            self.choose_position();
        } else if (PRESENTATION..=LAST_SETTING).contains(&id) {
            let style = self.edit.borrow().appearance.adjusted(id);
            self.edit.borrow_mut().appearance = style;
            if id == PRESENTATION && style.presentation {
                self.dismiss();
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
    fn appearance_is_local_and_presentation_preserves_every_alert_choice() {
        let original = Config {
            notifications: true,
            alerts: Alerts {
                locks: [false, true, false],
                low_battery: true,
            },
            indicators: true,
            ..Default::default()
        };
        let mut draft = original.clone();
        draft.appearance = Appearance {
            size: 120,
            opacity: 80,
            position: 2,
            duration_ms: 3000,
            animate: false,
            presentation: true,
        };
        assert!(draft.same_input_settings(&original));
        assert!(!draft.lock_alerts() && !draft.battery_alerts());
        let raw = serde_json::to_vec(&draft).unwrap();
        let mut restored: Config = serde_json::from_slice(&raw).unwrap();
        assert_eq!(restored.appearance, draft.appearance);
        let mut portable = restored.portable();
        assert_eq!(portable.appearance, Appearance::default());
        portable.retain_local(&restored);
        assert_eq!(portable.appearance, draft.appearance);
        restored.appearance = restored.appearance.adjusted(RESET_STYLE);
        assert!(restored.appearance.presentation);
        restored.appearance = restored.appearance.adjusted(PRESENTATION);
        assert!(restored.lock_alerts() && restored.battery_alerts());
        assert_eq!(restored, original);
    }

    #[test]
    fn adjustments_stop_at_screen_safe_limits() {
        let mut style = Appearance::default();
        for _ in 0..20 {
            style = style
                .adjusted(SIZE_UP)
                .adjusted(OPACITY_DOWN)
                .adjusted(LONGER);
        }
        assert_eq!(
            (style.size, style.opacity, style.duration_ms),
            (150, 50, 8000)
        );
        assert_eq!(style.alpha(), 128);
        assert_eq!(style.scaled_dpi(144), 216);
        assert_eq!(style.timeout_ms(true), 8000);
        assert_eq!(style.timeout_ms(false), 8000);
        for _ in 0..20 {
            style = style
                .adjusted(SIZE_DOWN)
                .adjusted(OPACITY_UP)
                .adjusted(SHORTER);
        }
        assert_eq!((style.size, style.opacity, style.duration_ms), (80, 100, 0));
        let invalid: Appearance =
            serde_json::from_str(r#"{"position":99,"size":65535,"opacity":0,"duration_ms":1}"#)
                .unwrap();
        let safe = invalid.bounded();
        assert_eq!(
            (safe.position, safe.size, safe.opacity, safe.duration_ms),
            (7, 150, 50, 0)
        );
        assert!(safe.animate && !safe.adjusted(ANIMATE).animate);
    }

    #[test]
    fn each_lock_can_preview_both_states() {
        for key in 0..3 {
            let prior = (key + 2) % 3;
            assert!(next_preview(prior, true, key));
            assert!(next_preview(prior, false, key));
            assert!(!next_preview(key, true, key));
            assert!(next_preview(key, false, key));
        }
    }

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
            data.as_object_mut().unwrap().remove("appearance");
            data["notifications"] = enabled.into();
            let before: Config = serde_json::from_value(data).unwrap();
            assert_eq!(before.appearance, Appearance::default());
            assert_eq!(before.appearance.timeout_ms(true), 1400);
            assert_eq!(before.appearance.timeout_ms(false), 2200);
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
