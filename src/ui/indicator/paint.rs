use super::*;

// Colours are stored as RGB for the top-down BGRA bitmap.
const PANEL: u32 = 0x192531;
const EDGE: u32 = 0x415568;
const MINT: u32 = 0x44ead2;
const LABEL: u32 = 0xeff5fa;
const QUIET: u32 = 0xb6c8d7;
const GRAY: u32 = 0x2b3a48;
const INK: u32 = 0x092c28;
const HALO: i32 = 8;
const ROW_HEIGHT: i32 = 46;
const BLEND: BLENDFUNCTION = BLENDFUNCTION {
    BlendOp: AC_SRC_OVER as u8,
    BlendFlags: 0,
    SourceConstantAlpha: 255,
    AlphaFormat: AC_SRC_ALPHA as u8,
};

fn mix(a: u32, b: u32, amount: f32) -> u32 {
    let k = (amount.clamp(0., 1.) * 256.) as u32;
    let channel = |mask: u32| (((a & mask) * (256 - k) + (b & mask) * k) >> 8) & mask;
    channel(0xff00ff) | channel(0x00ff00)
}

fn rounded(x: f32, y: f32, half_width: f32, half_height: f32, radius: f32) -> f32 {
    let a = x.abs() - half_width + radius;
    let b = y.abs() - half_height + radius;
    let corner = a.max(0.).powi(2) + b.max(0.).powi(2);
    corner.sqrt() + a.max(b).min(0.) - radius
}

// Line paths for Caps Lock, the number sign and Scroll Lock. No icon-font
// dependency or missing glyphs on systems with restricted font sets.
fn glyph(id: usize, x: f32, y: f32) -> f32 {
    let lines: &[(i8, i8, i8, i8)] = match id {
        0 => &[
            (-8, 0, 0, -8),
            (0, -8, 8, 0),
            (8, 0, 4, 0),
            (4, 0, 4, 4),
            (4, 4, -4, 4),
            (-4, 4, -4, 0),
            (-4, 0, -8, 0),
            (-4, 8, 4, 8),
        ],
        1 => &[
            (-2, -8, -5, 8),
            (5, -8, 2, 8),
            (-7, -3, 8, -3),
            (-8, 3, 7, 3),
        ],
        _ => &[(-7, -8, 7, -8), (0, -4, 0, 7), (-6, 1, 0, 7), (0, 7, 6, 1)],
    };
    let mut distance = f32::MAX;
    for &(ax, ay, bx, by) in lines {
        let (dx, dy) = ((bx - ax) as f32, (by - ay) as f32);
        let (u, v) = (x - ax as f32, y - ay as f32);
        let t = ((u * dx + v * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        distance = distance.min((u - t * dx).powi(2) + (v - t * dy).powi(2));
    }
    distance.sqrt() - 1.0
}

struct Card {
    dc: HDC,
    bmp: HBITMAP,
    old: HBITMAP,
    pixels: *mut u32,
    size: SIZE,
    dpi: i32,
}

impl Drop for Card {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.bmp.is_null() {
                DeleteObject(self.bmp);
            }
            DeleteDC(self.dc);
        }
    }
}

impl Card {
    fn px(&self, logical: i32) -> i32 {
        (logical * self.dpi + 48) / 96
    }

    unsafe fn render(content: &Content<'_>, dpi: i32, available: i32) -> Option<Self> {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut card = Self {
            dc,
            bmp: null_mut(),
            old: null_mut(),
            pixels: null_mut(),
            size: SIZE::default(),
            dpi,
        };
        if available < card.px(208) {
            return None;
        }
        let (width, height) = match content {
            Content::Locks(rows) => (card.px(236), card.px(28 + ROW_HEIGHT * rows.len() as i32)),
            Content::Status(text) => {
                let mut extent = SIZE::default();
                let caption = wide(text);
                card.with_font(15, 600, || {
                    GetTextExtentPoint32W(
                        dc,
                        caption.as_ptr(),
                        caption.len() as i32 - 1,
                        &mut extent,
                    );
                });
                let width = (extent.cx + card.px(72)).clamp(card.px(196), card.px(476));
                (width, card.px(64))
            }
        };
        card.size = SIZE {
            cx: width.min(available),
            cy: height,
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: card.size.cx,
                biHeight: -card.size.cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        card.bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if card.bmp.is_null() || bits.is_null() {
            return None;
        }
        card.old = SelectObject(dc, card.bmp);
        if card.old.is_null() {
            return None;
        }
        card.pixels = bits.cast();
        card.background(content);
        SetBkMode(dc, TRANSPARENT as i32);
        match content {
            Content::Locks(rows) => {
                card.with_font(16, 600, || {
                    for (i, &(id, _)) in rows.iter().enumerate() {
                        card.text(LOCKS[id], 66, 85, 37 + i as i32 * ROW_HEIGHT, LABEL, false);
                    }
                });
                card.with_font(12, 700, || {
                    for (i, &(_, on)) in rows.iter().enumerate() {
                        let left = card.size.cx - card.px(70);
                        card.draw(
                            if on { "ON" } else { "OFF" },
                            left,
                            card.size.cx - card.px(22),
                            37 + i as i32 * ROW_HEIGHT,
                            if on { INK } else { QUIET },
                            true,
                        );
                    }
                });
            }
            Content::Status(text) => {
                card.with_font(15, 600, || card.text(text, 43, 23, 32, LABEL, false))
            }
        }
        // GDI writes RGB without alpha. All text is inside the opaque body.
        if GdiFlush() == 0 {
            return None;
        }
        let side = card.px(19) as usize;
        let w = card.size.cx as usize;
        let rows = card.size.cy as usize;
        let bits = std::slice::from_raw_parts_mut(card.pixels, w * rows);
        for y in side..rows - side {
            for p in &mut bits[y * w + side..(y + 1) * w - side] {
                *p |= 0xff000000;
            }
        }
        Some(card)
    }

    unsafe fn with_font(&self, size: i32, weight: i32, draw: impl FnOnce()) {
        let font = CreateFontW(
            -self.px(size),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            ANTIALIASED_QUALITY as u32,
            0,
            w!("Segoe UI"),
        );
        if font.is_null() {
            draw();
            return;
        }
        let old = SelectObject(self.dc, font);
        draw();
        SelectObject(self.dc, old);
        DeleteObject(font);
    }

    unsafe fn text(&self, text: &str, left: i32, right: i32, y: i32, colour: u32, center: bool) {
        self.draw(
            text,
            self.px(left),
            self.size.cx - self.px(right),
            y,
            colour,
            center,
        );
    }

    unsafe fn draw(&self, text: &str, left: i32, right: i32, y: i32, colour: u32, center: bool) {
        let mut rect = RECT {
            left,
            right,
            top: self.px(y - 12),
            bottom: self.px(y + 12),
        };
        let align = if center { DT_CENTER } else { DT_LEFT };
        SetTextColor(self.dc, colour.swap_bytes() >> 8);
        DrawTextW(
            self.dc,
            wide(text).as_ptr(),
            -1,
            &mut rect,
            DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | align,
        );
    }

    unsafe fn background(&mut self, content: &Content<'_>) {
        let w = self.size.cx as usize;
        let h = self.size.cy as usize;
        let scale = self.dpi as f32 / 96.;
        let width = w as f32 / scale;
        let height = h as f32 / scale;
        let bits = std::slice::from_raw_parts_mut(self.pixels, w * h);
        for (row, line) in bits.chunks_exact_mut(w).enumerate() {
            let y = (row as f32 + 0.5) / scale;
            for (column, dst) in line.iter_mut().enumerate() {
                let x = (column as f32 + 0.5) / scale;
                let edge = rounded(
                    x - width / 2.,
                    y - height / 2.,
                    width / 2. - HALO as f32,
                    height / 2. - HALO as f32,
                    15.,
                );
                if edge > 0. {
                    let shadow = (1. - edge / HALO as f32).clamp(0., 1.).powi(2);
                    let coverage = (0.5 - edge * scale).max(0.);
                    let alpha = coverage + (1. - coverage) * shadow * 0.38;
                    *dst = ((alpha * 255.) as u32) << 24 | mix(0, EDGE, coverage);
                    continue;
                }
                let mut colour = mix(EDGE, PANEL, 0.5 - (edge + 1.) * scale);
                match content {
                    Content::Locks(rows) => {
                        let index = (((y - 14.) / ROW_HEIGHT as f32) as usize).min(rows.len() - 1);
                        let (id, on) = rows[index];
                        let cy = y - (37 + index as i32 * ROW_HEIGHT) as f32;
                        if x < 55. && cy.abs() < 18. {
                            let distance = rounded(x - 37., cy, 17., 17., 9.);
                            colour = mix(
                                colour,
                                if on { 0x173c39 } else { GRAY },
                                0.5 - distance * scale,
                            );
                            if (x - 37.).abs() < 10. && cy.abs() < 10. {
                                colour = mix(
                                    colour,
                                    if on { MINT } else { QUIET },
                                    0.5 - glyph(id, x - 37., cy) * scale,
                                );
                            }
                        } else if x > width - 71. && cy.abs() < 13. {
                            let distance = rounded(x - width + 46., cy, 24., 12., 12.);
                            colour =
                                mix(colour, if on { MINT } else { GRAY }, 0.5 - distance * scale);
                        }
                    }
                    Content::Status(_) => {
                        let distance = ((x - 28.).powi(2) + (y - 32.).powi(2)).sqrt();
                        colour = mix(colour, 0x173c39, 0.5 - (distance - 8.) * scale);
                        colour = mix(colour, MINT, 0.5 - (distance - 4.) * scale);
                    }
                }
                *dst = 0xff000000 | colour;
            }
        }
    }
}

fn location(work: RECT, size: SIZE, gap: i32, position: u8) -> Option<POINT> {
    let axis = |start: i32, end: i32, length: i32, align: u8| {
        let free = end - start - length;
        (free >= 0).then(|| {
            start
                + match align {
                    0 => gap.min(free),
                    1 => free / 2,
                    _ => (free - gap).max(0),
                }
        })
    };
    Some(POINT {
        x: axis(work.left, work.right, size.cx, position % 3)?,
        y: axis(work.top, work.bottom, size.cy, position / 3)?,
    })
}

fn blend(alpha: u8) -> BLENDFUNCTION {
    BLENDFUNCTION {
        SourceConstantAlpha: alpha,
        ..BLEND
    }
}

// Composite the same artwork used by the desktop window over the settings page.
pub(super) unsafe fn sample(dc: HDC, rect: RECT, key: usize, on: bool, style: Appearance) {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let dpi = style.scaled_dpi((height * 96 + 56) / 112);
    let Some(card) = Card::render(&Content::Locks(&[(key, on)]), dpi, width) else {
        return;
    };
    let SIZE { cx, cy } = card.size;
    if cy <= height {
        GdiAlphaBlend(
            dc,
            rect.left + (width - cx) / 2,
            rect.top + (height - cy) / 2,
            cx,
            cy,
            card.dc,
            0,
            0,
            cx,
            cy,
            blend(style.alpha()),
        );
    }
}

pub(super) struct Surface {
    card: Card,
    point: POINT,
    offset: i32,
    alpha: u8,
}

impl Surface {
    pub(super) unsafe fn new(
        dpi: i32,
        work: RECT,
        content: &Content<'_>,
        style: Appearance,
    ) -> Option<Self> {
        let width = work.right - work.left;
        let height = work.bottom - work.top;
        let logical_height = match content {
            Content::Locks(rows) => 28 + ROW_HEIGHT * rows.len() as i32,
            Content::Status(_) => 64,
        };
        // A high zoom setting must not push any key off a small work area.
        let scale = style
            .scaled_dpi(dpi)
            .min(width * 96 / 236)
            .min(height * 96 / logical_height);
        if scale < 64 {
            return None;
        }
        let card = Card::render(content, scale, width)?;
        let point = location(work, card.size, (dpi * 36 + 48) / 96, style.position)?;
        let travel = card.px(8);
        let offset = match style.position / 3 {
            0 => -travel.min(point.y - work.top),
            _ => travel.min(work.bottom - point.y - card.size.cy),
        };
        Some(Self {
            card,
            point,
            offset,
            alpha: style.alpha(),
        })
    }

    pub(super) unsafe fn display(&self, window: HWND, amount: f32) -> bool {
        let mut point = self.point;
        point.y += ((1. - amount) * self.offset as f32).round() as i32;
        let alpha = (amount * self.alpha as f32).round() as u8;
        UpdateLayeredWindow(
            window,
            null_mut(),
            &point,
            &self.card.size,
            self.card.dc,
            &POINT::default(),
            0,
            &blend(alpha),
            ULW_ALPHA,
        ) != 0
    }
}

#[cfg(test)]
mod tests;
