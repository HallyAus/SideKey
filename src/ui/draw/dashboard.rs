use super::*;
use crate::battery_history::Trend;

impl Canvas<'_> {
    unsafe fn level_card(&self, i: usize, trend: Option<&Trend>, failed: bool) {
        let a = self.app;
        let x = 24;
        let y = 76 + 142 * i as i32;
        let r = |u, v, w, h| self.rect(x + u, y + v, w, h);
        let name = if i == 0 { a.mouse_name() } else { a.key_name() };
        let level = a.batteries.get()[i];
        let colour = if level.is_some_and(|v| v <= 15) {
            AMBER
        } else {
            MINT
        };
        self.surface(r(0, 0, 465, 130), 12, ROW_BG, PANEL);
        self.glyph(
            if i == 0 { MOUSE } else { KEYS },
            x + 18,
            y + 13,
            colour,
            ROW_BG,
        );
        self.text(name, 2, WHITE, r(51, 11, 224, 25), DT_LEFT);
        let label = level
            .map(|v| {
                if a.link.get() == battery::Link::Busy {
                    format!("Last {v}%")
                } else {
                    format!("{v}%")
                }
            })
            .unwrap_or_else(|| {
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
            r(281, 9, 164, 29),
            DT_RIGHT,
        );
        self.round(r(20, 46, 425, 7), 4, BLACK);
        if let Some(v) = level.filter(|&v| v > 0) {
            self.round(r(20, 46, 425 * i32::from(v) / 100, 7), 4, colour);
        }
        let recording = a.saved.borrow().battery_history;
        let note = if !recording {
            "History is off".into()
        } else if failed {
            "History file unavailable".into()
        } else if let Some(t) = trend {
            if level.is_some()
                && a.link.get() != battery::Link::Busy
                && t.days_left.is_some()
                && t.drain_per_day.is_some()
            {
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
            _ => "Stored on this PC when enabled".into(),
        };
        self.text(&detail, 0, FAINT, r(20, 86, 215, 21), DT_LEFT);
        if let Some(t) = trend.filter(|v| recording && v.points.len() >= 2) {
            let first = t.points[0].at;
            for grid in [66, 88, 110] {
                self.fill(r(267, grid, 178, 1), MID);
            }
            let span = t.points.last().unwrap().at.saturating_sub(first).max(1);
            let points: Vec<_> = t
                .points
                .iter()
                .map(|p| {
                    (
                        x + 267 + ((p.at - first) * 178 / span) as i32,
                        y + 110 - i32::from(p.level) * 44 / 100,
                    )
                })
                .collect();
            self.stroke(&points, colour, 2);
            if let Some(&(u, v)) = points.last() {
                self.round(self.rect(u - 3, v - 3, 7, 7), 4, colour);
            }
        }
    }

    pub(super) unsafe fn dashboard(&self) {
        let a = self.app;
        let r = |x, y, w, h| self.rect(x, y, w, h);
        if let Some(checked) = a.battery_time.get() {
            self.text(
                &format!(
                    "Last check   {:02}/{:02}   {:02}:{:02}",
                    checked.wDay, checked.wMonth, checked.wHour, checked.wMinute
                ),
                1,
                FAINT,
                r(493, 15, 341, 31),
                DT_RIGHT,
            );
        }
        let busy = a.insights.busy.get() || a.reading.get();
        self.btn(
            if busy { 0 } else { STATS_REFRESH },
            if busy { "Checking…" } else { "Refresh" },
            r(851, 13, 137, 34),
            2,
        );
        let history = a.insights.history.lock().ok();
        let data = history.as_deref().and_then(|h| h.as_ref());
        for i in 0..2 {
            let trend = data.and_then(|d| d.as_ref().ok()).map(|t| &t[i]);
            self.level_card(i, trend, matches!(data, Some(Err(()))));
        }
        drop(history);
        self.surface(r(24, 360, 465, 126), 12, ROW_BG, PANEL);
        self.surface(r(505, 76, 483, 410), 12, ROW_BG, PANEL);
        self.text(
            "SIDEKEY.EXE    ·    LAST 30 DAYS",
            4,
            MINT,
            r(44, 376, 421, 22),
            DT_LEFT,
        );
        let usage = a.insights.traffic.lock().ok().and_then(|u| *u);
        let (sent, received) = insights::summary(usage, a.insights.busy.get());
        self.text(&sent, 5, WHITE, r(44, 403, 421, 30), DT_LEFT);
        self.text(&received, 0, FAINT, r(44, 441, 421, 22), DT_LEFT);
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
                "On screen indicators",
                cfg.indicators,
                "Show profile changes, battery levels and microphone status.",
                "Meeting apps can use separate mute controls.",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 82 + 94 * i as i32;
            self.text(title, 5, WHITE, r(525, y, 325, 31), DT_LEFT);
            self.btn(
                id,
                if on { "ON" } else { "OFF" },
                r(887, y, 81, 30),
                if on { 1 } else { 2 },
            );
            self.text(first, 0, FAINT, r(525, y + 34, 443, 22), DT_LEFT);
            self.text(last, 0, FAINT, r(525, y + 55, 443, 22), DT_LEFT);
            self.fill(r(525, y + 86, 443, 1), PANEL);
        }
        drop(cfg);
        self.text(
            "Network usage in Windows",
            2,
            WHITE,
            r(525, 376, 440, 24),
            DT_LEFT,
        );
        self.text(
            "SideKey reads network totals when you open or refresh this page.",
            0,
            FAINT,
            r(525, 404, 443, 21),
            DT_LEFT,
        );
        self.text(
            "Windows counts OneDrive transfers and browser traffic",
            0,
            FAINT,
            r(525, 425, 443, 21),
            DT_LEFT,
        );
        self.text(
            "separately. SideKey does not capture packets.",
            0,
            FAINT,
            r(525, 446, 443, 21),
            DT_LEFT,
        );
        self.footer();
    }
}
