use super::*;
impl Canvas<'_> {
    pub(super) unsafe fn studio(&self) {
        let a = self.app;
        let cfg = a.edit.borrow();
        let profile = &cfg.profiles[a.index.get()];
        let r = |x, y, w, h| self.rect(x, y, w, h);
        self.fill(r(0, 0, W, 60), BLACK);
        self.icon_btn(BACK, "", 21, 13, 36, false);
        self.text("Studio", 3, WHITE, r(72, 6, 160, 46), DT_LEFT);
        self.text("Editing", 0, FAINT, r(504, 12, 61, 36), DT_RIGHT);
        self.profile_picker(579, 13, 256);
        self.btn(ADD, "Add app", r(846, 13, 142, 34), 0);
        self.surface(r(24, 78, 566, 282), 14, ROW_BG, PANEL);
        self.text("Controls", 5, WHITE, r(44, 89, 220, 32), DT_LEFT);
        let check = a.review.borrow();
        let ring = if profile.ring.is_some() {
            "Custom layout for this app"
        } else if a.index.get() == 0 {
            "Default layout for every app"
        } else {
            "Using the global layout"
        };
        for (i, (name, description, id, button)) in [
            (
                "Press and scroll",
                "Double press, hold and scroll speed",
                PRESSES,
                "Set up",
            ),
            ("Actions Ring", ring, ACTIONS_EDITOR, "Edit ring"),
            (
                "Shortcut guide",
                "Preview this profile’s assignments",
                GUIDE_PREVIEW,
                "Preview",
            ),
            (
                "Battery in tray",
                "Show the lowest available percentage",
                TRAY_BATTERY,
                if cfg.tray_battery { "ON" } else { "OFF" },
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 130 + 54 * i as i32;
            self.fill(r(44, y - 3, 526, 1), PANEL);
            self.text(name, 2, WHITE, r(44, y, 250, 26), DT_LEFT);
            self.text(description, 0, FAINT, r(44, y + 21, 325, 24), DT_LEFT);
            if id == ACTIONS_EDITOR && profile.ring.is_some() {
                self.btn(GLOBAL_RING, "Use global ring", r(314, y + 7, 131, 34), 0);
            }
            self.btn(id, button, r(456, y + 7, 114, 34), 2);
        }
        self.surface(r(24, 374, 566, 110), 14, ROW_BG, PANEL);
        self.text(
            if check.is_some() {
                "Shortcut conflict"
            } else {
                "No mapping conflicts found"
            },
            2,
            if check.is_some() { AMBER } else { MINT },
            r(44, 384, 300, 27),
            DT_LEFT,
        );
        self.text(
            check
                .as_deref()
                .map(|reason| reason.split_once(". ").map_or(reason, |(first, _)| first))
                .unwrap_or("Windows checks reserved shortcuts when you save."),
            0,
            FAINT,
            r(44, 409, 524, 23),
            DT_LEFT,
        );
        if check.is_some() {
            self.btn(REVIEW_CONFLICT, "View details", r(438, 381, 132, 27), 2);
        }
        self.btn(
            RESTORE_EDIT,
            "Restore previous save",
            r(44, 440, 200, 31),
            0,
        );
        self.btn(PACKS, "Action packs", r(256, 440, 147, 31), 0);
        self.btn(ALERTS, "Notifications", r(416, 440, 154, 31), 0);
        self.surface(r(606, 78, 382, 406), 14, ROW_BG, PANEL);
        self.text("SideKey usage", 5, WHITE, r(626, 89, 225, 32), DT_LEFT);
        self.btn(STUDIO_REFRESH, "Refresh", r(872, 91, 96, 30), 0);
        let stats = a.stats.get();
        let bytes = |v: Option<usize>| {
            v.map(|n| format!("{:.2} MB", n as f64 / 1e6))
                .unwrap_or_else(|| "Unavailable".into())
        };
        self.text("Private RAM", 1, FAINT, r(626, 136, 320, 23), DT_LEFT);
        self.text(
            &bytes(stats.private),
            3,
            WHITE,
            r(626, 159, 325, 38),
            DT_LEFT,
        );
        self.round(r(626, 207, 342, 6), 3, PANEL);
        if let Some(n) = stats.private {
            self.round(
                r(626, 207, ((n as f64 / 5e6).min(1.0) * 342.) as i32, 6),
                3,
                if n >= 5_000_000 { AMBER } else { MINT },
            );
        }
        self.text(
            "5 MB idle target   •   Includes this open view",
            0,
            FAINT,
            r(626, 217, 342, 24),
            DT_LEFT,
        );
        for (i, (name, value)) in [
            ("Total working set", bytes(stats.ram)),
            (
                "CPU  /  one core",
                stats
                    .cpu
                    .map(|n| format!("{n:.2}%"))
                    .unwrap_or_else(|| "Sampling…".into()),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 248 + i as i32 * 36;
            self.fill(r(626, y, 342, 1), PANEL);
            self.text(name, 1, FAINT, r(626, y, 187, 36), DT_LEFT);
            self.text(&value, 2, WHITE, r(810, y, 158, 36), DT_RIGHT);
        }
        let net = a.insights.traffic.lock().ok().and_then(|d| *d);
        let (sent, received) = insights::summary(net, a.insights.busy.get());
        self.fill(r(626, 322, 342, 1), PANEL);
        self.text(
            "Network  /  past 30 days",
            2,
            WHITE,
            r(626, 334, 342, 25),
            DT_LEFT,
        );
        self.text(&sent, 1, MINT, r(626, 362, 342, 22), DT_LEFT);
        self.text(&received, 0, FAINT, r(626, 385, 342, 22), DT_LEFT);
        self.text(
            "Windows reports traffic by executable name.",
            0,
            FAINT,
            r(626, 432, 342, 20),
            DT_LEFT,
        );
        self.text(
            "Browser and OneDrive activity are separate.",
            0,
            FAINT,
            r(626, 451, 342, 20),
            DT_LEFT,
        );
        self.footer();
    }
}
