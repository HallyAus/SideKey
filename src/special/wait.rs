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
    font: HFONT,
    tick: u64,
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE | WM_SYSCOMMAND => 0,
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
            hbrBackground: GetSysColorBrush(COLOR_3DFACE),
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
            right: px(334),
            bottom: px(92),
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
        let make_label = |text: PCWSTR, y: i32| {
            CreateWindowExW(
                0,
                WC_STATICW,
                text,
                WS_CHILD | WS_VISIBLE,
                px(22),
                px(y),
                px(290),
                px(25),
                window,
                null_mut(),
                instance,
                null(),
            )
        };
        let title = make_label(label, 18);
        let status = make_label(w!("Waiting for the Bolt receiver…"), 49);
        if title.is_null() || status.is_null() {
            DestroyWindow(window);
            return None;
        }
        let font = CreateFontW(
            -px(15),
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            0,
            0,
            CLEARTYPE_QUALITY as _,
            0,
            w!("Segoe UI"),
        );
        if !font.is_null() {
            for child in [title, status] {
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
            font,
            tick: u64::MAX,
        })
    }

    unsafe fn paint(&mut self, elapsed: Duration) {
        let tick = elapsed.as_millis() as u64 / 350;
        if tick != self.tick {
            self.tick = tick;
            let dots = [".", "..", "..."][(tick % 3) as usize];
            let label: Vec<u16> =
                format!("Bolt receiver   ·   {} s elapsed{dots}", elapsed.as_secs())
                    .encode_utf16()
                    .chain([0])
                    .collect();
            SetWindowTextW(self.status, label.as_ptr());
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
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
        }
    }
}
