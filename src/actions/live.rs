use super::paint::{self, Theme};
use super::*;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};

const CLASS: *const u16 = w!("SideKey.ActionsRing.1");
const RADIUS: i32 = 196;
const TIMER: usize = 1;
const LIFETIME: Duration = Duration::from_secs(12);
const MIN_GAP: Duration = Duration::from_millis(80);

thread_local! {
    static LIVE:RefCell<Option<Rc<Live>>>=const{RefCell::new(None)};
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Destination {
    window: HWND,
    thread: u32,
    process: u32,
    focus: HWND,
}
impl Destination {
    unsafe fn capture(window: HWND) -> Option<Self> {
        if window.is_null()
            || window != GetForegroundWindow()
            || IsWindowVisible(window) == 0
            || IsIconic(window) != 0
        {
            return None;
        }
        let mut process = 0;
        let thread = GetWindowThreadProcessId(window, &mut process);
        if thread == 0 || process == 0 || process == GetCurrentProcessId() {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(thread, &mut info) == 0 || info.hwndActive != window {
            return None;
        }
        Some(Self {
            window,
            thread,
            process,
            focus: info.hwndFocus,
        })
    }
    unsafe fn current(self) -> bool {
        Self::capture(self.window) == Some(self)
    }
}

#[derive(Debug, PartialEq)]
enum Next {
    Wait,
    Stop,
    Fire(Step, bool),
}
struct Schedule {
    steps: VecDeque<Step>,
    due: Duration,
}
impl Schedule {
    fn new(steps: Vec<Step>, now: Duration) -> Self {
        let mut s = Self {
            steps: steps.into(),
            due: now,
        };
        s.advance(now);
        s
    }
    fn advance(&mut self, now: Duration) {
        if let Some(step) = self.steps.front() {
            self.due = now + MIN_GAP.max(Duration::from_millis(step.wait as u64));
        }
    }
    fn poll(&mut self, now: Duration, ready: bool) -> Next {
        if !ready || self.steps.is_empty() || now > self.due + Duration::from_secs(1) {
            self.steps.clear();
            return Next::Stop;
        }
        if now < self.due {
            return Next::Wait;
        }
        let step = self.steps.pop_front().unwrap();
        if !step.runnable() {
            self.steps.clear();
            return Next::Stop;
        }
        self.advance(now);
        Next::Fire(step, self.steps.is_empty())
    }
}

struct Live {
    h: HWND,
    parent: HWND,
    destination: Destination,
    config: Actions,
    theme: Theme,
    started: Instant,
    hover: Cell<Option<usize>>,
    pressed: Cell<Option<usize>>,
    schedule: RefCell<Option<Schedule>>,
    busy: Cell<bool>,
}
unsafe fn down(vk: u16) -> bool {
    GetAsyncKeyState(vk as i32) < 0
}
unsafe fn interrupted() -> bool {
    [VK_ESCAPE, VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
        .into_iter()
        .any(|key| down(key))
}

fn unicode_frames(text: &str) -> Vec<INPUT> {
    if !printable(text) {
        return vec![];
    }
    text.encode_utf16()
        .flat_map(|unit| {
            [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP].map(|flags| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wScan: unit,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            })
        })
        .collect()
}
unsafe fn send_text(to: Destination, text: &str) -> bool {
    let frames = unicode_frames(text);
    if frames.is_empty() || to.focus.is_null() || !to.current() || interrupted() {
        return false;
    }
    // Native password edits can be recognised. Other apps can draw their own
    // fields, so the editor still warns against storing any secrets.
    let mut buf = [0u16; 64];
    let n = GetClassNameW(to.focus, buf.as_mut_ptr(), buf.len() as i32);
    if n <= 0 {
        return false;
    }
    let class = String::from_utf16_lossy(&buf[..n as usize]).to_ascii_lowercase();
    if (class == "edit" || class.starts_with("richedit"))
        && GetWindowLongW(to.focus, GWL_STYLE) & ES_PASSWORD != 0
    {
        return false;
    }
    if !to.current() || interrupted() {
        return false;
    }
    // One bounded Unicode batch. No clipboard, Enter key, command line or retry.
    let sent = SendInput(
        frames.len() as u32,
        frames.as_ptr(),
        size_of::<INPUT>() as i32,
    ) as usize;
    if sent % 2 == 1 && sent < frames.len() && to.current() {
        SendInput(1, &frames[sent], size_of::<INPUT>() as i32);
    }
    sent == frames.len()
}

impl Live {
    fn current(&self) -> bool {
        LIVE.with_borrow(|live| live.as_ref().is_some_and(|v| v.h == self.h))
    }
    unsafe fn start(&self, b: Binding) {
        if matches!(b.action, SPOT..=MAGNIFY) {
            cancel();
            if self.destination.current() && !interrupted() && !crate::spotlight::toggle(b.action) {
                PostMessageW(self.parent, crate::input::FAILED, 0, 0);
            }
            return;
        }
        let plan = self.config.plan(b);
        if plan.is_empty() {
            cancel();
            return;
        }
        self.schedule
            .replace(Some(Schedule::new(plan, self.started.elapsed())));
        ShowWindow(self.h, SW_HIDE);
    }
    fn hit(&self, l: LPARAM) -> Option<usize> {
        let x = self.theme.logical(l as i16 as i32) - RADIUS;
        let y = self.theme.logical((l >> 16) as i16 as i32) - RADIUS;
        paint::sector(x as f64 / RADIUS as f64, y as f64 / RADIUS as f64)
    }
    unsafe fn tick(&self) {
        if self.busy.replace(true) {
            return;
        }
        self.update();
        self.busy.set(false);
    }
    unsafe fn update(&self) {
        let now = self.started.elapsed();
        if !self.current() {
            return;
        }
        if IsWindow(self.parent) == 0
            || IsWindowEnabled(self.parent) == 0
            || !self.destination.current()
            || interrupted()
        {
            cancel();
            return;
        }
        let next = self
            .schedule
            .borrow_mut()
            .as_mut()
            .map(|seq| seq.poll(now, true));
        if let Some(next) = next {
            match next {
                Next::Stop => cancel(),
                Next::Wait => {}
                Next::Fire(step, last) => {
                    if !self.destination.current() || interrupted() {
                        cancel();
                        return;
                    }
                    // No macro ID can reach emit. It also checks foreground
                    // and physically held modifiers just before sending.
                    let ok = match step.text {
                        Some(text) => send_text(self.destination, &text),
                        None => crate::input::emit(step.binding, self.destination.window as usize),
                    };
                    if self.current() && (last || !ok) {
                        cancel()
                    }
                    if !ok {
                        PostMessageW(self.parent, crate::input::FAILED, 0, 0);
                    }
                }
            }
            return;
        }
        let mut pt = POINT::default();
        if now > LIFETIME || GetCursorPos(&mut pt) == 0 {
            cancel();
            return;
        }
        if WindowFromPoint(pt) != self.h {
            if down(VK_LBUTTON) || down(VK_RBUTTON) || self.pressed.get().is_some() {
                cancel();
                return;
            }
            if self.hover.take().is_some() {
                InvalidateRect(self.h, null(), 0);
            }
        }
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(a) = LIVE.with_borrow(|live| live.as_ref().filter(|a| a.h == h).cloned()) else {
        return DefWindowProcW(h, m, w, l);
    };
    match m {
        WM_NCDESTROY => {
            LIVE.with_borrow_mut(|v| v.take());
            DefWindowProcW(h, m, w, l)
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint::repaint(h, &a.theme, |s| {
                s.fill(s.rect(0, 0, 2 * RADIUS, 2 * RADIUS), paint::BG);
                s.ring(&a.config, (RADIUS, RADIUS), RADIUS, a.hover.get(), false);
            });
            0
        }
        WM_TIMER if w == TIMER => {
            a.tick();
            0
        }
        WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_CANCELMODE | WM_CLOSE => {
            cancel();
            0
        }
        WM_MOUSEMOVE => {
            let hot = a.hit(l);
            if a.hover.replace(hot) != hot {
                InvalidateRect(h, null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            if a.schedule.borrow().is_none() {
                a.pressed.set(a.hit(l));
                if a.pressed.get().is_none() {
                    cancel()
                }
            }
            0
        }
        WM_LBUTTONUP => {
            if a.schedule.borrow().is_none() {
                if let Some(i) = a.pressed.take().filter(|&i| a.hit(l) == Some(i)) {
                    if a.destination.current() && !interrupted() {
                        a.start(a.config.ring[i]);
                        return 0;
                    }
                }
                cancel();
            }
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// Cancel on the parent window's UI thread when pausing, applying settings
/// or shutting down. No wait or background worker survives cancellation.
pub unsafe fn cancel() {
    if let Some(a) = LIVE.with_borrow_mut(Option::take) {
        KillTimer(a.h, TIMER);
        DestroyWindow(a.h);
    }
}

/// Dispatch on the UI thread with the original foreground HWND captured at
/// the trigger. No focus changes or recovery of lost focus are attempted.
pub unsafe fn trigger(parent: HWND, cfg: &Actions, action: u8, target: HWND) {
    if !matches!(action, RING..=LAST) || edit::editing() || !cfg.valid() {
        return;
    }
    if parent.is_null()
        || GetWindowThreadProcessId(parent, null_mut()) != GetCurrentThreadId()
        || IsWindowEnabled(parent) == 0
    {
        return;
    }
    if LIVE.with_borrow(Option::is_some) {
        cancel();
        return;
    }
    let Some(destination) = Destination::capture(target) else {
        return;
    };
    if interrupted() || !register(CLASS, Some(proc)) {
        return;
    }
    let mut point = POINT::default();
    if GetCursorPos(&mut point) == 0 {
        return;
    }
    let (work, dpi) = work_area(point);
    let d = ((RADIUS * 2 * dpi as i32) / 96)
        .min(work.right - work.left)
        .min(work.bottom - work.top);
    if d < 180 {
        return;
    }
    let x = (point.x - d / 2).clamp(work.left, work.right - d);
    let y = (point.y - d / 2).clamp(work.top, work.bottom - d);
    // The controller exists even for a delayed sequence with no visible ring.
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        CLASS,
        w!("SideKey Actions Ring"),
        WS_POPUP,
        x,
        y,
        d,
        d,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if h.is_null() {
        return;
    }
    let a = Rc::new(Live {
        h,
        parent,
        destination,
        config: cfg.clone(),
        theme: Theme::new(d as f64 / (RADIUS * 2) as f64),
        started: Instant::now(),
        hover: Cell::new(None),
        pressed: Cell::new(None),
        schedule: RefCell::new(None),
        busy: Cell::new(false),
    });
    LIVE.with_borrow_mut(|v| *v = Some(a.clone()));
    if SetTimer(h, TIMER, 25, None) == 0 {
        cancel();
        return;
    }
    if action != RING {
        a.start(Binding::preset(action));
        return;
    }
    let r = CreateEllipticRgn(0, 0, d, d);
    if r.is_null() || SetWindowRgn(h, r, 0) == 0 {
        if !r.is_null() {
            DeleteObject(r);
        }
        cancel();
        return;
    }
    if SetWindowPos(h, HWND_TOPMOST, x, y, d, d, SWP_NOACTIVATE | SWP_SHOWWINDOW) == 0 {
        cancel()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_packets_are_bounded_and_do_not_send() {
        let text = "Café 🖋";
        let v = unicode_frames(text);
        assert_eq!(v.len(), 2 * text.encode_utf16().count());
        for (pair, unit) in v.as_chunks::<2>().0.iter().zip(text.encode_utf16()) {
            for (i, item) in pair.iter().enumerate() {
                assert_eq!(item.r#type, INPUT_KEYBOARD);
                let key = unsafe { item.Anonymous.ki };
                assert_eq!((key.wVk, key.wScan), (0, unit));
                assert_eq!(
                    key.dwFlags,
                    KEYEVENTF_UNICODE | if i == 1 { KEYEVENTF_KEYUP } else { 0 }
                );
            }
        }
        for bad in [
            "",
            "line\nbreak",
            "tab\t",
            "a\0b",
            "a\u{2028}b",
            &"a".repeat(MAX_TEXT + 1),
        ] {
            assert!(unicode_frames(bad).is_empty());
        }
    }
    fn plan() -> Schedule {
        Schedule::new(
            vec![
                Step {
                    text: None,
                    binding: Binding::preset(5),
                    wait: 0,
                },
                Step {
                    text: None,
                    binding: Binding::preset(6),
                    wait: 250,
                },
            ],
            Duration::ZERO,
        )
    }
    #[test]
    fn delay_and_finish() {
        let mut s = plan();
        let ms = Duration::from_millis;
        assert_eq!(s.poll(ms(50), true), Next::Wait);
        assert_eq!(
            s.poll(ms(100), true),
            Next::Fire(
                Step {
                    binding: Binding::preset(5),
                    wait: 0,
                    text: None
                },
                false
            )
        );
        assert_eq!(s.poll(ms(349), true), Next::Wait);
        assert_eq!(
            s.poll(ms(350), true),
            Next::Fire(
                Step {
                    binding: Binding::preset(6),
                    wait: 250,
                    text: None
                },
                true
            )
        );
        assert_eq!(s.poll(ms(410), true), Next::Stop);
    }
    #[test]
    fn cancelled_stale_or_nested_steps_are_never_replayed() {
        let mut s = plan();
        assert_eq!(s.poll(Duration::ZERO, false), Next::Stop);
        assert_eq!(s.poll(MIN_GAP, true), Next::Stop);
        assert_eq!(plan().poll(Duration::from_secs(10), true), Next::Stop);
        let mut s = plan();
        s.steps[0].binding = Binding::preset(FIRST);
        assert_eq!(s.poll(MIN_GAP, true), Next::Stop);
    }
}
