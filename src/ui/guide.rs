//! Render only while a button is held. No global input listener or captured text.
use super::*;

fn assignments(cfg: &Config, p: &Profile) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let mut push = |name: &str, b: Binding| {
        if b.action != 0 {
            rows.push((name.to_string(), cfg.actions.title(b)));
        }
    };
    for (i, &name) in DEFAULTS.iter().enumerate() {
        push(name, p.buttons[i]);
        if i < 3 {
            push(&format!("Double {name}"), p.double[i]);
            push(&format!("Hold {name}"), p.hold[i]);
        }
    }
    push("Thumb button", cfg.special.thumb);
    push("Top button", cfg.special.top);
    if p.buttons
        .iter()
        .chain([&cfg.special.thumb, &cfg.special.top])
        .any(|b| b.action == GESTURE)
    {
        let gestures = p.effective_gestures(&cfg.gestures);
        for (i, label) in ["Tap", "Left", "Right", "Up", "Down"].iter().enumerate() {
            push(&format!("Gesture {label}"), gesture_action(&gestures, i));
        }
    }
    for (name, b) in special::KEYS.iter().zip(cfg.special.keys) {
        push(name, b);
    }
    for ((name, _), b) in keyboard::KEYS.iter().zip(p.keys.unwrap_or(cfg.keyboard)) {
        push(name, b);
    }
    rows
}

impl App {
    pub(super) unsafe fn hide_guide(&self) {
        KillTimer(self.h, GUIDE_TIMEOUT);
        let old = self.guide.replace(null_mut());
        if !old.is_null() {
            DestroyWindow(old);
        }
    }
    pub(super) unsafe fn show_guide(&self, target: HWND) {
        self.hide_guide();
        let preview = target.is_null();
        let (title, rows) = {
            let cfg = if preview {
                self.edit.borrow()
            } else {
                self.saved.borrow()
            };
            let p = if preview {
                &cfg.profiles[self.index.get()]
            } else if cfg.profiles.len() == 1 {
                &cfg.profiles[0]
            } else {
                let Some(path) = profiles::executable(target) else {
                    return;
                };
                cfg.resolve(&path)
            };
            (p.name(), assignments(&cfg, p))
        };
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut monitor) == 0 {
            return;
        }
        let area = monitor.rcWork;
        let h = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            WC_STATICW,
            w!("SideKey shortcuts"),
            WS_POPUP,
            pt.x,
            pt.y,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return;
        }
        let available = (area.right - area.left - 20, area.bottom - area.top - 20);
        let columns = if rows.len() > 32 {
            3
        } else if rows.len() > 13 {
            2
        } else {
            1
        };
        let per = rows.len().max(1).div_ceil(columns);
        let width = (columns * 354 + 18) as i32;
        let height = 106 + per as i32 * 31;
        let ratio = (GetDpiForWindow(h) as f64 / 96.)
            .min(available.0 as f64 / width as f64)
            .min(available.1 as f64 / height as f64);
        let size = |d: i32| (ratio * d as f64).round() as i32;
        let (w, hgt) = (size(width), size(height));
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut pixels = null_mut();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as _,
                biWidth: w,
                biHeight: -hgt,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
        if w < 1
            || hgt < 1
            || screen.is_null()
            || dc.is_null()
            || bitmap.is_null()
            || pixels.is_null()
        {
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !dc.is_null() {
                DeleteDC(dc);
            }
            if !screen.is_null() {
                ReleaseDC(null_mut(), screen);
            }
            DestroyWindow(h);
            return;
        }
        let old = SelectObject(dc, bitmap);
        let pixel_count = (w * hgt) as usize;
        std::ptr::write_bytes(pixels.cast::<u32>(), 0, pixel_count);
        let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
        let pen = SelectObject(dc, GetStockObject(NULL_PEN));
        let panel = |x, y, ww, hh, colour| {
            SetDCBrushColor(dc, colour);
            RoundRect(
                dc,
                size(x),
                size(y),
                size(x + ww),
                size(y + hh),
                size(12),
                size(12),
            );
        };
        panel(0, 0, width, height, 0x211810);
        let fonts = [(14, 400), (15, 600), (20, 600)].map(|(v, weight)| {
            CreateFontW(
                -size(v),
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
                ANTIALIASED_QUALITY as _,
                0,
                w!("Segoe UI"),
            )
        });
        SetBkMode(dc, TRANSPARENT as i32);
        let text = |x, y, ww, hh, t: &str, f: usize, c, align| {
            let prev = SelectObject(dc, fonts[f]);
            SetTextColor(dc, c);
            let mut r = RECT {
                left: size(x),
                right: size(x + ww),
                top: size(y),
                bottom: size(y + hh),
            };
            DrawTextW(
                dc,
                wide(t).as_ptr(),
                -1,
                &mut r,
                DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | DT_VCENTER | align,
            );
            SelectObject(dc, prev);
        };
        text(
            20,
            9,
            width - 40,
            32,
            "Shortcut guide",
            2,
            0xfaf5ef,
            DT_LEFT,
        );
        text(20, 39, width - 40, 22, &title, 0, 0xd2ea44, DT_LEFT);
        if rows.is_empty() {
            text(
                20,
                67,
                width - 40,
                27,
                "No shortcuts assigned",
                0,
                0xcabba7,
                DT_LEFT,
            );
        }
        for (i, (input, action)) in rows.iter().enumerate() {
            let x = 12 + (i / per) as i32 * 354;
            let y = 68 + (i % per) as i32 * 31;
            panel(x, y, 348, 29, 0x312519);
            text(x + 10, y, 147, 29, input, 0, 0xcabba7, DT_LEFT);
            text(x + 163, y, 174, 29, action, 1, 0xfaf5ef, DT_RIGHT);
        }
        text(
            20,
            height - 34,
            width - 40,
            26,
            if preview {
                "Draft preview   •   closes in 4 seconds"
            } else {
                "Release to close"
            },
            0,
            0xd2ea44,
            DT_LEFT,
        );
        GdiFlush();
        for px in std::slice::from_raw_parts_mut(pixels.cast::<u32>(), pixel_count) {
            if *px != 0 {
                *px |= 0xff000000;
            }
        }
        let dest = POINT {
            x: area.left + (area.right - area.left - w) / 2,
            y: area.top + (area.bottom - area.top - hgt) / 2,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let ok = UpdateLayeredWindow(
            h,
            screen,
            &dest,
            &SIZE { cx: w, cy: hgt },
            dc,
            &POINT::default(),
            0,
            &blend,
            ULW_ALPHA,
        ) != 0;
        SelectObject(dc, old);
        SelectObject(dc, brush);
        SelectObject(dc, pen);
        for f in fonts {
            DeleteObject(f);
        }
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        if ok
            && (preview || GetForegroundWindow() == target)
            && SetTimer(
                self.h,
                GUIDE_TIMEOUT,
                if preview { 4000 } else { 30000 },
                None,
            ) != 0
        {
            self.guide.set(h);
            if !cfg!(test) {
                ShowWindow(h, SW_SHOWNOACTIVATE);
            }
        } else {
            DestroyWindow(h);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lists_only_current_mappings() {
        let mut cfg = Config::default();
        assert!(assignments(&cfg, &cfg.profiles[0]).is_empty());
        cfg.profiles[0].hold[1] = Binding::preset(GUIDE);
        cfg.special.keys[0] = Binding::preset(5);
        cfg.keyboard[0] = Binding::preset(6);
        let rows = assignments(&cfg, &cfg.profiles[0]);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].0, "Hold Forward");
        assert_eq!(rows[2].1, "Paste");
    }
}
