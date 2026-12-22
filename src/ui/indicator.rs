use super::*;
use windows_sys::Win32::System::SystemServices::{
    SS_CENTER, SS_CENTERIMAGE, SS_ENDELLIPSIS, SS_NOPREFIX,
};

const HIDE: usize = 78;
pub(super) const MIC: u32 = WM_APP + 73;

// Short-lived, click-through native label. Never activate a second window
// over a shortcut target, and release it completely once the timer expires.
impl App {
    pub(super) unsafe fn dismiss(&self) {
        KillTimer(self.h, HIDE);
        let label = self.indicator.replace(null_mut());
        if !label.is_null() {
            DestroyWindow(label);
        }
    }
    pub(super) unsafe fn announce(&self, text: &str, force: bool) {
        if cfg!(test) || self.paused.get() || (!force && !self.saved.borrow().indicators) {
            return;
        }
        self.dismiss();
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let r = info.rcWork;
        let width = self.px(426).min(r.right - r.left);
        let height = self.px(44);
        let label = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            WC_STATICW,
            wide(text).as_ptr(),
            WS_POPUP | SS_CENTER | SS_CENTERIMAGE | SS_NOPREFIX | SS_ENDELLIPSIS,
            r.left + (r.right - r.left - width) / 2,
            r.bottom - height - self.px(44),
            width,
            height,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if label.is_null() {
            return;
        }
        self.indicator.set(label);
        SendMessageW(label, WM_SETFONT, self.fonts.get()[2] as usize, 0);
        if SetLayeredWindowAttributes(label, 0, 242, LWA_ALPHA) == 0
            || SetTimer(self.h, HIDE, 2200, None) == 0
        {
            self.dismiss();
            return;
        }
        ShowWindow(label, SW_SHOWNOACTIVATE);
    }
    pub(super) fn microphone_check(&self) {
        if cfg!(test) || !self.saved.borrow().indicators || self.mic_pending.replace(true) {
            return;
        }
        let hwnd = self.h as usize;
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
                    PostMessageW(hwnd as HWND, MIC, state, 0);
                }
            });
        if task.is_err() {
            self.mic_pending.set(false);
        }
    }
    pub(super) unsafe fn mic_done(&self, state: usize) {
        if self.mic_pending.replace(false) {
            self.announce(
                match state {
                    1 => "Default microphone   •   Muted",
                    2 => "Default microphone   •   Unmuted",
                    _ => "Microphone shortcut sent   •   Check your app",
                },
                false,
            );
        }
    }
}
pub(super) const TIMER: usize = HIDE;
