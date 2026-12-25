use super::*;
mod chrome;
mod dashboard;
mod home;
mod notices;
#[path = "press.rs"]
mod press;
mod studio;
const fn rgb(hex: u32) -> u32 {
    (hex & 255) << 16 | hex & 0xff00 | hex >> 16
}

const BG: u32 = rgb(0x101821);
const BLACK: u32 = rgb(0x0c131c);
const WHITE: u32 = rgb(0xeff5fa);
const PANEL: u32 = rgb(0x283847);
const MID: u32 = rgb(0x3a5164);
const ROW_BG: u32 = rgb(0x192531);
const MINT: u32 = rgb(0x44ead2);
const FAINT: u32 = rgb(0xa7bbca);
const AMBER: u32 = rgb(0xffbf78);
const SELECTED: u32 = rgb(0x163d41);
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
        SetDCBrushColor(self.dc, clr);
        FillRect(self.dc, &r, GetStockObject(DC_BRUSH));
    }
    unsafe fn round(&self, r: RECT, radius: i32, clr: u32) {
        SetDCBrushColor(self.dc, clr);
        let b = GetStockObject(DC_BRUSH);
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
    }
    unsafe fn text(&self, s: &str, f: usize, c: u32, mut r: RECT, align: u32) {
        let prev = SelectObject(self.dc, self.app.fonts.get()[f]);
        SetTextColor(self.dc, c);
        SetBkMode(self.dc, TRANSPARENT as i32);
        #[cfg(test)]
        {
            let mut needed = RECT::default();
            DrawTextW(
                self.dc,
                wide(s).as_ptr(),
                -1,
                &mut needed,
                DT_NOPREFIX | DT_SINGLELINE | DT_CALCRECT,
            );
            let excess = needed.right - (r.right - r.left);
            if excess > 0 || needed.bottom > r.bottom - r.top + 1 {
                self.app.clipped.borrow_mut().push(format!(
                    "Page {}, label {s:?}, {excess} extra pixels",
                    self.app.page.get()
                ));
            }
        }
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
    unsafe fn mouse(&self) {
        let a = self.app;
        let open = a.slot.get().is_some();
        let x = if open { 337 } else { 615 };
        let r = |l, y, w, h| self.rect(x + l, y, w, h);
        self.text(
            "Select a button to change its action.",
            1,
            FAINT,
            r(-300, 75, 600, 29),
            DT_CENTER,
        );
        art::put(self.dc, art::MOUSE, r(-101, 118, 202, 326));
        // The first two coordinates are the physical centres on the side view.
        // Place callouts clear of the device so none of its switches are hidden.
        let boxes = [
            (-10, 310, -309, 350, "Back button"),
            (-30, 258, -309, 179, "Forward button"),
            (43, 172, 127, 132, "Wheel button"),
            (-6, 260, 127, 274, "Thumb wheel left"),
            (10, 284, 127, 345, "Thumb wheel right"),
            (-84, 302, -309, 265, "Thumb button"),
            (58, 229, 127, 203, "Top button"),
        ];
        for (i, (mx, my, l, y, label)) in boxes.into_iter().enumerate() {
            let id = ROW + i as u32;
            let active =
                a.hover.get() == id || a.slot.get() == Some(i) || a.preview.get() == Some(i);
            let ink = if active { MINT } else { FAINT };
            let edge = if l < 0 { l + 182 } else { l };
            let joint = if l < 0 { -110 } else { 110 };
            let b = a.binding(i);
            let configured = a.label(b);
            let value = if b.action != 0 {
                configured.as_str()
            } else {
                DEFAULTS.get(i).copied().unwrap_or("Device default")
            };
            self.stroke(
                &[(x + mx, my), (x + joint, y + 26), (x + edge, y + 26)],
                ink,
                if active { 2 } else { 1 },
            );
            self.target(id, r(mx - 9, my - 9, 19, 19));
            self.round(r(mx - 6, my - 6, 13, 13), 7, BLACK);
            self.round(r(mx - 4, my - 4, 9, 9), 5, ink);
            self.tile(id, r(l, y, 182, 53), 9, active);
            self.text(
                label,
                0,
                if active { BLACK } else { FAINT },
                r(l + 13, y + 4, 158, 19),
                DT_LEFT,
            );
            self.text(
                value,
                2,
                if active {
                    BLACK
                } else if b.action == 0 {
                    WHITE
                } else {
                    MINT
                },
                r(l + 13, y + 23, 158, 23),
                DT_LEFT,
            );
        }
        if a.slot.get().is_some_and(|i| i >= 5) {
            self.text(
                "Applies in every app. Quit the Options+ agent before using hardware mappings.",
                0,
                FAINT,
                r(-310, 466, 620, 30),
                DT_CENTER,
            );
        } else if !open {
            self.btn(CUSTOMIZE, "Edit Back button", r(-90, 455, 180, 34), 1);
        }
        if !open {
            self.footer();
        }
    }
    unsafe fn keys(&self) {
        let a = self.app;
        let drawer = a.slot.get().is_some();
        let x = if drawer { 337 } else { 615 };
        let r = |l, y, w, h| self.rect(x + l, y, w, h);
        let width = if drawer { 574 } else { 695 };
        art::put(
            self.dc,
            art::BOARD,
            r(-width / 2, 117, width, (width as f32 * 0.305) as i32),
        );
        for i in 0..18 {
            let step = if drawer { 104 } else { 118 };
            let l = -3 * step + (i % 6) as i32 * step + 3;
            let y = if drawer { 313 } else { 354 } + (i / 6) as i32 * 46;
            let b = a.binding(i);
            let label = keyboard::KEYS[i].0;
            let action = a.label(b);
            let rect = r(l, y, step - 6, 41);
            let id = ROW + i as u32;
            let active = a.hover.get() == id || a.slot.get() == Some(i);
            self.tile(id, rect, 7, active);
            self.text(
                label,
                4,
                if active { BLACK } else { WHITE },
                r(l + 1, y + 1, step - 8, 18),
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
                r(l + 2, y + 18, step - 10, 19),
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
        self.fill(r(675, 0, 337, 59), ROW_BG);
        self.fill(r(675, 0, 1, H), PANEL);
        self.text("Choose an action", 5, WHITE, r(693, 0, 240, 59), DT_LEFT);
        self.icon_btn(CANCEL, "", 959, 13, 36, false);
        if a.custom.get() {
            self.text("Keyboard shortcut", 5, WHITE, r(703, 115, 283, 32), DT_LEFT);
            self.text(
                "Press the combination you want to send.",
                0,
                FAINT,
                r(703, 154, 283, 23),
                DT_LEFT,
            );
            self.btn(HOT, "Use shortcut", r(705, 260, 160, 34), 1);
            return;
        }
        self.surface(r(692, 65, 303, 44), 8, BLACK, MID);
        let list = a.candidates();
        let start = a.wheel.get();
        if list.is_empty() {
            self.text(
                "Try a different action or shortcut.",
                1,
                FAINT,
                r(692, 178, 303, 29),
                DT_CENTER,
            );
        }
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
            self.surface(
                rect,
                7,
                if active { SELECTED } else { ROW_BG },
                if a.hover.get() == id { MINT } else { PANEL },
            );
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
        let x = if open { 337 } else { 615 };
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
        self.stroke(&[(x - 184, 323), (x + 184, 323)], MID, 2);
        self.stroke(&[(x, 235), (x, 411)], MID, 2);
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
            let active = a.slot.get() == Some(i) || a.hover.get() == id;
            self.tile(id, bounds, 10, active);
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
        let x = if open { 26 } else { 305 };
        let r = |l, y, w, h| self.rect(x + l, y, w, h);
        self.text("Special keys", 5, WHITE, r(0, 77, 450, 31), DT_LEFT);
        self.text("Applies in all apps over Bolt. Close the Options+ agent before activating these mappings.",0,FAINT,r(0,109,625,27),DT_LEFT);
        for (i, label) in special::KEYS.iter().enumerate() {
            let id = ROW + i as u32;
            let x = i as i32 % 3 * 210;
            let y = 148 + (i as i32 / 3) * 55;
            let card = r(x, y, 200, 49);
            let hot = a.hover.get() == id || a.slot.get() == Some(i);
            self.tile(id, card, 8, hot);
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
            self.tile(id, card, 12, false);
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
                "Easy Switch"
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
                "Verifying…"
            } else if busy {
                "Reading…"
            } else {
                "Refresh"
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
                self.surface(
                    r(x, 179, 198, 185),
                    12,
                    if current { SELECTED } else { ROW_BG },
                    if current { MINT } else { PANEL },
                );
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
                            "Switch mouse"
                        } else {
                            "Switch keyboard"
                        },
                        r(x + 14, 271, 170, 32),
                        1,
                    );
                    if devices[1 - d].can_switch(i) {
                        self.btn(100 + i as u32, "Switch both", r(x + 14, 313, 170, 32), 2)
                    }
                }
            }
            self.text(
                "Use the physical Easy Switch buttons to return to this PC.",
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
                self.btn(ARM_EDGE, "Set up edge switch", r(671, 421, 219, 33), 2)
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
                self.surface(r(265, 184, 630, 180), 12, ROW_BG, PANEL);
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
                        "View device details",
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
            self.surface(
                card,
                10,
                if hot { SELECTED } else { ROW_BG },
                if hot { MINT } else { PANEL },
            );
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
            if busy { "Checking…" } else { "Refresh" },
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
                crate::share::Kind::Profiles => "Review",
                crate::share::Kind::File => "Save as",
                crate::share::Kind::Text => "Copy text",
            };
            self.btn(id(ITEM + i as u32), action, r(778, y + 6, 137, 30), 2);
        }
        self.text("Items stay in the SideKey folder in OneDrive until you delete them. Only send content you want stored there.",0,FAINT,r(95,452,822,29),DT_LEFT);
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
            if busy { "Checking…" } else { "Refresh" },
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
            self.tile(cid, rect, 11, false);
            let fw = if busy {
                None
            } else {
                channels[i].firmware.as_deref()
            };
            self.text(name, 2, WHITE, r(x + 16, 130, 219, 24), DT_LEFT);
            self.text("Release notes", 4, MINT, r(x + 228, 130, 160, 24), DT_RIGHT);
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
                "Open Options+",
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
                "Open Bluetooth",
                203,
            ),
            (
                "Logi Bolt",
                "Connect a new mouse or keyboard to a Bolt receiver.",
                "Pairing guide",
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
            ("Update help", 204),
            ("Recovery guide", 205),
            ("Get Options+", 206),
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
            self.surface(r(24, 76, 322, 410), 12, ROW_BG, PANEL);
            self.surface(r(362, 76, 626, 410), 12, ROW_BG, PANEL);
            DrawIconEx(
                self.dc,
                self.px(45),
                self.px(99),
                a.icon,
                self.px(52),
                self.px(52),
                0,
                null_mut(),
                DI_NORMAL,
            );
            self.text("SideKey", 3, WHITE, r(112, 91, 203, 39), DT_LEFT);
            self.text(
                concat!("Version ", env!("CARGO_PKG_VERSION")),
                0,
                FAINT,
                r(112, 128, 203, 22),
                DT_LEFT,
            );
            self.fill(r(45, 172, 280, 1), MID);
            self.text("THIS PC", 4, MINT, r(45, 184, 278, 22), DT_LEFT);
            for (i, detail) in [a.link.get().title(), a.tray_state()]
                .into_iter()
                .enumerate()
            {
                self.text(
                    detail,
                    1,
                    WHITE,
                    r(45, 214 + 25 * i as i32, 280, 25),
                    DT_LEFT,
                );
            }
            let count = a.saved.borrow().profiles.len();
            self.text(
                &format!(
                    "{count} saved {}",
                    if count == 1 { "profile" } else { "profiles" }
                ),
                0,
                FAINT,
                r(45, 270, 280, 22),
                DT_LEFT,
            );
            self.btn(STUDIO, "Open Studio", r(45, 315, 280, 38), 1);
            self.btn(INSIGHTS, "Battery & privacy", r(45, 364, 280, 38), 2);
            self.btn(EXIT, "Exit SideKey", r(45, 427, 280, 38), 3);

            self.text("Preferences", 5, WHITE, r(382, 90, 497, 30), DT_LEFT);
            for (i, (id, title, on, detail)) in [
                (
                    STARTUP,
                    "Start with Windows",
                    a.edit.borrow().start,
                    "Run in the tray when a feature is enabled.",
                ),
                (
                    NOTICES,
                    "Notifications",
                    a.edit.borrow().notifications,
                    "Lock keys, battery alerts and appearance.",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let y = 133 + i as i32 * 73;
                self.fill(r(382, y, 586, 1), MID);
                self.text(title, 2, WHITE, r(382, y + 10, 340, 25), DT_LEFT);
                self.text(detail, 0, FAINT, r(382, y + 34, 342, 25), DT_LEFT);
                if id == NOTICES {
                    self.btn(ALERTS, "Customise", r(734, y + 18, 119, 36), 2);
                }
                if id != STARTUP || a.start_ok.get() {
                    self.btn(
                        id,
                        if on { "ON" } else { "OFF" },
                        r(880, y + 18, 88, 36),
                        if on { 1 } else { 2 },
                    );
                } else {
                    self.text("Unavailable", 0, FAINT, r(799, y + 18, 169, 36), DT_RIGHT);
                }
            }
            self.fill(r(382, 279, 586, 1), MID);
            self.text("Profile backups", 5, WHITE, r(382, 294, 236, 30), DT_LEFT);
            self.text(
                "Local files include shortcuts, app paths and Smart Action text.",
                0,
                FAINT,
                r(382, 325, 581, 23),
                DT_LEFT,
            );
            self.btn(EXPORT, "Export", r(382, 360, 122, 36), 2);
            self.btn(IMPORT, "Import", r(514, 360, 122, 36), 2);
            self.fill(r(382, 412, 586, 1), MID);
            self.btn(MIGRATE, "Import Options+ mappings", r(382, 429, 226, 36), 2);
            self.text(
                a.device.import_hint,
                0,
                FAINT,
                r(628, 429, 325, 36),
                DT_LEFT,
            );
        } else if page == POINTING {
            self.text("Point and scroll", 3, WHITE, r(274, 80, 520, 44), DT_LEFT);
            self.surface(r(250, 164, 730, 278), 12, ROW_BG, PANEL);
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
                    self.btn(ADJUST + i as u32 * 2, "−", r(791, y, 38, 36), 2);
                    self.text(
                        &if *value == u32::MAX {
                            "Page".into()
                        } else {
                            value.to_string()
                        },
                        2,
                        WHITE,
                        r(835, y, 68, 36),
                        DT_CENTER,
                    );
                    self.btn(ADJUST + 1 + i as u32 * 2, "+", r(915, y, 38, 36), 2);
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
                        r(863, y, 90, 36),
                        if *v { 1 } else { 2 },
                    );
                }
                if a.current.get() != a.pending.get() {
                    self.btn(APPLY, "Apply to Windows", r(757, 453, 196, 34), 1);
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
            self.text("Device details", 3, WHITE, r(265, 65, 425, 40), DT_LEFT);
            self.btn(
                REFRESH,
                if a.reading.get() {
                    "Reading…"
                } else {
                    "Refresh"
                },
                r(835, 69, 120, 31),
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
                let y = 137 + i as i32 * 21;
                self.fill(r(265, y, 690, 1), PANEL);
                self.text(name, 0, FAINT, r(265, y, 308, 22), DT_LEFT);
                self.text(
                    value,
                    4,
                    if i < live.len() { MINT } else { WHITE },
                    r(575, y, 380, 21),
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
            if self.page.get() != STUDIO {
                c.nav();
            }
            match self.page.get() {
                MOUSE => c.mouse(),
                PRESSES => c.presses(),
                STUDIO => c.studio(),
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
