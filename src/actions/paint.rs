use super::*;
use std::f64::consts::{FRAC_PI_4, FRAC_PI_8, TAU};

pub(super) const fn rgb(c: u32) -> u32 {
    (c & 255) << 16 | (c & 0xff00) | (c >> 16)
}
pub(super) const BG: u32 = rgb(0x101821);
pub(super) const SIDEBAR: u32 = rgb(0x0c131c);
pub(super) const PANEL: u32 = rgb(0x192531);
pub(super) const SOFT: u32 = rgb(0x283847);
pub(super) const FAINT: u32 = rgb(0xa7bbca);
pub(super) const WHITE: u32 = 0xffffff;
pub(super) const MINT: u32 = rgb(0x44ead2);
pub(super) const ACTIVE: u32 = rgb(0x163d41);
pub(super) const WARNING: u32 = rgb(0xffbf78);
const INNER: f64 = 0.35;

pub(super) fn sector(x: f64, y: f64) -> Option<usize> {
    let d = x.hypot(y);
    if !(INNER..=1.).contains(&d) {
        return None;
    }
    let angle = (x.atan2(-y) + FRAC_PI_8).rem_euclid(TAU);
    Some(((angle / FRAC_PI_4) as usize) % COUNT)
}
pub(super) struct Theme {
    pub scale: f64,
    fonts: [HFONT; 6],
    pub bg: HBRUSH,
}
impl Theme {
    pub unsafe fn new(scale: f64) -> Self {
        let fonts = [
            (12, 400),
            (14, 400),
            (14, 600),
            (19, 600),
            (24, 700),
            (12, 600),
        ]
        .map(|(height, weight)| {
            CreateFontW(
                -((height as f64 * scale).round() as i32),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                w!("Segoe UI"),
            )
        });
        Self {
            scale,
            fonts,
            bg: CreateSolidBrush(PANEL),
        }
    }
    pub fn px(&self, n: i32) -> i32 {
        (n as f64 * self.scale).round() as i32
    }
    pub fn logical(&self, n: i32) -> i32 {
        (n as f64 / self.scale).round() as i32
    }
    pub fn font(&self) -> usize {
        self.fonts[1] as usize
    }
    pub fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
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
        unsafe {
            for f in self.fonts {
                DeleteObject(f);
            }
            DeleteObject(self.bg);
        }
    }
}

pub(super) struct Surface<'a> {
    pub dc: HDC,
    pub theme: &'a Theme,
}
impl Surface<'_> {
    pub fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        self.theme.rect(x, y, w, h)
    }
    pub unsafe fn fill(&self, r: RECT, color: u32) {
        let b = CreateSolidBrush(color);
        FillRect(self.dc, &r, b);
        DeleteObject(b);
    }
    unsafe fn solid(&self, color: u32, draw: impl FnOnce()) {
        let b = CreateSolidBrush(color);
        let old = SelectObject(self.dc, b);
        let p = SelectObject(self.dc, GetStockObject(NULL_PEN));
        draw();
        SelectObject(self.dc, p);
        SelectObject(self.dc, old);
        DeleteObject(b);
    }
    pub unsafe fn round(&self, r: RECT, radius: i32, color: u32) {
        self.solid(color, || {
            let d = self.theme.px(radius * 2);
            RoundRect(self.dc, r.left, r.top, r.right, r.bottom, d, d);
        })
    }
    pub unsafe fn label(&self, s: &str, mut r: RECT, font: usize, color: u32, align: u32) {
        let f = SelectObject(self.dc, self.theme.fonts[font]);
        SetBkMode(self.dc, TRANSPARENT as i32);
        SetTextColor(self.dc, color);
        DrawTextW(
            self.dc,
            wide(s).as_ptr(),
            -1,
            &mut r,
            DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | DT_VCENTER | align,
        );
        SelectObject(self.dc, f);
    }
    unsafe fn fit(&self, caption: &str, width: i32) -> usize {
        let label = wide(caption);
        let old = SelectObject(self.dc, self.theme.fonts[2]);
        let mut measured = SIZE::default();
        GetTextExtentPoint32W(
            self.dc,
            label.as_ptr(),
            (label.len() - 1) as i32,
            &mut measured,
        );
        SelectObject(self.dc, old);
        if measured.cx > self.theme.px(width) {
            5
        } else {
            2
        }
    }
    pub unsafe fn ring(
        &self,
        cfg: &Actions,
        center: (i32, i32),
        radius: i32,
        selected: Option<usize>,
        preview: bool,
    ) {
        let (cx, cy) = center;
        let r = self.rect(cx - radius, cy - radius, 2 * radius, 2 * radius);
        self.solid(rgb(0x111113), || {
            Ellipse(self.dc, r.left, r.top, r.right, r.bottom);
        });
        let coords = |angle: f64, dist: f64| {
            let d = dist * radius as f64;
            (
                cx + (d * angle.sin()).round() as i32,
                cy - (d * angle.cos()).round() as i32,
            )
        };
        for (i, &binding) in cfg.ring.iter().enumerate() {
            let angle = i as f64 * FRAC_PI_4;
            let over = Some(i) == selected;
            let (bg, fg, sub) = if over {
                (MINT, BG, ACTIVE)
            } else if binding.action == 0 {
                (SIDEBAR, FAINT, FAINT)
            } else {
                (PANEL, WHITE, FAINT)
            };
            let mut points = [POINT::default(); 82];
            for (k, pt) in points.iter_mut().enumerate() {
                let (t, dist) = if k < 41 {
                    (k, 0.982)
                } else {
                    (81 - k, INNER + 0.025)
                };
                let a = angle + (t as f64 / 20. - 1.) * (FRAC_PI_8 - 0.012 / dist);
                let d = dist * radius as f64;
                *pt = POINT {
                    x: ((cx as f64 + d * a.sin()) * self.theme.scale).round() as i32,
                    y: ((cy as f64 - d * a.cos()) * self.theme.scale).round() as i32,
                };
            }
            self.solid(bg, || {
                Polygon(self.dc, points.as_ptr(), points.len() as i32);
            });
            let (x, y) = coords(angle, 0.69);
            let width = radius
                * match i {
                    0 | 4 => 49,
                    2 | 6 => 54,
                    _ => 56,
                }
                / 100;
            let caption = cfg.title(binding);
            let detail = if let Some(j) = routine_index(binding.action) {
                format!("Smart {}", j + 1)
            } else if binding.action == CUSTOM {
                "Shortcut".into()
            } else {
                ACTIONS
                    .get(binding.action as usize)
                    .map(|row| row.1)
                    .unwrap_or("")
                    .into()
            };
            let y1 = if detail.is_empty() { y - 12 } else { y - 20 };
            self.label(
                &caption,
                self.rect(x - width / 2, y1, width, 24),
                self.fit(&caption, width - 2),
                fg,
                DT_CENTER,
            );
            if !detail.is_empty() {
                self.label(
                    &detail,
                    self.rect(x - width / 2, y + 2, width, 20),
                    0,
                    sub,
                    DT_CENTER,
                );
            }
        }
        let caption = selected
            .map(|i| {
                if preview {
                    CAPTIONS[i].to_string()
                } else {
                    cfg.title(cfg.ring[i])
                }
            })
            .unwrap_or_else(|| "Actions Ring".into());
        let help = if preview {
            "Choose a slot"
        } else {
            "Click to close"
        };
        self.label(
            &caption,
            self.rect(cx - 57, cy - 24, 114, 25),
            self.fit(&caption, 112),
            MINT,
            DT_CENTER,
        );
        self.label(
            help,
            self.rect(cx - 56, cy + 2, 112, 21),
            0,
            FAINT,
            DT_CENTER,
        );
    }
}

pub(super) unsafe fn repaint(h: HWND, theme: &Theme, draw: impl FnOnce(&Surface<'_>)) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(h, &mut ps);
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, r.right, r.bottom);
    if mem.is_null() || bmp.is_null() {
        draw(&Surface { dc, theme });
    } else {
        let old = SelectObject(mem, bmp);
        draw(&Surface { dc: mem, theme });
        BitBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
    }
    if !bmp.is_null() {
        DeleteObject(bmp);
    }
    if !mem.is_null() {
        DeleteDC(mem);
    }
    EndPaint(h, &ps);
}
