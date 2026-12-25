use super::*;

fn required(inputs: &special::Special) -> [bool; 2] {
    [
        inputs.thumb.action != 0 || inputs.top.action != 0,
        inputs.keys.iter().any(|key| key.action != 0),
    ]
}

pub(super) fn ready(inputs: &special::Special, online: [bool; 2]) -> bool {
    let [mouse, keys] = required(inputs);
    (mouse || keys) && (!mouse || online[0]) && (!keys || online[1])
}

fn tip_text(state: &str, levels: [Option<u8>; 2], checked: Option<SYSTEMTIME>) -> String {
    let mut text = format!("SideKey • {state}");
    if let Some(t) = checked {
        let [mouse, keyboard] = levels.map(|value| match value {
            Some(v) => format!("{v}%"),
            None => "unavailable".into(),
        });
        text.push_str(&format!(
            "\nMX Master 3S  {mouse}  |  MX Keys S  {keyboard}\nLast check  {:02}/{:02}  {:02}:{:02}",
            t.wDay, t.wMonth, t.wHour, t.wMinute
        ));
    } else {
        text.push_str("\nRight-click to check batteries");
    }
    text
}

impl App {
    pub(super) fn tray_state(&self) -> &'static str {
        if self.resume_pending.get() {
            return "Waiting to resume";
        }
        if self.paused.get() {
            return "Paused";
        }
        let cfg = self.saved.borrow();
        let needs = required(&cfg.special);
        if let Some(s) = self.service.borrow().as_ref() {
            let online = s.online();
            match [needs[0] && !online[0], needs[1] && !online[1]] {
                [true, true] => return "Waiting for devices",
                [true, false] => return "Waiting for mouse",
                [false, true] => return "Waiting for keyboard",
                _ => {}
            }
        }
        if cfg.special.active()
            && !self
                .service
                .borrow()
                .as_ref()
                .is_some_and(special::Service::running)
        {
            "Check receiver"
        } else if self.watch.borrow().is_some() && self.keymap.get().is_none() {
            "Key conflict"
        } else if cfg.appearance.presentation {
            "Presentation mode"
        } else if self.service.borrow().is_some()
            || self.precision.borrow().is_some()
            || self.hooks.borrow().is_some()
            || self.shortcuts.borrow().is_some()
        {
            "Shortcuts on"
        } else if self.watch.borrow().is_some() {
            "App profiles on"
        } else if cfg.battery_history {
            "Battery history on"
        } else if cfg.lock_alerts() || cfg.battery_alerts() {
            "Notifications on"
        } else {
            "No active shortcuts"
        }
    }
    // Shell copies the icon. Release the temporary HICON immediately after use.
    pub(super) unsafe fn tray_badge(&self, n: &mut NOTIFYICONDATAW) -> HICON {
        n.uFlags |= NIF_ICON;
        n.hIcon = self.icon;
        if !self.saved.borrow().tray_battery {
            return null_mut();
        }
        let Some(level) = self.live_levels().into_iter().flatten().min() else {
            return null_mut();
        };
        let icon = badge(level);
        if !icon.is_null() {
            n.hIcon = icon;
        }
        icon
    }
    pub(super) fn fill_tip(&self, n: &mut NOTIFYICONDATAW) {
        let text = tip_text(
            if self.link.get() == battery::Link::Busy {
                "Receiver busy • last check"
            } else {
                self.tray_state()
            },
            self.batteries.get(),
            self.battery_time.get(),
        );
        let capacity = n.szTip.len() - 1;
        for (dest, ch) in n.szTip[..capacity].iter_mut().zip(text.encode_utf16()) {
            *dest = ch;
        }
    }
    pub(super) unsafe fn update_tip(&self) {
        if !self.tray.get() {
            return;
        }
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.h,
            uID: 1,
            uFlags: NIF_TIP,
            ..Default::default()
        };
        self.fill_tip(&mut n);
        let badge = self.tray_badge(&mut n);
        Shell_NotifyIconW(NIM_MODIFY, &n);
        if !badge.is_null() {
            DestroyIcon(badge);
        }
    }
}

// A fixed pixel grid avoids temporary GDI fonts at notification icon sizes.
unsafe fn badge(level: u8) -> HICON {
    const DIGITS: [[u8; 5]; 10] = [
        [7, 5, 5, 5, 7],
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 2, 2, 2],
        [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7],
    ];
    let mut pixels = [0xff101821u32; 32 * 32];
    let ink = if level <= 15 { 0xffffbf78 } else { 0xff44ead2 };
    let digits = level.min(100).to_string();
    let scale = if digits.len() == 3 { 2 } else { 4 };
    let start = (32 - (4 * digits.len() - 1) * scale) / 2;
    for (i, digit) in digits.bytes().enumerate() {
        for (y, row) in DIGITS[(digit - b'0') as usize].iter().enumerate() {
            for x in 0..3 {
                if row & (4 >> x) == 0 {
                    continue;
                }
                for j in 0..4 {
                    let base = (4 + y * 4 + j) * 32 + start + (4 * i + x) * scale;
                    pixels[base..base + scale].fill(ink);
                }
            }
        }
    }
    for y in 26..29 {
        pixels[y * 32 + 2..y * 32 + 2 + 28 * (level.min(100) as usize) / 100].fill(ink);
    }
    CreateIcon(
        GetModuleHandleW(null()),
        32,
        32,
        1,
        32,
        [0u8; 128].as_ptr(),
        pixels.as_ptr().cast(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_badges_cover_minimum_low_and_full() {
        unsafe {
            for n in [0, 1, 9, 15, 16, 99, 100] {
                let icon = badge(n);
                assert!(!icon.is_null());
                assert_ne!(DestroyIcon(icon), 0);
            }
        }
    }

    #[test]
    fn readiness_requires_every_requested_device() {
        let mut inputs = special::Special::default();
        assert!(!ready(&inputs, [true, true]));
        inputs.thumb.action = 1;
        assert!(ready(&inputs, [true, false]));
        inputs.keys[0].action = 1;
        assert!(!ready(&inputs, [true, false]));
        assert!(!ready(&inputs, [false, true]));
        assert!(ready(&inputs, [true, true]));
        inputs.thumb.action = 0;
        assert!(ready(&inputs, [false, true]));
    }

    #[test]
    fn tip_distinguishes_an_unchecked_device_from_an_unavailable_one() {
        let before = tip_text("Paused", [None; 2], None);
        assert!(before.contains("Paused") && before.contains("Right-click"));
        let checked = Some(SYSTEMTIME {
            wDay: 22,
            wMonth: 12,
            wHour: 9,
            wMinute: 7,
            ..Default::default()
        });
        let partial = tip_text("Shortcuts on", [Some(0), None], checked);
        assert!(partial.contains("MX Master 3S  0%"));
        assert!(partial.contains("MX Keys S  unavailable"));
        assert!(partial.contains("22/12  09:07"));
        let longest = tip_text("No active shortcuts", [None; 2], checked);
        assert!(longest.encode_utf16().count() < NOTIFYICONDATAW::default().szTip.len());
    }
}
