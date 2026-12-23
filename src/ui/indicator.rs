//! A short lived, click through overlay. Cache one rendered card during motion.
//! A single timer sleeps through the hold and stops when the window closes.
use super::notices::Appearance;
use super::*;
use std::time::{Duration, Instant};

mod paint;
#[cfg(test)]
mod tests;

pub(super) unsafe fn draw_sample(dc: HDC, rect: RECT, key: usize, on: bool, style: Appearance) {
    paint::sample(dc, rect, key, on, style)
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
    pub(super) preview_key: Cell<usize>,
    motion: Cell<Option<Motion>>,
}

struct Motion {
    card: paint::Surface,
    start: Instant,
    entering: bool,
}

// Use elapsed time, so a delayed WM_TIMER never extends the notice or makes
// it replay stale frames. During the hold there is no per-frame timer.
fn frame(elapsed: Duration, remaining: Duration, entering: bool) -> (f32, u32) {
    const ENTER: u32 = 145;
    const EXIT: u32 = 175;
    let left = remaining.as_millis() as u32;
    let age = elapsed.as_millis() as u32;
    if left <= EXIT {
        let t = left as f32 / EXIT as f32;
        return (t * t * (3. - 2. * t), left.clamp(1, 16));
    }
    if entering && age < ENTER {
        let t = age as f32 / ENTER as f32;
        return (1. - 0.9 * (1. - t).powi(3), 16);
    }
    (1., left - EXIT)
}

unsafe fn motion_enabled() -> bool {
    let mut enabled = 0i32;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0) != 0
        && enabled != 0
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
        self.indicator.motion.take();
        let window = self.indicator.window.replace(null_mut());
        if !window.is_null() {
            DestroyWindow(window);
        }
    }

    pub(super) unsafe fn indicator_tick(&self) {
        // A queued WM_TIMER can outlive KillTimer or a replacement SetTimer.
        if let Some((until, _)) = self.indicator.active.get() {
            let now = Instant::now();
            if now < until {
                let left = until - now;
                let delay = if let Some(motion) = self.indicator.motion.take() {
                    let (amount, delay) = frame(now - motion.start, left, motion.entering);
                    if !motion.card.display(self.indicator.window.get(), amount) {
                        self.dismiss();
                        return;
                    }
                    self.indicator.motion.set(Some(motion));
                    delay
                } else {
                    left.as_millis() as u32 + 1
                };
                if SetTimer(self.h, TIMER, delay, None) != 0 {
                    return;
                }
            }
        }
        self.dismiss();
    }

    pub(super) unsafe fn show_locks(&self, changes: &[(usize, bool)]) -> bool {
        let style = self.saved.borrow().appearance;
        !self.paused.get()
            && self.saved.borrow().lock_alerts()
            && self.present_indicator(Content::Locks(changes), Priority::Lock, style)
    }

    pub(super) unsafe fn preview_locks(&self, changes: &[(usize, bool)]) -> bool {
        let style = self.edit.borrow().appearance;
        if style.presentation || self.saved.borrow().appearance.presentation {
            // The inline preview still works while sharing a screen.
            return true;
        }
        self.present_indicator(Content::Locks(changes), Priority::Lock, style)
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
        let style = self.saved.borrow().appearance;
        self.present_indicator(Content::Status(text), priority, style);
    }

    unsafe fn present_indicator(
        &self,
        content: Content<'_>,
        priority: Priority,
        style: Appearance,
    ) -> bool {
        if cfg!(test) || style.presentation || !self.indicator.accepts(priority, Instant::now()) {
            return false;
        }
        if let Content::Locks(changes) = &content {
            if !(1..=LOCKS.len()).contains(&changes.len())
                || changes.iter().any(|&(i, _)| i >= LOCKS.len())
            {
                return false;
            }
        }
        let style = style.bounded();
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
        let entering = window.is_null();
        if entering {
            window = popup(r, &title);
            if window.is_null() {
                return false;
            }
            self.indicator.window.set(window);
        } else {
            SetWindowTextW(window, title.as_ptr());
        }
        let dpi = GetDpiForWindow(window).clamp(96, 768) as i32;
        let timeout = style.timeout_ms(priority == Priority::Lock);
        let Some(card) = paint::Surface::new(dpi, r, &content, style) else {
            self.dismiss();
            return false;
        };
        let animate = style.animate && motion_enabled();
        let duration = Duration::from_millis(timeout.into());
        let (amount, delay) = if animate {
            frame(Duration::ZERO, duration, entering)
        } else {
            (1., timeout)
        };
        if !card.display(window, amount) || SetTimer(self.h, TIMER, delay, None) == 0 {
            self.dismiss();
            return false;
        }
        let start = Instant::now();
        self.indicator.motion.set(animate.then_some(Motion {
            card,
            start,
            entering,
        }));
        self.indicator
            .active
            .set(Some((start + duration, priority)));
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
        if cfg!(test)
            || !self.saved.borrow().indicators
            || self.saved.borrow().appearance.presentation
            || self.mic_pending.replace(true)
        {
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
