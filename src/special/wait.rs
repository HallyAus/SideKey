//! Wait for the Bolt worker without running a nested command loop. A filtered
//! PeekMessage can still deliver pending SendMessage calls. UpdateWindow sends
//! WM_PAINT directly, leaving commands, hotkeys and timers on the outer loop.

use std::{
    mem::size_of,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{Controls::WC_STATICW, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

// COLORREF values in BGR order, matching the SideKey editor.
const SURFACE: u32 = 0x211810;
const INSET: u32 = 0x1c130c;
const EDGE: u32 = 0x473828;
const TEXT: u32 = 0xfaf5ef;
const ACCENT: u32 = 0xd2ea44;

const DELAY: Duration = Duration::from_millis(450);
const CLASS: PCWSTR = w!("SideKey.ButtonProgress");
const EX_STYLE: u32 = WS_EX_DLGMODALFRAME | WS_EX_TOOLWINDOW;
const STYLE: u32 = WS_POPUP | WS_CAPTION | WS_CLIPCHILDREN;

pub(super) struct Progress {
    owner: HWND,
    start: Instant,
    label: PCWSTR,
    tried: bool,
    dialog: Option<Dialog>,
}

impl Progress {
    pub fn new(owner: HWND, stopping: bool) -> Self {
        let label = if stopping {
            w!("Restoring your device buttons…")
        } else {
            w!("Checking your device buttons…")
        };
        // A tray startup, hidden owner or off-thread teardown stays silent.
        let visible = !cfg!(test)
            && !owner.is_null()
            && unsafe {
                GetWindowThreadProcessId(owner, null_mut()) == GetCurrentThreadId()
                    && IsWindowVisible(owner) != 0
                    && IsIconic(owner) == 0
                    && IsWindowEnabled(owner) != 0
            };
        Self {
            owner: if visible { owner } else { null_mut() },
            label,
            start: Instant::now(),
            tried: false,
            dialog: None,
        }
    }

    pub fn idle(&mut self) {
        if self.owner.is_null() {
            std::thread::sleep(Duration::from_millis(25));
            return;
        }
        let elapsed = self.start.elapsed();
        // SAFETY: all handles refer to this UI thread. No unrelated window
        // messages are translated or dispatched while a service is changing.
        unsafe {
            if !self.tried && elapsed >= DELAY {
                self.tried = true;
                self.dialog = Dialog::open(self.owner, self.label);
            }
            UpdateWindow(self.owner);
            if let Some(dialog) = self.dialog.as_mut() {
                dialog.paint(elapsed);
            }
            let before = Instant::now();
            MsgWaitForMultipleObjectsEx(0, null(), 25, QS_PAINT, 0);
            if before.elapsed() < Duration::from_millis(5) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

struct Dialog {
    owner: HWND,
    window: HWND,
    title: HWND,
    status: HWND,
    fonts: [HFONT; 2],
    tick: u64,
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE | WM_SYSCOMMAND | WM_ERASEBKGND => 0,
        WM_CTLCOLORSTATIC => {
            let dc = w as HDC;
            SetTextColor(
                dc,
                if GetDlgCtrlID(l as HWND) == 1 {
                    TEXT
                } else {
                    ACCENT
                },
            );
            SetBkColor(dc, SURFACE);
            SetDCBrushColor(dc, SURFACE);
            GetStockObject(DC_BRUSH) as isize
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(dc, SURFACE);
            FillRect(dc, &r, brush);
            let px = |v: i32| (v * GetDpiForWindow(hwnd).max(96) as i32 + 48) / 96;
            r.left = px(24);
            r.right -= px(24);
            r.top = px(92);
            r.bottom = px(97);
            SetDCBrushColor(dc, EDGE);
            FillRect(dc, &r, brush);
            let tick = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as i32;
            let width = (r.right - r.left) / 4;
            r.left += (r.right - r.left - width) * (10 - (tick % 20 - 10).abs()) / 10;
            r.right = r.left + width;
            SetDCBrushColor(dc, ACCENT);
            FillRect(dc, &r, brush);
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

impl Dialog {
    unsafe fn open(owner: HWND, label: PCWSTR) -> Option<Self> {
        let mut bounds = RECT::default();
        if IsWindowVisible(owner) == 0
            || IsIconic(owner) != 0
            || IsWindowEnabled(owner) == 0
            || GetWindowRect(owner, &mut bounds) == 0
        {
            return None;
        }
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: CLASS,
            lpfnWndProc: Some(procedure),
            hCursor: LoadCursorW(null_mut(), IDC_WAIT),

            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return None;
        }
        let dpi = GetDpiForWindow(owner).max(96);
        let px = |v: i32| (v * dpi as i32 + 48) / 96;
        let mut size = RECT {
            left: 0,
            top: 0,
            right: px(398),
            bottom: px(121),
        };
        if AdjustWindowRectExForDpi(&mut size, STYLE, 0, EX_STYLE, dpi) == 0 {
            return None;
        }
        let (width, height) = (size.right - size.left, size.bottom - size.top);
        let mut x = (bounds.left + bounds.right - width) / 2;
        let mut y = (bounds.top + bounds.bottom - height) / 2;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(
            MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
            &mut info,
        ) != 0
        {
            let r = info.rcWork;
            x = x.min(r.right - width).max(r.left);
            y = y.min(r.bottom - height).max(r.top);
        }
        let window = CreateWindowExW(
            EX_STYLE,
            CLASS,
            w!("SideKey"),
            STYLE,
            x,
            y,
            width,
            height,
            owner,
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return None;
        }
        for (attr, colour) in [(20, 1u32), (34, EDGE), (35, INSET), (36, TEXT)] {
            // Older Windows versions can ignore unsupported custom frame colours.
            windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                window,
                attr,
                (&colour as *const u32).cast(),
                size_of::<u32>() as u32,
            );
        }
        let make_label = |id: usize, text: PCWSTR, y: i32| {
            CreateWindowExW(
                0,
                WC_STATICW,
                text,
                WS_CHILD | WS_VISIBLE,
                px(24),
                px(y),
                px(350),
                px(25),
                window,
                id as HMENU,
                instance,
                null(),
            )
        };
        let title = make_label(1, label, 19);
        let status = make_label(2, w!("Waiting for the Bolt receiver…"), 52);
        if title.is_null() || status.is_null() {
            DestroyWindow(window);
            return None;
        }
        let fonts = [(19, FW_SEMIBOLD), (15, FW_NORMAL)].map(|(size, weight)| {
            CreateFontW(
                -px(size),
                0,
                0,
                0,
                weight as i32,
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
        for (child, font) in [title, status].into_iter().zip(fonts) {
            if !font.is_null() {
                SendMessageW(child, WM_SETFONT, font as usize, 1);
            }
        }
        let foreground = GetForegroundWindow() == owner;
        EnableWindow(owner, 0);
        ShowWindow(
            window,
            if foreground {
                SW_SHOWNORMAL
            } else {
                SW_SHOWNOACTIVATE
            },
        );
        Some(Self {
            owner,
            window,
            title,
            status,
            fonts,
            tick: u64::MAX,
        })
    }

    unsafe fn paint(&mut self, elapsed: Duration) {
        let tick = elapsed.as_millis() as u64 / 125;
        if tick != self.tick {
            let update = self.tick / 8 != tick / 8;
            self.tick = tick;
            SetWindowLongPtrW(self.window, GWLP_USERDATA, (tick % 20) as isize);
            InvalidateRect(self.window, null(), 0);
            if update {
                let label: Vec<u16> =
                    format!("Waiting for Bolt receiver    ·    {} s", elapsed.as_secs())
                        .encode_utf16()
                        .chain([0])
                        .collect();
                SetWindowTextW(self.status, label.as_ptr());
            }
        }
        for h in [self.window, self.title, self.status] {
            UpdateWindow(h);
        }
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        // Re-enable the owner before destroying its modal window. We only
        // disable an owner that was previously enabled.
        unsafe {
            if IsWindow(self.owner) != 0 {
                EnableWindow(self.owner, 1);
            }
            if IsWindow(self.window) != 0 {
                DestroyWindow(self.window);
            }
            for font in self.fonts {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
        }
    }
}
