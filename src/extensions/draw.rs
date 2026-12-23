use super::super::{App, Command};
use super::*;
const fn rgb(c: u32) -> u32 {
    (c & 255) << 16 | (c & 0xff00) | (c >> 16)
}
const BG: u32 = rgb(0x101821);
const SIDE: u32 = rgb(0x0c131c);
const PANEL: u32 = rgb(0x192531);
const HOVER: u32 = rgb(0x283847);
const FAINT: u32 = rgb(0xa7bbca);
const GRAY: u32 = rgb(0xa7bbca);
const MINT: u32 = rgb(0x44ead2);
const ACTIVE: u32 = rgb(0x163d41);
const WARNING: u32 = rgb(0xffbf78);
const WHITE: u32 = 0xffffff;

pub(super) struct Theme {
    scale: f64,
    fonts: [HFONT; 5],
}
impl Theme {
    pub(super) unsafe fn new(scale: f64) -> Self {
        let fonts = [(12, 400), (14, 400), (14, 600), (18, 600), (25, 700)].map(|(sz, wt)| {
            CreateFontW(
                -((sz as f64 * scale).round() as i32),
                0,
                0,
                0,
                wt,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                w!("Segoe UI"),
            )
        });
        Self { scale, fonts }
    }
    pub(super) fn px(&self, n: i32) -> i32 {
        (self.scale * n as f64).round() as i32
    }
    pub(super) fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + w),
            bottom: self.px(y + h),
        }
    }
}
impl Drop for Theme {
    fn drop(&mut self) {
        for f in self.fonts {
            unsafe {
                DeleteObject(f);
            }
        }
    }
}
struct Canvas<'a> {
    dc: HDC,
    theme: &'a Theme,
}
impl Canvas<'_> {
    unsafe fn fill(&self, r: RECT, color: u32) {
        let b = CreateSolidBrush(color);
        FillRect(self.dc, &r, b);
        DeleteObject(b);
    }
    unsafe fn rounded(&self, r: RECT, radius: i32, color: u32) {
        let b = CreateSolidBrush(color);
        let old = SelectObject(self.dc, b);
        let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        let d = self.theme.px(radius * 2);
        RoundRect(self.dc, r.left, r.top, r.right, r.bottom, d, d);
        SelectObject(self.dc, pen);
        SelectObject(self.dc, old);
        DeleteObject(b);
    }
    unsafe fn label(&self, text: &str, mut r: RECT, font: usize, color: u32, align: u32) {
        let old = SelectObject(self.dc, self.theme.fonts[font]);
        SetTextColor(self.dc, color);
        SetBkMode(self.dc, TRANSPARENT as i32);
        DrawTextW(
            self.dc,
            wide(text).as_ptr(),
            -1,
            &mut r,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | align,
        );
        SelectObject(self.dc, old);
    }
}
impl Library {
    pub(super) unsafe fn paint(&self, dc: HDC) {
        let c = Canvas {
            dc,
            theme: &self.theme,
        };
        let r = |x, y, w, h| self.theme.rect(x, y, w, h);
        let entry = self.shown();
        let imported = self.selected.get() == IMPORTED;
        let current = self.selected.get() == CURRENT;
        c.fill(r(0, 0, W, H), BG);
        c.fill(r(0, 0, 236, H), SIDE);
        c.fill(r(0, 548, W, 1), PANEL);
        c.label("Action packs", r(24, 14, 198, 38), 3, WHITE, DT_LEFT);
        c.label(
            "INCLUDED WITH SIDEKEY",
            r(24, 52, 199, 24),
            0,
            FAINT,
            DT_LEFT,
        );
        c.label("LOCAL", r(24, LOCAL_LABEL, 193, 21), 0, FAINT, DT_LEFT);
        c.label(entry.title, r(260, 14, 440, 41), 4, WHITE, DT_LEFT);
        let origin = if imported {
            "Imported JSON"
        } else if current {
            "Current draft"
        } else {
            "SideKey preset"
        };
        c.rounded(
            r(798, 22, 135, 29),
            14,
            if imported { PANEL } else { ACTIVE },
        );
        c.label(
            origin,
            r(798, 22, 135, 29),
            0,
            if imported { WARNING } else { MINT },
            DT_CENTER,
        );
        c.label(entry.summary, r(260, 56, 671, 31), 1, FAINT, DT_LEFT);
        c.rounded(r(259, 99, 674, 61), 9, PANEL);
        c.label("Destination", r(273, 105, 124, 48), 2, FAINT, DT_LEFT);
        c.label(
            &self.destination_label(false),
            r(389, 105, 366, 48),
            2,
            if self.destination.borrow().is_some() {
                WHITE
            } else {
                WARNING
            },
            DT_LEFT,
        );
        c.label("INPUT", r(310, 171, 137, 23), 0, FAINT, DT_LEFT);
        c.label("CURRENT", r(456, 171, 165, 23), 0, FAINT, DT_LEFT);
        c.label("PROPOSED ACTION", r(668, 171, 247, 23), 0, FAINT, DT_LEFT);
        let n = self.filtered().mouse.iter().flatten().count();
        let summary = if n == 0 {
            if current && entry.pack.mouse.iter().all(Option::is_none) {
                "No supported commands in this profile. Smart Actions and typed text are excluded."
                    .into()
            } else {
                "Select at least one assignment to add or export.".into()
            }
        } else if self.destination.borrow().is_none() {
            format!(
                "Choose {} for this draft. Selecting an app does not open it.",
                entry.pack.app.exe()
            )
        } else if n == 1 {
            "1 assignment checked. Unchecked inputs keep their current actions.".into()
        } else {
            format!("{n} assignments checked. Unchecked inputs keep their current actions.")
        };
        c.label(
            &summary,
            r(260, 476, 672, 26),
            1,
            if n == 0 { WARNING } else { WHITE },
            DT_LEFT,
        );
        let note = if entry
            .pack
            .mouse
            .iter()
            .flatten()
            .any(|c| matches!(c, Command::OpenCodex | Command::OpenChatGPT))
        {
            "These buttons can open an app or website. Adding a draft never opens either."
        } else if entry.pack.app == App::ChatDesktop {
            "Both control packs use the same desktop profile. Select individual rows to mix their shortcuts."
        } else {
            "Local shortcuts only. Logitech plug-ins require Logi Plugin Service."
        };
        c.label(note, r(260, 505, 669, 24), 0, FAINT, DT_LEFT);
        c.label(
            "Save in SideKey to activate",
            r(438, 564, 207, 36),
            0,
            FAINT,
            DT_CENTER,
        );
    }
    pub(super) unsafe fn draw(&self, d: &DRAWITEMSTRUCT) {
        let c = Canvas {
            dc: d.hDC,
            theme: &self.theme,
        };
        let id = d.CtlID as usize;
        let rect = d.rcItem;
        let r = |x, y, w, h| self.theme.rect(x, y, w, h);
        let pressed = d.itemState & ODS_SELECTED != 0;
        let disabled = d.itemState & ODS_DISABLED != 0;
        if (PRESET..=PRESET + IMPORTED).contains(&id) {
            let i = id - PRESET;
            let chosen = i == self.selected.get();
            c.fill(rect, SIDE);
            if chosen || pressed {
                c.rounded(rect, 7, if chosen { ACTIVE } else { HOVER });
            }
            c.label(
                self.entry(i).title,
                r(12, 0, 188, LIST_HEIGHT),
                if chosen { 2 } else { 1 },
                if chosen { MINT } else { WHITE },
                DT_LEFT,
            );
        } else if (SLOT..SLOT + 5).contains(&id) {
            let i = id - SLOT;
            let enabled = self.enabled.get()[i];
            let entry = self.shown();
            let option = entry.pack.mouse[i];
            let fg = if disabled { GRAY } else { WHITE };
            c.fill(rect, BG);
            c.rounded(
                rect,
                7,
                if pressed {
                    HOVER
                } else if enabled {
                    rgb(0x252f30)
                } else {
                    SIDE
                },
            );
            c.rounded(r(14, 15, 20, 20), 5, if enabled { MINT } else { HOVER });
            if enabled {
                c.label("✓", r(14, 14, 20, 21), 2, BG, DT_CENTER);
            } else if !disabled {
                c.rounded(r(16, 17, 16, 16), 4, SIDE);
            }
            c.label(INPUTS[i], r(51, 0, 138, 49), 2, fg, DT_LEFT);
            c.label(&self.previous(i), r(197, 0, 166, 49), 1, FAINT, DT_LEFT);
            if let Some(command) = option {
                c.label(
                    "→",
                    r(364, 0, 36, 49),
                    3,
                    if enabled { MINT } else { GRAY },
                    DT_CENTER,
                );
                c.label(
                    command.spec().0,
                    r(409, 2, 249, 24),
                    2,
                    if enabled { MINT } else { GRAY },
                    DT_LEFT,
                );
                c.label(&command.shortcut(), r(409, 24, 249, 21), 0, FAINT, DT_LEFT);
            } else {
                c.label("Keep current action", r(409, 0, 254, 49), 1, GRAY, DT_LEFT);
            }
        } else {
            let label = match id {
                APPLY => "Add to draft",
                IMPORT => "Import JSON…",
                EXPORT => "Export checked…",
                PROFILE => "Choose profile…",
                _ => "Cancel",
            };
            let background = match id {
                IMPORT => SIDE,
                PROFILE => PANEL,
                _ => BG,
            };
            let primary = id == APPLY && !disabled;
            let bg = if disabled {
                SIDE
            } else if primary {
                if pressed {
                    rgb(0x73ffed)
                } else {
                    MINT
                }
            } else if pressed {
                HOVER
            } else if id == PROFILE {
                BG
            } else {
                PANEL
            };
            c.fill(rect, background);
            c.rounded(rect, if primary { 18 } else { 8 }, bg);
            c.label(
                label,
                rect,
                2,
                if disabled {
                    GRAY
                } else if primary {
                    BG
                } else {
                    WHITE
                },
                DT_CENTER,
            );
        }
        if d.itemState & ODS_FOCUS != 0 && d.itemState & ODS_NOFOCUSRECT == 0 {
            DrawFocusRect(c.dc, &rect);
        }
    }
}
