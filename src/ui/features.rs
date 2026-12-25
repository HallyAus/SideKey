use super::*;
use std::time::Instant;

// Only a device whose own reading is missing can request a retry. If the
// keyboard wakes a few seconds after the mouse it gets its own opportunity.
fn recover_levels(
    last: &mut [Option<Instant>; 2],
    online: [bool; 2],
    levels: [Option<u8>; 2],
    now: Instant,
) -> bool {
    let mut due = false;
    for i in 0..2 {
        if online[i]
            && levels[i].is_none()
            && last[i].is_none_or(|t| now.saturating_duration_since(t).as_secs() >= 60)
        {
            last[i] = Some(now);
            due = true;
        }
    }
    due
}

#[cfg(test)]
#[test]
fn independent_recovery_checks_wait_for_evidence_and_coalesce() {
    use std::time::Duration;
    let now = Instant::now();
    let mut last = [None, None];
    assert!(!recover_levels(
        &mut last,
        [false, false],
        [None, None],
        now
    ));
    assert!(recover_levels(&mut last, [true, false], [None, None], now));
    assert!(!recover_levels(&mut last, [true, false], [None, None], now));
    let later = now + Duration::from_secs(3);
    assert!(recover_levels(
        &mut last,
        [true, true],
        [Some(55), None],
        later
    ));
    assert!(!recover_levels(
        &mut last,
        [true, true],
        [None, None],
        later
    ));
    let due = now + Duration::from_secs(60);
    assert!(!recover_levels(
        &mut last,
        [true, true],
        [Some(55), Some(68)],
        due
    ));
    assert!(recover_levels(&mut last, [true, true], [None, None], due));
    assert!(!recover_levels(&mut last, [true, true], [None, None], due));
}

#[derive(Default)]
pub(super) struct Devices {
    pub controls: [Vec<battery::Control>; 2],
    pub channels: [hosts::Paired; 2],
    result: Option<Result<&'static str, String>>,
}
enum Request {
    Poll,
    Set(usize, battery::Control, i32),
    Switch(Vec<(usize, hosts::Paired)>, u8),
}

// Only ask the receiver for the information a visible page can use.
// In particular a tray check never needs DPI, backlight or host discovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Poll {
    Battery,
    Details,
    Controls,
    Channels,
}
impl Poll {
    pub(super) fn for_page(page: u32) -> Self {
        match page {
            DEVICE | KEYINFO => Self::Details,
            M_HW | K_HW => Self::Controls,
            M_SWITCH | K_SWITCH | TOOLS => Self::Channels,
            _ => Self::Battery,
        }
    }
}
fn switch(devices: Vec<(usize, hosts::Paired)>, channel: u8) -> Result<&'static str, String> {
    for (n, (device, seen)) in devices.into_iter().enumerate() {
        if let Err(e) = hosts::switch(device, &seen, channel) {
            return Err(if n == 0 {
                format!("Switch not confirmed. Check the physical Easy-Switch key.\n{e}")
            } else {
                format!("The keyboard switch was sent but the mouse switch was not confirmed.\n{e}")
            });
        }
    }
    Ok("Switch requested")
}
impl App {
    pub(super) unsafe fn arm_edge(&self) {
        if self.reading.get()
            || self.edge.borrow().is_some()
            || !matches!(self.page.get(), M_SWITCH | K_SWITCH)
        {
            return;
        }
        if self.service.borrow().is_some() {
            self.prompt("Pause shortcuts to release the physical buttons before switching.");
            return;
        }
        let Ok(channels) = self.hardware.lock().map(|v| v.channels.clone()) else {
            return;
        };
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let mut options = Vec::new();
        for target in 0..3u8 {
            if !channels[0].can_switch(target) {
                continue;
            }
            for both in [false, true] {
                if both && !channels[1].can_switch(target) {
                    continue;
                }
                for right in [false, true] {
                    let label = format!(
                        "{} edge   /   {} to channel {}",
                        if right { "Right" } else { "Left" },
                        if both { "Both" } else { "Mouse" },
                        target + 1
                    );
                    options.push((right, target, both, label));
                    AppendMenuW(
                        menu,
                        MF_STRING,
                        options.len(),
                        wide(&options.last().unwrap().3).as_ptr(),
                    );
                }
            }
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        let id = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            p.x,
            p.y,
            0,
            self.h,
            null(),
        );
        DestroyMenu(menu);
        if id < 1 {
            return;
        }
        let Some((right, channel, both, title)) = options.get(id as usize - 1) else {
            return;
        };
        let detail=format!("{title}\n\nEnable one switch for the next five minutes? Start inside the desktop. Hold Ctrl against the selected outer edge for one second, then release Ctrl there. Press Esc or use the tray menu to cancel.\n\nInput will leave this PC. Use the physical Easy-Switch buttons to return. The same channel number may refer to different computers. No clipboard or files will transfer.");
        if msg(self.h, &detail, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
            return;
        }
        if self.service.borrow().is_some() || self.reading.get() {
            self.prompt("Check the current channels and try again.");
            return;
        }
        if SetTimer(self.h, 46, 50, None) == 0 {
            self.prompt("Could not start the edge timer.");
            return;
        }
        self.edge.replace(Some((
            crate::edge::Edge::new(*right, *channel, *both),
            channels,
        )));
        self.status.set("Edge switch ready");
        self.invalidate()
    }
    pub(super) unsafe fn cancel_edge(&self) {
        KillTimer(self.h, 46);
        if self.edge.borrow_mut().take().is_some() {
            self.status.set("");
            self.invalidate()
        }
    }
    pub(super) unsafe fn edge_tick(&self) {
        use crate::edge::Outcome;
        let mut p = POINT::default();
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let right = left
            .saturating_add(GetSystemMetrics(SM_CXVIRTUALSCREEN))
            .saturating_sub(1);
        let cancel = GetCursorPos(&mut p) == 0
            || GetAsyncKeyState(VK_ESCAPE as i32) < 0
            || self.service.borrow().is_some()
            || self.writing.get()
            || IsWindowEnabled(self.h) == 0;
        let ctrl = GetAsyncKeyState(VK_CONTROL as i32) < 0;
        let clear = [
            VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON,
        ]
        .iter()
        .all(|v| GetAsyncKeyState(*v as i32) >= 0);
        let outcome = self
            .edge
            .borrow_mut()
            .as_mut()
            .map(|(e, _)| e.tick(p.x, left, right, ctrl, cancel || !clear));
        match outcome {
            Some(Outcome::Wait) => {}
            Some(Outcome::Switch) if !self.reading.get() && clear && !ctrl && !cancel => {
                let state = self.edge.borrow_mut().take();
                KillTimer(self.h, 46);
                if let Some((edge, channels)) = state {
                    let mut devices = Vec::new();
                    if edge.both {
                        devices.push((1, channels[1].clone()))
                    }
                    devices.push((0, channels[0].clone()));
                    self.status.set("Switching…");
                    self.worker(Request::Switch(devices, edge.channel));
                }
            }
            _ => self.cancel_edge(),
        }
    }
    // Cached percentages are display hints only. They must not suppress a
    // retry when the receiver becomes available or appear on a live badge.
    pub(super) fn live_levels(&self) -> [Option<u8>; 2] {
        if self.link.get() == battery::Link::Detected {
            self.batteries.get()
        } else {
            [None; 2]
        }
    }
    // One extra read on recovery when an earlier read missed a device.
    // A stream of status changes cannot make us continuously poll Bolt.
    pub(super) unsafe fn recheck_levels(&self, online: [bool; 2]) {
        let visible = IsWindowVisible(self.h) != 0 && IsIconic(self.h) == 0;
        let wants_read = {
            let cfg = self.saved.borrow();
            visible || cfg.battery_alerts() || cfg.battery_history || cfg.tray_battery
        };
        if !wants_read
            || self.paused.get()
            || self.insights.suspending.get()
            || self.insights.ending_session.get()
        {
            return;
        }
        // Do not reserve another read on the basis of the *previous*
        // sample. The current transaction may return that device's level.
        if self.reading.get() {
            self.recheck_when_done.set(true);
            return;
        }
        if self.battery_time.get().is_none() && self.link.get() != battery::Link::Busy {
            return;
        }
        let mut last = self.last_recheck.get();
        if !recover_levels(
            &mut last,
            online,
            self.live_levels(),
            std::time::Instant::now(),
        ) {
            return;
        }
        self.last_recheck.set(last);
        self.refresh_battery();
    }
    pub(super) unsafe fn refresh_battery(&self) {
        self.worker(Request::Poll)
    }
    unsafe fn worker(&self, req: Request) {
        if self.holding_dpi() {
            if matches!(req, Request::Poll) {
                self.queued.set(true);
            } else {
                self.prompt("Release the precision shortcut before changing the device.");
            }
            return;
        }
        if self.reading.replace(true) {
            return;
        }
        self.writing.set(!matches!(req, Request::Poll));
        self.insights.pending_dpi.set(match &req {
            Request::Set(0, c, value) if c.id == "dpi" => Some(*value),
            _ => None,
        });
        if self.writing.get() {
            self.cancel_edge();
            self.status.set("Working…")
        }
        let info = self.hardware.clone();
        let history = (self.saved.borrow().battery_history
            && !self.paused.get()
            && !self.path.as_os_str().is_empty()
            && !cfg!(test))
        .then(|| (self.path.clone(), self.insights.history.clone()));
        let live = self.live.clone();
        let hwnd = self.h as usize;
        let poll = if IsWindowVisible(self.h) != 0 && IsIconic(self.h) == 0 {
            Poll::for_page(self.page.get())
        } else {
            Poll::Battery
        };
        let result = std::thread::Builder::new()
            .name("SideKey receiver".into())
            .spawn(move || {
                let result = match req {
                    Request::Poll => None,
                    Request::Set(d, c, v) => {
                        Some(battery::update(d, &c.id, c.value, v).map(|_| "Change verified"))
                    }
                    Request::Switch(devices, channel) => Some(switch(devices, channel)),
                };
                let (levels, link) = battery::reading();
                if let Some((path, store)) = history {
                    let trends = crate::battery_history::record(&path, levels);
                    if let Ok(mut guard) = store.lock() {
                        *guard = Some(trends.map_err(|_| ()));
                    }
                }
                let [m, k] = levels.map(|v| v.unwrap_or(255) as usize);
                let readings = if poll == Poll::Details {
                    battery::live_settings()
                } else {
                    Default::default()
                };
                if let Ok(mut data) = live.lock() {
                    *data = readings
                }
                let controls = if poll == Poll::Controls {
                    battery::controls()
                } else {
                    Default::default()
                };
                let channels = if poll == Poll::Channels {
                    hosts::both()
                } else {
                    Default::default()
                };
                if let Ok(mut data) = info.lock() {
                    *data = Devices {
                        controls,
                        channels,
                        result,
                    }
                }
                PostMessageW(hwnd as HWND, WM_APP_BATTERY, m | (k << 8), link as isize);
            });
        if result.is_err() {
            self.insights.show_battery.set(false);
            self.insights.pending_dpi.set(None);
            self.reading.set(false);
            self.writing.set(false);
            self.prompt("Could not start the receiver worker.")
        }
        self.invalidate()
    }
    pub(super) unsafe fn finish_read(&self, levels: [Option<u8>; 2]) {
        self.reading.set(false);
        self.writing.set(false);
        if levels.iter().any(Option::is_some) {
            self.link.set(battery::Link::Detected);
        }
        // Busy is not a new measurement. Preserve the prior reading and
        // timestamp for display only. Notifications use the new sample.
        if self.link.get() != battery::Link::Busy {
            self.batteries.set(levels);
            let mut checked = SYSTEMTIME::default();
            windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut checked);
            self.battery_time.set(Some(checked));
        }
        if !self.paused.get() {
            if let Some(s) = self.service.borrow().as_ref() {
                s.seen_devices(levels.map(|value| value.is_some()));
            }
        }
        let mut low = self.low.get();
        let warnings = notices::low_changes(
            &mut low,
            levels,
            !self.paused.get() && self.saved.borrow().battery_alerts(),
        );
        self.low.set(low);
        if self.insights.show_battery.replace(false) && !warnings.contains(&true) {
            let [mouse, keys] =
                levels.map(|p| p.map_or_else(|| "unavailable".into(), |n| format!("{n}%")));
            self.announce(
                &format!("Mouse   {mouse}      •      Keyboard   {keys}"),
                false,
            );
        }
        let result = self
            .hardware
            .lock()
            .ok()
            .and_then(|mut data| data.result.take());
        let dpi = self.insights.pending_dpi.take();
        match result {
            Some(Err(e)) => {
                self.status.set("Check device");
                self.prompt(&e)
            }
            Some(Ok(s)) => {
                self.status.set(s);
                if let Some(value) = dpi {
                    self.announce(&format!("Mouse   •   {value} DPI"), false);
                }
            }
            None => {}
        }
        if warnings.contains(&true) {
            let text = warnings
                .into_iter()
                .enumerate()
                .filter(|(_, warn)| *warn)
                .map(|(i, _)| {
                    format!(
                        "{} battery at {}%",
                        if i == 0 {
                            self.mouse_name()
                        } else {
                            self.key_name()
                        },
                        levels[i].unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            self.notify(&text);
        }
        let check_again = self.recheck_when_done.replace(false);
        if self.queued.replace(false) && !self.reading.get() {
            self.refresh_battery()
        } else if check_again {
            let online = self
                .service
                .borrow()
                .as_ref()
                .map(|s| s.online())
                .unwrap_or_default();
            self.recheck_levels(online);
        }
        if !self.reading.get() && self.resume_pending.replace(false) && self.paused.get() {
            self.paused.set(false);
            self.apply();
        }
        self.update_tip();
        self.invalidate()
    }
    pub(super) unsafe fn change(&self, row: usize) {
        if self.reading.get() || !matches!(self.page.get(), M_HW | K_HW) {
            return;
        }
        let d = usize::from(self.page.get() == K_HW);
        let Some(c) = self
            .hardware
            .lock()
            .ok()
            .and_then(|v| v.controls[d].get(row).cloned())
        else {
            return;
        };
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (n, group) in c.choices.chunks(18).enumerate() {
            let m = if c.choices.len() > 18 {
                let sub = CreatePopupMenu();
                if sub.is_null() {
                    continue;
                }
                let name = format!("{}  to  {}", group[0].1, group.last().unwrap().1);
                if AppendMenuW(menu, MF_POPUP, sub as usize, wide(&name).as_ptr()) == 0 {
                    DestroyMenu(sub);
                    continue;
                }
                sub
            } else {
                menu
            };
            for (i, (value, label)) in group.iter().enumerate() {
                AppendMenuW(
                    m,
                    MF_STRING | if *value == c.value { MF_CHECKED } else { 0 },
                    1 + n * 18 + i,
                    wide(&label.replace('&', "&&")).as_ptr(),
                );
            }
        }
        let mut point = POINT::default();
        GetCursorPos(&mut point);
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
        if choice <= 0 {
            return;
        }
        let Some(&(value, ref label)) = c.choices.get(choice as usize - 1) else {
            return;
        };
        if value == c.value {
            return;
        }
        let Some((_, prev)) = c.choices.iter().find(|(v, _)| *v == c.value) else {
            return;
        };
        let name = if d == 0 {
            self.mouse_name()
        } else {
            self.key_name()
        };
        if msg(self.h,&format!("Change {} on {name} from {prev} to {label} now?\n\nThis changes the device directly. Options+ may also manage this setting.",c.label),MB_YESNO|MB_DEFBUTTON2|MB_ICONQUESTION)==IDYES{
            if self.reading.get(){self.prompt("A refresh started. Check the current value and try again.");return}
            self.worker(Request::Set(d,c,value))
        }
    }
    pub(super) unsafe fn switch_to(&self, n: u8, both: bool) {
        if self.reading.get() || !matches!(self.page.get(), M_SWITCH | K_SWITCH) {
            return;
        }
        let keyboard = self.page.get() == K_SWITCH;
        let Ok(channels) = self.hardware.lock().map(|v| v.channels.clone()) else {
            return;
        };
        let indexes = if both {
            vec![1, 0]
        } else {
            vec![usize::from(keyboard)]
        };
        let devices: Vec<_> = indexes
            .into_iter()
            .map(|i| (i, channels[i].clone()))
            .collect();
        if devices.iter().any(|(_, p)| !p.can_switch(n)) {
            return;
        }
        if self.service.borrow().is_some() {
            self.prompt(
                "Pause shortcuts before switching computers to release the hardware buttons.",
            );
            return;
        }
        let name = if both {
            "both devices"
        } else if keyboard {
            self.key_name()
        } else {
            self.mouse_name()
        };
        if msg(self.h,&format!("Switch {name} to channel {}?\n\nInput will leave this PC. Use the physical Easy-Switch buttons to return. Check that each device is paired with the intended computer on that channel.",n+1),MB_ICONWARNING|MB_YESNO|MB_DEFBUTTON2)==IDYES{
            if self.reading.get(){self.prompt("A refresh started. Check the channels and try again.");return}
            self.worker(Request::Switch(devices,n))
        }
    }
    pub(super) unsafe fn notify(&self, text: &str) {
        // Low battery opt-in is checked by the caller. A device recovery or
        // shortcut failure must remain visible even with lock alerts off.
        if !self.tray.get() {
            return;
        }
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as _,
            hWnd: self.h,
            uID: 1,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO | NIIF_NOSOUND,
            ..Default::default()
        };
        for (dest, ch) in n.szInfo.iter_mut().take(255).zip(text.encode_utf16()) {
            *dest = ch
        }
        n.szInfoTitle[..7].copy_from_slice(&wide("SideKey")[..7]);
        Shell_NotifyIconW(NIM_MODIFY, &n);
    }
    pub(super) unsafe fn route(&self, b: Binding, target: HWND) {
        if self.paused.get()
            || target.is_null()
            || GetForegroundWindow() != target
            || target == self.h
            || !b.valid(3)
        {
            return;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(target, &mut pid);
        if pid == 0 || pid == windows_sys::Win32::System::Threading::GetCurrentProcessId() {
            return;
        }
        let ok = match b.action {
            OPEN_CODEX | OPEN_CHATGPT => {
                if let Err(e) = crate::assistants::open(b.action, self.h) {
                    self.notify(e);
                    false
                } else {
                    true
                }
            }
            42..=48 => {
                let cfg = {
                    let saved = self.saved.borrow();
                    if b.action == crate::model::RING
                        && saved.profiles.iter().any(|p| p.ring.is_some())
                    {
                        let Some(path) = profiles::executable(target) else {
                            return;
                        };
                        saved.actions.scoped(saved.resolve(&path))
                    } else {
                        saved.actions.clone()
                    }
                };
                actions::trigger(self.h, &cfg, b.action, target);
                true
            }
            49..=51 => spotlight::toggle(b.action),
            _ => input::emit(b, target as usize),
        };
        if ok && b.action == MICROPHONE {
            self.microphone_check();
        }
        if !ok {
            self.status.set("Shortcut blocked");
            self.invalidate()
        }
    }
    pub(super) unsafe fn foreground(&self) {
        if self.paused.get() || self.watch.borrow().is_none() {
            return;
        }
        if self.saved.borrow().indicators {
            if let Some(name) = profiles::current_name(&self.saved.borrow(), GetForegroundWindow())
            {
                if self.active_name.borrow().as_ref() != Some(&name) {
                    self.active_name.replace(Some(name.clone()));
                    self.announce(&format!("Profile   •   {name}"), false);
                }
            }
        }
        let keys = profiles::current(&self.saved.borrow(), GetForegroundWindow());
        if self.keymap.get() == Some(keys) {
            return;
        }
        self.shortcuts.borrow_mut().take();
        self.keymap.set(None);
        match keyboard::Shortcuts::start(&keys, self.h) {
            Ok(s) => {
                self.shortcuts.replace(s);
                self.keymap.set(Some(keys));
                if self.status.get() == "Key conflict" {
                    self.status.set("");
                    self.invalidate()
                }
            }
            Err(_) => {
                self.status.set("Key conflict");
                self.notify("A key in this app profile is already in use. Keyboard mappings have stopped for this app.");
                self.invalidate()
            }
        }
        self.update_tip();
    }
    pub(super) unsafe fn backup(&self, write: bool) {
        let Some(p) = profiles::choose(self.h, write) else {
            return;
        };
        if p == self.path {
            self.prompt("Choose a separate file for the backup.");
            return;
        }
        let cfg = self.edit.borrow().clone();
        if write {
            match profiles::export(&p, &cfg) {
                Ok(()) => self.status.set("Backup saved"),
                Err(e) => self.prompt(&e),
            }
        } else {
            match profiles::import(&p, &cfg) {
                Ok(new) => {
                    let hint = if new.special.active() {
                        "\nThis backup includes physical button mappings."
                    } else {
                        ""
                    };
                    if msg(self.h,&format!("Load {} profiles into the editor? This replaces any unsaved work. Only import trusted backups. Review shortcuts and Smart Actions before saving.{hint}\n\nYour sign-in preference will stay unchanged.",new.profiles.len()),MB_YESNO|MB_ICONWARNING|MB_DEFBUTTON2)==IDYES{
                        self.edit.replace(new);self.refresh(0);
                    }
                }
                Err(e) => self.prompt(&e),
            }
        }
        self.invalidate()
    }
}
