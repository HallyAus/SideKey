use super::{
    files::{self, Pick},
    Config, Entry, Pack, Result, Target, BUILTINS, INPUTS,
};
use crate::model::{ACTIONS, CUSTOM, DEFAULTS};
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    path::Path,
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

#[path = "draw.rs"]
mod draw;
const CLASS: *const u16 = w!("SideKey.ActionPacks.1");
const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
const W: i32 = 958;
const H: i32 = 620;
const PRESET: usize = 100;
const CURRENT: usize = BUILTINS.len();
const IMPORTED: usize = CURRENT + 1;
const LIST_TOP: i32 = 78;
const LIST_STEP: i32 = 22;
const LIST_HEIGHT: i32 = 22;
const LOCAL_LABEL: i32 = LIST_TOP + CURRENT as i32 * LIST_STEP + 3;
const SLOT: usize = 200;
const PROFILE: usize = 300;
const EXPORT: usize = 301;
const IMPORT: usize = 302;
const CANCEL: usize = 303;
const APPLY: usize = 304;
thread_local! {
    static OPEN:RefCell<Option<Rc<Library>>>=const{RefCell::new(None)};
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn notice(h: HWND, s: &str, mode: u32) -> i32 {
    MessageBoxW(h, wide(s).as_ptr(), w!("SideKey  |  Action packs"), mode)
}
struct Library {
    h: HWND,
    theme: draw::Theme,
    cfg: Config,
    source: usize,
    selected: Cell<usize>,
    imported: Cell<Option<Pack>>,
    enabled: Cell<[bool; 5]>,
    destination: RefCell<Option<Target>>,
    done: Cell<bool>,
    result: RefCell<Option<Config>>,
}
impl Library {
    fn entry(&self, i: usize) -> Entry {
        match i{
            CURRENT=>Entry{title:"Current mouse setup",summary:"Only supported shortcuts are included. Other controls and private text stay out of packs.",pack:Pack::from_profile(&self.cfg.profiles[self.source])},
            IMPORTED=>Entry{title:"Imported pack",summary:"Local JSON • Review the proposed assignments before adding them to your draft.",pack:self.imported.get().unwrap_or(BUILTINS[0].pack)},
            _=>BUILTINS[i]
        }
    }
    fn shown(&self) -> Entry {
        self.entry(self.selected.get())
    }
    fn filtered(&self) -> Pack {
        self.shown().pack.filtered(self.enabled.get())
    }
    fn destination_label(&self, full: bool) -> String {
        match self.destination.borrow().as_ref() {
            Some(Target::Existing(i)) => {
                let p = &self.cfg.profiles[*i];
                if full {
                    p.exe
                        .clone()
                        .unwrap_or_else(|| "All apps (default profile)".into())
                } else {
                    p.name()
                }
            }
            Some(Target::New(path)) => {
                if full {
                    format!("New profile for {path}")
                } else {
                    format!(
                        "New • {}",
                        Path::new(path)
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    )
                }
            }
            None => format!("Choose a {} profile", self.shown().pack.app.label()),
        }
    }
    fn previous(&self, i: usize) -> String {
        let binding = match self.destination.borrow().as_ref() {
            Some(Target::Existing(index)) => self.cfg.profiles[*index].buttons[i],
            Some(Target::New(_)) => self.cfg.profiles[0].buttons[i],
            None => return "Choose profile".into(),
        };
        match binding.action {
            0 => DEFAULTS[i].into(),
            CUSTOM => self.cfg.actions.title(binding),
            43..=48 => format!("Smart Action {}", binding.action - 42),
            _ => ACTIONS
                .get(binding.action as usize)
                .map(|r| r.0)
                .unwrap_or("Existing action")
                .into(),
        }
    }
    fn summary(&self, export: bool) -> String {
        let pack = self.filtered();
        let mut lines = if export {
            vec![
                "Export the checked shortcuts to a new local JSON file?".to_string(),
                format!("Pack scope  •  {}", pack.app.label()),
                "Only action IDs and the app category are included.".into(),
            ]
        } else {
            vec![
                "Add these mouse assignments to the unsaved SideKey draft?".into(),
                self.destination_label(true),
            ]
        };
        lines.push(String::new());
        for (i, c) in pack.mouse.iter().enumerate() {
            if let Some(c) = c {
                let before = if export {
                    String::new()
                } else {
                    format!("{}  →  ", self.previous(i))
                };
                lines.push(format!(
                    "{}    {}{} ({})",
                    INPUTS[i],
                    before,
                    c.spec().0,
                    c.shortcut()
                ));
            }
        }
        if !export {
            lines.push(
                "\nOther assignments stay unchanged. Save in SideKey to activate the draft.".into(),
            );
        }
        lines.join("\n")
    }
    unsafe fn select(&self, index: usize) {
        self.selected.set(index);
        let pack = self.shown().pack;
        self.enabled.set(pack.mouse.map(|s| s.is_some()));
        self.destination.replace(pack.app.destination(
            &self.cfg,
            self.source,
            super::detected_chat,
        ));
        self.refresh()
    }
    unsafe fn child(&self, id: usize) -> HWND {
        GetDlgItem(self.h, id as i32)
    }
    unsafe fn refresh(&self) {
        ShowWindow(
            self.child(PRESET + IMPORTED),
            if self.imported.get().is_some() {
                SW_SHOWNA
            } else {
                SW_HIDE
            },
        );
        let pack = self.shown().pack;
        let any = self.filtered().mouse.iter().any(Option::is_some);
        EnableWindow(
            self.child(APPLY),
            (any && self.destination.borrow().is_some()) as i32,
        );
        EnableWindow(self.child(EXPORT), any as i32);
        for (i, option) in pack.mouse.iter().enumerate() {
            let h = self.child(SLOT + i);
            EnableWindow(h, option.is_some() as i32);
            let state = if self.enabled.get()[i] {
                "Selected"
            } else {
                "Skipped"
            };
            let name = option.map(|c| c.spec().0).unwrap_or("Keep current action");
            SetWindowTextW(
                h,
                wide(&format!("{} • {name} • {state}", INPUTS[i])).as_ptr(),
            );
        }
        InvalidateRect(self.h, null(), 0);
        let mut h = GetWindow(self.h, GW_CHILD);
        while !h.is_null() {
            InvalidateRect(h, null(), 0);
            h = GetWindow(h, GW_HWNDNEXT);
        }
    }
    unsafe fn button(&self, id: usize, name: &str, bounds: (i32, i32, i32, i32)) -> bool {
        let (x, y, w, h) = bounds;
        let p = |n| self.theme.px(n);
        let h = CreateWindowExW(
            0,
            w!("BUTTON"),
            wide(name).as_ptr(),
            WS_CHILD | WS_TABSTOP | WS_VISIBLE | BS_OWNERDRAW as u32,
            p(x),
            p(y),
            p(x + w) - p(x),
            p(y + h) - p(y),
            self.h,
            id as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        !h.is_null()
    }
    unsafe fn setup(&self) -> bool {
        for i in 0..=IMPORTED {
            let y = if i < CURRENT {
                LIST_TOP + i as i32 * LIST_STEP
            } else {
                LOCAL_LABEL + 23 + (i - CURRENT) as i32 * LIST_STEP
            };
            if !self.button(PRESET + i, self.entry(i).title, (14, y, 208, LIST_HEIGHT)) {
                return false;
            }
        }
        for (i, &name) in INPUTS.iter().enumerate() {
            if !self.button(SLOT + i, name, (259, 201 + i as i32 * 54, 674, 49)) {
                return false;
            }
        }
        for (id, label, r) in [
            (PROFILE, "Choose profile…", (766, 113, 153, 33)),
            (IMPORT, "Import JSON…", (14, 564, 208, 36)),
            (EXPORT, "Export checked…", (259, 564, 170, 36)),
            (CANCEL, "Cancel", (658, 564, 96, 36)),
            (APPLY, "Add to draft", (767, 564, 166, 36)),
        ] {
            if !self.button(id, label, r) {
                return false;
            }
        }
        let exe = self.cfg.profiles[self.source].exe.as_deref();
        let initial = BUILTINS
            .iter()
            .position(|e| !e.pack.app.exe().is_empty() && e.pack.app.accepts(exe))
            .unwrap_or(0);
        self.select(initial);
        true
    }
    unsafe fn pick_profile(&self) -> Result<()> {
        let app = self.shown().pack.app;
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return Err("Windows could not show the profile menu.".into());
        }
        for (i, p) in self.cfg.profiles.iter().enumerate() {
            if app.accepts(p.exe.as_deref()) {
                let name = p.exe.as_deref().unwrap_or("All apps").replace('&', "&&");
                AppendMenuW(menu, MF_STRING, i + 1, wide(&name).as_ptr());
            }
        }
        let label = if app.exe().is_empty() {
            "Add app profile…".into()
        } else {
            format!("Choose {}…", app.exe())
        };
        AppendMenuW(menu, MF_STRING, 1000, wide(&label).as_ptr());
        let mut r = RECT::default();
        GetWindowRect(self.child(PROFILE), &mut r);
        let code = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_RIGHTBUTTON,
            r.right,
            r.bottom,
            0,
            self.h,
            null(),
        );
        DestroyMenu(menu);
        if code == 1000 {
            if let Some(path) = files::pick(self.h, Pick::Application)? {
                let path = path.to_str().ok_or("Use a valid Windows app path.")?;
                if !app.accepts(Some(path)) {
                    return Err(format!("This pack needs {}.", app.exe()));
                }
                let installed = self.cfg.profiles.iter().position(|p| {
                    p.exe
                        .as_deref()
                        .is_some_and(|s| path.eq_ignore_ascii_case(s))
                });
                self.destination.replace(Some(
                    installed
                        .map(Target::Existing)
                        .unwrap_or_else(|| Target::New(path.into())),
                ));
            }
        } else if (1..=self.cfg.profiles.len()).contains(&(code as usize)) {
            self.destination
                .replace(Some(Target::Existing(code as usize - 1)));
        }
        self.refresh();
        Ok(())
    }
    unsafe fn command(&self, id: usize) -> Result<()> {
        match id {
            CANCEL | 2 => self.done.set(true),
            PROFILE => self.pick_profile()?,
            IMPORT => {
                if let Some(path) = files::pick(self.h, Pick::Import)? {
                    let pack = files::read(&path)?;
                    self.imported.set(Some(pack));
                    self.select(IMPORTED);
                }
            }
            EXPORT => {
                let pack = self.filtered();
                pack.validate()?;
                if notice(
                    self.h,
                    &self.summary(true),
                    MB_ICONQUESTION | MB_YESNO | MB_DEFBUTTON2,
                ) == IDYES
                {
                    if let Some(path) = files::pick(self.h, Pick::Export)? {
                        files::write(&path, pack)?;
                        notice(
                            self.h,
                            "Action pack saved. Your profiles are unchanged.",
                            MB_ICONINFORMATION,
                        );
                    }
                }
            }
            APPLY => {
                let target = self
                    .destination
                    .borrow()
                    .clone()
                    .ok_or("Choose a profile first.")?;
                let next = self.filtered().changes(&self.cfg, &target)?;
                if notice(
                    self.h,
                    &self.summary(false),
                    MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                ) == IDYES
                {
                    self.result.replace(Some(next));
                    self.done.set(true);
                }
            }
            _ if (PRESET..=PRESET + IMPORTED).contains(&id) => {
                if id != PRESET + IMPORTED || self.imported.get().is_some() {
                    self.select(id - PRESET)
                }
            }
            _ if (SLOT..SLOT + 5).contains(&id) => {
                let i = id - SLOT;
                if self.shown().pack.mouse[i].is_some() {
                    let mut enabled = self.enabled.get();
                    enabled[i] = !enabled[i];
                    self.enabled.set(enabled);
                    self.refresh();
                }
            }
            _ => {}
        }
        Ok(())
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(app) = OPEN.with_borrow(|a| a.as_ref().filter(|v| v.h == h).cloned()) else {
        return DefWindowProcW(h, m, w, l);
    };
    match m {
        WM_CLOSE | WM_DESTROY => {
            app.done.set(true);
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            app.paint(dc);
            EndPaint(h, &ps);
            0
        }
        WM_DRAWITEM if l != 0 => {
            app.draw(&*(l as *const DRAWITEMSTRUCT));
            1
        }
        WM_COMMAND if w >> 16 == 0 => {
            if let Err(error) = app.command(w & 65535) {
                notice(h, &error, MB_ICONWARNING);
            }
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

unsafe fn create(parent: HWND, cfg: &Config, index: usize) -> Option<Rc<Library>> {
    if OPEN.with_borrow(Option::is_some) || index >= cfg.profiles.len() {
        return None;
    }
    let instance = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        hInstance: instance,
        lpfnWndProc: Some(proc),
        lpszClassName: CLASS,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
        return None;
    }
    let mut owner = RECT::default();
    GetWindowRect(parent, &mut owner);
    let monitor = MonitorFromWindow(parent, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return None;
    }
    let work = info.rcWork;
    let dpi = if parent.is_null() {
        GetDpiForSystem()
    } else {
        GetDpiForWindow(parent)
    };
    let scale = (dpi as f64 / 96.)
        .min((work.right - work.left - 32) as f64 / W as f64)
        .min((work.bottom - work.top - 96) as f64 / H as f64)
        .max(0.45);
    let theme = draw::Theme::new(scale);
    let mut r = theme.rect(0, 0, W, H);
    AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, dpi);
    let width = r.right - r.left;
    let height = r.bottom - r.top;
    let x = ((owner.left + owner.right - width) / 2)
        .max(work.left)
        .min((work.right - width).max(work.left));
    let y = ((owner.top + owner.bottom - height) / 2)
        .max(work.top)
        .min((work.bottom - height).max(work.top));
    let h = CreateWindowExW(
        0,
        CLASS,
        w!("SideKey   |   Action packs"),
        STYLE,
        x,
        y,
        width,
        height,
        parent,
        null_mut(),
        instance,
        null(),
    );
    if h.is_null() {
        return None;
    }
    let dark = 1i32;
    DwmSetWindowAttribute(h, 20, (&dark as *const i32).cast(), 4);
    let app = Rc::new(Library {
        h,
        theme,
        cfg: cfg.clone(),
        source: index,
        selected: Cell::new(0),
        imported: Cell::new(None),
        enabled: Cell::new([false; 5]),
        destination: RefCell::new(None),
        done: Cell::new(false),
        result: RefCell::new(None),
    });
    OPEN.with_borrow_mut(|v| *v = Some(app.clone()));
    if !app.setup() {
        release(h);
        return None;
    }
    Some(app)
}
unsafe fn release(h: HWND) {
    OPEN.with_borrow_mut(|v| v.take());
    if IsWindow(h) != 0 {
        DestroyWindow(h);
    }
}
/// Returns an explicitly reviewed unsaved draft only. The caller retains
/// control of saving and runtime activation.
pub unsafe fn configure(parent: HWND, cfg: &Config, index: usize) -> Option<Config> {
    if parent.is_null() || IsWindowEnabled(parent) == 0 {
        return None;
    }
    let app = create(parent, cfg, index)?;
    EnableWindow(parent, 0);
    ShowWindow(app.h, SW_SHOWNORMAL);
    SetFocus(app.child(PRESET + app.selected.get()));
    let mut msg = MSG::default();
    while !app.done.get() && IsWindow(parent) != 0 {
        let result = GetMessageW(&mut msg, null_mut(), 0, 0);
        if result <= 0 {
            if result == 0 {
                PostQuitMessage(msg.wParam as i32);
            }
            break;
        }
        if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
            break;
        }
        if IsDialogMessageW(app.h, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let active = GetForegroundWindow() == app.h;
    if IsWindow(parent) != 0 {
        EnableWindow(parent, 1);
    }
    release(app.h);
    if active && IsWindow(parent) != 0 {
        SetActiveWindow(parent);
    }
    app.result.take()
}
#[cfg(test)]
mod tests {
    use super::*;
    unsafe fn snapshot(app: &Library, file: &str) {
        let (w, h) = (app.theme.px(W), app.theme.px(H));
        let n = (w * h * 4) as u32;
        let screen = GetDC(app.h);
        let dc = CreateCompatibleDC(screen);
        let mut bits = null_mut();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: 40,
                biWidth: w,
                biHeight: h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let bmp = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        assert!(!bmp.is_null());
        let old = SelectObject(dc, bmp);
        app.paint(dc);
        let mut child = GetWindow(app.h, GW_CHILD);
        while !child.is_null() {
            if GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
                let mut rc = RECT::default();
                GetWindowRect(child, &mut rc);
                let mut pt = POINT {
                    x: rc.left,
                    y: rc.top,
                };
                ScreenToClient(app.h, &mut pt);
                let state = SaveDC(dc);
                SetViewportOrgEx(dc, pt.x, pt.y, null_mut());
                IntersectClipRect(dc, 0, 0, rc.right - rc.left, rc.bottom - rc.top);
                SendMessageW(
                    child,
                    WM_PRINT,
                    dc as usize,
                    (PRF_NONCLIENT | PRF_CLIENT | PRF_ERASEBKGND) as isize,
                );
                RestoreDC(dc, state);
            }
            child = GetWindow(child, GW_HWNDNEXT);
        }
        GdiFlush();
        let mut bytes = b"BM".to_vec();
        for v in [
            54 + n,
            0,
            54,
            40,
            w as u32,
            h as u32,
            0x200001,
            0,
            n,
            0,
            0,
            0,
            0,
        ] {
            bytes.extend(v.to_le_bytes())
        }
        bytes.extend(std::slice::from_raw_parts(bits.cast::<u8>(), n as usize));
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/verification");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(file), bytes).unwrap();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(app.h, screen);
    }
    #[test]
    fn hidden_library_only_stages_choices() {
        unsafe {
            let mut cfg = Config::default();
            let index = cfg.add_app(r"C:\Examples\excel.exe".into()).unwrap();
            let old = cfg.clone();
            let view = create(null_mut(), &cfg, index).unwrap();
            assert_eq!(IsWindowVisible(view.h), 0);
            assert_eq!(view.destination_label(false), "excel.exe");
            view.command(SLOT + 1).unwrap();
            assert!(view.filtered().mouse[1].is_none());
            assert!(view.summary(false).contains("First cell"));
            assert!(!view.summary(true).contains("Examples"));
            snapshot(&view, "action-packs.bmp");
            view.imported.set(Some(BUILTINS[0].pack));
            view.select(IMPORTED);
            assert_eq!(view.cfg, old);
            view.command(CANCEL).unwrap();
            assert!(view.result.borrow().is_none());
            release(view.h);
            assert_eq!(cfg, old);
        }
    }

    #[test]
    fn assistant_templates_support_partial_drafts_and_share_the_desktop_profile() {
        unsafe {
            let mut cfg = Config::default();
            let chat = cfg.add_app(r"C:\Examples\ChatGPT.exe".into()).unwrap();
            let view = create(null_mut(), &cfg, 0).unwrap();
            assert_eq!(view.shown().title, "Codex + ChatGPT");
            assert_eq!(view.enabled.get(), [true, true, false, false, false]);
            for i in 2..5 {
                assert_eq!(IsWindowEnabled(view.child(SLOT + i)), 0);
            }
            snapshot(&view, "action-packs-launch.bmp");
            view.command(SLOT).unwrap();
            assert!(!view.summary(false).contains("Open Codex"));
            assert!(view.summary(false).contains("Open ChatGPT"));
            view.command(SLOT + 1).unwrap();
            assert_eq!(IsWindowEnabled(view.child(APPLY)), 0);
            assert_eq!(IsWindowEnabled(view.child(EXPORT)), 0);
            view.imported.set(Some(BUILTINS[0].pack));
            view.select(1);
            assert_eq!(view.shown().title, "Codex controls");
            assert_eq!(*view.destination.borrow(), Some(Target::Existing(chat)));
            let mut previous = RECT::default();
            for id in (PRESET..=PRESET + IMPORTED).chain([IMPORT]) {
                let mut rect = RECT::default();
                assert_ne!(GetWindowRect(view.child(id), &mut rect), 0);
                assert!(id == PRESET || previous.bottom <= rect.top);
                previous = rect;
            }
            snapshot(&view, "action-packs-codex.bmp");
            view.select(2);
            assert_eq!(view.shown().title, "ChatGPT controls");
            assert_eq!(*view.destination.borrow(), Some(Target::Existing(chat)));
            view.command(CANCEL).unwrap();
            assert!(view.result.borrow().is_none());
            assert_eq!(view.cfg, cfg);
            release(view.h);
        }
    }
}
