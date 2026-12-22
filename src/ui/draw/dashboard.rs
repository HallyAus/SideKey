use super::*;
use crate::battery_history::Trend;

impl Canvas<'_> {
    unsafe fn level_card(&self, i: usize, trend: Option<&Trend>, failed: bool) {
        let a = self.app;
        let x = 55;
        let y = 80 + 139 * i as i32;
        let r = |u, v, w, h| self.rect(x + u, y + v, w, h);
        let name = if i == 0 { a.mouse_name() } else { a.key_name() };
        let level = a.batteries.get()[i];
        let colour = if level.is_some_and(|v| v <= 15) {
            rgb(0xffb76a)
        } else {
            MINT
        };
        self.round(r(0, 0, 421, 126), 12, BLACK);
        self.text(name, 2, WHITE, r(20, 11, 230, 25), DT_LEFT);
        let label = level.map(|v| format!("{v}%")).unwrap_or_else(|| {
            if a.reading.get() {
                "Checking…".into()
            } else {
                "Unavailable".into()
            }
        });
        self.text(
            &label,
            5,
            if level.is_some() { colour } else { FAINT },
            r(256, 9, 145, 29),
            DT_RIGHT,
        );
        if let Some(v) = level {
            self.round(r(20, 44, 381, 5), 3, PANEL);
            if v > 0 {
                self.round(r(20, 44, 381 * i32::from(v) / 100, 5), 3, colour);
            }
        }
        let recording = a.saved.borrow().battery_history;
        let note = if !recording {
            "History is off".into()
        } else if failed {
            "History file unavailable".into()
        } else if let Some(t) = trend {
            if level.is_some() && t.days_left.is_some() && t.drain_per_day.is_some() {
                let days = t.days_left.unwrap_or_default();
                if days < 1. {
                    "Under a day left".into()
                } else {
                    format!("About {days:.0} days left")
                }
            } else {
                "Learning discharge rate".into()
            }
        } else {
            "Waiting for a reading".into()
        };
        self.text(&note, 4, WHITE, r(20, 66, 208, 20), DT_LEFT);
        let detail = match trend.filter(|_| recording) {
            Some(t) if !t.points.is_empty() => match t.drain_per_day {
                Some(d) => format!("{d:.1} points per day"),
                None => t.change.map_or_else(
                    || "First reading saved".to_string(),
                    |v| format!("Net change   {v:+} points"),
                ),
            },
            _ => "Local battery readings".into(),
        };
        self.text(&detail, 0, FAINT, r(20, 86, 215, 21), DT_LEFT);
        if let Some(t) = trend.filter(|v| recording && v.points.len() >= 2) {
            let first = t.points[0].at;
            let span = t.points.last().unwrap().at.saturating_sub(first).max(1);
            let points: Vec<_> = t
                .points
                .iter()
                .map(|p| {
                    (
                        x + 243 + ((p.at - first) * 155 / span) as i32,
                        y + 106 - i32::from(p.level) * 43 / 100,
                    )
                })
                .collect();
            self.stroke(&[(x + 243, y + 108), (x + 398, y + 108)], PANEL, 1);
            self.stroke(&points, colour, 2);
        }
    }

    pub(super) unsafe fn dashboard(&self) {
        let a = self.app;
        let r = |x, y, w, h| self.rect(x, y, w, h);
        self.text(a.tray_state(), 2, MINT, r(493, 15, 308, 31), DT_RIGHT);
        let busy = a.insights.busy.get() || a.reading.get();
        self.btn(
            if busy { 0 } else { STATS_REFRESH },
            if busy {
                "CHECKING…"
            } else {
                "↻    REFRESH"
            },
            r(821, 14, 137, 33),
            2,
        );
        let history = a.insights.history.lock().ok();
        let data = history.as_deref().and_then(|h| h.as_ref());
        for i in 0..2 {
            let trend = data.and_then(|d| d.as_ref().ok()).map(|t| &t[i]);
            self.level_card(i, trend, matches!(data, Some(Err(()))));
        }
        drop(history);
        self.round(r(55, 358, 421, 116), 12, ROW_BG);
        self.text(
            "SIDEKEY.EXE    /    LAST 30 DAYS",
            4,
            MINT,
            r(75, 370, 383, 22),
            DT_LEFT,
        );
        let usage = a.insights.traffic.lock().ok().and_then(|u| *u);
        let (sent, received) = insights::summary(usage, a.insights.busy.get());
        self.text(&sent, 5, WHITE, r(75, 395, 383, 30), DT_LEFT);
        self.text(&received, 0, FAINT, r(75, 431, 383, 22), DT_LEFT);
        let cfg = a.edit.borrow();
        for (i, (id, title, on, first, last)) in [
            (
                HISTORY,
                "Battery history",
                cfg.battery_history,
                "Keep up to 60 days of levels and times on this PC.",
                "Estimates need at least a day of discharge data.",
            ),
            (
                PRECISION,
                "Precision hold",
                cfg.precision,
                "Hold Ctrl + Alt + P to lower DPI for up to 30 seconds.",
                "Release to restore your previous speed.",
            ),
            (
                INDICATORS,
                "On-screen indicators",
                cfg.indicators,
                "Show profile changes, battery checks and default mic",
                "status. Meeting apps can have separate mute controls.",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 82 + 94 * i as i32;
            self.text(title, 5, WHITE, r(515, y, 325, 31), DT_LEFT);
            self.btn(
                id,
                if on { "ON" } else { "OFF" },
                r(876, y, 81, 30),
                if on { 1 } else { 2 },
            );
            self.text(first, 0, FAINT, r(515, y + 34, 443, 22), DT_LEFT);
            self.text(last, 0, FAINT, r(515, y + 55, 443, 22), DT_LEFT);
            self.fill(r(515, y + 86, 443, 1), PANEL);
        }
        drop(cfg);
        self.text(
            "What Windows counts",
            2,
            WHITE,
            r(515, 376, 440, 24),
            DT_LEFT,
        );
        self.text(
            "SideKey reads local network totals when you open this",
            0,
            FAINT,
            r(515, 404, 443, 21),
            DT_LEFT,
        );
        self.text(
            "page or refresh it. Windows counts OneDrive transfers",
            0,
            FAINT,
            r(515, 425, 443, 21),
            DT_LEFT,
        );
        self.text(
            "and browser traffic separately. No packets are captured.",
            0,
            FAINT,
            r(515, 446, 443, 21),
            DT_LEFT,
        );
        self.footer();
    }
}
