//! A short-lived, click-through overlay. The main window owns the one timer.
//! No permanent drawing surface, animation loop or system notification queue.
use super::*;
use std::time::{Duration, Instant};

mod paint;
#[cfg(test)]
mod tests;

pub(super) unsafe fn draw_sample(dc: HDC, rect: RECT, on: bool) {
    paint::sample(dc, rect, on)
}

pub(super) const TIMER: usize = 78;
pub(super) const MIC: u32 = WM_APP + 73;
const LOCKS: [&str; 3] = ["Caps Lock", "Num Lock", "Scroll Lock"];
const POPUP_STYLE: WINDOW_EX_STYLE =
    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    Profile,
    Status,
    Precision,
    Lock,
}

#[derive(Default)]
pub(super) struct Overlay {
    window: Cell<HWND>,
    active: Cell<Option<(Instant, Priority)>>,
    mic_token: Cell<usize>,
}

impl Overlay {
    fn accepts(&self, next: Priority, now: Instant) -> bool {
        self.active
            .get()
            .is_none_or(|(until, current)| now >= until || next >= current)
    }
}

enum Content<'a> {
    Locks(&'a [(usize, bool)]),
    Status(&'a str),
}

impl Content<'_> {
    fn title(&self) -> String {
        match self {
            Self::Locks(changes) => changes
                .iter()
                .map(|&(id, on)| format!("{} {}", LOCKS[id], if on { "on" } else { "off" }))
                .collect::<Vec<_>>()
                .join(", "),
            Self::Status(text) => text.to_string(),
        }
    }
}

// Create on the destination monitor. The settings window may be
// hidden on another display with an entirely different DPI.
unsafe fn popup(work: RECT, title: &[u16]) -> HWND {
    CreateWindowExW(
        POPUP_STYLE,
        WC_STATICW,
        title.as_ptr(),
        WS_POPUP,
        work.left + (work.right - work.left) / 2,
        work.top + (work.bottom - work.top) / 2,
        1,
        1,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    )
}

impl App {
    pub(super) unsafe fn dismiss(&self) {
        KillTimer(self.h, TIMER);
        self.indicator.active.set(None);
        let window = self.indicator.window.replace(null_mut());
        if !window.is_null() {
            DestroyWindow(window);
        }
    }

    pub(super) unsafe fn indicator_tick(&self) {
        // A queued WM_TIMER can outlive KillTimer or a replacement SetTimer.
        if let Some((until, _)) = self.indicator.active.get() {
            let left = until.saturating_duration_since(Instant::now());
            if !left.is_zero() && SetTimer(self.h, TIMER, left.as_millis() as u32 + 1, None) != 0 {
                return;
            }
        }
        self.dismiss();
    }

    pub(super) unsafe fn show_locks(&self, changes: &[(usize, bool)]) -> bool {
        !self.paused.get() && self.saved.borrow().notifications && self.preview_locks(changes)
    }

    pub(super) unsafe fn preview_locks(&self, changes: &[(usize, bool)]) -> bool {
        if !(1..=LOCKS.len()).contains(&changes.len())
            || changes.iter().any(|&(i, _)| i >= LOCKS.len())
        {
            return false;
        }
        self.present_indicator(Content::Locks(changes), Priority::Lock)
    }

    pub(super) unsafe fn announce(&self, text: &str, force: bool) {
        if self.paused.get() || (!force && !self.saved.borrow().indicators) {
            return;
        }
        let priority = if force {
            Priority::Precision
        } else if text.starts_with("Profile   •") {
            Priority::Profile
        } else {
            Priority::Status
        };
        self.present_indicator(Content::Status(text), priority);
    }

    unsafe fn present_indicator(&self, content: Content<'_>, priority: Priority) -> bool {
        if cfg!(test) || !self.indicator.accepts(priority, Instant::now()) {
            return false;
        }
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return false;
        }
        let r = info.rcWork;
        let mut window = self.indicator.window.get();
        let title = wide(&content.title());
        if !window.is_null() && MonitorFromWindow(window, MONITOR_DEFAULTTONULL) != monitor {
            self.dismiss();
            window = null_mut();
        }
        if window.is_null() {
            window = popup(r, &title);
            if window.is_null() {
                return false;
            }
            self.indicator.window.set(window);
        } else {
            SetWindowTextW(window, title.as_ptr());
        }
        let dpi = GetDpiForWindow(window).clamp(96, 768) as i32;
        let timeout = if priority == Priority::Lock {
            1400
        } else {
            2200
        };
        if !paint::present(window, dpi, r, &content) || SetTimer(self.h, TIMER, timeout, None) == 0
        {
            self.dismiss();
            return false;
        }
        self.indicator.active.set(Some((
            Instant::now() + Duration::from_millis(timeout.into()),
            priority,
        )));
        ShowWindow(window, SW_SHOWNOACTIVATE);
        true
    }

    pub(super) fn cancel_mic(&self) {
        self.mic_pending.set(false);
        self.indicator
            .mic_token
            .set(self.indicator.mic_token.get().wrapping_add(4));
    }

    pub(super) fn microphone_check(&self) {
        if cfg!(test) || !self.saved.borrow().indicators || self.mic_pending.replace(true) {
            return;
        }
        let hwnd = self.h as usize;
        let token = self.indicator.mic_token.get();
        let task = std::thread::Builder::new()
            .name("SideKey mute check".into())
            .spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                let state = match crate::microphone::is_muted() {
                    Some(true) => 1,
                    Some(false) => 2,
                    None => 0,
                };
                unsafe {
                    PostMessageW(hwnd as HWND, MIC, token | state, 0);
                }
            });
        if task.is_err() {
            self.mic_pending.set(false);
        }
    }
    pub(super) unsafe fn mic_done(&self, result: usize) {
        if result & !3 == self.indicator.mic_token.get() && self.mic_pending.replace(false) {
            self.announce(
                match result & 3 {
                    1 => "Default microphone   •   Muted",
                    2 => "Default microphone   •   Unmuted",
                    _ => "Microphone shortcut sent   •   Check your app",
                },
                false,
            );
        }
    }
}
