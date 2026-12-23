use super::*;
use crate::ui::notices::{
    next_preview, Appearance, ANIMATE, LONGER, OPACITY_DOWN, OPACITY_UP, POSITION, POSITIONS,
    PRESENTATION, RESET_STYLE, SHORTER, SIZE_DOWN, SIZE_UP,
};

impl Canvas<'_> {
    unsafe fn alert_step(
        &self,
        style: Appearance,
        label: &str,
        y: i32,
        value: &str,
        ids: [u32; 2],
    ) {
        let r = |x, y, w, h| self.rect(x, y, w, h);
        self.text(label, 2, WHITE, r(536, y, 188, 32), DT_LEFT);
        self.round(r(758, y, 210, 32), 8, BLACK);
        self.text(value, 2, MINT, r(797, y, 132, 32), DT_CENTER);
        for (i, id) in ids.into_iter().enumerate() {
            let enabled = style.adjusted(id) != style;
            let x = if i == 0 { 758 } else { 932 };
            self.btn(if enabled { id } else { 0 }, "", r(x, y, 36, 32), 2);
            let d = if i == 0 { -3 } else { 3 };
            self.stroke(
                &[
                    (x + 18 - d, y + 10),
                    (x + 18 + d, y + 16),
                    (x + 18 - d, y + 22),
                ],
                if enabled { WHITE } else { MID },
                2,
            );
        }
    }

    pub(super) unsafe fn notices(&self) {
        let a = self.app;
        let r = |x, y, w, h| self.rect(x, y, w, h);
        let switch = |id, x, y, on| {
            self.btn(id, if on { "ON" } else { "OFF" }, r(x, y, 84, 32), 2);
        };
        let cfg = a.edit.borrow();
        let style = cfg.appearance.bounded();
        let preview_key = a.indicator.preview_key.get();
        let inline = style.presentation || a.saved.borrow().appearance.presentation;
        if a.paused.get() {
            self.text(
                "Live alerts are paused with your shortcuts.",
                0,
                FAINT,
                r(456, 13, 368, 34),
                DT_RIGHT,
            );
            self.btn(
                PAUSE,
                if a.resume_pending.get() {
                    "Cancel resume"
                } else {
                    "Resume"
                },
                r(840, 13, 148, 34),
                2,
            );
        }

        self.surface(r(24, 76, 472, 410), 12, ROW_BG, PANEL);
        self.text(
            "Lock keys and battery",
            5,
            WHITE,
            r(44, 86, 332, 32),
            DT_LEFT,
        );
        switch(NOTICES, 392, 86, cfg.notifications);
        self.text(
            if inline {
                "Previews stay here during presentation mode."
            } else {
                "Preview an alert without changing your keyboard."
            },
            0,
            FAINT,
            r(44, 116, 432, 22),
            DT_LEFT,
        );
        for (i, name) in ["Caps Lock", "Num Lock", "Scroll Lock"]
            .into_iter()
            .enumerate()
        {
            let y = 144 + 47 * i as i32;
            self.fill(r(44, y, 432, 1), PANEL);
            self.text(name, 2, WHITE, r(44, y + 8, 168, 32), DT_LEFT);
            self.btn(
                PREVIEW_LOCK + i as u32,
                if next_preview(preview_key, a.preview_on.get(), i) {
                    "Preview on"
                } else {
                    "Preview off"
                },
                r(239, y + 8, 124, 32),
                2,
            );
            switch(
                LOCK_CAPS + i as u32,
                392,
                y + 8,
                cfg.notifications && cfg.alerts.locks[i],
            );
        }
        for (id, title, detail, y, on) in [
            (
                LOW_BATTERY,
                "Low battery",
                "Windows warns once at 15% or below.",
                285,
                cfg.notifications && cfg.alerts.low_battery,
            ),
            (
                INDICATORS,
                "Other indicators",
                "Profile, DPI, battery checks and microphone.",
                349,
                cfg.indicators,
            ),
            (
                PRESENTATION,
                "Presentation mode",
                "Hide alerts while keeping shortcuts active.",
                413,
                style.presentation,
            ),
        ] {
            self.fill(r(44, y, 432, 1), PANEL);
            self.text(
                title,
                2,
                if id == PRESENTATION && on {
                    AMBER
                } else {
                    WHITE
                },
                r(44, y + 8, 338, 24),
                DT_LEFT,
            );
            self.text(detail, 0, FAINT, r(44, y + 31, 338, 22), DT_LEFT);
            switch(id, 392, y + 16, on);
        }

        self.surface(r(516, 76, 472, 410), 12, ROW_BG, PANEL);
        self.text("On screen preview", 5, WHITE, r(536, 86, 285, 32), DT_LEFT);
        self.btn(RESET_STYLE, "Reset style", r(844, 86, 124, 32), 0);
        let sample = r(536, 126, 432, 112);
        self.round(sample, 9, BLACK);
        indicator::draw_sample(self.dc, sample, preview_key, a.preview_on.get(), style);

        self.text("Position", 2, WHITE, r(536, 249, 188, 32), DT_LEFT);
        self.btn(POSITION, "", r(758, 249, 210, 32), 2);
        self.surface(r(771, 255, 28, 20), 4, BLACK, FAINT);
        let x = 774 + i32::from(style.position % 3) * 8;
        let y = 258 + i32::from(style.position / 3) * 5;
        self.round(r(x, y, 6, 4), 2, MINT);
        self.text(
            POSITIONS[style.position as usize],
            2,
            WHITE,
            r(801, 249, 136, 32),
            DT_CENTER,
        );
        self.stroke(&[(941, 263), (946, 268), (951, 263)], WHITE, 2);
        self.alert_step(
            style,
            "Size",
            289,
            &format!("{}%", style.size),
            [SIZE_DOWN, SIZE_UP],
        );
        self.alert_step(
            style,
            "Opacity",
            329,
            &format!("{}%", style.opacity),
            [OPACITY_DOWN, OPACITY_UP],
        );
        let duration = if style.duration_ms == 0 {
            "Automatic".to_string()
        } else {
            format!("{:.1} s", f32::from(style.duration_ms) / 1000.)
        };
        self.alert_step(style, "Duration", 369, &duration, [SHORTER, LONGER]);
        self.fill(r(536, 413, 432, 1), PANEL);
        self.text("Animate alerts", 2, WHITE, r(536, 421, 330, 24), DT_LEFT);
        self.text(
            "Follows Windows animation settings.",
            0,
            FAINT,
            r(536, 444, 330, 22),
            DT_LEFT,
        );
        switch(ANIMATE, 884, 429, style.animate);
        drop(cfg);
        self.footer();
    }
}
