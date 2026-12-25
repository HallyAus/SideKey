use crate::{devices, input, model::*, startup};
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    path::PathBuf,
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            Controls::{Dialogs::*, *},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
};

use crate::{actions, battery, hosts, keyboard, pointer, profiles, special, spotlight};
mod art;
mod draw;
mod features;
mod guide;
mod indicator;
mod insights;
pub(crate) mod notices;
mod studio;
const STUDIO: u32 = 240;
const UNDO_EDIT: u32 = 241;
const RESTORE_EDIT: u32 = 242;
const TRAY_BATTERY: u32 = 243;
const GLOBAL_RING: u32 = 244;
const STUDIO_REFRESH: u32 = 245;
const GUIDE_PREVIEW: u32 = 246;
const REVIEW_CONFLICT: u32 = 247;
const PRESSES: u32 = 250;
const SAMPLE: usize = 124;
const GUIDE_TIMEOUT: usize = 125;
mod precision;
mod transfer;
mod tray;
const SHARING: u32 = 180;
const TOOLS: u32 = 181;
const PACKS: u32 = 182;
const SEND_TEXT: u32 = 183;
const SEND_FILE: u32 = 184;
const SEND_PROFILE: u32 = 185;
const SYNC_REFRESH: u32 = 186;
const SYNC_LOCAL: u32 = 187;
const ITEM: u32 = 190;
const OLDER: u32 = 194;
const NEWER: u32 = 195;
const TRANSFER_DONE: u32 = WM_APP + 61;
const ACTIVE_INPUT: u32 = WM_APP + 62;
const TRAFFIC_DONE: u32 = WM_APP + 74;
const INSIGHTS: u32 = 211;
const HISTORY: u32 = 212;
const PRECISION: u32 = 213;
const INDICATORS: u32 = 214;
const STATS_REFRESH: u32 = 215;
const ALERTS: u32 = 216;
const LOCK_CAPS: u32 = 217;
const LOCK_SCROLL: u32 = 219;
const LOW_BATTERY: u32 = 220;
const PREVIEW_LOCK: u32 = 221;
const SELECT_END: u32 = SELECT + ACTIONS.len() as u32 - 1;
const W: i32 = 1012;
const H: i32 = 558;
const HOME: u32 = 1;
const MOUSE: u32 = 2;
const KEYS: u32 = 3;
const POINTING: u32 = 4;
const DEVICE: u32 = 5;
const KEYINFO: u32 = 6;
const SETTINGS: u32 = 7;
const SAVE: u32 = 10;
const PROFILE: u32 = 11;
const ADD: u32 = 12;
const REMOVE: u32 = 13;
const RESET: u32 = 14;
const STARTUP: u32 = 15;
const BACK: u32 = 16;
const CANCEL: u32 = 17;
const CUSTOMIZE: u32 = 18;
const GESTURES: u32 = 19;
const REFRESH: u32 = 20;

const HOT: u32 = 25;
const SEARCH: u32 = 26;
const NEXT: u32 = 27;
const PREV: u32 = 28;
const ROW: u32 = 40;
const SELECT: u32 = 300;
const SPECIAL_KEYS: u32 = 60;
const M_HW: u32 = 61;
const K_HW: u32 = 62;
const M_SWITCH: u32 = 63;
const K_SWITCH: u32 = 64;
const ACTIONS_EDITOR: u32 = 65;
const EXPORT: u32 = 66;
const IMPORT: u32 = 67;
const NOTICES: u32 = 68;
const PRESENT: u32 = 69;
const OVERLAY: u32 = 70;
const UPDATE: u32 = 80;
const SWITCH: u32 = 90;
const REVERT: u32 = 94;
const MIGRATE: u32 = 95;
const STOP_EFFECT: u32 = 96;
const ARM_EDGE: u32 = 97;
const CANCEL_EDGE: u32 = 98;
const OPEN: u32 = 150;
const PAUSE: u32 = 151;
const EXIT: u32 = 152;
const ADJUST: u32 = 160;
const APPLY: u32 = 170;
const TRAY: u32 = WM_APP + 21;
const REOPEN: u32 = WM_APP + 22;
const STYLE: u32 = WS_SYSMENU | WS_CAPTION | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
const CLASS: *const u16 = w!("SideKey.Desktop.1");
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
unsafe fn msg(h: HWND, s: &str, style: u32) -> i32 {
    MessageBoxW(h, wide(s).as_ptr(), w!("SideKey"), style)
}
type HardwareViews = [Vec<(String, String)>; 2];
struct App {
    journal: RefCell<studio::Journal>,
    review: RefCell<Option<String>>,
    stats: Cell<studio::Stats>,
    guide: Cell<HWND>,
    insights: insights::Insights,
    precision: RefCell<Option<precision::Precision>>,
    indicator: indicator::Overlay,
    preview_on: Cell<bool>,
    mic_pending: Cell<bool>,
    active_name: RefCell<Option<String>>,
    board: transfer::Board,
    hardware: std::sync::Arc<std::sync::Mutex<features::Devices>>,
    queued: Cell<bool>,
    recheck_when_done: Cell<bool>,
    resume_pending: Cell<bool>,
    options_available: Cell<bool>,
    writing: Cell<bool>,
    low: Cell<[bool; 2]>,
    locks: Cell<[bool; 3]>,
    watch: RefCell<Option<profiles::Watch>>,
    keymap: Cell<Option<keyboard::Keyboard>>,
    service: RefCell<Option<special::Service>>,
    edge: RefCell<Option<(crate::edge::Edge, [hosts::Paired; 2])>>,
    live: std::sync::Arc<std::sync::Mutex<HardwareViews>>,
    h: HWND,
    dpi: Cell<i32>,
    fonts: Cell<[HFONT; 6]>,
    path: PathBuf,
    source: RefCell<Option<Vec<u8>>>,
    saved: RefCell<Config>,
    edit: RefCell<Config>,
    index: Cell<usize>,
    icon: HICON,
    device: devices::DeviceInfo,
    prefs: devices::Preferences,
    tray: Cell<bool>,
    taskbar: u32,
    paused: Cell<bool>,
    hooks: RefCell<Option<input::Hooks>>,
    shortcuts: RefCell<Option<keyboard::Shortcuts>>,
    preview: Cell<Option<usize>>,
    status: Cell<&'static str>,
    page: Cell<u32>,
    slot: Cell<Option<usize>>,
    wheel: Cell<usize>,
    custom: Cell<bool>,
    query: RefCell<String>,
    #[cfg(test)]
    clipped: RefCell<Vec<String>>,
    targets: RefCell<Vec<(u32, RECT)>>,
    hover: Cell<u32>,
    pressed: Cell<u32>,
    current: Cell<Option<pointer::Pointer>>,
    pending: Cell<Option<pointer::Pointer>>,
    batteries: Cell<[Option<u8>; 2]>,
    battery_time: Cell<Option<SYSTEMTIME>>,
    last_recheck: Cell<[Option<std::time::Instant>; 2]>,
    link: Cell<battery::Link>,
    reading: Cell<bool>,
    start_ok: Cell<bool>,
}
const WM_APP_BATTERY: u32 = WM_APP + 26;
thread_local! {static INSTANCE:RefCell<Option<Rc<App>>>=const{RefCell::new(None)};}
impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            for f in self.fonts.get() {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
        }
    }
}
impl App {
    fn px(&self, x: i32) -> i32 {
        (x * self.dpi.get() + 48) / 96
    }
    fn dirty(&self) -> bool {
        *self.edit.borrow() != *self.saved.borrow()
    }
    unsafe fn child(&self, id: u32) -> HWND {
        GetDlgItem(self.h, id as i32)
    }
    unsafe fn send(&self, id: u32, m: u32, a: usize, b: isize) -> isize {
        SendMessageW(self.child(id), m, a, b)
    }
    unsafe fn invalidate(&self) {
        InvalidateRect(self.h, null(), 0);
    }
    unsafe fn prompt(&self, s: &str) {
        msg(self.h, s, MB_OK | MB_ICONWARNING);
    }
    unsafe fn add(
        &self,
        id: u32,
        class: *const u16,
        caption: &str,
        style: u32,
    ) -> Result<(), String> {
        let c = CreateWindowExW(
            0,
            class,
            wide(caption).as_ptr(),
            WS_CHILD | WS_TABSTOP | WS_VISIBLE | style,
            0,
            0,
            1,
            1,
            self.h,
            id as usize as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        if c.is_null() {
            return Err(format!("Windows could not create control {id}."));
        }
        Ok(())
    }

    unsafe fn init(&self) -> Result<(), String> {
        self.add(SEARCH, w!("EDIT"), "", ES_AUTOHSCROLL as u32)?;
        self.add(HOT, HOTKEY_CLASSW, "", 0)?;
        ShowWindow(self.child(SEARCH), SW_HIDE);
        ShowWindow(self.child(HOT), SW_HIDE);
        self.send(SEARCH, EM_SETCUEBANNER, 1, w!("Search actions") as isize);
        self.send(SEARCH, EM_SETLIMITTEXT, 64, 0);
        let dark = 1i32;
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            self.h,
            20,
            (&dark as *const i32).cast(),
            4,
        );
        self.layout();
        Ok(())
    }
    unsafe fn layout(&self) {
        let fonts = [
            (13, 400),
            (15, 400),
            (15, 600),
            (27, 700),
            (12, 600),
            (19, 600),
        ]
        .map(|(sz, wt)| {
            CreateFontW(
                -self.px(sz),
                0,
                0,
                0,
                wt,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                w!("Segoe UI"),
            )
        });
        let old = self.fonts.replace(fonts);
        for (id, y) in [(SEARCH, 75), (HOT, 202)] {
            self.send(id, WM_SETFONT, fonts[1] as usize, 0);
            MoveWindow(
                self.child(id),
                self.px(704),
                self.px(y),
                self.px(278),
                self.px(26),
                1,
            );
        }
        for f in old {
            if !f.is_null() {
                DeleteObject(f);
            }
        }
        self.invalidate();
    }
    fn hit(&self, x: i32, y: i32) -> u32 {
        self.targets
            .borrow()
            .iter()
            .rev()
            .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            .map_or(0, |i| i.0)
    }
    fn candidates(&self) -> Vec<usize> {
        let q = self.query.borrow().to_lowercase();
        let mut order = vec![
            0,
            1,
            2,
            42,
            OPEN_CODEX as usize,
            OPEN_CHATGPT as usize,
            5,
            6,
            7,
            8,
            9,
            43,
            44,
            45,
            46,
            47,
            48,
            49,
            50,
            51,
            21,
            23,
            27,
            28,
            31,
            32,
        ];
        order.extend(
            (3..crate::model::RING as usize)
                .filter(|i| !matches!(i, 5..=9 | 21 | 23 | 27 | 28 | 31 | 32)),
        );
        order.extend(
            (52..ACTIONS.len())
                .filter(|&id| !matches!(id as u8, OPEN_CODEX | OPEN_CHATGPT | GUIDE)),
        );
        if self.page.get() == PRESSES && self.slot.get().is_some_and(|s| (6..9).contains(&s)) {
            order.insert(1, GUIDE as usize);
        }
        let cfg = self.edit.borrow();
        order.retain(|&i| {
            let (label, name, ..) = ACTIONS[i];
            (i != GESTURE as usize
                || self.page.get() == PRESSES && self.slot.get().is_some_and(|s| s < 3)
                || self.page.get() == MOUSE
                    && self.slot.get().is_some_and(|s| s < 3 || matches!(s, 5 | 6)))
                && (label.to_lowercase().contains(&q)
                    || name.to_lowercase().contains(&q)
                    || (i == 0
                        && self.page.get() == GESTURES
                        && self.index.get() != 0
                        && "use all apps inherit".contains(&q))
                    || ((43..=48).contains(&i)
                        && cfg
                            .actions
                            .title(Binding::preset(i as u8))
                            .to_lowercase()
                            .contains(&q)))
        });
        order
    }
    fn label(&self, b: Binding) -> String {
        if self.page.get() == PRESSES && self.slot.get().is_some_and(|s| s >= 3) && b.action == 0 {
            "Off".into()
        } else if self.page.get() == GESTURES && self.index.get() != 0 && b.action == 0 {
            "Use All apps".into()
        } else if (43..=48).contains(&b.action) || b.action == CUSTOM {
            self.edit.borrow().actions.title(b)
        } else {
            ACTIONS[b.action as usize].0.into()
        }
    }
    fn binding(&self, i: usize) -> Binding {
        let edit = self.edit.borrow();
        if self.page.get() == PRESSES {
            edit.profiles[self.index.get()].press(i)
        } else if self.page.get() == KEYS {
            profiles::keys(&edit, self.index.get())[i]
        } else if self.page.get() == SPECIAL_KEYS {
            edit.special.keys[i]
        } else if self.page.get() == MOUSE && i >= 5 {
            if i == 5 {
                edit.special.thumb
            } else {
                edit.special.top
            }
        } else if self.page.get() == GESTURES {
            if self.index.get() == 0 {
                edit.gestures[i]
            } else {
                edit.profiles[self.index.get()].gestures.unwrap_or_default()[i]
            }
        } else {
            edit.profiles[self.index.get()].buttons[i]
        }
    }
    unsafe fn drawer(&self, idx: Option<usize>) {
        self.slot.set(idx);
        self.wheel.set(0);
        self.custom.set(false);
        self.hover.set(0);
        SetWindowTextW(self.child(SEARCH), w!(""));
        self.query.borrow_mut().clear();
        ShowWindow(
            self.child(SEARCH),
            if idx.is_some() { SW_SHOWNA } else { SW_HIDE },
        );
        ShowWindow(self.child(HOT), SW_HIDE);
        SetFocus(self.h);
        self.invalidate()
    }
    unsafe fn refresh(&self, index: usize) {
        self.index.set(index);
        self.drawer(None);
        self.status.set("");
    }
    unsafe fn page(&self, p: u32) {
        if !cfg!(test)
            && self.page.get() == POINTING
            && self.pending.get() != self.current.get()
            && msg(
                self.h,
                "Discard the pending Windows pointer changes?",
                MB_YESNO | MB_ICONQUESTION,
            ) != IDYES
        {
            return;
        }
        self.page.set(p);
        KillTimer(self.h, SAMPLE);
        if p == STUDIO {
            self.review_draft();
            self.start_stats();
            if self.insights.traffic.lock().is_ok_and(|u| u.is_none()) {
                self.read_insights();
            }
        }
        self.status.set("");
        if p == INSIGHTS && !cfg!(test) && !self.path.as_os_str().is_empty() {
            self.read_insights()
        }
        if p == TOOLS {
            self.options_available.set(crate::maintenance::installed());
        }
        if p == SHARING && !cfg!(test) && !self.path.as_os_str().is_empty() {
            self.transfer(SYNC_LOCAL)
        }
        if !cfg!(test)
            && !self.path.as_os_str().is_empty()
            && features::Poll::for_page(p) != features::Poll::Battery
        {
            if self.reading.get() {
                self.queued.set(true)
            } else {
                self.refresh_battery()
            }
        }
        self.preview.set(None);
        self.drawer(None);
        if p == POINTING {
            let v = pointer::read().ok();
            self.current.set(v);
            self.pending.set(v);
        }
    }
    unsafe fn assign(&self, b: Binding) {
        let Some(i) = self.slot.get() else { return };
        if self.page.get() == PRESSES {
            self.assign_press(i, b);
            return;
        }
        if self.page.get() == KEYS {
            let mut proposed = profiles::keys(&self.edit.borrow(), self.index.get());
            proposed[i] = b;
            if let Err(e) = keyboard::check(&proposed) {
                self.prompt(&e);
                return;
            }
            let idx = self.index.get();
            if idx == 0 {
                self.edit.borrow_mut().keyboard = proposed
            } else {
                self.edit.borrow_mut().profiles[idx].keys = Some(proposed)
            }
        } else if self.page.get() == SPECIAL_KEYS || (self.page.get() == MOUSE && i >= 5) {
            let mut spec = self.edit.borrow().special.clone();
            if self.page.get() == SPECIAL_KEYS {
                spec.keys[i] = b
            } else if i == 5 {
                spec.thumb = b
            } else {
                spec.top = b
            }
            if !spec.valid() {
                self.prompt("Choose a valid shortcut. A custom key needs Ctrl, Alt or Shift.");
                return;
            }
            self.edit.borrow_mut().special = spec;
        } else {
            if !b.valid(if self.page.get() == GESTURES { 3 } else { i }) {
                self.prompt("Choose a valid shortcut.");
                return;
            }
            if self.page.get() == GESTURES {
                self.edit.borrow_mut().set_gesture(self.index.get(), i, b);
            } else {
                self.edit.borrow_mut().profiles[self.index.get()].buttons[i] = b;
            }
        }
        self.status.set("");
        self.drawer(None);
    }
    unsafe fn clear_hook_posts(&self) {
        // Stop old posts from invoking an action after a configuration swap.
        let mut msg = MSG::default();
        for id in [
            input::UI_ACTION,
            input::GUIDE_VISIBILITY,
            input::MICROPHONE_USED,
        ] {
            while PeekMessageW(&mut msg, self.h, id, id, PM_REMOVE) != 0 {}
        }
        self.hide_guide();
    }
    unsafe fn stop(&self) -> Result<(), String> {
        self.dismiss();
        self.cancel_mic();
        self.active_name.take();
        let dpi = self.precision.take().map(|mut p| p.finish()).transpose();
        self.cancel_edge();
        actions::cancel();
        self.hide_guide();
        spotlight::cancel();
        self.stop_locks();
        self.hooks.borrow_mut().take();
        self.clear_hook_posts();
        self.watch.borrow_mut().take();
        self.shortcuts.borrow_mut().take();
        self.keymap.set(None);
        let buttons = self.service.take().map(special::Service::stop).transpose();
        dpi?;
        buttons?;
        Ok(())
    }
    unsafe fn activate(&self, cfg: &Config) -> Result<(), String> {
        self.stop()?;
        if self.paused.get() {
            return Ok(());
        }
        let watch = profiles::Watch::start(cfg, self.h)?;
        let map = profiles::current(cfg, GetForegroundWindow());
        let keys = keyboard::Shortcuts::start(&map, self.h)?;
        let precision = cfg
            .precision
            .then(|| precision::Precision::register(self.h))
            .transpose()?;
        let hooks = input::Hooks::start(cfg, self.h)?;
        let service = special::Service::start_with_gestures(&cfg.special, cfg.gestures, self.h)?;
        self.watch.replace(watch);
        self.keymap.set(Some(map));
        self.shortcuts.replace(keys);
        self.hooks.replace(hooks);
        self.service.replace(service);
        self.precision.replace(precision);
        self.start_locks(cfg);
        Ok(())
    }
    unsafe fn apply(&self) {
        let cfg = self.saved.borrow().clone();
        if let Err(e) = self.activate(&cfg) {
            self.paused.set(true);
            self.open();
            self.prompt(&e);
        }
        self.update_tip();
        self.invalidate()
    }
    unsafe fn commit(&self) -> bool {
        // Repeated Ctrl+S must not replace the last real backup with itself.
        if !self.dirty() && self.source.borrow().is_some() {
            return true;
        }
        if self.holding_dpi() {
            self.prompt("Release Ctrl + Alt + P and wait for your DPI to return before saving.");
            return false;
        }
        let cfg = self.edit.borrow().clone();
        if let Some(problem) = studio::conflict(&cfg) {
            self.prompt(&problem);
            return false;
        }
        if !cfg.check() {
            self.prompt(if cfg.output_conflict(){"A mouse, gesture or special key sends a key that has its own assignment. Remove one of the assignments before saving."}else{"Check the shortcuts and Smart Actions before saving. A key sent by an action cannot trigger another assigned key."});
            return false;
        }
        let local_only = self.saved.borrow().same_input_settings(&cfg);
        if !local_only
            && (cfg.special.active() || self.service.borrow().is_some())
            && self.reading.get()
        {
            self.prompt("Wait for the device check to finish before saving button assignments.");
            return false;
        }
        let prior = self.saved.borrow().start;
        // Notification and history edits should not interrupt either
        // device listener or unregister the user's keyboard shortcuts.
        let mut added_watch = None;
        if local_only {
            if !self.paused.get() && self.watch.borrow().is_none() && profiles::Watch::needed(&cfg)
            {
                match profiles::Watch::start(&cfg, self.h) {
                    Ok(w) => added_watch = w,
                    Err(e) => {
                        self.prompt(&e);
                        return false;
                    }
                }
            }
        } else if let Err(e) = self.activate(&cfg) {
            self.apply();
            self.prompt(&e);
            return false;
        }
        if cfg.start != prior {
            if let Err(e) = startup::set(cfg.start) {
                if !local_only {
                    self.apply();
                }
                self.prompt(&e);
                return false;
            }
        }
        let result = crate::model::save(&self.path, &self.source.borrow(), &cfg);
        match result {
            Ok(raw) => {
                let start_reading = (cfg.tray_battery && !self.saved.borrow().tray_battery)
                    || (cfg.battery_history && !self.saved.borrow().battery_history)
                    || (cfg.battery_alerts() && !self.saved.borrow().battery_alerts());
                if local_only {
                    if let Some(w) = added_watch {
                        self.watch.replace(Some(w));
                    } else if !profiles::Watch::needed(&cfg) {
                        self.watch.take();
                    }
                    if !cfg.indicators {
                        self.cancel_mic();
                        self.active_name.take();
                    }
                    self.dismiss();
                    self.start_locks(&cfg);
                }
                self.source.replace(Some(raw));
                self.saved.replace(cfg);
                self.journal.borrow_mut().clear();
                if start_reading && !self.paused.get() && !cfg!(test) {
                    if self.reading.get() {
                        self.queued.set(true);
                    } else {
                        self.refresh_battery();
                    }
                }
                self.update_tip();
                self.status.set("Saved");
                SetTimer(self.h, 43, 2500, None);
                self.drawer(None);
                true
            }
            Err(e) => {
                if !local_only {
                    self.apply();
                }
                let undo = if cfg.start != prior && startup::set(prior).is_err() {
                    " Check your sign-in setting."
                } else {
                    ""
                };
                self.prompt(&format!("Could not save the profile. {e}{undo}"));
                false
            }
        }
    }
    unsafe fn profiles(&self) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (i, p) in self.edit.borrow().profiles.iter().enumerate() {
            let name = p
                .exe
                .as_deref()
                .unwrap_or("All applications")
                .replace('&', "&&");
            AppendMenuW(
                menu,
                MF_STRING | if self.index.get() == i { MF_CHECKED } else { 0 },
                i + 1,
                wide(&name).as_ptr(),
            );
        }
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        let id = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            point.x,
            point.y,
            0,
            self.h,
            null(),
        );
        DestroyMenu(menu);
        if id > 0 {
            self.refresh(id as usize - 1);
        }
    }
    unsafe fn command(&self, id: u32, code: u32) {
        let keep = !matches!(
            id,
            SAVE | UNDO_EDIT
                | EXIT
                | REVERT
                | PAUSE
                | OPEN
                | REFRESH
                | STUDIO_REFRESH
                | REVIEW_CONFLICT
                | PREVIEW_LOCK..=223
        );
        let before = keep.then(|| self.edit.borrow().clone());
        self.dispatch(id, code);
        if let Some(old) = before {
            if old != *self.edit.borrow() {
                self.journal.borrow_mut().record(&old);
                if self.page.get() == STUDIO {
                    self.review_draft();
                }
                if self.status.get() == "Saved" {
                    self.status.set("");
                }
                self.invalidate();
            }
        }
        if self.page.get() == STUDIO && matches!(id, UNDO_EDIT | REVERT) {
            self.review_draft();
        }
        if id == REVERT {
            self.journal.borrow_mut().clear();
        }
    }
    unsafe fn dispatch(&self, id: u32, _code: u32) {
        let page = self.page.get();
        match id {
            HOME..=SETTINGS
            | SPECIAL_KEYS..=K_SWITCH
            | PRESENT
            | SHARING
            | TOOLS
            | INSIGHTS
            | ALERTS => self.page(id),
            STATS_REFRESH if page == INSIGHTS => self.read_insights(),
            HISTORY | PRECISION | INDICATORS if page == INSIGHTS => self.insight_setting(id),
            INDICATORS if page == ALERTS => self.insight_setting(id),
            STUDIO | PRESSES => self.page(id),
            251..=257 | RESET if page == PRESSES => self.press_command(id),
            UNDO_EDIT => self.undo(),
            RESTORE_EDIT..=REVIEW_CONFLICT if page == STUDIO => self.studio_command(id),
            LOCK_CAPS..=notices::LAST_SETTING if page == ALERTS => self.alert_choice(id),
            SEND_TEXT..=SYNC_REFRESH | ITEM..=NEWER => self.transfer(id),
            201..=208 => self.device_tool(id),
            PACKS => {
                let draft = self.edit.borrow().clone();
                if let Some(new) = crate::extensions::configure(self.h, &draft, self.index.get()) {
                    let changed = new
                        .profiles
                        .iter()
                        .enumerate()
                        .find(|(i, p)| draft.profiles.get(*i) != Some(*p))
                        .map_or(self.index.get(), |(i, _)| i);
                    self.edit.replace(new);
                    self.refresh(changed);
                }
            }
            ACTIONS_EDITOR => self.configure_ring(),
            REVERT => {
                self.edit.replace(self.saved.borrow().clone());
                self.refresh(0)
            }
            STOP_EFFECT => spotlight::cancel(),
            ARM_EDGE => self.arm_edge(),
            CANCEL_EDGE => self.cancel_edge(),
            MIGRATE => {
                let cfg = self.edit.borrow().clone();
                match crate::migrate::draft(&cfg,&self.device,&self.prefs){
                    Err(e)=>self.prompt(&e),
                    Ok((new,summary))=>{if msg(self.h,&format!("{summary}\n\nLoad these mappings into the editor for review? They stay inactive until you save."),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)==IDYES{
                        self.edit.replace(new);self.refresh(0);
                    }}
                }
            }
            IMPORT | EXPORT => self.backup(id == EXPORT),
            NOTICES => {
                let mut cfg = self.edit.borrow_mut();
                cfg.notifications = !cfg.notifications;
                if cfg.notifications && !cfg.alerts.locks.contains(&true) && !cfg.alerts.low_battery
                {
                    cfg.alerts = Alerts::default();
                }
                drop(cfg);
                self.invalidate()
            }
            OVERLAY..=72 => {
                if !spotlight::toggle(SPOTLIGHT + (id - OVERLAY) as u8) {
                    self.prompt("Windows could not display the pointer effect.")
                }
            }
            UPDATE..=87 => self.change((id - UPDATE) as usize),
            SWITCH..=92 | 100..=102 => self.switch_to((id % 10) as u8, id >= 100),
            REFRESH => {
                if !self.reading.get() {
                    self.insights.show_battery.set(true);
                }
                self.refresh_battery();
            }
            BACK => {
                if self.slot.get().is_some() {
                    self.drawer(None)
                } else if page == ALERTS {
                    self.page(SETTINGS)
                } else {
                    self.page(HOME)
                }
            }
            CANCEL => self.drawer(None),
            PROFILE => self.profiles(),
            ADD => self.pick(),
            REMOVE if self.index.get() > 0 => {
                self.edit.borrow_mut().profiles.remove(self.index.get());
                self.refresh(0);
            }
            RESET => {
                if page == GESTURES {
                    if self.index.get() == 0 {
                        self.edit.borrow_mut().gestures = Default::default();
                    } else {
                        self.edit.borrow_mut().profiles[self.index.get()].gestures = None;
                    }
                } else if page == KEYS {
                    if self.index.get() == 0 {
                        self.edit.borrow_mut().keyboard = Default::default()
                    } else {
                        self.edit.borrow_mut().profiles[self.index.get()].keys = None
                    }
                } else if page == SPECIAL_KEYS {
                    self.edit.borrow_mut().special.keys = Default::default();
                } else {
                    let mut edit = self.edit.borrow_mut();
                    edit.profiles[self.index.get()].buttons = Buttons::default();
                    if self.index.get() == 0 {
                        edit.special.thumb = Binding::default();
                        edit.special.top = Binding::default()
                    }
                }
                self.refresh(self.index.get())
            }
            STARTUP if self.start_ok.get() => {
                let on = self.edit.borrow().start;
                self.edit.borrow_mut().start = !on;
                self.invalidate();
            }
            SAVE => {
                self.commit();
            }
            PAUSE => {
                self.status.set("");
                // Resume needs exclusive receiver access. Keep the shortcuts
                // paused until the last queued read finishes. A second click
                // cancels that request. Device writes are never auto-resumed.
                if self.resume_pending.replace(false) {
                    self.update_tip();
                    self.invalidate();
                    return;
                }
                if self.paused.get() && self.reading.get() && self.saved.borrow().special.active() {
                    if self.writing.get() {
                        self.prompt("Wait for the device change to finish before resuming.");
                    } else {
                        self.resume_pending.set(true);
                        self.update_tip();
                        self.invalidate();
                    }
                    return;
                }
                self.paused.set(!self.paused.get());
                self.apply();
            }
            OPEN => self.open(),
            EXIT => self.close(true),
            CUSTOMIZE => self.drawer(Some(0)),
            GESTURES => self.page(GESTURES),
            ROW..=57 => {
                let slot = (id - ROW) as usize;
                if page == KEYS && slot == 11 {
                    self.prompt("F12 is reserved by Windows.")
                } else if page == KEYS
                    || page == PRESSES && slot < 9
                    || page == MOUSE && slot < 7
                    || page == GESTURES && slot < 5
                    || page == SPECIAL_KEYS && slot < special::KEYS.len()
                {
                    self.drawer(Some(slot))
                }
            }
            NEXT | PREV => {
                let max = self.candidates().len().saturating_sub(8);
                self.wheel.set(if id == NEXT {
                    (self.wheel.get() + 8).min(max)
                } else {
                    self.wheel.get().saturating_sub(8)
                });
                self.invalidate();
            }
            SELECT..=SELECT_END if self.slot.get().is_some() => {
                let choice = (id - SELECT) as u8;
                if choice == CUSTOM {
                    self.custom.set(true);
                    let prior = self.binding(self.slot.get().unwrap());
                    self.send(HOT, HKM_SETHOTKEY, prior.hotkey as usize, 0);
                    ShowWindow(self.child(SEARCH), SW_HIDE);
                    ShowWindow(self.child(HOT), SW_SHOWNA);
                    SetFocus(self.child(HOT));
                    self.invalidate();
                } else {
                    self.assign(Binding::preset(choice));
                }
            }
            HOT => self.assign(Binding {
                action: CUSTOM,
                hotkey: self.send(HOT, HKM_GETHOTKEY, 0, 0) as u16,
            }),
            ADJUST..=167 => {
                if let Some(mut p) = self.pending.get() {
                    let change = |v: u32, min, max| {
                        if id.is_multiple_of(2) {
                            v.saturating_sub(1).clamp(min, max)
                        } else {
                            v.saturating_add(1).clamp(min, max)
                        }
                    };
                    match id - ADJUST {
                        0 | 1 => p.speed = change(p.speed, 1, 20),
                        2 | 3 => p.lines = change(p.lines, 0, 100),
                        4 | 5 => p.chars = change(p.chars, 0, 100),
                        6 => p.enhanced = !p.enhanced,
                        _ => p.lines = if p.lines == u32::MAX { 3 } else { u32::MAX },
                    }
                    self.pending.set(Some(p));
                    self.invalidate()
                }
            }
            APPLY => {
                if let (Some(a), Some(b)) = (self.current.get(), self.pending.get()) {
                    if a != b
                        && msg(
                            self.h,
                            "Apply these Windows pointer and scroll settings to all mice?",
                            MB_YESNO | MB_ICONQUESTION,
                        ) == IDYES
                    {
                        match pointer::set_if_unchanged(a, b) {
                            Ok(()) => self.current.set(Some(b)),
                            Err(e) => self.prompt(&e),
                        }
                        self.invalidate()
                    }
                }
            }
            _ => {}
        }
    }
    unsafe fn pick(&self) {
        let mut buf = vec![0u16; 32768];
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.h,
            lpstrFilter: w!("Applications (*.exe)\0*.exe\0"),
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            lpstrTitle: w!("Choose an application for these shortcuts"),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut ofn) != 0 {
            let path = String::from_utf16_lossy(
                &buf[..buf.iter().position(|&v| v == 0).unwrap_or(buf.len())],
            );
            if !path.to_ascii_lowercase().ends_with(".exe") {
                self.prompt("Select an application (.exe).");
                return;
            }
            let idx = self.edit.borrow_mut().add_app(path);
            if let Some(i) = idx {
                self.refresh(i)
            } else {
                self.prompt("Remove an app before adding another profile.")
            }
        }
    }
    unsafe fn open(&self) {
        ShowWindow(self.h, SW_RESTORE);
        if self.page.get() == STUDIO {
            self.start_stats();
        }
        SetForegroundWindow(self.h);
        if self.reading.get() {
            if features::Poll::for_page(self.page.get()) != features::Poll::Battery {
                self.queued.set(true);
            }
        } else {
            self.refresh_battery();
        }
    }
    unsafe fn close(&self, quit: bool) {
        if self.board.busy.get() {
            self.prompt("Wait for the transfer to finish before closing SideKey.");
            return;
        }
        if self.writing.get() {
            self.prompt("Wait for the device change to finish before exiting.");
            return;
        }
        if self.page.get() == POINTING
            && self.pending.get() != self.current.get()
            && msg(
                self.h,
                "Discard the pending Windows pointer changes?",
                MB_YESNO | MB_ICONQUESTION,
            ) != IDYES
        {
            return;
        }
        if self.page.get() == POINTING {
            self.pending.set(self.current.get());
            self.invalidate()
        }
        if self.dirty() {
            match msg(
                self.h,
                "Save changes to your SideKey profiles and preferences?",
                MB_YESNOCANCEL | MB_ICONQUESTION,
            ) {
                IDYES => {
                    if !self.commit() {
                        return;
                    }
                }
                IDNO => {
                    self.journal.borrow_mut().clear();
                    self.edit.replace(self.saved.borrow().clone());
                    self.refresh(0);
                }
                _ => return,
            }
        }
        if !quit
            && (self.saved.borrow().active() || spotlight::active() || self.edge.borrow().is_some())
            && self.tray.get()
        {
            KillTimer(self.h, SAMPLE);
            ShowWindow(self.h, SW_HIDE);
        } else {
            DestroyWindow(self.h);
        }
    }
    unsafe fn tray_icon(&self, add: bool) -> bool {
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.h,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        self.fill_tip(&mut n);
        let badge = if add {
            self.tray_badge(&mut n)
        } else {
            null_mut()
        };
        let ok = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &n) != 0;
        if !badge.is_null() {
            DestroyIcon(badge);
        }
        self.tray.set(add && ok);
        ok
    }
    unsafe fn menu(&self) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            self.open();
            return;
        }
        AppendMenuW(menu, MF_STRING, OPEN as usize, w!("Open SideKey"));
        AppendMenuW(menu, MF_STRING, STUDIO as usize, w!("Studio…"));
        AppendMenuW(menu, MF_STRING, ALERTS as usize, w!("Notifications…"));
        AppendMenuW(
            menu,
            MF_STRING,
            INSIGHTS as usize,
            w!("Battery and privacy…"),
        );
        let checking = self.reading.get() || self.holding_dpi();
        AppendMenuW(
            menu,
            MF_STRING | if checking { MF_GRAYED } else { 0 },
            REFRESH as usize,
            if checking {
                w!("Checking devices…")
            } else {
                w!("Check batteries")
            },
        );
        if self.edge.borrow().is_some() {
            AppendMenuW(
                menu,
                MF_STRING,
                CANCEL_EDGE as usize,
                w!("Cancel edge switch"),
            );
        }
        if spotlight::active() {
            AppendMenuW(menu, MF_STRING, STOP_EFFECT as usize, w!("Stop Spotlight"));
        }
        if self.saved.borrow().active() {
            AppendMenuW(
                menu,
                MF_STRING,
                PAUSE as usize,
                if self.resume_pending.get() {
                    w!("Cancel resume")
                } else if self.paused.get() {
                    w!("Resume shortcuts")
                } else {
                    w!("Pause shortcuts")
                },
            );
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, EXIT as usize, w!("Exit SideKey"));
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(self.h);
        let id = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            point.x,
            point.y,
            0,
            self.h,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(self.h, WM_NULL, 0, 0);
        if id > 0 {
            if matches!(id as u32, INSIGHTS | ALERTS | STUDIO) {
                ShowWindow(self.h, SW_RESTORE);
                SetForegroundWindow(self.h);
            }
            self.command(id as u32, 0)
        }
    }
}
unsafe extern "system" fn procedure(h: HWND, m: u32, a: usize, b: isize) -> isize {
    let app = INSTANCE.with(|s| s.borrow().clone());
    let Some(app) = app.filter(|v| v.h == h) else {
        return DefWindowProcW(h, m, a, b);
    };
    match m {
        WM_COMMAND if a & 65535 == SEARCH as usize && a >> 16 == EN_CHANGE as usize => {
            let mut buf = [0u16; 66];
            let len = GetWindowTextW(app.child(SEARCH), buf.as_mut_ptr(), 66);
            app.query
                .replace(String::from_utf16_lossy(&buf[..len as usize]));
            app.wheel.set(0);
            app.invalidate();
        }
        WM_HOTKEY if a == precision::ID as usize => app.precision_start(),
        precision::LOWERED | precision::DONE => app.precision_event(m, a, b),
        WM_TIMER if a == precision::REAP => app.reap_precision(),
        indicator::MIC => app.mic_done(a),
        WM_TIMER if a == indicator::TIMER => app.indicator_tick(),
        crate::assistants::FAILED => app.launch_failed(a as u8),
        WM_TIMER if a == SAMPLE => {
            if app.page.get() == STUDIO && IsWindowVisible(h) != 0 && IsIconic(h) == 0 {
                app.sample_stats();
            } else {
                KillTimer(h, SAMPLE);
            }
        }
        WM_SIZE if a as u32 == SIZE_RESTORED && app.page.get() == STUDIO => app.start_stats(),
        input::MICROPHONE_USED
            if app.hooks.borrow().is_some()
                && !app.paused.get()
                && !app.insights.suspending.get()
                && !app.insights.ending_session.get() =>
        {
            app.microphone_check()
        }
        input::GUIDE_VISIBILITY => {
            if a == 1
                && app.hooks.borrow().is_some()
                && !app.insights.suspending.get()
                && !app.insights.ending_session.get()
                && !app.paused.get()
                && b != 0
                && GetForegroundWindow() == b as HWND
            {
                app.show_guide(b as HWND)
            } else {
                app.hide_guide()
            }
        }
        WM_TIMER if a == GUIDE_TIMEOUT => app.hide_guide(),
        TRAFFIC_DONE => {
            app.insights.busy.set(false);
            app.invalidate();
        }
        WM_QUERYENDSESSION | WM_ENDSESSION | WM_POWERBROADCAST
            if m != WM_POWERBROADCAST || a as u32 == PBT_APMSUSPEND =>
        {
            if m == WM_POWERBROADCAST {
                app.insights.suspending.set(true);
            } else {
                app.insights
                    .ending_session
                    .set(m == WM_QUERYENDSESSION || a != 0);
                if m == WM_ENDSESSION && a == 0 {
                    if !app.insights.suspending.get() {
                        if let Some(hooks) = app.hooks.borrow().as_ref() {
                            hooks.resume();
                        }
                    }
                    app.start_locks(&app.saved.borrow());
                    return 0;
                }
            }
            if let Some(hooks) = app.hooks.borrow().as_ref() {
                hooks.cancel_pending();
            }
            app.clear_hook_posts();
            actions::cancel();
            app.stop_locks();
            app.dismiss();
            app.cancel_mic();
            let outcome = app
                .precision
                .borrow_mut()
                .as_mut()
                .map(precision::Precision::finish);
            if let Some(Err(e)) = outcome {
                app.status.set("Check DPI");
                app.notify(&e);
            }
            return isize::from(m != WM_ENDSESSION);
        }
        WM_POWERBROADCAST
            if matches!(
                a as u32,
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMECRITICAL | PBT_APMRESUMESUSPEND
            ) =>
        {
            let was_suspended = app.insights.suspending.replace(false);
            if was_suspended && !app.insights.ending_session.get() {
                app.clear_hook_posts();
                if let Some(hooks) = app.hooks.borrow().as_ref() {
                    hooks.resume();
                }
            }
            if !was_suspended && a as u32 == PBT_APMRESUMESUSPEND {
                return 1;
            }
            if !app.paused.get() {
                app.start_locks(&app.saved.borrow());
                if let Some(s) = app.service.borrow().as_ref() {
                    s.wake();
                }
                app.update_tip();
                app.invalidate();
            }
            return 1;
        }
        special::STATUS => {
            if app.service.borrow().as_ref().is_some_and(|s| s.owns(a)) {
                let online = app
                    .service
                    .borrow()
                    .as_ref()
                    .map(|s| s.online())
                    .unwrap_or_default();
                if online.contains(&true)
                    && !app.paused.get()
                    && !app.insights.suspending.get()
                    && !app.writing.get()
                {
                    app.recheck_levels(online);
                }
                app.update_tip();
                app.invalidate();
            }
        }
        WM_HOTKEY => {
            let fg = GetForegroundWindow();
            if fg != h && !fg.is_null() {
                let key = app.shortcuts.borrow().as_ref().and_then(|s| s.event(a));
                if let Some(k) = key {
                    if app.keymap.get() == Some(profiles::current(&app.saved.borrow(), fg)) {
                        app.route(k, fg)
                    }
                }
            }
        }
        profiles::CHANGED => app.foreground(),
        special::EVENT => {
            let next = app.service.borrow().as_ref().and_then(|s| s.next_action(a));
            if let Some((fallback, target, direction)) = next {
                let target = target as HWND;
                if GetForegroundWindow() == target && !app.paused.get() {
                    let action = profiles::gesture_for_target(
                        &app.saved.borrow(),
                        direction,
                        fallback,
                        || profiles::executable(target),
                    );
                    if let Some(binding) = action {
                        // route() rechecks focus after resolving the executable.
                        app.route(binding, target);
                    }
                }
            }
        }
        input::UI_ACTION => {
            if app.hooks.borrow().is_some()
                && !app.insights.suspending.get()
                && !app.insights.ending_session.get()
            {
                app.route(
                    Binding {
                        action: a as u8,
                        hotkey: (a >> 8) as u16,
                    },
                    b as HWND,
                )
            }
        }
        special::FAILED => {
            if app.service.borrow().as_ref().is_some_and(|s| s.owns(a)) {
                app.paused.set(true);
                let reason = app
                    .stop()
                    .err()
                    .unwrap_or_else(|| "The device listener stopped.".into());
                app.update_tip();
                app.open();
                app.prompt(&format!("Shortcuts paused. {reason}\n\nCheck the connection and select Resume to try again."));
            }
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let hit = app.hit(b as i16 as i32, (b >> 16) as i16 as i32);
            if app.hover.replace(hit) != hit {
                app.invalidate();
            }
            if hit != 0 {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            }
            if m == WM_LBUTTONDOWN {
                app.pressed.set(hit);
                SetFocus(h);
                SetCapture(h);
            }
            if m == WM_LBUTTONUP {
                let down = app.pressed.replace(0);
                ReleaseCapture();
                if hit != 0 && down == hit {
                    app.command(hit, 0);
                }
            }
        }
        WM_MOUSEWHEEL if app.slot.get().is_some() => {
            let max = app.candidates().len().saturating_sub(8);
            app.wheel.set(if (a >> 16) as i16 > 0 {
                app.wheel.get().saturating_sub(2)
            } else {
                (app.wheel.get() + 2).min(max)
            });
            app.invalidate();
        }
        WM_KEYDOWN if a as u16 == VK_ESCAPE => app.command(BACK, 0),
        WM_KEYDOWN if a as u16 == VK_TAB => {
            let mut ids = Vec::new();
            for &(id, _) in app.targets.borrow().iter() {
                if !ids.contains(&id) {
                    ids.push(id)
                }
            }
            if !ids.is_empty() {
                let n = ids.len();
                let delta = if GetKeyState(VK_SHIFT as i32) < 0 {
                    n - 1
                } else {
                    1
                };
                let i = ids
                    .iter()
                    .position(|id| *id == app.hover.get())
                    .map_or(0, |v| (v + delta) % n);
                app.hover.set(ids[i]);
                app.invalidate();
            }
        }
        WM_KEYDOWN if matches!(a as u16, VK_RETURN | VK_SPACE) => app.command(app.hover.get(), 0),
        WM_KEYDOWN
            if a as u16 == VK_Z
                && GetKeyState(VK_CONTROL as i32) < 0
                && app.slot.get().is_none()
                && app.can_undo() =>
        {
            app.command(UNDO_EDIT, 0)
        }
        WM_KEYDOWN if a as u16 == VK_S && GetKeyState(VK_CONTROL as i32) < 0 => {
            app.command(SAVE, 0)
        }
        WM_CTLCOLOREDIT if b as HWND == app.child(SEARCH) => {
            SetBkColor(a as HDC, 0x1C130C);
            SetTextColor(a as HDC, 0xFAF5EF);
            SetDCBrushColor(a as HDC, 0x1C130C);
            return GetStockObject(DC_BRUSH) as isize;
        }
        ACTIVE_INPUT => {
            // Read-only liveness probe for a tray launch. Never report active
            // during a setup dialog, a failed start or a stopped listener.
            if app.paused.get() {
                return 0;
            }
            let Ok(config) = app.saved.try_borrow() else {
                return 0;
            };
            return isize::from(app.service.try_borrow().ok().is_some_and(|s| {
                s.as_ref()
                    .is_some_and(|v| tray::ready(&config.special, v.online()))
            }));
        }
        TRANSFER_DONE => app.transfer_done(),
        WM_APP_BATTERY => {
            app.link.set(battery::Link::from_message(b));
            app.finish_read(
                [a as u8, (a >> 8) as u8].map(|v| if v <= 100 { Some(v) } else { None }),
            );
            app.invalidate();
        }
        WM_CLOSE => app.close(false),
        WM_DESTROY => {
            if app.tray.get() {
                app.tray_icon(false);
            }
            if let Err(e) = app.stop() {
                msg(null_mut(), &e, MB_OK | MB_ICONWARNING);
            }
            #[cfg(not(test))]
            PostQuitMessage(0);
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            app.paint(dc);
            EndPaint(h, &ps);
        }
        WM_PRINTCLIENT => app.paint(a as HDC),
        WM_DPICHANGED if b != 0 => {
            let r = &*(b as *const RECT);
            let dpi = a as u32 & 65535;
            app.dpi.set(dpi as i32);
            let (width, height) = dimensions(dpi);
            SetWindowPos(
                h,
                null_mut(),
                r.left,
                r.top,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            app.layout();
        }
        TRAY => match b as u32 {
            WM_LBUTTONUP => app.open(),
            WM_RBUTTONUP => app.menu(),
            _ => {}
        },
        REOPEN => app.open(),
        WM_XBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEHWHEEL => {
            let val = (a as u32 >> 16) as i16;
            let i = if m == WM_MBUTTONDOWN {
                2
            } else if m == WM_XBUTTONDOWN {
                if val == 1 {
                    0
                } else {
                    1
                }
            } else if val < 0 {
                3
            } else {
                4
            };
            app.preview.set(Some(i));
            SetTimer(h, 42, 1300, None);
            app.invalidate();
            return 1;
        }
        WM_TIMER if a == 42 => {
            KillTimer(h, 42);
            app.preview.set(None);
            app.invalidate();
        }
        WM_TIMER if a == notices::LOCK_TIMER => app.check_locks(),
        WM_TIMER if a == 46 => app.edge_tick(),
        WM_TIMER if a == 44 => {
            if (IsWindowVisible(h) != 0 && IsIconic(h) == 0)
                || (!app.paused.get()
                    && (app.saved.borrow().battery_alerts()
                        || app.saved.borrow().battery_history
                        || app.saved.borrow().tray_battery))
            {
                app.refresh_battery();
            }
        }
        WM_TIMER if a == 43 => {
            KillTimer(h, 43);
            if app.status.get() == "Saved" {
                app.status.set("");
                app.invalidate();
            }
        }
        input::FAILED => {
            app.status.set("Shortcut blocked");
            app.invalidate();
        }
        _ if m == app.taskbar && app.taskbar != 0 => {
            if !app.tray_icon(true) {
                app.open()
            }
        }
        _ => return DefWindowProcW(h, m, a, b),
    }
    0
}
unsafe fn dimensions(dpi: u32) -> (i32, i32) {
    let mut r = RECT {
        right: (W * dpi as i32 + 48) / 96,
        bottom: (H * dpi as i32 + 48) / 96,
        ..Default::default()
    };
    AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, dpi);
    (r.right - r.left, r.bottom - r.top)
}
unsafe fn make(
    path: PathBuf,
    device: devices::DeviceInfo,
    cfg: Config,
    source: Option<Vec<u8>>,
) -> Result<Rc<App>, String> {
    let controls = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_STANDARD_CLASSES | ICC_HOTKEY_CLASS,
    };
    InitCommonControlsEx(&controls);
    let module = GetModuleHandleW(null());
    // MAKEINTRESOURCEW(1) addresses the executable's icon resource.
    let icon = LoadIconW(module, std::ptr::without_provenance(1));
    let class = WNDCLASSW {
        hInstance: module,
        lpfnWndProc: Some(procedure),
        hIcon: icon,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: CLASS,
        ..Default::default()
    };
    RegisterClassW(&class);
    let dpi = GetDpiForSystem();
    let (width, height) = dimensions(dpi);
    let h = CreateWindowExW(
        0,
        CLASS,
        w!("SideKey"),
        STYLE,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        width,
        height,
        null_mut(),
        null_mut(),
        module,
        null(),
    );
    if h.is_null() {
        return Err("Unable to open the SideKey window.".into());
    }
    let app = Rc::new(App {
        last_recheck: Default::default(),
        journal: Default::default(),
        review: Default::default(),
        stats: Default::default(),
        guide: Default::default(),
        insights: Default::default(),
        precision: Default::default(),
        indicator: Default::default(),
        preview_on: Cell::new(true),
        mic_pending: Cell::new(false),
        active_name: Default::default(),
        hardware: Default::default(),
        queued: Cell::new(false),
        recheck_when_done: Cell::new(false),
        resume_pending: Cell::new(false),
        options_available: Cell::new(false),
        writing: Cell::new(false),
        low: Cell::new([false; 2]),
        locks: Cell::new([false; 3]),
        watch: Default::default(),
        keymap: Cell::new(None),
        board: Default::default(),
        edge: Default::default(),
        service: Default::default(),
        live: Default::default(),
        h,
        dpi: Cell::new(GetDpiForWindow(h) as i32),
        fonts: Cell::new([null_mut(); 6]),
        path,
        source: RefCell::new(source),
        edit: RefCell::new(cfg.clone()),
        saved: RefCell::new(cfg),
        index: Cell::new(0),
        prefs: devices::preferences(),
        shortcuts: RefCell::new(None),
        page: Cell::new(HOME),
        slot: Cell::new(None),
        wheel: Cell::new(0),
        custom: Cell::new(false),
        query: RefCell::new(String::new()),
        #[cfg(test)]
        clipped: RefCell::new(Vec::new()),
        targets: RefCell::new(Vec::new()),
        hover: Cell::new(0),
        pressed: Cell::new(0),
        current: Cell::new(None),
        pending: Cell::new(None),
        batteries: Cell::new([None, None]),
        battery_time: Cell::new(None),
        link: Cell::new(if device.receiver_present {
            battery::Link::Detected
        } else {
            battery::Link::Unavailable
        }),
        reading: Cell::new(false),
        start_ok: Cell::new(true),
        icon,
        device,
        tray: Cell::new(false),
        taskbar: RegisterWindowMessageW(w!("TaskbarCreated")),
        paused: Cell::new(false),
        hooks: RefCell::new(None),
        preview: Cell::new(None),
        status: Cell::new(""),
    });
    INSTANCE.with(|s| s.replace(Some(app.clone())));
    if let Err(e) = app.init() {
        DestroyWindow(app.h);
        INSTANCE.with(|s| s.take());
        return Err(e);
    }
    Ok(app)
}
struct Mutex(HANDLE);
impl Drop for Mutex {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
unsafe fn run() -> Result<(), String> {
    // In-process acceptance check, with no remaps, tray, registry changes,
    // persistent settings or access to any other application's windows.
    if std::env::args_os().any(|a| a == "--self-test") {
        let app = make(PathBuf::new(), devices::detect(), Config::default(), None)?;
        let dc = CreateCompatibleDC(null_mut());
        let screen = GetDC(app.h);
        let surface = CreateCompatibleBitmap(screen, app.px(W), app.px(H));
        ReleaseDC(app.h, screen);
        if dc.is_null() || surface.is_null() {
            std::process::exit(2)
        }
        let old = SelectObject(dc, surface);
        app.batteries.set(crate::battery::read());
        *app.live.lock().unwrap() = crate::battery::live_settings();
        for page in [
            HOME,
            MOUSE,
            KEYS,
            GESTURES,
            POINTING,
            DEVICE,
            KEYINFO,
            SETTINGS,
            SPECIAL_KEYS,
            M_HW,
            K_HW,
            M_SWITCH,
            K_SWITCH,
            PRESENT,
            SHARING,
            TOOLS,
            INSIGHTS,
            ALERTS,
            STUDIO,
            PRESSES,
            HOME,
        ] {
            app.page(page);
            app.paint(dc);
            if app.targets.borrow().is_empty() {
                std::process::exit(3)
            }
        }
        SelectObject(dc, old);
        DeleteObject(surface);
        DeleteDC(dc);
        if app.hooks.borrow().is_some() || app.shortcuts.borrow().is_some() {
            std::process::exit(4)
        }
        std::thread::sleep(std::time::Duration::from_millis(1800));
        DestroyWindow(app.h);
        INSTANCE.with(|s| s.take());
        return Ok(());
    }
    let background = std::env::args_os().any(|v| v == "--tray");
    let handle = CreateMutexW(null(), 0, w!("Local\\SideKey.MouseShortcuts.1"));
    if handle.is_null() {
        return Err("Unable to check for another SideKey window.".into());
    }
    let _lock = Mutex(handle);
    if GetLastError() == ERROR_ALREADY_EXISTS {
        if !background {
            let other = FindWindowW(CLASS, null());
            if !other.is_null() {
                PostMessageW(other, REOPEN, 0, 0);
            }
        }
        return Ok(());
    }
    let path =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing local app data folder.")?)
            .join("SideKey")
            .join("settings.json");
    let (mut cfg, source) = crate::model::load(&path).map_err(|e| {
        format!(
            "Could not open {}. Your file is unchanged.\n\n{e}",
            path.display()
        )
    })?;
    let startup = startup::enabled();
    if let Ok(on) = &startup {
        cfg.start = *on
    }
    if background && (!cfg.active() || startup != Ok(true)) {
        return Ok(());
    }
    let app = make(path, devices::detect(), cfg, source)?;
    if startup.is_err() {
        app.start_ok.set(false);
    }
    // A session-only startup option for upgrades of a paused instance.
    // Do not change the saved profile or the normal sign-in command.
    app.paused.set(std::env::args_os().any(|v| v == "--paused"));
    app.apply();
    let tray = app.tray_icon(true);
    SetTimer(app.h, 44, 300000, None);
    if background
        && tray
        && !app.paused.get()
        && (app.saved.borrow().battery_alerts()
            || app.saved.borrow().battery_history
            || app.saved.borrow().tray_battery)
    {
        app.refresh_battery()
    }
    if !background || !tray || app.paused.get() {
        ShowWindow(app.h, SW_SHOWNORMAL);
        app.refresh_battery();
        UpdateWindow(app.h);
    }
    let mut m = MSG::default();
    while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        if m.message == WM_KEYDOWN && m.wParam == VK_ESCAPE as usize && m.hwnd != app.h {
            app.drawer(None);
        } else {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    INSTANCE.with(|s| s.take());
    Ok(())
}
pub fn launch() {
    // Explicit, create-only export. No active profile, input or startup changes.
    if std::env::args_os()
        .skip(1)
        .eq([std::ffi::OsString::from("--stage-options")])
    {
        let result = (|| -> Result<(), String> {
            let (device, prefs) = devices::desktop_snapshot().ok_or("Profile unavailable")?;
            let (cfg, _) = crate::migrate::draft(&Config::default(), &device, &prefs)?;
            let path =
                PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing data folder")?)
                    .join("SideKey")
                    .join("options-import.json");
            crate::model::save(&path, &None, &cfg).map_err(|e| e.to_string())?;
            Ok(())
        })();
        std::process::exit(if result.is_ok() { 0 } else { 1 })
    }
    unsafe {
        if let Err(s) = run() {
            msg(null_mut(), &s, MB_OK | MB_ICONERROR);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    unsafe fn render(app: &App, name: &str) {
        let (w, h) = (app.px(W), app.px(H));
        let window = GetDC(app.h);
        let dc = CreateCompatibleDC(window);
        let mut pixels = null_mut();
        let len = (w * h * 4) as usize;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let bmp = CreateDIBSection(window, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
        assert!(!bmp.is_null());
        let old = SelectObject(dc, bmp);
        SendMessageW(app.h, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
        let mut child = GetWindow(app.h, GW_CHILD);
        while !child.is_null() {
            if GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
                let mut r = RECT::default();
                GetWindowRect(child, &mut r);
                let mut p = POINT {
                    x: r.left,
                    y: r.top,
                };
                ScreenToClient(app.h, &mut p);
                let save = SaveDC(dc);
                SetViewportOrgEx(dc, p.x, p.y, null_mut());
                SendMessageW(
                    child,
                    WM_PRINT,
                    dc as usize,
                    (PRF_CLIENT | PRF_NONCLIENT | PRF_ERASEBKGND | PRF_CHILDREN) as isize,
                );
                RestoreDC(dc, save);
            }
            child = GetWindow(child, GW_HWNDNEXT);
        }
        GdiFlush();
        let mut out = b"BM".to_vec();
        for v in [
            (len + 54) as u32,
            0,
            54,
            40,
            w as u32,
            (-h) as u32,
            0x00200001,
            0,
            len as u32,
            0,
            0,
            0,
            0,
        ] {
            out.extend(v.to_le_bytes())
        }
        out.extend(std::slice::from_raw_parts(pixels.cast::<u8>(), len));
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/verification");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(name), out).unwrap();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(app.h, window);
    }

    #[test]
    fn every_page_keeps_its_controls_after_a_scale_change() {
        unsafe {
            let app = make(PathBuf::new(), devices::detect(), Config::default(), None).unwrap();
            app.link.set(battery::Link::Detected);
            app.batteries.set([Some(80), Some(70)]);
            let pages = [
                HOME,
                MOUSE,
                KEYS,
                GESTURES,
                POINTING,
                DEVICE,
                KEYINFO,
                SETTINGS,
                SPECIAL_KEYS,
                M_HW,
                K_HW,
                M_SWITCH,
                K_SWITCH,
                PRESENT,
                SHARING,
                TOOLS,
                INSIGHTS,
                ALERTS,
                STUDIO,
                PRESSES,
            ];
            let mut baseline = Vec::new();
            for dpi in [96, 120, 144, 168, 192, 96] {
                app.dpi.set(dpi);
                app.layout();
                let screen = GetDC(app.h);
                let dc = CreateCompatibleDC(screen);
                let (w, h) = (app.px(W), app.px(H));
                let surface = CreateCompatibleBitmap(screen, w, h);
                ReleaseDC(app.h, screen);
                assert!(!dc.is_null() && !surface.is_null());
                let old = SelectObject(dc, surface);
                let mut inventory = Vec::new();
                for page in pages {
                    app.page(page);
                    app.targets.borrow_mut().clear();
                    app.paint(dc);
                    let targets = app.targets.borrow();
                    assert!(!targets.is_empty());
                    for &(id, rect) in targets.iter() {
                        let label = || format!("page {page}, action {id}, DPI {dpi}");
                        assert!(
                            rect.left >= 0
                                && rect.top >= 0
                                && rect.right <= w
                                && rect.bottom <= h
                                && rect.left < rect.right
                                && rect.top < rect.bottom,
                            "Outside the window on {}",
                            label()
                        );
                        let middle =
                            app.hit((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
                        assert_eq!(middle, id, "Covered control on {}", label());
                        inventory.push((page, id));
                    }
                }
                for page in [MOUSE, KEYS, GESTURES, SPECIAL_KEYS, PRESSES] {
                    app.page(page);
                    app.drawer(Some(0));
                    let candidates = app.candidates();
                    for i in (0..candidates.len()).step_by(8) {
                        app.wheel.set(i);
                        app.paint(dc);
                        for action in candidates.iter().skip(i).take(8) {
                            let id = SELECT + *action as u32;
                            let targets = app.targets.borrow();
                            let (_, rect) = targets.iter().find(|t| t.0 == id).unwrap();
                            let middle =
                                app.hit((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
                            assert_eq!(middle, id, "Covered picker action at DPI {dpi}");
                        }
                    }
                    app.drawer(None);
                }
                assert!(
                    app.clipped.borrow().is_empty(),
                    "Labels at DPI {dpi}: {:?}",
                    app.clipped.borrow()
                );
                if baseline.is_empty() {
                    baseline = inventory;
                } else {
                    assert_eq!(inventory, baseline, "Control list changed at DPI {dpi}");
                }
                SelectObject(dc, old);
                DeleteObject(surface);
                DeleteDC(dc);
            }
            app.close(true);
            INSTANCE.with(|s| s.take());
        }
    }

    #[test]
    fn receiver_queries_follow_the_page() {
        use features::Poll;
        for p in [
            HOME,
            SETTINGS,
            SHARING,
            GESTURES,
            POINTING,
            KEYS,
            MOUSE,
            SPECIAL_KEYS,
        ] {
            assert_eq!(Poll::for_page(p), Poll::Battery);
        }
        for p in [DEVICE, KEYINFO] {
            assert_eq!(Poll::for_page(p), Poll::Details);
        }
        for p in [M_HW, K_HW] {
            assert_eq!(Poll::for_page(p), Poll::Controls);
        }
        for p in [M_SWITCH, K_SWITCH, TOOLS] {
            assert_eq!(Poll::for_page(p), Poll::Channels);
        }
    }

    #[test]
    fn paused_shortcuts_can_wait_for_or_cancel_a_busy_receiver() {
        unsafe {
            let mut cfg = Config::default();
            cfg.special.thumb = Binding::preset(GESTURE);
            let app = make(PathBuf::new(), devices::detect(), cfg, None).unwrap();
            app.paused.set(true);
            app.reading.set(true);
            app.command(PAUSE, 0);
            assert!(app.paused.get() && app.resume_pending.get());
            app.command(PAUSE, 0);
            assert!(app.paused.get() && !app.resume_pending.get());
            app.finish_read([None; 2]);
            assert!(app.paused.get());
            app.reading.set(true);
            app.command(PAUSE, 0);
            // A neutral test profile exercises deferred activation without
            // registering real hooks or opening a hardware listener.
            app.saved.replace(Config::default());
            app.edit.replace(Config::default());
            app.finish_read([Some(80), Some(90)]);
            assert!(!app.paused.get() && !app.resume_pending.get());
            assert!(app.service.borrow().is_none());
            app.close(true);
            INSTANCE.with(|s| s.take());
        }
    }

    #[test]
    fn busy_receiver_preserves_verified_values_without_replaying_alerts() {
        unsafe {
            let cfg = Config {
                tray_battery: true,
                ..Default::default()
            };
            let app = make(PathBuf::new(), devices::detect(), cfg, None).unwrap();
            app.reading.set(true);
            app.recheck_levels([true, false]);
            assert!(app.recheck_when_done.get());
            assert!(!app.queued.get());
            app.finish_read([Some(60), None]);
            assert!(!app.recheck_when_done.get() && !app.reading.get());
            assert_eq!(app.last_recheck.get(), [None, None]);
            assert_eq!(app.live_levels(), [Some(60), None]);
            assert_eq!(app.link.get(), battery::Link::Detected);
            app.battery_time.set(Some(SYSTEMTIME {
                wDay: 10,
                wHour: 9,
                ..Default::default()
            }));
            SendMessageW(app.h, WM_APP_BATTERY, 0xffff, battery::Link::Busy as isize);
            assert_eq!(app.batteries.get(), [Some(60), None]);
            assert_eq!(app.live_levels(), [None; 2]);
            assert_eq!(app.battery_time.get().unwrap().wHour, 9);
            assert_eq!(app.link.get(), battery::Link::Busy);
            assert!(app.tray_badge(&mut NOTIFYICONDATAW::default()).is_null());
            SendMessageW(
                app.h,
                WM_APP_BATTERY,
                0xffff,
                battery::Link::Unavailable as isize,
            );
            assert_eq!(app.batteries.get(), [None, None]);
            app.close(true);
            INSTANCE.with(|s| s.take());
        }
    }
    #[test]
    fn accepting_synced_profiles_restores_the_current_draft_on_undo() {
        unsafe {
            let original = Config::default();
            let app = make(PathBuf::new(), devices::detect(), original.clone(), None).unwrap();
            app.page(STUDIO);
            app.command(TRAY_BATTERY, 0);
            let draft = app.edit.borrow().clone();
            let mut imported = Config::default();
            imported.profiles[0].buttons[0] = Binding::preset(5);
            app.accept_profile(imported.clone());
            app.accept_profile(imported);
            assert!(app.can_undo() && app.edit.borrow().tray_battery);
            app.command(UNDO_EDIT, 0);
            assert_eq!(*app.edit.borrow(), draft);
            app.command(UNDO_EDIT, 0);
            assert_eq!(*app.edit.borrow(), original);
            assert!(!app.can_undo());
            app.close(true);
            INSTANCE.with(|s| s.take());
        }
    }
    #[test]
    fn regression_clean_save_preserves_previous_version_and_status() {
        unsafe {
            let path = std::env::temp_dir().join(format!(
                "SideKey-clean-{}-{}.json",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let cfg = Config::default();
            let first = crate::model::save(&path, &None, &cfg).unwrap();
            let app = make(path.clone(), devices::detect(), cfg, Some(first.clone())).unwrap();
            app.page(STUDIO);
            app.edit.borrow_mut().tray_battery = true;
            assert!(app.commit());
            let current = fs::read(&path).unwrap();
            let backup = path.with_extension("bak");
            assert_eq!(fs::read(&backup).unwrap(), first);
            app.command(SAVE, 0);
            let preserved =
                fs::read(&backup).unwrap() == first && fs::read(&path).unwrap() == current;
            app.command(TRAY_BATTERY, 0);
            let fresh = app.dirty() && app.status.get() != "Saved";
            app.command(REVERT, 0);
            app.close(true);
            INSTANCE.with(|s| s.take());
            fs::remove_file(path).unwrap();
            fs::remove_file(backup).unwrap();
            assert!(preserved, "saving without changes replaced the backup");
            assert!(
                fresh,
                "a new edit should clear the previous save confirmation"
            );
        }
    }
    #[test]
    fn preferences_can_save_during_a_read_without_restarting_input() {
        unsafe {
            let path = std::env::temp_dir().join(format!(
                "SideKey-alerts-{}-{}.json",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let mut cfg = Config::default();
            cfg.special.thumb = Binding::preset(GESTURE);
            let app = make(path.clone(), devices::detect(), cfg.clone(), None).unwrap();
            app.reading.set(true);
            app.command(ALERTS, 0);
            assert!(app.service.borrow().is_none());
            app.command(LOCK_CAPS, 0);
            assert_eq!(app.edit.borrow().alerts.locks, [true, false, false]);
            assert!(app.commit());
            assert!(app.saved.borrow().lock_alerts());
            assert!(app.service.borrow().is_none());
            assert!(app.reading.get());
            assert_eq!(app.saved.borrow().special, cfg.special);
            app.paused.set(true);
            app.locks.set([true; 3]);
            SendMessageW(app.h, WM_TIMER, notices::LOCK_TIMER, 0);
            assert_eq!(app.locks.get(), [true; 3]);
            app.reading.set(false);
            app.close(true);
            INSTANCE.with(|s| s.take());
            fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn native_views() {
        unsafe {
            let path = std::env::temp_dir().join(format!(
                "SideKey-{}-{}.json",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let app = make(path.clone(), devices::detect(), Config::default(), None).unwrap();
            assert!(app.hooks.borrow().is_none() && app.shortcuts.borrow().is_none());
            assert!(art::MOUSE.len() > 8 && art::BOARD.len() > 8 && art::FRONT.len() > 8);
            assert_eq!(SendMessageW(app.h, WM_QUERYENDSESSION, 0, 0), 1);
            assert!(app.insights.ending_session.get());
            SendMessageW(app.h, WM_ENDSESSION, 0, 0);
            assert!(!app.insights.ending_session.get());
            SendMessageW(app.h, WM_POWERBROADCAST, PBT_APMSUSPEND as usize, 0);
            assert!(app.insights.suspending.get());
            SendMessageW(app.h, WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as usize, 0);
            assert!(!app.insights.suspending.get());
            if std::env::var_os("SIDEKEY_LIVE_VIEW").is_some() {
                app.batteries.set(crate::battery::read());
                *app.live.lock().unwrap() = crate::battery::live_settings();
                println!("Live battery readings {:?}", app.batteries.get());
                println!("Windows counters for SideKey {:?}", crate::traffic::read());
                println!(
                    "Default mic status available {}",
                    crate::microphone::is_muted().is_some()
                );
            }
            if std::env::var_os("SIDEKEY_LIVE_VIEW").is_none() {
                app.link.set(battery::Link::Detected);
                app.batteries.set([Some(80), Some(70)]);
                render(&app, "example.bmp");
                let original = app.edit.borrow().clone();
                app.command(STUDIO, 0);
                render(&app, "studio.bmp");
                // A conflict must be reviewable even on a narrow display.
                {
                    let mut cfg = app.edit.borrow_mut();
                    cfg.keyboard[15] = Binding::preset(5);
                    cfg.profiles[0].buttons[0] = Binding::preset(33);
                }
                app.review_draft();
                app.sample_stats();
                render(&app, "studio-conflict.bmp");
                assert!(app.targets.borrow().iter().any(|t| t.0 == REVIEW_CONFLICT));
                assert!(app.review.borrow().as_ref().unwrap().contains("Mute"));
                app.command(REVERT, 0);
                assert!(app.review.borrow().is_none());
                app.command(TRAY_BATTERY, 0);
                assert!(app.edit.borrow().tray_battery);
                app.command(UNDO_EDIT, 0);
                assert_eq!(*app.edit.borrow(), original);
                app.command(PRESSES, 0);
                app.command(ROW + 6, 0);
                assert!(app.candidates().contains(&(GUIDE as usize)));
                render(&app, "hold-picker.bmp");
                app.command(SELECT + GUIDE as u32, 0);
                app.command(257, 0);
                assert_eq!(
                    app.edit.borrow().profiles[0].hold[0],
                    Binding::preset(GUIDE)
                );
                assert!(app.edit.borrow().profiles[0].scroll.reverse);
                render(&app, "presses.bmp");
                app.show_guide(null_mut());
                assert!(!app.guide.get().is_null());
                app.hide_guide();
                assert!(app.guide.get().is_null());
                app.command(UNDO_EDIT, 0);
                app.command(UNDO_EDIT, 0);
                assert_eq!(*app.edit.borrow(), original);
                app.command(HOME, 0);
                app.batteries.set([None, None]);
                app.battery_time.set(Some(SYSTEMTIME {
                    wDay: 19,
                    wMonth: 12,
                    wHour: 14,
                    wMinute: 9,
                    ..Default::default()
                }));
                app.link.set(battery::Link::Busy);
                render(&app, "busy.bmp");
                app.link.set(battery::Link::Unavailable);
                render(&app, "unavailable.bmp");
                app.battery_time.set(None);
            }
            render(&app, "home.bmp");
            app.command(SHARING, 0);
            render(&app, "sharing.bmp");
            assert!(!app.board.busy.get());
            {
                use crate::share;
                let fixture = path.with_extension("exchange");
                std::fs::create_dir(&fixture).unwrap();
                let source = fixture.join("Project notes.txt");
                std::fs::write(&source, "Test document").unwrap();
                let info = share::file_info(&source).unwrap();
                share::send_text(&fixture, "SideKey test").unwrap();
                share::send_file(&fixture, &source, &info).unwrap();
                drop(info);
                share::publish(&fixture, &Config::default()).unwrap();
                let list = share::latest_local(&fixture).unwrap();
                assert_eq!(list.len(), 3);
                for item in &list {
                    std::fs::remove_file(fixture.join(&item.id)).unwrap();
                }
                std::fs::remove_file(&source).unwrap();
                std::fs::remove_dir(&fixture).unwrap();
                app.board.items.replace(list);
                render(&app, "sharing-recent.bmp");
                app.board.items.borrow_mut().clear();
            }
            app.command(TOOLS, 0);
            render(&app, "tools.bmp");
            app.command(INSIGHTS, 0);
            render(&app, "insights.bmp");
            assert!(app.targets.borrow().iter().any(|t| t.0 == PRECISION));
            assert!(!app.insights.busy.get());
            app.command(HISTORY, 0);
            assert!(app.edit.borrow().battery_history && !app.saved.borrow().battery_history);
            if std::env::var_os("SIDEKEY_LIVE_VIEW").is_none() {
                use crate::battery_history::{Point, Trend};
                app.saved.borrow_mut().battery_history = true;
                let example = |levels: &[u8], rate: f64, remaining: f64| Trend {
                    points: levels
                        .iter()
                        .enumerate()
                        .map(|(i, &level)| Point {
                            at: i as u64 * 86_400,
                            level,
                        })
                        .collect(),
                    change: None,
                    drain_per_day: Some(rate),
                    days_left: Some(remaining),
                };
                *app.insights.history.lock().unwrap() = Some(Ok([
                    example(&[86, 79, 71, 60, 52, 46], 8., 5.75),
                    example(&[93, 91, 90, 87, 84, 83], 2., 41.5),
                ]));
                app.batteries.set([Some(46), Some(83)]);
                *app.insights.traffic.lock().unwrap() = Some(crate::traffic::Usage::NoRecord);
                render(&app, "insights-example.bmp");
                app.insights.history.lock().unwrap().take();
                app.insights.traffic.lock().unwrap().take();
                app.batteries.set([None; 2]);
                app.saved.borrow_mut().battery_history = false;
            }
            app.command(HISTORY, 0);
            app.command(TOOLS, 0);
            println!(
                "Official companion verified {}",
                crate::maintenance::available()
            );
            for (p, name) in [
                (PRESENT, "spotlight.bmp"),
                (SPECIAL_KEYS, "special-keys.bmp"),
                (M_SWITCH, "switch-offline.bmp"),
                (K_HW, "hardware-offline.bmp"),
            ] {
                app.command(p, 0);
                render(&app, name);
            }
            app.command(SPECIAL_KEYS, 0);
            app.command(ROW + 16, 0);
            assert!(!app.candidates().contains(&2));
            app.command(SELECT + 42, 0);
            assert_eq!(app.binding(16).action, 42);
            app.command(RESET, 0);
            assert!(!app.edit.borrow().special.active());
            app.command(MOUSE, 0);
            app.command(ROW + 5, 0);
            assert!(app.candidates().contains(&2));
            app.command(SELECT + 2, 0);
            assert_eq!(app.binding(5).action, 2);
            app.command(ROW + 6, 0);
            app.command(SELECT + 51, 0);
            assert_eq!(app.binding(6).action, 51);
            app.command(RESET, 0);
            assert!(!app.edit.borrow().special.active());
            app.command(NOTICES, 0);
            assert!(app.dirty());
            app.command(REVERT, 0);
            assert!(!app.dirty());
            let db = hosts::Paired {
                count: 3,
                current: Some(0),
                paired: [true, true, false],
                firmware: Some("Example".into()),
            };
            {
                let mut data = app.hardware.lock().unwrap();
                data.channels = [db.clone(), db];
                data.controls[0] = [
                    "DPI",
                    "Wheel mode",
                    "SmartShift",
                    "Wheel force",
                    "High resolution",
                    "Reverse scrolling",
                    "Reverse thumb wheel",
                ]
                .iter()
                .map(|s| battery::Control {
                    id: "demo".into(),
                    label: s.to_string(),
                    value: 1,
                    choices: vec![(0, "Off".into()), (1, "On".into())],
                })
                .collect();
            }
            app.command(M_HW, 0);
            render(&app, "hardware-fixture.bmp");
            assert!(app.targets.borrow().iter().any(|(id, _)| *id == UPDATE + 6));
            app.command(M_SWITCH, 0);
            render(&app, "switch-fixture.bmp");
            for (id, visible) in [
                (SWITCH, false),
                (SWITCH + 1, true),
                (SWITCH + 2, false),
                (101, true),
                (102, false),
            ] {
                assert_eq!(app.targets.borrow().iter().any(|x| x.0 == id), visible)
            }
            if std::env::var_os("SIDEKEY_LIVE_VIEW").is_some() {
                let controls = battery::controls();
                let channels = hosts::both();
                println!(
                    "Live controls {:?}",
                    controls
                        .each_ref()
                        .map(|list| list.iter().map(|c| (&c.label, c.value)).collect::<Vec<_>>())
                );
                println!("Live channels {channels:?}");
                {
                    let mut data = app.hardware.lock().unwrap();
                    data.controls = controls;
                    data.channels = channels;
                }
                for (p, name) in [
                    (TOOLS, "tools-live.bmp"),
                    (M_HW, "hardware-mouse.bmp"),
                    (K_HW, "hardware-keys.bmp"),
                    (M_SWITCH, "switch-mouse.bmp"),
                    (K_SWITCH, "switch-keys.bmp"),
                ] {
                    app.command(p, 0);
                    render(&app, name);
                }
            }
            app.command(MOUSE, 0);
            render(&app, "mouse.bmp");
            app.command(KEYS, 0);
            render(&app, "keyboard.bmp");
            app.command(KEYINFO, 0);
            render(&app, "keyboard-settings.bmp");
            app.command(DEVICE, 0);
            render(&app, "mouse-settings.bmp");
            app.command(POINTING, 0);
            render(&app, "pointer.bmp");
            app.command(SETTINGS, 0);
            render(&app, "settings.bmp");
            assert!(app.targets.borrow().iter().any(|t| t.0 == ALERTS));
            app.command(ALERTS, 0);
            app.command(NOTICES, 0);
            render(&app, "notifications.bmp");
            assert!(app.targets.borrow().iter().any(|t| t.0 == PREVIEW_LOCK));
            let previous = app.edit.borrow().clone();
            app.command(PREVIEW_LOCK, 0);
            assert!(!app.preview_on.get());
            assert_eq!(*app.edit.borrow(), previous);
            app.command(LOCK_SCROLL, 0);
            app.command(LOW_BATTERY, 0);
            assert!(!app.edit.borrow().battery_alerts());
            app.command(INDICATORS, 0);
            render(&app, "notifications-off.bmp");
            app.command(REVERT, 0);
            app.paused.set(true);
            render(&app, "notifications-paused.bmp");
            assert!(app.targets.borrow().iter().any(|t| t.0 == PAUSE));
            app.paused.set(false);
            app.command(BACK, 0);
            assert_eq!(app.page.get(), SETTINGS);
            app.command(GESTURES, 0);
            render(&app, "gestures.bmp");
            app.command(ROW + 4, 0);
            app.command(SELECT + 5, 0);
            assert_eq!(app.binding(4).action, 5);
            let profile = app
                .edit
                .borrow_mut()
                .add_app(r"C:\SideKeyFixture\GestureApp.exe".into())
                .unwrap();
            app.refresh(profile);
            render(&app, "gestures-app.bmp");
            assert!(app.targets.borrow().iter().any(|t| t.0 == PROFILE));
            assert_eq!(app.binding(4), Binding::default());
            app.command(ROW + 1, 0);
            assert!(!app.candidates().contains(&(GESTURE as usize)));
            app.command(SELECT + 6, 0);
            assert_eq!(app.binding(1).action, 6);
            assert_eq!(app.edit.borrow().gestures[1].action, 0);
            app.command(ROW + 1, 0);
            app.command(SELECT, 0);
            assert!(app.edit.borrow().profiles[profile].gestures.is_none());
            app.command(ROW + 4, 0);
            app.command(SELECT + 7, 0);
            app.command(RESET, 0);
            assert!(app.edit.borrow().profiles[profile].gestures.is_none());
            app.command(REMOVE, 0);
            assert_eq!(app.binding(4).action, 5);
            app.command(RESET, 0);
            assert_eq!(app.binding(4).action, 0);
            app.command(MOUSE, 0);
            assert!(app.targets.borrow().iter().any(|t| t.0 == ROW));
            app.command(ROW, 0);
            render(&app, "picker.bmp");
            for id in [OPEN_CODEX, OPEN_CHATGPT] {
                assert_eq!(
                    app.candidates()
                        .into_iter()
                        .filter(|i| *i == id as usize)
                        .count(),
                    1
                );
                app.command(SELECT + u32::from(id), 0);
                assert_eq!(app.binding(0), Binding::preset(id));
                app.command(ROW, 0);
            }
            app.command(SELECT + 5, 0);
            assert_eq!(app.binding(0).action, 5);
            app.command(ROW + 3, 0);
            assert!(!app.candidates().contains(&2));
            app.command(CANCEL, 0);
            let idx = app
                .edit
                .borrow_mut()
                .add_app(r"C:\SideKeyFixture\Example.exe".into())
                .unwrap();
            app.refresh(idx);
            app.command(ROW + 2, 0);
            app.command(SELECT + 2, 0);
            assert_eq!(app.binding(2).action, 2);
            app.command(KEYS, 0);
            render(&app, "keys.bmp");
            app.command(ROW + 1, 0);
            app.command(SELECT + 1, 0);
            app.send(HOT, HKM_SETHOTKEY, 0x064b, 0);
            app.command(HOT, 0);
            assert_eq!(app.binding(1).hotkey, 0x064b);
            assert_eq!(app.edit.borrow().keyboard[1], Binding::default());
            assert!(app.edit.borrow().profiles[idx].keys.is_some());
            app.command(DEVICE, 0);
            render(&app, "device.bmp");
            app.command(POINTING, 0);
            render(&app, "point.bmp");
            if app.current.get().is_some() {
                app.command(ADJUST + 6, 0);
                assert_ne!(app.pending.get(), app.current.get());
            }
            app.command(HOME, 0);
            assert!(app.dirty());
            app.paused.set(true);
            assert!(app.commit());
            assert!(!app.dirty());
            assert_eq!(crate::model::load(&path).unwrap().0, *app.saved.borrow());
            assert!(app.hooks.borrow().is_none() && app.shortcuts.borrow().is_none());
            app.close(true);
            INSTANCE.with(|s| s.take());
            drop(app);
            fs::remove_file(path).unwrap();
        }
    }
}
