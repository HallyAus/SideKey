use super::*;

impl Canvas<'_> {
    pub(super) unsafe fn notices(&self) {
        let a = self.app;
        let r = |x, y, w, h| self.rect(x, y, w, h);
        let cfg = a.edit.borrow();
        if a.paused.get() {
            self.text(
                "Live alerts are paused with your shortcuts.",
                0,
                FAINT,
                r(402, 14, 415, 32),
                DT_RIGHT,
            );
            self.btn(
                PAUSE,
                if a.resume_pending.get() {
                    "CANCEL RESUME"
                } else {
                    "RESUME"
                },
                r(831, 14, 127, 32),
                2,
            );
        }
        self.text(
            "Lock keys and battery",
            5,
            WHITE,
            r(58, 84, 347, 36),
            DT_LEFT,
        );
        self.btn(
            NOTICES,
            if cfg.notifications { "ON" } else { "OFF" },
            r(460, 86, 80, 30),
            if cfg.notifications { 1 } else { 2 },
        );
        self.text(
            "Choose which changes to show on this PC.",
            0,
            FAINT,
            r(58, 124, 460, 26),
            DT_LEFT,
        );
        for (i, (id, name, detail, enabled)) in [
            (
                LOCK_CAPS,
                "Caps Lock",
                "Uppercase typing",
                cfg.alerts.locks[0],
            ),
            (LOCK_CAPS + 1, "Num Lock", "Number pad", cfg.alerts.locks[1]),
            (
                LOCK_SCROLL,
                "Scroll Lock",
                "Scroll mode",
                cfg.alerts.locks[2],
            ),
            (
                LOW_BATTERY,
                "Low battery",
                "One Windows alert at 15% or below",
                cfg.alerts.low_battery,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 166 + 74 * i as i32;
            self.fill(r(58, y, 483, 1), PANEL);
            self.text(name, 2, WHITE, r(58, y + 10, 350, 26), DT_LEFT);
            self.text(detail, 0, FAINT, r(58, y + 36, 377, 24), DT_LEFT);
            let on = cfg.notifications && enabled;
            self.btn(
                id,
                if on { "ON" } else { "OFF" },
                r(460, y + 21, 80, 30),
                if on { 1 } else { 2 },
            );
        }
        self.round(r(583, 77, 375, 236), 16, ROW_BG);
        self.text("LOCK KEY PREVIEW", 4, MINT, r(603, 91, 335, 24), DT_CENTER);
        indicator::draw_sample(self.dc, r(591, 122, 359, 98), a.preview_on.get());
        self.btn(
            PREVIEW_LOCK,
            if a.preview_on.get() {
                "SHOW OFF ALERT"
            } else {
                "SHOW ON ALERT"
            },
            r(693, 225, 155, 33),
            2,
        );
        self.text(
            "Your keyboard state stays unchanged.",
            0,
            FAINT,
            r(599, 269, 343, 24),
            DT_CENTER,
        );
        self.text("Other indicators", 2, WHITE, r(589, 346, 265, 31), DT_LEFT);
        self.btn(
            INDICATORS,
            if cfg.indicators { "ON" } else { "OFF" },
            r(875, 346, 80, 30),
            if cfg.indicators { 1 } else { 2 },
        );
        self.text(
            "Show the active profile, DPI, battery checks",
            0,
            FAINT,
            r(589, 388, 366, 24),
            DT_LEFT,
        );
        self.text(
            "and default microphone status.",
            0,
            FAINT,
            r(589, 411, 366, 24),
            DT_LEFT,
        );
        drop(cfg);
        self.footer();
    }
}
