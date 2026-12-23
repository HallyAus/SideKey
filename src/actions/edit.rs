use super::paint::*;
use super::*;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

const CLASS: *const u16 = w!("SideKey.ActionEditor.1");
const W: i32 = 1000;
const H: i32 = 592;
const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
const NAV: u32 = 100;
const ROW: u32 = 120;
const NAME: u32 = 140;
const FILTER: u32 = 141;
const LIST: u32 = 142;
const WAIT: u32 = 143;
const HOT: u32 = 144;
const PLAIN: u32 = 145;
const UP: u32 = 150;
const DOWN: u32 = 151;
const CLEAR: u32 = 152;
const RESET: u32 = 153;
const CANCEL: u32 = 154;
const DONE: u32 = 155;
const CX: i32 = 407;
const CY: i32 = 276;
const RADIUS: i32 = 182;

thread_local! {
    static EDITOR:RefCell<Option<Rc<Editor>>>=const{RefCell::new(None)};
}
pub(super) fn editing() -> bool {
    EDITOR.with_borrow(Option::is_some)
}

// The native HOTKEY_CLASS control owns keystroke handling and notifications.
// Give it a consistent dark field in both normal paint and WM_PRINT captures.
unsafe fn paint_shortcut(h: HWND, dc: HDC, theme: &Theme) {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let s = Surface { dc, theme };
    let focused = GetFocus() == h;
    s.fill(r, BG);
    if focused {
        s.round(r, 7, MINT);
        InflateRect(&mut r, -theme.px(1), -theme.px(1));
    }
    s.round(r, 7, PANEL);
    let value = SendMessageW(h, HKM_GETHOTKEY, 0, 0) as u16;
    let empty = value & 255 == 0;
    let label = if empty {
        "Press shortcut".to_string()
    } else {
        chord_label(Binding {
            action: CUSTOM,
            hotkey: value,
        })
    };
    r.left = theme.px(10);
    r.right -= theme.px(7);
    s.label(&label, r, 1, if empty { FAINT } else { WHITE }, DT_LEFT);
}
unsafe extern "system" fn shortcut_proc(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    if m == WM_NCDESTROY {
        RemoveWindowSubclass(h, Some(shortcut_proc), id);
    }
    if matches!(m, WM_PAINT | WM_PRINT | WM_PRINTCLIENT | WM_ERASEBKGND) {
        let parent = GetParent(h);
        if let Some(a) = EDITOR.with_borrow(|e| e.as_ref().filter(|a| a.h == parent).cloned()) {
            match m {
                WM_ERASEBKGND => return 1,
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(h, &mut ps);
                    paint_shortcut(h, dc, &a.theme);
                    EndPaint(h, &ps);
                    return 0;
                }
                _ if w != 0 => {
                    paint_shortcut(h, w as HDC, &a.theme);
                    return 0;
                }
                _ => {}
            }
        }
    }
    let result = DefSubclassProc(h, m, w, l);
    if matches!(
        m,
        WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_SYSKEYDOWN
            | WM_SYSKEYUP
            | HKM_SETHOTKEY
    ) {
        InvalidateRect(h, null(), 0);
    }
    result
}

fn choice_name(cfg: &Actions, id: u8) -> String {
    if id == TEXT {
        "Insert text".into()
    } else {
        cfg.title(Binding::preset(id))
    }
}
fn choice_hint(id: u8) -> &'static str {
    if id == TEXT {
        "Plain text"
    } else {
        ACTIONS[id as usize].1
    }
}
fn choices(cfg: &Actions, ring: bool, query: &str) -> Vec<u8> {
    let q = query.trim().to_lowercase();
    let mut list = vec![0, CUSTOM];
    if ring {
        list.extend(FIRST..=MAGNIFY);
    } else {
        list.push(TEXT)
    }
    list.extend(
        (3..ACTIONS.len().min(TEXT as usize) as u8).filter(|&id| terminal(Binding::preset(id))),
    );
    list.retain(|&id| {
        choice_name(cfg, id).to_lowercase().contains(&q)
            || choice_hint(id).to_lowercase().contains(&q)
            || ACTIONS
                .get(id as usize)
                .is_some_and(|r| r.0.to_lowercase().contains(&q))
    });
    list
}

struct Editor {
    h: HWND,
    theme: Theme,
    draft: RefCell<Actions>,
    page: Cell<usize>,
    slot: Cell<usize>,
    syncing: Cell<bool>,
    done: Cell<Option<bool>>,
    items: RefCell<Vec<u8>>,
}
impl Editor {
    fn step(&self) -> Step {
        let cfg = self.draft.borrow();
        let i = self.slot.get();
        if self.page.get() == 0 {
            Step {
                text: None,
                binding: cfg.ring[i],
                wait: 0,
            }
        } else {
            cfg.routines[self.page.get() - 1].steps[i].clone()
        }
    }
    fn replace(&self, step: Step) {
        let mut cfg = self.draft.borrow_mut();
        let i = self.slot.get();
        if self.page.get() == 0 {
            cfg.ring[i] = step.binding
        } else {
            cfg.routines[self.page.get() - 1].steps[i] = step
        }
    }
    fn ring(&self) -> bool {
        self.page.get() == 0
    }
    unsafe fn ctrl(&self, id: u32) -> HWND {
        GetDlgItem(self.h, id as i32)
    }
    unsafe fn send(&self, id: u32, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        SendMessageW(self.ctrl(id), msg, w, l)
    }
    unsafe fn value(&self, id: u32) -> String {
        let mut b = [0u16; MAX_TEXT + 1];
        let n = GetWindowTextW(self.ctrl(id), b.as_mut_ptr(), b.len() as i32);
        String::from_utf16_lossy(&b[..n as usize])
    }
    unsafe fn title(&self, id: u32, s: &str) {
        SetWindowTextW(self.ctrl(id), wide(s).as_ptr());
    }
    unsafe fn shown(&self, id: u32, show: bool) {
        ShowWindow(self.ctrl(id), if show { SW_SHOWNA } else { SW_HIDE });
    }
    unsafe fn add(&self, id: u32, class: *const u16, text: &str, style: u32, rect: RECT) -> bool {
        let h = CreateWindowExW(
            0,
            class,
            wide(text).as_ptr(),
            WS_CHILD | WS_TABSTOP | style,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            self.h,
            id as usize as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return false;
        }
        SendMessageW(h, WM_SETFONT, self.theme.font(), 0);
        SetWindowTheme(h, w!("DarkMode_Explorer"), null());
        ShowWindow(h, SW_SHOWNA);
        true
    }
    unsafe fn setup(&self) -> bool {
        let r = |x, y, w, h| self.theme.rect(x, y, w, h);
        let button = |id, name, rect| self.add(id, w!("BUTTON"), name, BS_OWNERDRAW as u32, rect);
        if !button(NAV, "Actions Ring", r(14, 62, 174, 42)) {
            return false;
        }
        for i in 0..6 {
            if !button(NAV + 1 + i, "", r(14, 155 + i as i32 * 49, 174, 41)) {
                return false;
            }
        }
        if !button(RESET, "Restore ring", r(14, 472, 174, 35)) {
            return false;
        }
        if !self.add(
            NAME,
            w!("EDIT"),
            "",
            ES_AUTOHSCROLL as u32,
            r(294, 72, 285, 25),
        ) {
            return false;
        }
        self.send(NAME, EM_SETLIMITTEXT, MAX_NAME, 0);

        for i in 0..COUNT as u32 {
            if !button(ROW + i, "", r(223, 133 + i as i32 * 42, 368, 38)) {
                return false;
            }
        }
        if !button(UP, "Move up", r(223, 478, 102, 32))
            || !button(DOWN, "Move down", r(332, 478, 113, 32))
        {
            return false;
        }
        if !self.add(
            FILTER,
            w!("EDIT"),
            "",
            ES_AUTOHSCROLL as u32,
            r(704, 69, 257, 25),
        ) {
            return false;
        }
        self.send(FILTER, EM_SETLIMITTEXT, 70, 0);

        let list_style = (LBS_NOTIFY | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOINTEGRALHEIGHT)
            as u32
            | WS_VSCROLL;
        if !self.add(LIST, w!("LISTBOX"), "", list_style, r(631, 110, 342, 288)) {
            return false;
        }
        self.send(LIST, LB_SETITEMHEIGHT, 0, self.theme.px(32) as isize);
        if !self.add(HOT, HOTKEY_CLASSW, "", 0, r(631, 427, 205, 40))
            || SetWindowSubclass(self.ctrl(HOT), Some(shortcut_proc), 1, 0) == 0
        {
            return false;
        }
        if !self.add(WAIT, w!("EDIT"), "0", ES_NUMBER as u32, r(864, 435, 97, 25)) {
            return false;
        }
        self.send(WAIT, EM_SETLIMITTEXT, 5, 0);
        if !self.add(
            PLAIN,
            w!("EDIT"),
            "",
            ES_AUTOHSCROLL as u32,
            r(640, 435, 188, 25),
        ) {
            return false;
        }
        self.send(PLAIN, EM_SETLIMITTEXT, MAX_TEXT, 0);

        if !button(CLEAR, "Clear", r(862, 477, 111, 33))
            || !button(CANCEL, "Cancel", r(714, 540, 106, 36))
            || !button(DONE, "Done", r(835, 540, 138, 36))
        {
            return false;
        }
        self.sync(false);
        true
    }
    unsafe fn redraw(&self) {
        InvalidateRect(self.h, null(), 0);
        for i in 0..COUNT as u32 {
            if !self.ring() {
                InvalidateRect(self.ctrl(ROW + i), null(), 0);
            }
        }
    }
    unsafe fn rebuild(&self) {
        let values = choices(&self.draft.borrow(), self.ring(), &self.value(FILTER));
        let id = self.step().action();
        let selected = values.iter().position(|&v| v == id);
        if *self.items.borrow() == values {
            self.send(LIST, LB_SETCURSEL, selected.unwrap_or(usize::MAX), 0);
            InvalidateRect(self.ctrl(LIST), null(), 0);
            return;
        }
        self.send(LIST, WM_SETREDRAW, 0, 0);
        self.send(LIST, LB_RESETCONTENT, 0, 0);
        for &value in &values {
            let label = choice_name(&self.draft.borrow(), value);
            self.send(LIST, LB_ADDSTRING, 0, wide(&label).as_ptr() as isize);
        }
        self.items.replace(values);
        self.send(LIST, LB_SETCURSEL, selected.unwrap_or(usize::MAX), 0);
        self.send(LIST, WM_SETREDRAW, 1, 0);
        InvalidateRect(self.ctrl(LIST), null(), 0);
    }
    unsafe fn sync(&self, keep_filter: bool) {
        self.syncing.set(true);
        let ring = self.ring();
        let step = self.step();
        for i in 0..=6 {
            let id = NAV + i;
            if i > 0 {
                self.title(id, &self.draft.borrow().name(i as usize - 1))
            }
            InvalidateRect(self.ctrl(id), null(), 0);
        }
        for i in 0..COUNT {
            let id = ROW + i as u32;
            if !ring {
                let cfg = self.draft.borrow();
                let s = &cfg.routines[self.page.get() - 1].steps[i];
                self.title(id, &format!("Step {}   {}", i + 1, s.title(&cfg)));
            }
            self.shown(id, !ring);
        }
        self.shown(NAME, !ring);
        self.shown(UP, !ring);
        self.shown(DOWN, !ring);
        if !ring {
            self.title(
                NAME,
                &self.draft.borrow().routines[self.page.get() - 1].name,
            );
            EnableWindow(self.ctrl(UP), (self.slot.get() != 0) as i32);
            EnableWindow(self.ctrl(DOWN), (self.slot.get() + 1 < COUNT) as i32);
        }
        self.title(
            RESET,
            if ring {
                "Restore ring"
            } else {
                "Clear routine"
            },
        );
        self.title(CLEAR, if ring { "Clear slot" } else { "Clear step" });
        if !keep_filter {
            self.title(FILTER, "")
        }
        self.rebuild();
        self.send(HOT, HKM_SETHOTKEY, step.binding.hotkey as usize, 0);
        self.shown(HOT, step.binding.action == CUSTOM);
        self.title(PLAIN, step.text.as_deref().unwrap_or(""));
        self.shown(PLAIN, step.text.is_some());
        self.title(WAIT, &step.wait.to_string());
        self.shown(WAIT, !ring && step.action() != 0);
        self.syncing.set(false);
        self.redraw();
    }
    unsafe fn assign(&self, id: u8) {
        let current = self.step();
        if current.action() == id {
            return;
        }
        let step = Step {
            binding: if id == TEXT {
                Binding::default()
            } else {
                Binding::preset(id)
            },
            text: (id == TEXT).then(String::new),
            wait: if id == 0 { 0 } else { current.wait },
        };
        self.replace(step);
        self.sync(true);
        if id == CUSTOM {
            if IsWindowVisible(self.h) != 0 {
                SetFocus(self.ctrl(HOT));
            }
        } else if id == TEXT && IsWindowVisible(self.h) != 0 {
            SetFocus(self.ctrl(PLAIN));
        }
    }
    unsafe fn command(&self, id: u32, code: u32) {
        if self.syncing.get() {
            return;
        }
        match (id, code) {
            (FILTER, EN_CHANGE) => self.rebuild(),
            (PLAIN, EN_CHANGE) if !self.ring() && self.step().text.is_some() => {
                let mut step = self.step();
                step.text = Some(self.value(PLAIN));
                self.replace(step);
                self.redraw();
            }
            (NAME, EN_CHANGE) if !self.ring() => {
                let i = self.page.get() - 1;
                self.draft.borrow_mut().routines[i].name = self.value(NAME);
                self.title(NAV + 1 + i as u32, &self.draft.borrow().name(i));
                self.redraw();
            }
            (WAIT, EN_CHANGE) if !self.ring() && self.step().action() != 0 => {
                let mut step = self.step();
                let value = self.value(WAIT);
                step.wait = if value.is_empty() {
                    0
                } else {
                    value.parse().unwrap_or(MAX_WAIT + 1)
                };
                self.replace(step);
                self.redraw();
            }
            (HOT, EN_CHANGE) if self.step().action() == CUSTOM => {
                let mut step = self.step();
                step.binding.hotkey = self.send(HOT, HKM_GETHOTKEY, 0, 0) as u16;
                self.replace(step);
                self.redraw();
            }
            (LIST, LBN_SELCHANGE) => {
                let idx = self.send(LIST, LB_GETCURSEL, 0, 0) as usize;
                let value = self.items.borrow().get(idx).copied();
                if let Some(v) = value {
                    self.assign(v)
                }
            }
            (DONE, 0) => {
                if self.draft.borrow().valid() {
                    self.done.set(Some(true))
                } else {
                    self.redraw();
                }
            }
            (CANCEL, 0) | (2, 0) => self.done.set(Some(false)),
            (CLEAR, 0) => {
                self.replace(Step::default());
                self.sync(true);
            }
            (RESET, 0) => {
                if self.ring() {
                    self.draft.borrow_mut().ring = Actions::default().ring;
                } else {
                    self.draft.borrow_mut().routines[self.page.get() - 1] = Routine::default();
                }
                self.slot.set(0);
                self.sync(false);
            }
            (UP | DOWN, 0) if !self.ring() => {
                let idx = self.slot.get();
                let new = if id == UP {
                    idx.saturating_sub(1)
                } else {
                    (idx + 1).min(COUNT - 1)
                };
                self.draft.borrow_mut().routines[self.page.get() - 1]
                    .steps
                    .swap(idx, new);
                self.slot.set(new);
                self.sync(false);
            }
            (_, 0) if (NAV..=NAV + 6).contains(&id) => {
                self.page.set((id - NAV) as usize);
                self.slot.set(0);
                self.sync(false);
            }
            (_, 0) if !self.ring() && (ROW..ROW + COUNT as u32).contains(&id) => {
                self.slot.set((id - ROW) as usize);
                self.sync(false);
            }
            _ => {}
        }
    }
    unsafe fn draw_item(&self, d: &DRAWITEMSTRUCT) {
        let s = Surface {
            dc: d.hDC,
            theme: &self.theme,
        };
        let r = d.rcItem;
        let id = d.CtlID;
        let indent = |l: i32, right: i32| RECT {
            left: r.left + self.theme.px(l),
            right: r.right - self.theme.px(right),
            ..r
        };
        let cfg = self.draft.borrow();
        let press = d.itemState & ODS_SELECTED != 0;
        if id == LIST {
            let Some(&action) = self.items.borrow().get(d.itemID as usize) else {
                return;
            };
            let name = choice_name(&cfg, action);
            let detail = if let Some(i) = routine_index(action) {
                format!("Smart {}", i + 1)
            } else {
                choice_hint(action).into()
            };
            s.fill(r, if press { ACTIVE } else { SIDEBAR });
            s.label(
                &name,
                indent(11, 118),
                1,
                if press { MINT } else { WHITE },
                DT_LEFT,
            );
            s.label(&detail, indent(205, 9), 0, FAINT, DT_RIGHT);
        } else if (ROW..ROW + COUNT as u32).contains(&id) && !self.ring() {
            let idx = (id - ROW) as usize;
            let step = &cfg.routines[self.page.get() - 1].steps[idx];
            let sel = idx == self.slot.get();
            let fg = if sel { MINT } else { WHITE };
            s.fill(r, BG);
            s.round(
                r,
                7,
                if sel {
                    ACTIVE
                } else if press {
                    SOFT
                } else {
                    PANEL
                },
            );
            s.label(&format!("{:02}", idx + 1), indent(13, 315), 2, fg, DT_LEFT);
            s.label(
                &step.title(&cfg),
                indent(51, 96),
                1,
                if step.action() == 0 { FAINT } else { fg },
                DT_LEFT,
            );
            if step.action() != 0 {
                s.label(
                    &format!("{} ms", step.wait),
                    indent(270, 12),
                    0,
                    FAINT,
                    DT_RIGHT,
                );
            }
        } else if (NAV..=NAV + 6).contains(&id) {
            let idx = (id - NAV) as usize;
            let name = if idx == 0 {
                "Actions Ring".to_string()
            } else {
                cfg.name(idx - 1)
            };
            let sel = idx == self.page.get();
            s.fill(r, SIDEBAR);
            if sel || press {
                s.round(r, 9, if sel { ACTIVE } else { SOFT });
            }
            let fg = if sel { MINT } else { FAINT };
            s.label(&name, indent(11, 8), 2, fg, DT_LEFT);
        } else {
            let active = id == DONE;
            s.fill(r, if id == RESET { SIDEBAR } else { BG });
            s.round(
                r,
                if active { 17 } else { 7 },
                if active {
                    MINT
                } else if press {
                    SOFT
                } else {
                    PANEL
                },
            );
            let fg = if active {
                BG
            } else if d.itemState & ODS_DISABLED != 0 {
                rgb(0x98989b)
            } else {
                WHITE
            };
            s.label(&self.value(id), r, 2, fg, DT_CENTER);
        }
        if d.itemState & ODS_FOCUS != 0 && d.itemState & ODS_NOFOCUSRECT == 0 {
            DrawFocusRect(d.hDC, &r);
        }
    }
    unsafe fn draw(&self, s: &Surface<'_>) {
        let r = |x, y, w, h| s.rect(x, y, w, h);
        let cfg = self.draft.borrow();
        let slot = self.slot.get();
        let step = self.step();
        s.fill(r(0, 0, W, H), BG);
        s.fill(r(0, 0, 202, 523), SIDEBAR);
        s.fill(r(608, 15, 1, 494), PANEL);
        s.fill(r(0, 522, W, 1), PANEL);
        s.label("ACTIONS", r(25, 18, 152, 28), 2, FAINT, DT_LEFT);
        s.label("SMART ACTIONS", r(25, 118, 160, 25), 0, FAINT, DT_LEFT);
        if self.ring() {
            s.label("Actions Ring", r(226, 16, 352, 36), 4, WHITE, DT_LEFT);
            s.label(
                "Choose a segment, then assign an action.",
                r(226, 55, 366, 25),
                1,
                FAINT,
                DT_LEFT,
            );
            s.ring(&cfg, (CX, CY), RADIUS, Some(slot), true);
            s.label(
                &format!("{}   •   {}", CAPTIONS[slot], step.title(&cfg)),
                r(214, 475, 383, 31),
                2,
                MINT,
                DT_CENTER,
            );
        } else {
            s.label(
                &format!("Smart Action {}", self.page.get()),
                r(224, 16, 360, 36),
                4,
                WHITE,
                DT_LEFT,
            );
            s.round(r(223, 62, 368, 42), 8, PANEL);
            s.label("Name", r(235, 62, 45, 42), 2, FAINT, DT_LEFT);
            s.fill(r(282, 71, 1, 24), SOFT);
            s.label("STEP", r(235, 105, 37, 26), 0, FAINT, DT_LEFT);
            s.label("ACTION", r(274, 105, 139, 26), 0, FAINT, DT_LEFT);
            s.label("WAIT FIRST", r(470, 105, 109, 26), 0, FAINT, DT_RIGHT);
            s.label("8 steps max", r(456, 480, 128, 26), 0, FAINT, DT_RIGHT);
        }
        s.label("Choose an action", r(631, 16, 342, 36), 3, WHITE, DT_LEFT);
        s.round(r(631, 60, 342, 42), 8, PANEL);
        s.label("Search", r(643, 60, 50, 42), 2, FAINT, DT_LEFT);
        s.fill(r(694, 69, 1, 24), SOFT);
        if step.text.is_some() {
            s.label("INSERT TEXT", r(631, 400, 204, 26), 0, FAINT, DT_LEFT);
            s.round(r(631, 427, 205, 40), 7, PANEL);
            s.label(
                "One line, up to 256 characters",
                r(631, 475, 224, 26),
                0,
                FAINT,
                DT_LEFT,
            );
        } else if self.items.borrow().is_empty() {
            s.label("No matches", r(631, 401, 340, 25), 0, WARNING, DT_LEFT);
        } else if step.binding.action == CUSTOM {
            s.label("SHORTCUT", r(631, 400, 198, 28), 0, FAINT, DT_LEFT);
            s.label(
                "Include Ctrl or Alt",
                r(631, 468, 205, 27),
                0,
                FAINT,
                DT_LEFT,
            );
        } else {
            s.label(&step.title(&cfg), r(631, 409, 202, 30), 2, MINT, DT_LEFT);
            let detail = if let Some(i) = routine_index(step.binding.action) {
                let count = cfg.routines[i]
                    .steps
                    .iter()
                    .filter(|s| s.action() != 0)
                    .count();
                if count == 0 {
                    "No steps yet".to_string()
                } else {
                    format!("{count} steps")
                }
            } else if step.action() == 0 {
                "Choose an action above".into()
            } else {
                ACTIONS[step.binding.action as usize].1.into()
            };
            s.label(&detail, r(631, 438, 201, 26), 1, FAINT, DT_LEFT);
        }
        if !self.ring() && step.action() != 0 {
            s.label("WAIT FIRST (ms)", r(856, 400, 121, 26), 0, FAINT, DT_LEFT);
            s.round(r(855, 427, 118, 40), 7, PANEL);
        }
        if step.text.is_some() {
            s.label(
                "Text is stored locally and included in exports. Never enter passwords or secrets.",
                r(24, 532, 680, 25),
                1,
                WARNING,
                DT_LEFT,
            );
            if let Some(problem) = cfg.issue() {
                s.label(&problem, r(24, 557, 674, 20), 0, WARNING, DT_LEFT);
            }
        } else if let Some(problem) = cfg.issue() {
            s.label(&problem, r(24, 534, 676, 48), 1, WARNING, DT_LEFT);
        } else {
            let tip = if self.ring() {
                "Assign Actions Ring to a button or key, then save your profile."
            } else {
                "Wait up to 5,000 ms before each step. A change of focus stops playback."
            };
            s.label(tip, r(24, 534, 674, 48), 1, FAINT, DT_LEFT);
        }
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(a) = EDITOR.with_borrow(|e| e.as_ref().filter(|a| a.h == h).cloned()) else {
        return DefWindowProcW(h, m, w, l);
    };
    match m {
        WM_COMMAND => {
            a.command((w & 65535) as u32, (w >> 16) as u32);
            0
        }
        WM_MEASUREITEM if l != 0 => {
            (*(l as *mut MEASUREITEMSTRUCT)).itemHeight = a.theme.px(32) as u32;
            1
        }
        WM_DRAWITEM if l != 0 => {
            a.draw_item(&*(l as *const DRAWITEMSTRUCT));
            1
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            SetBkColor(w as HDC, PANEL);
            SetTextColor(w as HDC, WHITE);
            a.theme.bg as isize
        }
        WM_PAINT => {
            repaint(h, &a.theme, |s| a.draw(s));
            0
        }
        WM_ERASEBKGND => 1,
        WM_LBUTTONUP if a.ring() => {
            let x = a.theme.logical(l as i16 as i32) - CX;
            let y = a.theme.logical((l >> 16) as i16 as i32) - CY;
            if let Some(i) = sector(x as f64 / RADIUS as f64, y as f64 / RADIUS as f64) {
                a.slot.set(i);
                a.sync(false);
            }
            0
        }
        WM_CLOSE | WM_DESTROY => {
            if a.done.get().is_none() {
                a.done.set(Some(false));
            }
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

unsafe fn create(parent: HWND, cfg: &Actions) -> Option<Rc<Editor>> {
    if !cfg.valid() || editing() || !register(CLASS, Some(proc)) {
        return None;
    }
    InitCommonControlsEx(&INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
        dwICC: ICC_STANDARD_CLASSES | ICC_HOTKEY_CLASS,
    });
    let mut owner = RECT::default();
    GetWindowRect(parent, &mut owner);
    let center = POINT {
        x: (owner.left + owner.right) / 2,
        y: (owner.top + owner.bottom) / 2,
    };
    let (work, dpi) = work_area(center);
    let ratio = (dpi as f64 / 96.)
        .min((work.right - work.left - 30) as f64 / W as f64)
        .min((work.bottom - work.top - 92) as f64 / H as f64)
        .max(0.45);
    let theme = Theme::new(ratio);
    let mut bounds = theme.rect(0, 0, W, H);
    AdjustWindowRectExForDpi(&mut bounds, STYLE, 0, 0, dpi);
    let width = bounds.right - bounds.left;
    let height = bounds.bottom - bounds.top;
    let x = (center.x - width / 2)
        .max(work.left)
        .min((work.right - width).max(work.left));
    let y = (center.y - height / 2)
        .max(work.top)
        .min((work.bottom - height).max(work.top));
    let h = CreateWindowExW(
        0,
        CLASS,
        w!("SideKey   |   Actions"),
        STYLE,
        x,
        y,
        width,
        height,
        parent,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if h.is_null() {
        return None;
    }
    let dark = 1i32;
    windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
        h,
        20,
        (&dark as *const i32).cast(),
        4,
    );
    let a = Rc::new(Editor {
        h,
        theme,
        draft: RefCell::new(cfg.clone()),
        page: Cell::new(0),
        slot: Cell::new(0),
        syncing: Cell::new(true),
        done: Cell::new(None),
        items: RefCell::new(Vec::new()),
    });
    EDITOR.with_borrow_mut(|e| *e = Some(a.clone()));
    if !a.setup() {
        release(&a);
        return None;
    }
    Some(a)
}
unsafe fn release(a: &Editor) {
    EDITOR.with_borrow_mut(|e| e.take());
    if IsWindow(a.h) != 0 {
        DestroyWindow(a.h);
    }
}

/// A private draft lives in this window. Done returns it to the main editor.
/// Saving to disk or activating a profile remains the caller's responsibility.
pub unsafe fn configure(parent: HWND, cfg: &Actions, profile: &str) -> Option<Actions> {
    if parent.is_null() || IsWindowEnabled(parent) == 0 || editing() {
        return None;
    }
    live::cancel();
    let a = create(parent, cfg)?;
    EnableWindow(parent, 0);
    SetWindowTextW(
        a.h,
        wide(&format!(
            "Actions Ring for {profile}   •   Shared Smart Actions"
        ))
        .as_ptr(),
    );
    ShowWindow(a.h, SW_SHOWNORMAL);
    SetFocus(a.ctrl(NAV));
    let mut msg = MSG::default();
    while a.done.get().is_none() && IsWindow(parent) != 0 {
        let result = GetMessageW(&mut msg, null_mut(), 0, 0);
        if result <= 0 {
            if result == 0 {
                PostQuitMessage(msg.wParam as i32);
            }
            break;
        }
        if msg.message == WM_KEYDOWN
            && msg.wParam == VK_ESCAPE as usize
            && GetFocus() != a.ctrl(HOT)
        {
            a.done.set(Some(false));
            break;
        }
        if IsDialogMessageW(a.h, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let accepted = a.done.get() == Some(true) && a.draft.borrow().valid();
    let active = GetForegroundWindow() == a.h;
    if IsWindow(parent) != 0 {
        EnableWindow(parent, 1);
    }
    release(&a);
    if active && IsWindow(parent) != 0 {
        SetActiveWindow(parent);
    }
    accepted.then(|| a.draft.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn available_actions_are_terminal_only_for_steps() {
        let slots = choices(&Actions::default(), true, "");
        let steps = choices(&Actions::default(), false, "");
        for i in FIRST..=LAST {
            assert!(slots.contains(&i));
            assert!(!steps.contains(&i));
        }
        assert!(!slots.contains(&RING));
        assert!(!steps.contains(&GESTURE));
        for id in (MAGNIFY + 1)..ACTIONS.len() as u8 {
            if ACTIONS[id as usize].3 != 0 {
                assert!(slots.contains(&id) && steps.contains(&id));
            }
        }
        assert_eq!(choices(&Actions::default(), false, "ctrl + c"), [5]);
    }
    unsafe fn render(a: &Editor, filename: &str) {
        let popup = filename == "actions-popup.bmp";
        let (w, h) = if popup {
            (a.theme.px(392), a.theme.px(392))
        } else {
            (a.theme.px(W), a.theme.px(H))
        };
        let n = (w * h * 4) as u32;
        let screen = GetDC(a.h);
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
        let surface = Surface {
            dc,
            theme: &a.theme,
        };
        let mut child = if popup {
            surface.fill(surface.rect(0, 0, 392, 392), BG);
            surface.ring(&a.draft.borrow(), (196, 196), 196, Some(0), false);
            null_mut()
        } else {
            a.draw(&surface);
            GetWindow(a.h, GW_CHILD)
        };
        while !child.is_null() {
            if GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
                let mut rc = RECT::default();
                GetWindowRect(child, &mut rc);
                let mut pt = POINT {
                    x: rc.left,
                    y: rc.top,
                };
                ScreenToClient(a.h, &mut pt);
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
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/verification");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(filename), bytes).unwrap();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(a.h, screen);
    }
    #[test]
    fn native_hidden_configuration_draft() {
        unsafe {
            let cfg = Actions::default();
            let editor = create(null_mut(), &cfg).expect("hidden editor");
            assert_eq!(IsWindowVisible(editor.h), 0);
            assert_eq!(
                editor.send(LIST, LB_GETCOUNT, 0, 0) as usize,
                choices(&Actions::default(), true, "").len()
            );
            editor.command(NAV + 1, 0);
            editor.title(NAME, "Copy and save");
            editor.assign(12);
            editor.title(WAIT, "300");
            assert_eq!(
                editor.step(),
                Step {
                    text: None,
                    binding: Binding::preset(12),
                    wait: 300
                }
            );
            editor.command(DOWN, 0);
            editor.command(ROW, 0);
            assert_eq!(editor.step(), Step::default());
            editor.assign(5);
            editor.command(ROW + 2, 0);
            editor.assign(TEXT);
            editor.title(PLAIN, "Sample entry");
            assert_eq!(editor.step().text.as_deref(), Some("Sample entry"));
            render(&editor, "actions-text.bmp");
            editor.assign(CUSTOM);
            editor.send(HOT, HKM_SETHOTKEY, 0x064B, 0);
            editor.command(HOT, EN_CHANGE);
            assert_eq!(editor.step().binding.hotkey, 0x064B);
            render(&editor, "actions-custom.bmp");
            editor.command(CLEAR, 0);
            editor.command(ROW + 1, 0);
            render(&editor, "smart-actions.bmp");
            editor.command(NAV, 0);
            editor.assign(FIRST);
            render(&editor, "actions-ring.bmp");
            render(&editor, "actions-popup.bmp");
            let draft = editor.draft.borrow().clone();
            assert_eq!(draft.title(draft.ring[0]), "Copy and save");
            assert_eq!(draft.plan(draft.ring[0]).len(), 2);
            editor.command(CANCEL, 0);
            assert_eq!(editor.done.get(), Some(false));
            release(&editor);
            assert!(!editing());
            assert_eq!(cfg, Actions::default());
        }
    }
}
