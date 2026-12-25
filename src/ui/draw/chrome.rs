//! Shared controls. Coordinates use logical pixels except for existing RECTs.
use super::*;

impl Canvas<'_> {
    pub(super) unsafe fn surface(&self, mut r: RECT, radius: i32, fill: u32, edge: u32) {
        self.round(r, radius, edge);
        InflateRect(&mut r, -self.px(1), -self.px(1));
        self.round(r, radius - 1, fill);
    }

    pub(super) unsafe fn tile(&self, id: u32, r: RECT, radius: i32, selected: bool) {
        let over = id != 0 && self.app.hover.get() == id;
        self.target(id, r);
        let (body, rim) = if selected {
            (MINT, MINT)
        } else if over {
            (SELECTED, MINT)
        } else {
            (ROW_BG, PANEL)
        };
        self.surface(r, radius, body, rim);
    }

    pub(super) unsafe fn btn(&self, id: u32, s: &str, r: RECT, kind: u8) {
        self.target(id, r);
        let over = id != 0 && id == self.app.hover.get();
        if s == "ON" || s == "OFF" {
            let on = s == "ON";
            let x = r.right - self.px(44);
            let y = (r.top + r.bottom) / 2;
            let track = RECT {
                left: x,
                top: y - self.px(12),
                right: r.right,
                bottom: y + self.px(12),
            };
            let bg = match (on, over) {
                (true, true) => rgb(0x87ffec),
                (true, false) => MINT,
                (false, true) => MID,
                (false, false) => PANEL,
            };
            self.surface(
                track,
                12,
                bg,
                if over {
                    WHITE
                } else if on {
                    MINT
                } else {
                    MID
                },
            );
            let l = x + self.px(if on { 23 } else { 4 });
            let dot = RECT {
                left: l,
                top: y - self.px(8),
                right: l + self.px(16),
                bottom: y + self.px(8),
            };
            self.round(dot, 8, if on { BLACK } else { WHITE });
            self.text(
                if on { "On" } else { "Off" },
                0,
                if on { MINT } else { FAINT },
                RECT {
                    right: x - self.px(8),
                    ..r
                },
                DT_RIGHT,
            );
            return;
        }
        let (body, fg, rim) = match kind {
            _ if id == 0 => (BLACK, FAINT, PANEL),
            1 => (
                if over { rgb(0x8ff9e7) } else { MINT },
                BLACK,
                if over { WHITE } else { MINT },
            ),
            2 => (
                if over { MID } else { PANEL },
                WHITE,
                if over { MINT } else { MID },
            ),
            3 => (
                if over { PANEL } else { BLACK },
                if id == EXIT { rgb(0xffb1aa) } else { WHITE },
                if over { FAINT } else { PANEL },
            ),
            _ => (
                if over { PANEL } else { ROW_BG },
                if over { MINT } else { WHITE },
                if over { MINT } else { PANEL },
            ),
        };
        self.surface(r, 8, body, rim);
        self.text(
            s,
            if s.chars().any(|ch| ch.is_lowercase()) {
                2
            } else {
                4
            },
            fg,
            r,
            DT_CENTER,
        )
    }

    // Draw icons with the same coordinate grid and stroke weight at every DPI.
    pub(super) unsafe fn glyph(&self, id: u32, x: i32, y: i32, ink: u32, bg: u32) {
        let r = |u, v, w, h| self.rect(x + u, y + v, w, h);
        let line = |points: &[(i32, i32)]| {
            let mut path = [(0, 0); 12];
            for (p, &(u, v)) in path.iter_mut().zip(points) {
                *p = (x + u, y + v);
            }
            self.stroke(&path[..points.len()], ink, 2);
        };
        let ring = |u, v, d| self.surface(r(u, v, d, d), d / 2, bg, ink);
        match id {
            BACK => {
                line(&[(10, 4), (3, 11), (10, 18)]);
                line(&[(4, 11), (20, 11)]);
            }
            CANCEL => {
                line(&[(5, 5), (17, 17)]);
                line(&[(17, 5), (5, 17)]);
            }
            REFRESH => {
                line(&[
                    (18, 8),
                    (15, 4),
                    (10, 3),
                    (6, 5),
                    (3, 9),
                    (3, 14),
                    (6, 18),
                    (11, 19),
                    (16, 17),
                    (18, 14),
                ]);
                line(&[(12, 8), (18, 8), (18, 2)]);
            }
            PAUSE if self.app.resume_pending.get() => {
                self.glyph(CANCEL, x, y, ink, bg);
            }
            PAUSE if self.app.paused.get() => {
                line(&[(6, 3), (18, 11), (6, 19), (6, 3)]);
            }
            PAUSE => {
                self.round(r(5, 3, 4, 16), 2, ink);
                self.round(r(13, 3, 4, 16), 2, ink);
            }
            SETTINGS | M_HW | K_HW => {
                for (v, offset) in [(4, 7), (11, 15), (18, 9)] {
                    line(&[(2, v), (20, v)]);
                    ring(offset - 3, v - 3, 7);
                }
            }
            PROFILE | PACKS => {
                for (u, v) in [(2, 2), (12, 2), (2, 12), (12, 12)] {
                    self.surface(r(u, v, 8, 8), 2, bg, ink);
                }
            }
            ACTIONS_EDITOR => {
                ring(2, 2, 19);
                for (u, v) in [(9, 0), (9, 18), (0, 9), (18, 9)] {
                    self.round(r(u, v, 5, 5), 3, ink);
                }
                self.round(r(9, 9, 5, 5), 3, ink);
            }
            PRESENT => {
                ring(4, 4, 15);
                self.round(r(9, 9, 5, 5), 3, ink);
                for (u, v, w, h) in [(10, 0, 2, 6), (0, 10, 6, 2), (10, 16, 2, 6), (16, 10, 6, 2)] {
                    self.fill(r(u, v, w, h), ink);
                }
            }
            SHARING | M_SWITCH | K_SWITCH => {
                line(&[(2, 6), (19, 6), (15, 2)]);
                line(&[(19, 6), (15, 10)]);
                line(&[(20, 16), (3, 16), (7, 12)]);
                line(&[(3, 16), (7, 20)]);
            }
            INSIGHTS => {
                self.surface(r(0, 5, 20, 13), 3, bg, ink);
                self.round(r(20, 9, 3, 5), 1, ink);
                self.round(r(3, 8, 10, 7), 1, ink);
            }
            STUDIO => {
                line(&[(2, 7), (11, 2), (20, 7), (11, 12), (2, 7)]);
                line(&[(2, 11), (11, 16), (20, 11)]);
                line(&[(2, 15), (11, 20), (20, 15)]);
            }
            TOOLS => {
                line(&[
                    (3, 16),
                    (10, 9),
                    (10, 5),
                    (13, 2),
                    (16, 2),
                    (13, 6),
                    (16, 9),
                    (20, 6),
                    (20, 9),
                    (17, 12),
                    (13, 12),
                ]);
                line(&[(13, 12), (6, 19), (3, 19), (3, 16)]);
            }
            DEVICE | KEYINFO => {
                ring(1, 1, 20);
                self.round(r(10, 5, 3, 3), 2, ink);
                line(&[(11, 11), (11, 16)]);
            }
            PRESSES => {
                ring(1, 1, 20);
                line(&[(11, 5), (11, 11), (15, 13)]);
            }
            KEYS => {
                self.surface(r(0, 4, 22, 15), 3, bg, ink);
                for u in [3, 7, 11, 15] {
                    self.fill(r(u, 8, 2, 2), ink);
                }
                self.fill(r(5, 13, 12, 2), ink);
            }
            SPECIAL_KEYS => {
                line(&[
                    (11, 1),
                    (14, 8),
                    (21, 11),
                    (14, 14),
                    (11, 21),
                    (8, 14),
                    (1, 11),
                    (8, 8),
                    (11, 1),
                ]);
            }
            GESTURES => {
                line(&[(2, 10), (2, 3), (9, 3)]);
                line(&[(2, 3), (17, 18)]);
                line(&[(11, 18), (18, 18), (18, 11)]);
            }
            POINTING => {
                line(&[(3, 2), (19, 10), (12, 12), (9, 19), (3, 2)]);
                line(&[(12, 12), (19, 19)]);
            }
            MOUSE => {
                self.surface(r(4, 0, 15, 22), 8, bg, ink);
                self.round(r(10, 4, 3, 6), 2, ink);
            }
            _ => {}
        }
    }

    pub(super) unsafe fn icon_btn(
        &self,
        id: u32,
        name: &str,
        x: i32,
        y: i32,
        w: i32,
        primary: bool,
    ) {
        let b = self.rect(x, y, w, 34);
        self.btn(id, "", b, if primary { 1 } else { 0 });
        let over = self.app.hover.get() == id && id != 0;
        let (fg, bg) = if primary {
            (BLACK, if over { rgb(0x8ff9e7) } else { MINT })
        } else if over {
            (MINT, PANEL)
        } else {
            (WHITE, ROW_BG)
        };
        self.glyph(
            id,
            x + if name.is_empty() { (w - 22) / 2 } else { 11 },
            y + 6,
            fg,
            bg,
        );
        if !name.is_empty() {
            self.text(name, 2, fg, self.rect(x + 39, y, w - 46, 34), DT_LEFT);
        }
    }

    pub(super) unsafe fn profile_picker(&self, x: i32, y: i32, w: i32) {
        let r = |l, t, width, h| self.rect(x + l, y + t, width, h);
        let id = PROFILE;
        let over = self.app.hover.get() == id;
        let bg = if over { SELECTED } else { ROW_BG };
        self.target(id, r(0, 0, w, 34));
        self.surface(r(0, 0, w, 34), 8, bg, if over { MINT } else { MID });
        self.glyph(id, x + 10, y + 6, MINT, bg);
        self.text(
            &self.app.edit.borrow().profiles[self.app.index.get()].name(),
            2,
            WHITE,
            r(42, 0, w - 71, 34),
            DT_LEFT,
        );
        self.stroke(
            &[
                (x + w - 22, y + 15),
                (x + w - 17, y + 20),
                (x + w - 12, y + 15),
            ],
            FAINT,
            2,
        );
    }

    pub(super) unsafe fn footer(&self) {
        let a = self.app;
        let r = |x, y, w, h| self.rect(x, y, w, h);
        let p = a.page.get();
        let device = matches!(
            p,
            MOUSE
                | KEYS
                | GESTURES
                | PRESSES
                | DEVICE
                | KEYINFO
                | POINTING
                | M_HW
                | K_HW
                | M_SWITCH
                | K_SWITCH
                | SPECIAL_KEYS
        );
        self.fill(r(0, 502, W, 56), BLACK);
        self.fill(r(0, 502, W, 1), PANEL);
        let mut text_start = 24;
        if device {
            self.battery(
                usize::from(matches!(p, KEYS | KEYINFO | SPECIAL_KEYS | K_HW | K_SWITCH)),
                24,
                516,
            );
            text_start = 161;
        }
        let dirty = a.dirty();
        let status = a.status.get();
        let message = if dirty {
            "Unsaved changes"
        } else if !status.is_empty() {
            status
        } else if p == HOME {
            if a.reading.get() {
                "Checking devices…"
            } else {
                a.link.get().title()
            }
        } else {
            a.tray_state()
        };
        let extra = if dirty && !status.is_empty() {
            status.to_string()
        } else if p == HOME && !dirty && !a.reading.get() && status.is_empty() {
            a.battery_time
                .get()
                .map(|t| {
                    format!(
                        "Last check  {:02}/{:02}   {:02}:{:02}",
                        t.wDay, t.wMonth, t.wHour, t.wMinute
                    )
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
        let ink = if dirty
            || a.paused.get()
            || message.starts_with("Waiting")
            || (p == HOME && a.link.get() != battery::Link::Detected && !a.reading.get())
        {
            AMBER
        } else {
            MINT
        };
        self.round(r(text_start, 527, 7, 7), 4, ink);
        self.text(
            message,
            0,
            WHITE,
            r(
                text_start + 16,
                513,
                if extra.is_empty() { 264 } else { 145 },
                34,
            ),
            DT_LEFT,
        );
        self.text(
            &extra,
            0,
            FAINT,
            r(text_start + 166, 513, if device { 151 } else { 254 }, 34),
            DT_LEFT,
        );
        if dirty {
            if a.can_undo() {
                self.btn(UNDO_EDIT, "Undo", r(494, 513, 80, 34), 2);
            }
            self.btn(REVERT, "Discard", r(582, 513, 91, 34), 0);
            self.btn(SAVE, "Save changes", r(825, 513, 163, 34), 1);
        } else if p == HOME {
            let name = a.active_name.borrow();
            let active = name
                .as_deref()
                .or_else(|| (a.saved.borrow().profiles.len() == 1).then_some("All apps"));
            let advice = if !a.reading.get() && !a.paused.get() {
                match a.link.get() {
                    battery::Link::Busy => {
                        Some("A device check is in progress. Try Refresh shortly.")
                    }
                    battery::Link::Unavailable => {
                        Some("Check the Bolt connection, then select Refresh.")
                    }
                    battery::Link::Detected => match a.tray_state() {
                        "Waiting for devices" => {
                            Some("Wake the mouse and keyboard, then select Refresh.")
                        }
                        "Waiting for mouse" => Some("Move the mouse, then select Refresh."),
                        "Waiting for keyboard" => {
                            Some("Tap Shift on the keyboard, then select Refresh.")
                        }
                        _ => None,
                    },
                }
            } else {
                None
            };
            if let Some(tip) = advice {
                self.text(tip, 0, AMBER, r(464, 513, 524, 34), DT_RIGHT);
            } else if let Some(active) =
                active.filter(|_| !a.paused.get() && a.tray_state() != "No active shortcuts")
            {
                self.text(
                    &format!("Active profile    {active}"),
                    0,
                    FAINT,
                    r(540, 513, 448, 34),
                    DT_RIGHT,
                );
            } else {
                let n = a.edit.borrow().profiles.len();
                self.text(
                    &format!(
                        "{n} {}   ·   SideKey {}",
                        if n == 1 { "profile" } else { "profiles" },
                        env!("CARGO_PKG_VERSION")
                    ),
                    0,
                    FAINT,
                    r(600, 513, 388, 34),
                    DT_RIGHT,
                );
            }
        }
        if matches!(p, MOUSE | KEYS | GESTURES | PRESSES | SPECIAL_KEYS) {
            let reset = if p == GESTURES && a.index.get() != 0 {
                "Use All apps"
            } else {
                "Reset defaults"
            };
            self.btn(
                RESET,
                reset,
                r(if dirty { 681 } else { 852 }, 513, 136, 34),
                0,
            );
        }
    }

    pub(super) unsafe fn nav(&self) {
        let a = self.app;
        let p = a.page.get();
        let open = a.slot.get().is_some();
        let r = |x, y, w, h| self.rect(x, y, w, h);
        self.fill(r(0, 0, W, 59), BLACK);
        self.fill(r(0, 59, W, 1), PANEL);
        self.icon_btn(BACK, "", 21, 13, 36, false);
        let kb = matches!(p, KEYS | KEYINFO | SPECIAL_KEYS | K_HW | K_SWITCH);
        let title = match p {
            SHARING => "Share & sync",
            INSIGHTS => "Battery & privacy",
            ALERTS => "Notifications",
            TOOLS => "Device tools",
            PRESENT => "Spotlight",
            SETTINGS => "Settings",
            _ if kb => a.key_name(),
            _ => a.mouse_name(),
        };
        self.text(
            title,
            if open { 5 } else { 3 },
            WHITE,
            r(72, 6, if open { 190 } else { 380 }, 46),
            DT_LEFT,
        );
        if matches!(p, MOUSE | KEYS | GESTURES | PRESSES) {
            let end = if open { 655 } else { 988 };
            let width = if open { 152 } else { 215 };
            let picker = end - 108 - width;
            self.profile_picker(picker, 13, width);
            self.btn(ADD, "Add app", r(end - 99, 13, 99, 34), 2);
            if a.index.get() != 0 {
                self.btn(
                    REMOVE,
                    if open { "Remove" } else { "Remove profile" },
                    r(
                        picker - if open { 94 } else { 148 },
                        13,
                        if open { 85 } else { 139 },
                        34,
                    ),
                    3,
                );
            } else if !open {
                self.text("Profile", 0, FAINT, r(picker - 88, 13, 75, 34), DT_RIGHT);
            }
        }
        if matches!(p, SETTINGS | PRESENT | SHARING | TOOLS | INSIGHTS | ALERTS) || open {
            return;
        }
        let menu: &[(u32, &str)] = if kb {
            &[
                (KEYS, "Keys"),
                (SPECIAL_KEYS, "Special keys"),
                (K_HW, "Keyboard settings"),
                (K_SWITCH, "Easy Switch"),
                (KEYINFO, "Device details"),
            ]
        } else {
            &[
                (MOUSE, "Buttons"),
                (PRESSES, "Press & scroll"),
                (POINTING, "Point and scroll"),
                (GESTURES, "Gestures"),
                (M_HW, "Mouse settings"),
                (M_SWITCH, "Easy Switch"),
                (DEVICE, "Device details"),
            ]
        };
        self.fill(r(0, 60, 218, 442), BLACK);
        self.fill(r(217, 60, 1, 442), PANEL);
        self.text(
            if kb { "KEYBOARD" } else { "MOUSE" },
            4,
            FAINT,
            r(29, 83, 168, 25),
            DT_LEFT,
        );
        for (i, &(id, name)) in menu.iter().enumerate() {
            let y = 119 + i as i32 * 48;
            let label = r(15, y, 187, 41);
            self.target(id, label);
            let active = p == id;
            let hot = a.hover.get() == id;
            let fg = if active || hot { MINT } else { WHITE };
            let bg = if active {
                SELECTED
            } else if hot {
                ROW_BG
            } else {
                BLACK
            };
            self.round(label, 9, bg);
            if active {
                self.round(r(15, y + 9, 3, 23), 2, MINT);
            }
            self.glyph(id, 28, y + 9, if active || hot { MINT } else { FAINT }, bg);
            self.text(name, 2, fg, r(60, y, 139, 41), DT_LEFT);
        }
    }
}
