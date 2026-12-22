use super::*;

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
    fn tray_state(&self) -> &'static str {
        if self.resume_pending.get() {
            return "Waiting to resume";
        }
        if self.paused.get() {
            return "Paused";
        }
        let cfg = self.saved.borrow();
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
        } else if self.service.borrow().is_some()
            || self.hooks.borrow().is_some()
            || self.shortcuts.borrow().is_some()
        {
            "Shortcuts on"
        } else if self.watch.borrow().is_some() {
            "App profiles on"
        } else if cfg.notifications {
            "Notifications on"
        } else {
            "No active shortcuts"
        }
    }
    pub(super) fn fill_tip(&self, n: &mut NOTIFYICONDATAW) {
        let text = tip_text(
            self.tray_state(),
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
        Shell_NotifyIconW(NIM_MODIFY, &n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
