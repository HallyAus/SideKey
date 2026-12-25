use super::*;

fn mappings(cfg: &Config, index: usize) -> [usize; 2] {
    let count = |keys: &[Binding]| keys.iter().filter(|key| key.action != 0).count();
    let profile = &cfg.profiles[index];
    [
        count(&profile.buttons)
            + count(&profile.double)
            + count(&profile.hold)
            + count(&[cfg.special.thumb, cfg.special.top]),
        count(&profiles::keys(cfg, index)) + count(&cfg.special.keys),
    ]
}

impl Canvas<'_> {
    pub(super) unsafe fn battery(&self, i: usize, x: i32, y: i32) {
        let a = self.app;
        let r = |u, v, w, h| self.rect(x + u, y + v, w, h);
        let pct = a.batteries.get()[i];
        let ink = match pct {
            Some(0..=15) => AMBER,
            Some(_) => MINT,
            _ => FAINT,
        };
        self.surface(r(0, 7, 32, 15), 4, BLACK, ink);
        self.round(r(32, 11, 3, 7), 2, ink);
        let text = match pct {
            Some(p) => {
                if p > 0 {
                    self.round(r(3, 10, (26 * i32::from(p) / 100).clamp(1, 26), 9), 2, ink);
                }
                if a.link.get() == battery::Link::Busy {
                    format!("Last {p}%")
                } else {
                    format!("{p}%")
                }
            }
            None if a.reading.get() => "Checking…".into(),
            None if a.link.get() == battery::Link::Busy => "Busy".into(),
            None if a.battery_time.get().is_some() => "No reading".into(),
            None => "Pending".into(),
        };
        self.text(&text, 2, ink, r(43, 0, 86, 28), DT_LEFT);
    }

    // A low contrast pool of light gives the dark device edges separation.
    // Use the DC stock brush so the art never needs a second full card bitmap.
    unsafe fn light(&self, x: i32, y: i32, w: i32, h: i32, from: u32, to: u32) {
        let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        let old = SelectObject(self.dc, GetStockObject(DC_BRUSH));
        for i in 0..24u32 {
            let channel =
                |s: u32| ((((from >> s) & 255) * (24 - i) + ((to >> s) & 255) * i) / 24) << s;
            let col = channel(0) | channel(8) | channel(16);
            let dx = w * (24 - i as i32) / 48;
            let dy = h * (24 - i as i32) / 48;
            SetDCBrushColor(self.dc, col);
            Ellipse(
                self.dc,
                self.px(x - dx),
                self.px(y - dy),
                self.px(x + dx),
                self.px(y + dy),
            );
        }
        SelectObject(self.dc, old);
        SelectObject(self.dc, pen);
    }

    unsafe fn device_card(&self, i: usize, x: i32, width: i32, count: usize) {
        let a = self.app;
        let mouse = i == 0;
        let (id, name, edit, art) = if mouse {
            (MOUSE, a.mouse_name(), "Edit buttons", art::FRONT)
        } else {
            (KEYS, a.key_name(), "Edit keys", art::BOARD)
        };
        let hot = a.hover.get() == id;
        let r = |u, v, w, h| self.rect(x + u, 122 + v, w, h);
        let card = r(0, 0, width, 270);
        self.target(id, card);
        let bg = if hot { rgb(0x19333d) } else { ROW_BG };
        self.surface(card, 15, bg, if hot { MINT } else { MID });
        self.text(name, 5, WHITE, r(20, 10, width - 168, 32), DT_LEFT);
        let compact = a.batteries.get()[i].is_some() && a.link.get() != battery::Link::Busy;
        self.battery(i, x + width - if compact { 103 } else { 142 }, 134);

        let xc = x + width / 2;
        self.light(
            xc,
            255,
            width - 16,
            187,
            bg,
            if mouse { rgb(0x21565a) } else { rgb(0x2e4e63) },
        );
        // Fine registration dots at the edges of the two display surfaces.
        for col in 0..if mouse { 6 } else { 2 } {
            for row in 0..11 {
                let offset = 14 + col * 15;
                for u in [offset, width - offset] {
                    self.fill(
                        r(u, 57 + row * 15, 2, 2),
                        if hot { rgb(0x386976) } else { rgb(0x2f4352) },
                    );
                }
            }
        }
        let frame = if mouse {
            self.light(xc, 338, 169, 20, bg, BLACK);
            r((width - 124) / 2, 43, 124, 184)
        } else {
            self.light(xc, 334, 521, 25, bg, BLACK);
            r((width - 540) / 2, 54, 540, 165)
        };
        if !art::put(self.dc, art, frame) {
            self.text(name, 3, WHITE, frame, DT_CENTER);
        }
        self.fill(r(18, 229, width - 36, 1), if hot { MID } else { PANEL });
        self.text(
            &format!("{count} mapped"),
            2,
            FAINT,
            r(20, 230, 130, 38),
            DT_LEFT,
        );
        self.text(edit, 2, MINT, r(width - 154, 230, 109, 38), DT_RIGHT);
        let arrow = x + width - 23 + if hot { 3 } else { 0 };
        self.stroke(&[(arrow - 12, 371), (arrow, 371)], MINT, 2);
        self.stroke(&[(arrow - 5, 366), (arrow, 371), (arrow - 5, 376)], MINT, 2);
    }

    pub(super) unsafe fn home(&self) {
        let a = self.app;
        let r = |x, y, w, h| self.rect(x, y, w, h);
        self.fill(r(0, 0, W, 61), BLACK);
        self.fill(r(0, 61, W, 1), PANEL);
        if a.icon.is_null()
            || DrawIconEx(
                self.dc,
                self.px(23),
                self.px(12),
                a.icon,
                self.px(36),
                self.px(36),
                0,
                null_mut(),
                DI_NORMAL,
            ) == 0
        {
            self.glyph(MOUSE, 30, 20, MINT, BLACK);
        }
        self.text("SideKey", 3, WHITE, r(69, 7, 115, 45), DT_LEFT);
        self.fill(r(190, 20, 1, 21), PANEL);
        let state = a.tray_state();
        let ink = match state {
            "No active shortcuts" => FAINT,
            "Paused" | "Key conflict" | "Check receiver" => AMBER,
            _ if state.starts_with("Waiting") => AMBER,
            _ => MINT,
        };
        self.round(r(211, 26, 9, 9), 5, ink);
        self.text(state, 2, ink, r(230, 13, 256, 34), DT_LEFT);
        if a.reading.get() {
            self.btn(0, "Checking…", r(605, 13, 122, 34), 0);
        } else {
            self.icon_btn(REFRESH, "Refresh", 605, 13, 122, false);
        }
        self.icon_btn(
            PAUSE,
            if a.resume_pending.get() {
                "Cancel"
            } else if a.paused.get() {
                "Resume"
            } else {
                "Pause"
            },
            737,
            13,
            118,
            false,
        );
        self.icon_btn(SETTINGS, "Settings", 865, 13, 123, false);
        self.text("My devices", 3, WHITE, r(24, 69, 285, 44), DT_LEFT);
        self.text("Editing profile", 1, FAINT, r(440, 75, 168, 34), DT_RIGHT);
        self.profile_picker(622, 75, 235);
        self.icon_btn(STUDIO, "Studio", 869, 75, 119, true);
        let [mouse, keys] = mappings(&a.edit.borrow(), a.index.get());
        self.device_card(0, 24, 340, mouse);
        self.device_card(1, 380, 608, keys);

        // At 100% the hinted Segoe UI font needs two extra pixels for
        // "Battery & privacy". Keep the label and icon on the same inset.
        let inset = if a.dpi.get() <= 96 { 10 } else { 14 };
        for (i, (id, title)) in [
            (ACTIONS_EDITOR, "Ring & actions"),
            (PRESENT, "Spotlight"),
            (INSIGHTS, "Battery & privacy"),
            (SHARING, "Share & sync"),
            (PACKS, "Action packs"),
            (TOOLS, "Device tools"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 24 + i as i32 * 163;
            let hot = a.hover.get() == id;
            self.tile(id, r(x, 406, 149, 81), 11, false);
            self.glyph(
                id,
                x + inset,
                419,
                MINT,
                if hot { SELECTED } else { ROW_BG },
            );
            self.stroke(
                &[(x + 125, 425), (x + 130, 430), (x + 125, 435)],
                if hot { MINT } else { FAINT },
                2,
            );
            self.text(
                title,
                2,
                if hot { MINT } else { WHITE },
                r(x + inset, 449, 143 - inset, 27),
                DT_LEFT,
            );
        }
        self.footer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_counts_include_global_hardware_keys_and_the_selected_profile() {
        let mut cfg = Config::default();
        cfg.profiles[0].buttons = Default::default();
        cfg.keyboard = Default::default();
        cfg.special = Default::default();
        cfg.profiles.push(Profile::default());
        cfg.profiles[0].buttons[1] = Binding::preset(3);
        cfg.keyboard[0] = Binding::preset(5);
        cfg.special.thumb = Binding::preset(6);
        cfg.special.keys[3] = Binding::preset(7);
        assert_eq!(mappings(&cfg, 0), [2, 2]);
        assert_eq!(mappings(&cfg, 1), [1, 2]);
        cfg.profiles[1].keys = Some(Default::default());
        cfg.profiles[1].double[0] = Binding::preset(5);
        cfg.profiles[1].hold[2] = Binding::preset(6);
        assert_eq!(mappings(&cfg, 1), [3, 1]);
    }
}
