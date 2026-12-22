//! Click-through presentation overlays. A lens uses a transient screen blit only.
use crate::model::SPOTLIGHT;
use std::{
    cell::Cell,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
const CLASS: *const u16 = w!("SideKey.Presentation.2");
thread_local! {static CURRENT:Cell<HWND>=const{Cell::new(null_mut())};}
pub fn active() -> bool {
    !CURRENT.get().is_null()
}
pub unsafe fn cancel() {
    let h = CURRENT.replace(null_mut());
    if !h.is_null() {
        DestroyWindow(h);
    }
}
fn bounds(mode: u8, dpi: i32, pos: POINT, screen: RECT) -> RECT {
    if mode == SPOTLIGHT {
        return screen;
    }
    let r = (if mode == SPOTLIGHT + 1 { 10 } else { 107 }) * dpi / 96;
    RECT {
        left: pos.x - r,
        top: pos.y - r,
        right: pos.x + r,
        bottom: pos.y + r,
    }
}
unsafe fn place(h: HWND, mode: u8) {
    let mut p = POINT::default();
    if GetCursorPos(&mut p) == 0 {
        cancel();
        return;
    }
    let dpi = GetDpiForSystem() as i32;
    let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let screen = RECT {
        left: x,
        top: y,
        right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
        bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
    };
    let r = bounds(mode, dpi, p, screen);
    let (w, hgt) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || hgt <= 0 {
        cancel();
        return;
    }
    let region = if mode == SPOTLIGHT {
        let base = CreateRectRgn(0, 0, w, hgt);
        let d = 125 * dpi / 96;
        let hole = CreateEllipticRgn(p.x - x - d, p.y - y - d, p.x - x + d, p.y - y + d);
        let res = CombineRgn(base, base, hole, RGN_DIFF);
        DeleteObject(hole);
        if res == 0 {
            DeleteObject(base);
            cancel();
            return;
        }
        base
    } else {
        CreateEllipticRgn(0, 0, w, hgt)
    };
    if region.is_null() || SetWindowRgn(h, region, 1) == 0 {
        DeleteObject(region);
        cancel();
        return;
    }
    SetWindowPos(
        h,
        HWND_TOPMOST,
        r.left,
        r.top,
        w,
        hgt,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    if mode == SPOTLIGHT + 2 {
        InvalidateRect(h, null(), 0);
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    let mode = GetWindowLongPtrW(h, GWLP_USERDATA) as u8;
    match m {
        WM_HOTKEY if a == 1 => cancel(),
        WM_TIMER => place(h, mode),
        WM_ERASEBKGND => return 1,
        WM_NCHITTEST => return HTTRANSPARENT as isize,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            let color = match mode {
                49 => 0x100907,
                50 => 0x3333ff,
                _ => 0xb1ff61,
            };
            let brush = CreateSolidBrush(color);
            FillRect(dc, &r, brush);
            DeleteObject(brush);
            if mode == 51 {
                let mut p = POINT::default();
                if GetCursorPos(&mut p) != 0 {
                    let screen = GetDC(null_mut());
                    if !screen.is_null() {
                        let d = r.right - 6;
                        let circle = CreateEllipticRgn(3, 3, r.right - 3, r.bottom - 3);
                        if !circle.is_null() {
                            SelectClipRgn(dc, circle);
                            SetStretchBltMode(dc, HALFTONE);
                            StretchBlt(
                                dc,
                                3,
                                3,
                                d,
                                d,
                                screen,
                                p.x - d / 4,
                                p.y - d / 4,
                                d / 2,
                                d / 2,
                                SRCCOPY,
                            );
                            SelectClipRgn(dc, null_mut());
                            DeleteObject(circle);
                        }
                        ReleaseDC(null_mut(), screen);
                    }
                }
            }
            EndPaint(h, &ps);
        }
        WM_DESTROY => {
            UnregisterHotKey(h, 1);
            if CURRENT.get() == h {
                CURRENT.set(null_mut())
            }
        }
        _ => return DefWindowProcW(h, m, a, b),
    }
    0
}
pub unsafe fn toggle(mode: u8) -> bool {
    if !(SPOTLIGHT..=SPOTLIGHT + 2).contains(&mode) {
        return false;
    }
    let old = CURRENT.get();
    if !old.is_null() {
        let stop = GetWindowLongPtrW(old, GWLP_USERDATA) as u8 == mode;
        cancel();
        if stop {
            return true;
        }
    }
    let module = GetModuleHandleW(null());
    let class = WNDCLASSW {
        hInstance: module,
        lpfnWndProc: Some(proc),
        lpszClassName: CLASS,
        ..Default::default()
    };
    RegisterClassW(&class);
    let h = CreateWindowExW(
        WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW,
        CLASS,
        w!("SideKey Spotlight"),
        WS_POPUP,
        0,
        0,
        1,
        1,
        null_mut(),
        null_mut(),
        module,
        null(),
    );
    if h.is_null() {
        return false;
    }
    CURRENT.set(h);
    SetWindowLongPtrW(h, GWLP_USERDATA, mode as isize);
    if RegisterHotKey(h, 1, MOD_NOREPEAT, VK_ESCAPE as u32) == 0
        || SetLayeredWindowAttributes(h, 0, if mode == SPOTLIGHT { 164 } else { 255 }, LWA_ALPHA)
            == 0
        || SetTimer(h, 1, 25, None) == 0
    {
        cancel();
        return false;
    }
    place(h, mode);
    !CURRENT.get().is_null()
}
#[test]
fn covers_negative_monitor_and_centres_pointer() {
    let s = RECT {
        left: -1920,
        top: -300,
        right: 1920,
        bottom: 1080,
    };
    let p = POINT { x: -850, y: 30 };
    let shade = bounds(49, 144, p, s);
    assert_eq!((shade.left, shade.top, shade.right), (-1920, -300, 1920));
    for mode in [50, 51] {
        let v = bounds(mode, 144, p, s);
        assert_eq!(((v.left + v.right) / 2, (v.top + v.bottom) / 2), (-850, 30));
    }
}
