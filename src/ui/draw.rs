use super::*;
mod dashboard;
mod notices;
const fn rgb(hex: u32) -> u32 {
    (hex & 255) << 16 | hex & 0xff00 | hex >> 16
}

const BG: u32 = rgb(0x191919);
const BLACK: u32 = 0;
const WHITE: u32 = 0xffffff;
const PANEL: u32 = rgb(0x333333);
const MID: u32 = rgb(0x484848);
const ROW_BG: u32 = rgb(0x242628);
const MINT: u32 = rgb(0x00e5ce);
const FAINT: u32 = rgb(0xc9caca);
struct Canvas<'a> {
    dc: HDC,
    app: &'a App,
}
impl Canvas<'_> {
    fn px(&self, v: i32) -> i32 {
        self.app.px(v)
    }
    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + w),
            bottom: self.px(y + h),
        }
    }
    unsafe fn fill(&self, r: RECT, clr: u32) {
        let brush = CreateSolidBrush(clr);
        FillRect(self.dc, &r, brush);
        DeleteObject(brush);
    }
    unsafe fn round(&self, r: RECT, radius: i32, clr: u32) {
        let b = CreateSolidBrush(clr);
        let prev = SelectObject(self.dc, b);
        let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        RoundRect(
            self.dc,
            r.left,
            r.top,
            r.right,
            r.bottom,
            self.px(radius * 2),
            self.px(radius * 2),
        );
        SelectObject(self.dc, pen);
        SelectObject(self.dc, prev);
        DeleteObject(b);
    }
    unsafe fn text(&self, s: &str, f: usize, c: u32, mut r: RECT, align: u32) {
        let prev = SelectObject(self.dc, self.app.fonts.get()[f]);
        SetTextColor(self.dc, c);
        SetBkMode(self.dc, TRANSPARENT as i32);
        DrawTextW(
            self.dc,
            wide(s).as_ptr(),
            -1,
            &mut r,
            DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | align,
        );
        SelectObject(self.dc, prev);
    }
    unsafe fn stroke(&self, pts: &[(i32, i32)], c: u32, thick: i32) {
        let pts: Vec<_> = pts
            .iter()
            .map(|&(x, y)| POINT {
                x: self.px(x),
                y: self.px(y),
            })
            .collect();
        let pen = CreatePen(PS_SOLID, self.px(thick), c);
        let old = SelectObject(self.dc, pen);
        Polyline(self.dc, pts.as_ptr(), pts.len() as i32);
        SelectObject(self.dc, old);
        DeleteObject(pen);
    }

    fn target(&self, id: u32, r: RECT) {
        if id != 0 {
            self.app.targets.borrow_mut().push((id, r))
        }
    }
    unsafe fn btn(&self, id: u32, s: &str, r: RECT, kind: u8) {
        self.target(id, r);
        let over = id != 0 && id == self.app.hover.get();
        let (bg, fg) = match kind {
            1 => (if over { rgb(0x46fbe1) } else { MINT }, BLACK),
            2 => (if over { MID } else { PANEL }, WHITE),
            3 => (if over { MID } else { BLACK }, WHITE),
            _ => (
                if over { PANEL } else { BG },
                if over { MINT } else { WHITE },
            ),
        };
        self.round(r, if kind == 1 { 14 } else { 5 }, bg);
        self.text(s, 4, fg, r, DT_CENTER)
    }
    unsafe fn battery(&self, i: usize, x: i32, y: i32) {
        let r = self.rect(x - 55, y, 110, 27);
        self.round(r, 4, BLACK);
        let pct = self.app.batteries.get()[i];
        let v = match pct {
            Some(p) => format!(
                "{}{}%   •   Bolt",
                if self.app.cached.get() { "Last " } else { "" },
                p
            ),
            None if self.app.device.receiver_present => "Bolt receiver".into(),
            _ => "Saved profile".into(),
        };
        self.text(
            &v,
            4,
            if pct.is_some() { rgb(0x96ec6b) } else { FAINT },
            r,
            DT_CENTER,
        );
    }
    unsafe fn home(&self) {
        let r = |a, b, c, d| self.rect(a, b, c, d);
        let mut time = SYSTEMTIME::default();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut time);
        let title = match time.wHour {
            5..=11 => "Good Morning",
            12..=16 => "Good Afternoon",
            _ => "Good Evening",
        };
        self.text(title, 3, WHITE, r(27, 8, 330, 43), DT_LEFT);
        self.btn(
            ACTIONS_EDITOR,
            "◉   RING  +  SMART ACTIONS",
            r(261, 15, 243, 31),
            0,
        );
        self.btn(PRESENT, "✧   SPOTLIGHT", r(512, 15, 116, 31), 0);
        self.btn(SETTINGS, "⚙    SETTINGS", r(876, 15, 112, 31), 0);
        self.btn(
            PAUSE,
            if self.app.resume_pending.get() {
                "CANCEL"
            } else if self.app.paused.get() {
                "▷   RESUME"
            } else {
                "Ⅱ   PAUSE"
            },
            r(764, 15, 102, 31),
            0,
        );
        self.fill(r(870, 22, 1, 18), MID);
        self.btn(
            REFRESH,
            if self.app.reading.get() {
                "READING…"
            } else {
                "↻   REFRESH"
            },
            r(644, 15, 108, 31),
            0,
        );
        for (i, (id, art, rect, card, x, name)) in [
            (
                MOUSE,
                art::FRONT,
                r(183, 185, 114, 169),
                r(119, 113, 241, 322),
                240,
                self.app.mouse_name(),
            ),
            (
                KEYS,
                art::BOARD,
                r(405, 194, 476, 145),
                r(382, 113, 523, 322),
                643,
                self.app.key_name(),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.target(id, card);
            let over = self.app.hover.get() == id;
            if over {
                self.round(card, 16, rgb(0x222222));
            }
            self.text(
                name,
                5,
                if over { MINT } else { WHITE },
                r(x - 118, 125, 236, 34),
                DT_CENTER,
            );
            art::put(self.dc, art, rect);
            self.battery(i, x, 380);
        }
        self.btn(INSIGHTS, "▥   BATTERY & PRIVACY", r(98, 447, 210, 37), 2);
        self.btn(SHARING, "⇄   SHARE & SYNC", r(324, 447, 186, 37), 2);
        self.btn(PACKS, "▦   ACTION PACKS", r(526, 447, 186, 37), 2);
        self.btn(TOOLS, "⚙   DEVICE TOOLS", r(728, 447, 186, 37), 2);
        self.footer();
    }
    unsafe fn footer(&self) {
        let a = self.app;
        let r = |x, y, w, h| self.rect(x, y, w, h);
        let p = a.page.get();
        if matches!(
            p,
            MOUSE
                | KEYS
                | DEVICE
                | KEYINFO
                | POINTING
                | M_HW
                | K_HW
                | M_SWITCH
                | K_SWITCH
                | SPECIAL_KEYS
        ) {
            self.battery(
                usize::from(matches!(p, KEYS | KEYINFO | SPECIAL_KEYS | K_HW | K_SWITCH)),
                87,
                510,
            );
        }
        let status = if a.dirty() {
            "Unsaved changes"
        } else if a.resume_pending.get() {
            "Resume pending"
        } else if a.paused.get() {
            "Shortcuts paused"
        } else {
            a.status.get()
        };
        self.text(status, 0, MINT, r(166, 507, 178, 32), DT_LEFT);
        if status != a.status.get() {
            self.text(a.status.get(), 0, WHITE, r(345, 507, 201, 32), DT_LEFT)
        }
        if a.dirty() {
            self.btn(REVERT, "Discard edits", r(555, 504, 114, 34), 0);
            self.btn(SAVE, "SAVE CHANGES", r(815, 503, 159, 36), 1);
        }
        if matches!(p, MOUSE | KEYS | GESTURES | SPECIAL_KEYS) {
            let reset = if p == GESTURES && a.index.get() != 0 {
                "Use All apps"
            } else {
                "Reset defaults"
            };
            self.btn(RESET, reset, r(677, 504, 121, 34), 0);
        }
    }
    unsafe fn nav(&self) {
        let a = self.app;
        let p = a.page.get();
        let r = |x, y, w, h| self.rect(x, y, w, h);
        self.btn(BACK, "", r(14, 10, 39, 37), 0);
        self.stroke(&[(38, 23), (31, 30), (38, 37)], WHITE, 2);
        self.stroke(&[(31, 30), (44, 30)], WHITE, 2);
        let kb = matches!(p, KEYS | KEYINFO | SPECIAL_KEYS | K_HW | K_SWITCH);
        let title = if p == SHARING {
            "Share & sync"
        } else if p == INSIGHTS {
            "Battery & privacy"
        } else if p == ALERTS {
            "Notifications"
        } else if p == TOOLS {
            "Device tools"
        } else if p == PRESENT {
            "Spotlight"
        } else if p == SETTINGS {
            "Settings"
        } else if kb {
            a.key_name()
        } else {
            a.mouse_name()
        };
        self.text(title, 3, WHITE, r(56, 7, 315, 45), DT_LEFT);
        if matches!(p, MOUSE | KEYS | GESTURES) {
            let mut x = if a.slot.get().is_some() { 660 } else { 995 };
            self.btn(ADD, "＋   ADD APPLICATION", r(x - 174, 13, 170, 32), 0);
            x -= 178;
            self.fill(r(x, 19, 1, 19), MID);
            let name = a.edit.borrow().profiles[a.index.get()].name();
            self.btn(
                PROFILE,
                &format!("▦   {name}   ▾"),
                r(x - 151, 13, 141, 32),
                0,
            );
            self.fill(r(x - 105, 46, 49, 2), MINT);
            if a.index.get() != 0 {
                self.btn(REMOVE, "Remove profile", r(x - 143, 51, 128, 26), 2);
            }
        }
        if matches!(p, SETTINGS | PRESENT | SHARING | TOOLS | INSIGHTS | ALERTS)
            || a.slot.get().is_some()
        {
            return;
        }
        let menu: &[(u32, &str, &str)] = if kb {
            &[
                (KEYS, "⌨", "KEYS"),
                (SPECIAL_KEYS, "✦", "SPECIAL KEYS"),
                (K_HW, "☼", "KEYBOARD"),
                (K_SWITCH, "⇄", "EASY-SWITCH"),
                (KEYINFO, "⚙", "DEVICE DETAILS"),
            ]
        } else {
            &[
                (MOUSE, "☷", "BUTTONS"),
                (POINTING, "↕", "POINT AND SCROLL"),
                (GESTURES, "✣", "GESTURES"),
                (M_HW, "☷", "MOUSE SETTINGS"),
                (M_SWITCH, "⇄", "EASY-SWITCH"),
                (DEVICE, "⚙", "DEVICE DETAILS"),
            ]
        };
        for (i, &(id, symbol, name)) in menu.iter().enumerate() {
            let y = 274 - (menu.len() as i32 * 43) / 2 + i as i32 * 43;
            let label = r(24, y, 185, 34);
            self.target(id, label);
            let active = p == id;
            if active {
                self.round(label, 5, MINT);
            } else if a.hover.get() == id {
                self.round(label, 5, PANEL);
            }
            let fg = if active { BLACK } else { WHITE };
            self.text(symbol, 5, fg, r(32, y, 28, 34), DT_CENTER);
            self.text(name, 4, fg, r(66, y, 138, 34), DT_LEFT);
        }
    }
    unsafe fn mouse(&self) {
        let a = self.app;
        let x = if a.slot.get().is_some() { 368 } else { 551 };
        let r = |l, y, w, h| self.rect(x + l, y, w, h);
        art::put(self.dc, art::MOUSE, r(-101, 118, 202, 326));
        let boxes = [
            (ROW, -10, 310, -78, 350, 126, "Back button", "Back"),
            (
                ROW + 1,
                -30,
                258,
                -198,
                232,
                146,
                "Forward button",
                "Forward",
            ),
            (
                ROW + 2,
                43,
                172,
                65,
                147,
                147,
                "Wheel button",
                "Middle click",
            ),
            (
                ROW + 3,
                -6,
                260,
                49,
                246,
                155,
                "Thumb wheel left",
                "Scroll left",
            ),
            (
                ROW + 4,
                10,
                284,
                49,
                303,
                155,
                "Thumb wheel right",
                "Scroll right",
            ),
            (
                ROW + 5,
                -84,
                302,
                -253,
                285,
                148,
                "Thumb button",
                "Desktop gestures",
            ),
            (
                ROW + 6,
                58,
                229,
                80,
                199,
                154,
                "Top button",
                "Shift wheel mode",
            ),
        ];
        for (i, (id, mx, my, l, y, w, label, default)) in boxes.iter().copied().enumerate() {
            let active =
                a.hover.get() == id || a.slot.get() == Some(i) || a.preview.get() == Some(i);
            let color = if active { MINT } else { WHITE };
            let v = a.binding(i);
            let label_text = a.label(v);
            let value = if v.action != 0 {
                label_text.as_str()
            } else if i < 5 {
                DEFAULTS.get(i).copied().unwrap_or(default)
            } else {
                "Device default"
            };
            let bounds = r(l, y, w, 45);
            self.target(id, bounds);
            self.target(id, r(mx - 8, my - 8, 16, 16));
            self.round(r(mx - 5, my - 5, 11, 11), 6, color);
            self.round(
                r(mx - 3, my - 3, 7, 7),
                4,
                if active { MINT } else { rgb(0x414347) },
            );
            self.round(bounds, 4, if active { MINT } else { BLACK });
            self.text(
                label,
                0,
                if active { BLACK } else { FAINT },
                r(l + 9, y + 3, w - 17, 17),
                DT_LEFT,
            );
            self.text(
                value,
                2,
                if active { BLACK } else { WHITE },
                r(l + 9, y + 19, w - 17, 22),
                DT_LEFT,
            );
        }
        if a.slot.get().is_some_and(|i| i >= 5) {
            self.text(
                "Applies in every app. Quit the Options+ agent before using hardware mappings.",
                0,
                FAINT,
                r(-311, 467, 605, 30),
                DT_CENTER,
            )
        } else {
            self.btn(CUSTOMIZE, "CUSTOMIZE", r(-60, 463, 121, 34), 1);
        }
        if a.slot.get().is_none() {
            self.footer();
        }
    }
    unsafe fn keys(&self) {
        let a = self.app;
        let drawer = a.slot.get().is_some();
        let x = if drawer { 335 } else { 585 };
        let r = |l, y, w, h| self.rect(x + l, y, w, h);
        let width = if drawer { 574 } else { 695 };
        art::put(
            self.dc,
            art::BOARD,
            r(-width / 2, 117, width, (width as f32 * 0.305) as i32),
        );
        for i in 0..18 {
            let l = -297 + (i % 6) as i32 * 100;
            let y = if drawer { 313 } else { 354 } + (i / 6) as i32 * 46;
            let b = a.binding(i);
            let label = keyboard::KEYS[i].0;
            let action = a.label(b);
            let rect = r(l, y, 96, 40);
            let id = ROW + i as u32;
            let active = a.hover.get() == id || a.slot.get() == Some(i);
            self.target(id, rect);
            self.round(rect, 5, if active { MINT } else { BLACK });
            self.text(
                label,
                4,
                if active { BLACK } else { WHITE },
                r(l + 1, y + 1, 94, 18),
                DT_CENTER,
            );
            self.text(
                if i == 11 {
                    "Reserved"
                } else if b.action == 0 {
                    "Default"
                } else {
                    &action
                },
                0,
                if active {
                    BLACK
                } else if b.action == 0 {
                    FAINT
                } else {
                    MINT
                },
                r(l + 2, y + 18, 92, 19),
                DT_CENTER,
            );
        }
        self.text(
            if a.index.get() == 0 {
                "These shortcuts apply to all keyboards. Add an app for separate mappings."
            } else {
                "This profile applies to all keyboards while the selected app is active."
            },
            0,
            FAINT,
            r(-301, 82, 602, 25),
            DT_CENTER,
        );
        if !drawer {
            self.footer();
        }
    }
    unsafe fn drawer(&self) {
        let a = self.app;
        let r = |l, y, w, h| self.rect(l, y, w, h);
        self.fill(r(675, 0, 337, H), BLACK);
        self.fill(r(675, 0, 337, 52), PANEL);
        self.text("All actions", 5, WHITE, r(693, 0, 207, 52), DT_LEFT);
        self.btn(CANCEL, "✕", r(959, 10, 37, 33), 2);
        if a.custom.get() {
            self.text("Keyboard shortcut", 5, WHITE, r(703, 115, 283, 32), DT_LEFT);
            self.text(
                "Press the combination you want to send.",
                0,
                FAINT,
                r(703, 154, 283, 23),
                DT_LEFT,
            );
            self.btn(HOT, "USE SHORTCUT", r(705, 260, 160, 34), 1);
            return;
        }
        self.round(r(692, 64, 303, 44), 5, MID);
        self.round(r(693, 65, 301, 42), 4, BLACK);
        let list = a.candidates();
        let start = a.wheel.get();
        self.text(
            &format!("{} ACTIONS", list.len()),
            4,
            FAINT,
            r(693, 113, 280, 26),
            DT_LEFT,
        );
        for (j, i) in list.iter().skip(start).take(8).enumerate() {
            let y = 141 + j as i32 * 44;
            let (_, detail, ..) = ACTIONS[*i];
            let label = a.label(Binding::preset(*i as u8));
            let name = label.as_str();
            let id = SELECT + *i as u32;
            let rect = r(692, y, 303, 39);
            self.target(id, rect);
            let active =
                a.hover.get() == id || a.binding(a.slot.get().unwrap()).action as usize == *i;
            self.round(rect, 4, if active { rgb(0x134d48) } else { ROW_BG });
            self.text(
                name,
                2,
                if active { MINT } else { WHITE },
                r(702, y, 161, 39),
                DT_LEFT,
            );
            self.text(detail, 0, FAINT, r(865, y, 119, 39), DT_RIGHT);
        }
        if start > 0 {
            self.btn(PREV, "↑   Previous", r(692, 502, 142, 35), 2);
        }
        if start + 8 < list.len() {
            self.btn(NEXT, "Next   ↓", r(853, 502, 142, 35), 2);
        }
    }

    unsafe fn gestures(&self) {
        let a = self.app;
        let local = a.index.get() != 0;
        let gestures = {
            let edit = a.edit.borrow();
            edit.profiles[a.index.get()].effective_gestures(&edit.gestures)
        };
        let open = a.slot.get().is_some();
        let x = if open { 337 } else { 563 };
        let r = |l, y, w, h| self.rect(x + l, y, w, h);
        self.text(
            "Desktop gestures",
            3,
            WHITE,
            r(-278, 77, 556, 40),
            DT_CENTER,
        );
        self.text(
            if local {
                "Customise this app. Unassigned directions follow All apps."
            } else {
                "Choose Desktop gestures for a mouse button, then customise each direction."
            },
            0,
            FAINT,
            r(-307, 119, 614, 26),
            DT_CENTER,
        );
        self.text(
            "Hold the button, move in a direction, then release.",
            0,
            FAINT,
            r(-307, 144, 614, 23),
            DT_CENTER,
        );
        let steps = [
            (0, 291, "Tap"),
            (-182, 291, "←   Left"),
            (182, 291, "Right   →"),
            (0, 205, "↑   Up"),
            (0, 378, "↓   Down"),
        ];
        for (i, (l, y, title)) in steps.into_iter().enumerate() {
            let id = ROW + i as u32;
            let b = gesture_action(&gestures, i);
            let caption = if local && a.binding(i).action == 0 {
                format!("{title}  ·  All apps")
            } else {
                title.to_owned()
            };
            let bounds = r(l - 83, y, 166, 65);
            self.target(id, bounds);
            let active = a.slot.get() == Some(i) || a.hover.get() == id;
            self.round(bounds, 7, if active { MINT } else { BLACK });
            self.text(
                &caption,
                0,
                if active { BLACK } else { FAINT },
                r(l - 80, y + 4, 160, 23),
                DT_CENTER,
            );
            self.text(
                &a.label(b),
                2,
                if active { BLACK } else { WHITE },
                r(l - 81, y + 25, 162, 30),
                DT_CENTER,
            );
        }
        self.text(
            "Physical thumb and top button mappings require a compatible Bolt connection.",
            0,
            FAINT,
            r(-309, 461, 618, 23),
            DT_CENTER,
        );
        if !open {
            self.footer();
        }
    }
    unsafe fn special_keys(&self) {
        let a = self.app;
        let open = a.slot.get().is_some();
        let x = if open { 26 } else { 262 };
        let r = |l, y, w, h| self.rect(x + l, y, w, h);
        self.text("Special keys", 5, WHITE, r(0, 77, 450, 31), DT_LEFT);
        self.text("Applies in all apps over Bolt. Close the Options+ agent before activating these mappings.",0,FAINT,r(0,109,625,27),DT_LEFT);
        for (i, label) in special::KEYS.iter().enumerate() {
            let id = ROW + i as u32;
            let x = i as i32 % 3 * 210;
            let y = 148 + (i as i32 / 3) * 55;
            let card = r(x, y, 200, 49);
            self.target(id, card);
            let hot = a.hover.get() == id || a.slot.get() == Some(i);
            self.round(card, 6, if hot { MINT } else { BLACK });
            self.text(
                label,
                2,
                if hot { BLACK } else { WHITE },
                r(x + 13, y + 4, 178, 21),
                DT_LEFT,
            );
            let v = a.binding(i).action as usize;
            self.text(
                &a.label(a.binding(i)),
                0,
                if hot {
                    BLACK
                } else if v == 0 {
                    FAINT
                } else {
                    MINT
                },
                r(x + 13, y + 25, 178, 20),
                DT_LEFT,
            );
        }
        if !open {
            self.footer()
        }
    }
    unsafe fn presentation(&self) {
        let r = |x, y, w, h| self.rect(x, y, w, h);
        self.text("Pointer effects", 3, WHITE, r(0, 98, W, 42), DT_CENTER);
        self.text(
            "Select an effect to start. Press Esc or use the same shortcut again to stop.",
            1,
            FAINT,
            r(0, 147, W, 32),
            DT_CENTER,
        );
        for (i, (name, desc)) in [
            ("Highlight", "Dim the area around the pointer"),
            ("Digital laser", "Mark a precise point in red"),
            ("Magnify", "Zoom in on the pointer"),
        ]
        .iter()
        .enumerate()
        {
            let x = 132 + i as i32 * 254;
            let id = OVERLAY + i as u32;
            let active = self.app.hover.get() == id;
            let card = r(x, 218, 238, 170);
            self.round(card, 11, if active { PANEL } else { BLACK });
            self.target(id, card);
            match i {
                0 => {
                    self.round(r(x + 94, 242, 50, 50), 25, MINT);
                    self.round(r(x + 97, 245, 44, 44), 22, BG);
                }
                1 => {
                    self.round(r(x + 104, 251, 31, 31), 16, rgb(0xa33339));
                    self.round(r(x + 111, 258, 17, 17), 9, rgb(0xff424d));
                }
                _ => {
                    self.round(r(x + 97, 243, 43, 43), 22, MINT);
                    self.round(r(x + 100, 246, 37, 37), 19, BG);
                    self.stroke(&[(x + 133, 280), (x + 146, 293)], MINT, 4);
                    self.text("2×", 2, WHITE, r(x + 99, 246, 38, 36), DT_CENTER);
                }
            }
            self.text(
                name,
                5,
                if active { MINT } else { WHITE },
                r(x, 304, 238, 30),
                DT_CENTER,
            );
            self.text(desc, 0, FAINT, r(x + 3, 338, 232, 24), DT_CENTER);
        }
        self.text(
            "You can also assign an effect to a button, key or Actions Ring slot.",
            0,
            FAINT,
            r(0, 416, W, 32),
            DT_CENTER,
        );
        self.footer()
    }
    unsafe fn hardware(&self) {
        let a = self.app;
        let page = a.page.get();
        let switch = matches!(page, M_SWITCH | K_SWITCH);
        let d = usize::from(matches!(page, K_SWITCH | K_HW));
        let r = |x, y, w, h| self.rect(x, y, w, h);
        let (controls, devices) = a
            .hardware
            .lock()
            .map(|data| (data.controls[d].clone(), data.channels.clone()))
            .unwrap_or_default();
        let host = &devices[d];
        let busy = a.reading.get();
        self.text(
            if switch {
                "Easy-Switch"
            } else if d == 0 {
                "Mouse settings"
            } else {
                "Keyboard settings"
            },
            3,
            WHITE,
            r(265, 75, 441, 44),
            DT_LEFT,
        );
        self.btn(
            if busy { 0 } else { REFRESH },
            if a.writing.get() {
                "VERIFYING…"
            } else if busy {
                "READING…"
            } else {
                "↻   REFRESH"
            },
            r(769, 81, 127, 31),
            2,
        );
        if switch {
            self.text(
                "Switch to a paired channel. Check the destination before moving both devices.",
                0,
                FAINT,
                r(265, 124, 670, 27),
                DT_LEFT,
            );
            for i in 0..3u8 {
                let x = 265 + i as i32 * 216;
                let current = host.current == Some(i);
                let enabled = !busy && host.can_switch(i);
                self.round(r(x, 179, 198, 185), 9, BLACK);
                self.text(
                    &format!("{}", i + 1),
                    3,
                    if current { MINT } else { WHITE },
                    r(x, 194, 198, 40),
                    DT_CENTER,
                );
                self.text(
                    if busy {
                        "Checking…"
                    } else if current {
                        "This computer"
                    } else if enabled {
                        "Paired"
                    } else if host.current.is_none() {
                        "Unavailable"
                    } else {
                        "Pairing unconfirmed"
                    },
                    1,
                    if current { MINT } else { FAINT },
                    r(x, 233, 198, 30),
                    DT_CENTER,
                );
                if enabled {
                    self.btn(
                        SWITCH + i as u32,
                        if d == 0 {
                            "SWITCH MOUSE"
                        } else {
                            "SWITCH KEYBOARD"
                        },
                        r(x + 14, 271, 170, 32),
                        1,
                    );
                    if devices[1 - d].can_switch(i) {
                        self.btn(100 + i as u32, "SWITCH BOTH", r(x + 14, 313, 170, 32), 2)
                    }
                }
            }
            self.text(
                "Use the physical Easy-Switch buttons to return to this PC.",
                1,
                WHITE,
                r(265, 384, 650, 26),
                DT_LEFT,
            );
            if let Some((edge, _)) = a.edge.borrow().as_ref() {
                self.btn(
                    CANCEL_EDGE,
                    &format!(
                        "CANCEL  ·  CTRL + {}   →   {}",
                        if edge.right { "RIGHT" } else { "LEFT" },
                        edge.channel + 1
                    ),
                    r(657, 421, 234, 33),
                    1,
                )
            } else if !busy && (0..3).any(|i| devices[0].can_switch(i)) {
                self.btn(ARM_EDGE, "SET UP EDGE SWITCH", r(671, 421, 219, 33), 2)
            }
            if let Some(v) = &host.firmware {
                self.text(
                    &format!("Firmware   {v}"),
                    0,
                    MINT,
                    r(265, 424, 360, 26),
                    DT_LEFT,
                )
            }
            if !busy && host.current.is_none() {
                self.text(
                    "Wake the device on the Bolt receiver, then refresh to check channels.",
                    0,
                    FAINT,
                    r(265, 456, 650, 25),
                    DT_LEFT,
                )
            }
        } else {
            self.text(
                "Changes apply directly to this device after confirmation.",
                0,
                FAINT,
                r(265, 122, 650, 24),
                DT_LEFT,
            );
            if controls.is_empty() {
                self.round(r(265, 184, 630, 180), 10, BLACK);
                self.text(
                    if busy {
                        "Checking the Bolt receiver…"
                    } else {
                        "No live settings available"
                    },
                    5,
                    WHITE,
                    r(275, 222, 610, 32),
                    DT_CENTER,
                );
                self.text(
                    if busy {
                        "Only settings supported by the connected device will appear."
                    } else {
                        "Wake the device on the Bolt receiver and select Refresh."
                    },
                    1,
                    FAINT,
                    r(275, 263, 610, 28),
                    DT_CENTER,
                );
                if !busy {
                    self.btn(
                        if d == 0 { DEVICE } else { KEYINFO },
                        "VIEW DEVICE DETAILS",
                        r(466, 310, 226, 32),
                        2,
                    )
                }
            }
            for (i, c) in controls.iter().take(8).enumerate() {
                let y = 155 + i as i32 * 43;
                self.fill(r(265, y, 630, 1), PANEL);
                self.text(&c.label, 2, WHITE, r(265, y + 1, 376, 40), DT_LEFT);
                let label = c
                    .choices
                    .iter()
                    .find(|(v, _)| *v == c.value)
                    .map(|(_, s)| s.as_str());
                let enabled = !busy && label.is_some() && c.choices.len() > 1;
                self.btn(
                    if enabled { UPDATE + i as u32 } else { 0 },
                    &format!("{}   ▾", label.unwrap_or("Unknown")),
                    r(675, y + 5, 220, 32),
                    if enabled { 2 } else { 3 },
                );
            }
        }
        self.footer()
    }
    unsafe fn sharing(&self) {
        let a = self.app;
        let r = |x, y, w, h| self.rect(x, y, w, h);
        let busy = a.board.busy.get();
        let id = |v| if busy { 0 } else { v };
        self.text("Personal OneDrive", 5, WHITE, r(95, 70, 380, 34), DT_LEFT);
        self.text("Open SideKey on your other PC with the same personal OneDrive account to receive transfers.",0,FAINT,r(95,104,818,26),DT_LEFT);
        for (i, (cmd, title, sub)) in [
            (SEND_TEXT, "Send clipboard text", "Plain text up to 1 MiB"),
            (SEND_FILE, "Send a file", "Choose a file up to 128 MiB"),
            (
                SEND_PROFILE,
                "Publish profiles",
                "Include current edits and actions",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 95 + i as i32 * 278;
            let card = r(x, 146, 264, 74);
            let hot = !busy && a.hover.get() == cmd;
            self.round(card, 8, if hot { PANEL } else { BLACK });
            self.target(id(cmd), card);
            self.text(
                title,
                2,
                if busy { FAINT } else { MINT },
                r(x + 17, 156, 228, 26),
                DT_LEFT,
            );
            self.text(sub, 0, FAINT, r(x + 17, 182, 228, 25), DT_LEFT);
        }
        self.text("RECENT TRANSFERS", 4, WHITE, r(95, 237, 285, 30), DT_LEFT);
        let offset = a.board.offset.get();
        let list = a.board.items.borrow();
        if offset > 0 {
            self.btn(id(NEWER), "‹   Newer", r(593, 236, 90, 29), 0)
        }
        if offset + 4 < list.len() {
            self.btn(id(OLDER), "Older   ›", r(686, 236, 90, 29), 0)
        }
        self.btn(
            id(SYNC_REFRESH),
            if busy { "CHECKING…" } else { "↻   REFRESH" },
            r(794, 236, 121, 29),
            2,
        );
        if list.is_empty() {
            self.round(r(95, 282, 820, 127), 7, ROW_BG);
            self.text(
                if busy {
                    "Checking for transfers…"
                } else {
                    "No local transfers yet"
                },
                5,
                WHITE,
                r(105, 310, 800, 32),
                DT_CENTER,
            );
            self.text(
                "Select Refresh to check for transfers stored online.",
                0,
                FAINT,
                r(105, 345, 800, 28),
                DT_CENTER,
            )
        }
        for (i, v) in list.iter().skip(offset).take(4).enumerate() {
            let y = 274 + i as i32 * 42;
            let h = &v.header;
            self.fill(r(95, y, 820, 1), PANEL);
            self.text(h.kind.title(), 4, MINT, r(100, y + 1, 92, 40), DT_LEFT);
            self.text(&h.name, 2, WHITE, r(198, y + 1, 335, 40), DT_LEFT);
            self.text(
                &format!("{} KiB", h.size.div_ceil(1024)),
                0,
                FAINT,
                r(540, y + 1, 91, 40),
                DT_RIGHT,
            );
            self.text(&v.age(), 0, FAINT, r(651, y + 1, 95, 40), DT_RIGHT);
            let action = match h.kind {
                crate::share::Kind::Profiles => "REVIEW",
                crate::share::Kind::File => "SAVE AS",
                crate::share::Kind::Text => "COPY TEXT",
            };
            self.btn(id(ITEM + i as u32), action, r(778, y + 6, 137, 30), 2);
        }
        self.text("Items stay in OneDrive  /  SideKey until you delete them. Only send content you want stored there.",0,FAINT,r(95,452,822,29),DT_LEFT);
        self.footer()
    }
    unsafe fn device_tools(&self) {
        let r = |x, y, w, h| self.rect(x, y, w, h);
        let a = self.app;
        let busy = a.reading.get();
        self.text(
            "Pairing and firmware",
            5,
            WHITE,
            r(90, 73, 620, 34),
            DT_LEFT,
        );
        self.btn(
            if busy { 0 } else { REFRESH },
            if busy { "CHECKING…" } else { "↻   REFRESH" },
            r(764, 73, 152, 32),
            2,
        );
        let channels = a
            .hardware
            .lock()
            .map(|v| v.channels.clone())
            .unwrap_or_default();
        for (i, name) in ["MX Master 3S", "MX Keys S"].into_iter().enumerate() {
            let x = 90 + i as i32 * 420;
            let cid = 207 + i as u32;
            let rect = r(x, 121, 406, 103);
            self.round(rect, 9, if a.hover.get() == cid { PANEL } else { BLACK });
            self.target(cid, rect);
            let fw = if busy {
                None
            } else {
                channels[i].firmware.as_deref()
            };
            self.text(name, 2, WHITE, r(x + 16, 130, 219, 24), DT_LEFT);
            self.text(
                "RELEASE NOTES  ↗",
                4,
                MINT,
                r(x + 228, 130, 160, 24),
                DT_RIGHT,
            );
            self.text(
                fw.unwrap_or(if busy {
                    "Reading from Bolt…"
                } else {
                    "Wake the device and select Refresh"
                }),
                1,
                FAINT,
                r(x + 16, 156, 378, 25),
                DT_LEFT,
            );
            self.text(
                &crate::maintenance::release_note(i, fw),
                0,
                if fw.is_some() { WHITE } else { FAINT },
                r(x + 16, 183, 382, 24),
                DT_LEFT,
            );
        }
        self.text("These release references are saved offline. Options+ checks which updates your devices can install.",0,FAINT,r(90,228,826,28),DT_LEFT);
        let options = if a.options_available.get() {
            (
                "Logi Options+",
                "Select Add device or check for updates in device settings.",
                "OPEN OPTIONS+",
                201,
            )
        } else {
            (
                "Logi Options+",
                "Use Options+ for Bolt pairing and firmware updates.",
                "UNAVAILABLE",
                0,
            )
        };
        for (i, (title, note, label, cmd)) in [
            options,
            (
                "Windows Bluetooth",
                "Pair a Bluetooth device in Windows Settings.",
                "OPEN BLUETOOTH",
                203,
            ),
            (
                "Logi Bolt",
                "Connect a new mouse or keyboard to a Bolt receiver.",
                "PAIRING GUIDE",
                202,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 267 + i as i32 * 53;
            self.fill(r(90, y, 826, 1), PANEL);
            self.text(title, 2, WHITE, r(90, y + 2, 600, 25), DT_LEFT);
            self.text(note, 0, FAINT, r(90, y + 26, 600, 21), DT_LEFT);
            if cmd == 0 {
                self.text(label, 4, FAINT, r(737, y + 9, 179, 34), DT_CENTER);
                continue;
            }
            self.btn(
                if busy && cmd != 202 { 0 } else { cmd },
                label,
                r(737, y + 9, 179, 34),
                if i == 0 && !busy { 1 } else { 2 },
            );
        }
        for (i, (label, cmd)) in [
            ("UPDATE HELP", 204),
            ("RECOVERY GUIDE", 205),
            ("GET OPTIONS+", 206),
        ]
        .into_iter()
        .enumerate()
        {
            self.btn(cmd, label, r(90 + i as i32 * 280, 444, 266, 34), 2);
        }
        self.footer()
    }
    unsafe fn settings(&self) {
        let a = self.app;
        let page = a.page.get();
        let r = |x, y, w, h| self.rect(x, y, w, h);
        if page == SETTINGS {
            self.text(
                concat!("SideKey   /   ", env!("CARGO_PKG_VERSION")),
                5,
                WHITE,
                r(184, 82, 296, 38),
                DT_LEFT,
            );
            self.text(&a.device.detail, 0, FAINT, r(184, 121, 654, 25), DT_LEFT);
            for (i, (id, title, on, detail)) in [
                (
                    STARTUP,
                    "Start at sign-in",
                    a.edit.borrow().start,
                    "Runs when a shortcut or notification is enabled.",
                ),
                (
                    NOTICES,
                    "Notifications",
                    a.edit.borrow().notifications,
                    "Lock keys and low battery alerts.",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let y = 163 + i as i32 * 73;
                self.fill(r(184, y, 641, 1), PANEL);
                self.text(title, 2, WHITE, r(184, y + 9, 470, 25), DT_LEFT);
                self.text(
                    detail,
                    0,
                    FAINT,
                    r(184, y + 32, if id == NOTICES { 380 } else { 460 }, 25),
                    DT_LEFT,
                );
                if id == NOTICES {
                    self.btn(ALERTS, "CUSTOMISE", r(577, y + 15, 113, 36), 2);
                }
                if id != STARTUP || a.start_ok.get() {
                    self.btn(
                        id,
                        if on { "ON" } else { "OFF" },
                        r(712, y + 15, 113, 36),
                        if on { 1 } else { 2 },
                    )
                }
            }
            self.fill(r(184, 309, 641, 1), PANEL);
            self.text(
                "Local profile backups",
                2,
                WHITE,
                r(184, 317, 325, 32),
                DT_LEFT,
            );
            self.text(
                "Includes shortcuts, app paths and Smart Action text.",
                0,
                FAINT,
                r(184, 345, 378, 25),
                DT_LEFT,
            );
            self.btn(EXPORT, "EXPORT", r(577, 326, 113, 36), 2);
            self.btn(IMPORT, "IMPORT", r(712, 326, 113, 36), 2);
            self.fill(r(184, 387, 641, 1), PANEL);
            self.btn(MIGRATE, "IMPORT OPTIONS+ MAPPINGS", r(184, 404, 228, 36), 2);
            self.text(
                "Review before saving",
                0,
                FAINT,
                r(425, 404, 210, 36),
                DT_LEFT,
            );
            self.btn(EXIT, "EXIT SIDEKEY", r(692, 404, 133, 36), 3);
        } else if page == POINTING {
            self.text("Point and scroll", 3, WHITE, r(274, 86, 520, 44), DT_LEFT);
            self.text(
                "These Windows settings apply to all mice.",
                1,
                FAINT,
                r(274, 132, 571, 28),
                DT_LEFT,
            );
            if let Some(v) = a.pending.get() {
                for (i, (name, value)) in [
                    ("Pointer speed", v.speed),
                    ("Lines per scroll", v.lines),
                    ("Characters per horizontal scroll", v.chars),
                ]
                .iter()
                .enumerate()
                {
                    let y = 183 + i as i32 * 54;
                    self.text(name, 2, WHITE, r(274, y, 310, 36), DT_LEFT);
                    self.btn(ADJUST + i as u32 * 2, "−", r(631, y, 38, 36), 2);
                    self.text(
                        &if *value == u32::MAX {
                            "Page".into()
                        } else {
                            value.to_string()
                        },
                        2,
                        WHITE,
                        r(675, y, 64, 36),
                        DT_CENTER,
                    );
                    self.btn(ADJUST + 1 + i as u32 * 2, "＋", r(745, y, 38, 36), 2);
                }
                for (i, (name, v)) in [
                    ("Enhance pointer precision", v.enhanced),
                    ("Scroll one page at a time", v.lines == u32::MAX),
                ]
                .iter()
                .enumerate()
                {
                    let y = 345 + i as i32 * 54;
                    self.text(name, 2, WHITE, r(274, y, 312, 36), DT_LEFT);
                    self.btn(
                        ADJUST + 6 + i as u32,
                        if *v { "ON" } else { "OFF" },
                        r(693, y, 90, 36),
                        if *v { 1 } else { 2 },
                    );
                }
                if a.current.get() != a.pending.get() {
                    self.btn(APPLY, "APPLY TO WINDOWS", r(588, 453, 196, 34), 1);
                }
            } else {
                self.text(
                    "Windows pointer settings are unavailable.",
                    2,
                    WHITE,
                    r(274, 194, 575, 34),
                    DT_LEFT,
                );
            }
        } else {
            let rows = if page == KEYINFO {
                &a.prefs.keyboard
            } else {
                &a.prefs.mouse
            };
            let live = if a.reading.get() {
                Vec::new()
            } else {
                a.live
                    .lock()
                    .ok()
                    .map(|v| v[usize::from(page == KEYINFO)].clone())
                    .unwrap_or_default()
            };
            self.text("Device settings", 3, WHITE, r(265, 65, 425, 40), DT_LEFT);
            self.btn(
                REFRESH,
                if a.reading.get() {
                    "READING…"
                } else {
                    "↻   REFRESH"
                },
                r(750, 68, 120, 29),
                2,
            );
            self.text("Live readings are marked in teal. Other values come from the saved Options+ profile.",0,FAINT,r(265,107,700,24),DT_LEFT);
            let mut entries = live.clone();
            entries.extend(
                rows.iter()
                    .filter(|(n, _)| !live.iter().any(|(k, _)| k == n))
                    .cloned(),
            );
            if entries.is_empty() {
                self.text(
                    if a.reading.get() {
                        "Checking the receiver…"
                    } else {
                        "No readings available."
                    },
                    1,
                    WHITE,
                    r(265, 159, 520, 36),
                    DT_LEFT,
                );
            }
            for (i, (name, value)) in entries.iter().take(17).enumerate() {
                let y = 142 + i as i32 * 22;
                self.fill(r(265, y, 616, 1), PANEL);
                self.text(name, 0, FAINT, r(265, y, 308, 22), DT_LEFT);
                self.text(
                    value,
                    4,
                    if i < live.len() { MINT } else { WHITE },
                    r(575, y, 306, 22),
                    DT_RIGHT,
                );
            }
        }
        self.footer()
    }
}
impl App {
    pub(super) fn mouse_name(&self) -> &str {
        if self.device.device_name == "Windows mouse" {
            "MX Master 3S"
        } else {
            &self.device.device_name
        }
    }
    pub(super) fn key_name(&self) -> &str {
        if self.device.keyboard == "Unknown" {
            "MX Keys S"
        } else {
            &self.device.keyboard
        }
    }
    pub(super) unsafe fn paint(&self, dc: HDC) {
        if dc.is_null() {
            return;
        }
        let w = self.px(W);
        let h = self.px(H);
        let mem = CreateCompatibleDC(dc);
        let canvas = CreateCompatibleBitmap(dc, w, h);
        if mem.is_null() || canvas.is_null() {
            if !mem.is_null() {
                DeleteDC(mem);
            }
            if !canvas.is_null() {
                DeleteObject(canvas);
            }
            return;
        }
        let old = SelectObject(mem, canvas);
        let c = Canvas { dc: mem, app: self };
        self.targets.borrow_mut().clear();
        c.fill(c.rect(0, 0, W, H), BG);
        if self.page.get() == HOME {
            c.home()
        } else {
            c.nav();
            match self.page.get() {
                MOUSE => c.mouse(),
                GESTURES => c.gestures(),
                KEYS => c.keys(),
                SPECIAL_KEYS => c.special_keys(),
                M_HW | K_HW | M_SWITCH | K_SWITCH => c.hardware(),
                PRESENT => c.presentation(),
                SHARING => c.sharing(),
                TOOLS => c.device_tools(),
                INSIGHTS => c.dashboard(),
                ALERTS => c.notices(),
                _ => c.settings(),
            }
            if self.slot.get().is_some() {
                c.drawer()
            }
        }
        BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(canvas);
        DeleteDC(mem);
    }
}
