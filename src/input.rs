use crate::model::*;
mod dispatch;
use std::{
    cell::RefCell,
    collections::VecDeque,
    mem::size_of,
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount, Threading::*},
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

// One independent message loop. Neither window painting nor file I/O runs
// inside the low-level mouse procedure. No keyboard capture is installed.
const DISPATCH: u32 = WM_APP + 47;
pub const FAILED: u32 = WM_APP + 48;
pub const UI_ACTION: u32 = WM_APP + 49;
pub const GUIDE_VISIBILITY: u32 = WM_APP + 77;
const SUSPEND: u32 = WM_APP + 78;
const RESUME: u32 = WM_APP + 79;
pub const MICROPHONE_USED: u32 = WM_APP + 80;

#[derive(Clone, Copy)]
struct PressGuard {
    button: usize,
    focus: usize,
}

struct Runtime {
    window: usize,
    stopped: Arc<AtomicBool>,
    suspended: Arc<AtomicBool>,
    pending: VecDeque<(Decision, usize, u32, Option<PressGuard>)>,
    tracking: bool,
    focus: Option<usize>,
    timer: usize,
    guide: bool,
    config: Config,
    target: usize,
    current: Buttons,
    router: Router,
}
impl Runtime {
    fn pending_changed(&mut self) {
        self.tracking = self.router.tracks_pointer()
            || self
                .pending
                .iter()
                .any(|(d, _, _, f)| f.is_some() || matches!(d, Decision::Click(..)));
    }
    fn pointer_change(&mut self, msg: u32, data: u32, pos: (i32, i32)) {
        if !self.tracking {
            return;
        }
        let position = (msg == WM_MOUSEMOVE).then_some(pos);
        let keep = match decode(msg, data) {
            Some(Event::Down(i)) => Some(i),
            _ => None,
        };
        let button_down = matches!(
            msg,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_XBUTTONDOWN | WM_MBUTTONDOWN
        );
        let count = self.pending.len();
        self.pending.retain(|(d, _, _, guard)| match *d {
            Decision::Click(i, _) if keep == Some(i) => d.valid_at(Some(pos)),
            Decision::Send(..) if button_down => guard.is_none_or(|g| keep == Some(g.button)),
            _ => d.valid_at(position),
        });
        if self.router.pointer_change(position, keep, button_down) || self.pending.len() != count {
            self.sync_timer();
        }
    }
    fn verify_focus(&mut self, current: Option<usize>) {
        if self.focus.is_some() && self.focus != current {
            self.router.cancel();
            self.sync_timer();
        }
    }
    fn select_profile(&mut self, window: usize, path: Option<&str>) {
        self.pending.clear();
        self.router.cancel();
        self.sync_timer();
        self.target = window;
        if let Some(path) = path {
            let profile = self.config.resolve(path);
            self.current = profile.buttons;
            self.router.double = profile.double;
            self.router.hold = profile.hold;
            self.router.scroll = profile.scroll;
            self.router.gestures = profile.effective_gestures(&self.config.gestures);
        } else {
            self.current = Buttons::default();
            self.router.double = Default::default();
            self.router.hold = Default::default();
            self.router.scroll = Scroll::default();
            self.router.gestures = Buttons::default();
        }
    }
}
thread_local! {static ACTIVE:RefCell<Option<Runtime>>=const{RefCell::new(None)};}
fn decode(msg: u32, data: u32) -> Option<Event> {
    match msg {
        WM_XBUTTONDOWN | WM_XBUTTONUP => {
            let i = match (data >> 16) as u16 {
                XBUTTON1 => 0,
                XBUTTON2 => 1,
                _ => return None,
            };
            Some(if msg == WM_XBUTTONDOWN {
                Event::Down(i)
            } else {
                Event::Up(i)
            })
        }
        WM_MBUTTONDOWN => Some(Event::Down(2)),
        WM_MBUTTONUP => Some(Event::Up(2)),
        WM_MOUSEHWHEEL => Some(Event::Wheel((data as i32) >> 16)),
        WM_MOUSEWHEEL => Some(Event::Vertical((data as i32) >> 16)),
        _ => None,
    }
}
unsafe fn foreground(window: HWND) {
    // Store only the currently selected bindings. No paths or titles from
    // foreground changes are written to disk.
    let profiles = ACTIVE.with(|s| {
        s.borrow()
            .as_ref()
            .is_some_and(|s| s.config.profiles.len() > 1)
    });
    let path = if profiles {
        crate::profiles::executable(window)
    } else {
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        (pid != 0 && pid != GetCurrentProcessId()).then(String::new)
    };
    ACTIVE.with(|s| {
        if let Ok(mut a) = s.try_borrow_mut() {
            if let Some(r) = a.as_mut() {
                r.select_profile(window as usize, path.as_deref());
            }
        }
    });
}
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    foreground(GetForegroundWindow())
}
// Only compare focused window handles during a timed press. No key stream,
// control contents or window titles are needed.
fn focused_control(target: usize) -> Option<usize> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: query the foreground thread into our sized local buffer.
    (target != 0
        && unsafe { GetGUIThreadInfo(0, &mut info) } != 0
        && info.hwndActive as usize == target)
        .then_some(info.hwndFocus as usize)
}
unsafe fn modifier_down() -> bool {
    [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
        .into_iter()
        .any(|vk| GetAsyncKeyState(vk as i32) < 0)
}
unsafe extern "system" fn mouse(code: i32, msg: usize, ptr: isize) -> isize {
    let next = || CallNextHookEx(null_mut(), code, msg, ptr);
    // The test binary always chains hardware input unchanged.
    if cfg!(test) || code != 0 || ptr == 0 {
        return next();
    }
    let m = &*(ptr as *const MSLLHOOKSTRUCT);
    if m.flags & LLMHF_INJECTED != 0 {
        return next();
    }
    if matches!(
        msg as u32,
        WM_MOUSEMOVE
            | WM_LBUTTONDOWN
            | WM_RBUTTONDOWN
            | WM_XBUTTONDOWN
            | WM_MBUTTONDOWN
            | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
    ) {
        ACTIVE.with(|s| {
            if let Ok(mut state) = s.try_borrow_mut() {
                if let Some(rt) = state.as_mut() {
                    rt.pointer_change(msg as u32, m.mouseData, (m.pt.x, m.pt.y));
                }
            }
        });
    }
    let Some(event) = decode(msg as u32, m.mouseData) else {
        return next();
    };
    let vertical = matches!(event, Event::Vertical(_));
    let wheel = matches!(event, Event::Wheel(_) | Event::Vertical(_));
    if vertical
        && !ACTIVE.with(|s| {
            s.try_borrow().is_ok_and(|slot| {
                slot.as_ref()
                    .is_some_and(|r| r.router.scroll != Scroll::default())
            })
        })
    {
        return next();
    }
    let focus = GetForegroundWindow() as usize;
    let skip = modifier_down();
    let under_cursor = GetAncestor(WindowFromPoint(m.pt), GA_ROOT) as usize;
    let mut blocked = None;
    let decision = ACTIVE.with(|s| {
        let Ok(mut slot) = s.try_borrow_mut() else {
            return Decision::Pass;
        };
        let Some(r) = slot.as_mut() else {
            return Decision::Pass;
        };
        if r.stopped.load(Ordering::Acquire) {
            return Decision::Pass;
        }
        // Native fallback must not steal a click that would focus a different app.
        let native = matches!(event, Event::Down(i) if r.current[i].action == 0);
        let target = if r.suspended.load(Ordering::Acquire)
            || focus != r.target
            || skip
            || under_cursor == r.window
            || (vertical || native) && under_cursor != focus
        {
            0
        } else {
            focus
        };
        if !wheel && r.focus.is_some() {
            r.verify_focus(focused_control(target));
        }
        let buttons = if target == 0 {
            Buttons::default()
        } else {
            r.current
        };
        let guard = match event {
            Event::Down(button) | Event::Up(button) => {
                r.focus.map(|focus| PressGuard { button, focus })
            }
            _ => None,
        };
        let decision = r
            .router
            .event(event, &buttons, (m.pt.x, m.pt.y), target, m.time);
        if !wheel {
            r.sync_timer();
        }
        if !matches!(decision, Decision::Pass | Decision::Consume) {
            if !r.queue(decision, target, guard) {
                blocked = Some(r.window);
                if wheel {
                    return Decision::Pass;
                }
            }
            return Decision::Consume;
        }
        decision
    });
    if let Some(window) = blocked {
        PostMessageW(window as HWND, FAILED, 0, 0);
    }
    match decision {
        Decision::Pass => next(),
        _ => 1,
    }
}
fn keys(b: Binding) -> Vec<INPUT> {
    let Some(seq) = b.chord() else {
        return Vec::new();
    };
    let mut inputs = Vec::new();
    for up in [false, true] {
        for i in 0..seq.len() {
            let k = seq[if up { seq.len() - 1 - i } else { i }];
            let extended =
                matches!(
                    k,
                    VK_LEFT
                        | VK_RIGHT
                        | VK_HOME
                        | VK_END
                        | VK_PRIOR
                        | VK_NEXT
                        | VK_INSERT
                        | VK_DELETE
                        | VK_LWIN
                        | VK_RWIN
                        | VK_UP
                        | VK_DOWN
                        | 0xa6..=0xb7
                ) || (b.action == CUSTOM && b.hotkey & 0x800 != 0 && k == *seq.last().unwrap());
            let flags = if up { KEYEVENTF_KEYUP } else { 0 }
                | if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: k,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            });
        }
    }
    inputs
}
pub unsafe fn emit(binding: Binding, target: usize) -> bool {
    let frames = keys(binding);
    if frames.is_empty()
        || target == 0
        || GetForegroundWindow() as usize != target
        || modifier_down()
    {
        return true;
    }
    let len = frames.len() as u32;
    let sent = SendInput(len, frames.as_ptr(), size_of::<INPUT>() as i32);
    if sent > 0 && sent < len {
        // Release only keys whose down packets could already have been delivered.
        let releases = sent.min(len - sent);
        SendInput(
            releases,
            frames[(len - releases) as usize..].as_ptr(),
            size_of::<INPUT>() as i32,
        );
    }
    sent == len
}
pub struct Hooks {
    stopped: Arc<AtomicBool>,
    suspended: Arc<AtomicBool>,
    thread: u32,
    worker: Option<JoinHandle<()>>,
}
impl Hooks {
    pub fn cancel_pending(&self) {
        self.suspended.store(true, Ordering::Release);
        unsafe {
            PostThreadMessageW(self.thread, SUSPEND, 0, 0);
        }
    }
    pub fn resume(&self) {
        // Reopen input only after the hook thread has discarded all old work.
        unsafe {
            PostThreadMessageW(self.thread, RESUME, 0, 0);
        }
    }
    pub fn start(config: &Config, notify: HWND) -> Result<Option<Self>, String> {
        if !config.mouse_active() {
            return Ok(None);
        }
        if !config.check() {
            return Err("Please finish the shortcut first.".into());
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let config = config.clone();
        let window = notify as usize;
        let stopped = Arc::new(AtomicBool::new(false));
        let suspended = Arc::new(AtomicBool::new(false));
        let sleeping = suspended.clone();
        let quit = stopped.clone();
        let worker = thread::Builder::new()
            .name("Mouse shortcuts".into())
            .spawn(move || unsafe {
                let mut m = MSG::default();
                PeekMessageW(&mut m, null_mut(), 0, 0, PM_NOREMOVE);
                ACTIVE.with(|s| {
                    s.replace(Some(Runtime {
                        window,
                        stopped: quit.clone(),
                        suspended: sleeping.clone(),
                        tracking: false,
                        focus: None,
                        pending: VecDeque::with_capacity(64),
                        timer: 0,
                        guide: false,
                        config,
                        target: 0,
                        current: Buttons::default(),
                        router: Router::default(),
                    }))
                });
                let focus = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    null_mut(),
                    Some(changed),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );
                foreground(GetForegroundWindow());
                let hook = SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(mouse),
                    GetModuleHandleW(std::ptr::null()),
                    0,
                );
                if !focus.is_null() && !hook.is_null() && tx.send(GetCurrentThreadId()).is_ok() {
                    while !quit.load(Ordering::Acquire) && GetMessageW(&mut m, null_mut(), 0, 0) > 0
                    {
                        if m.message == SUSPEND {
                            ACTIVE.with(|s| {
                                if let Some(rt) = s.borrow_mut().as_mut() {
                                    rt.select_profile(0, None);
                                }
                            });
                        } else if m.message == RESUME {
                            foreground(GetForegroundWindow());
                            sleeping.store(false, Ordering::Release);
                        } else if m.message == DISPATCH {
                            let action = ACTIVE.with(|s| {
                                s.borrow_mut().as_mut().and_then(|r| {
                                    let item = r.pending.pop_front()?;
                                    if item.3.is_some() || matches!(item.0, Decision::Click(..)) {
                                        r.pending_changed();
                                    }
                                    Some(item)
                                })
                            });
                            if let Some((decision, target, time, guard)) = action {
                                if GetTickCount().wrapping_sub(time) < ACTION_LIMIT_MS
                                    && guard
                                        .is_none_or(|g| focused_control(target) == Some(g.focus))
                                    && !dispatch::deliver(
                                        window as HWND,
                                        decision,
                                        target,
                                        &quit,
                                        &sleeping,
                                    )
                                {
                                    PostMessageW(window as HWND, FAILED, 0, 0);
                                }
                            }
                        } else if m.message == WM_TIMER && m.hwnd.is_null() {
                            dispatch::tick(m.wParam);
                        } else {
                            DispatchMessageW(&m);
                        }
                    }
                }
                if !hook.is_null() {
                    UnhookWindowsHookEx(hook);
                }
                if !focus.is_null() {
                    UnhookWinEvent(focus);
                }
                if let Some(mut runtime) = ACTIVE.with(|s| s.replace(None)) {
                    runtime.router.cancel();
                    runtime.sync_timer();
                }
            })
            .map_err(|e| e.to_string())?;
        match rx.recv_timeout(std::time::Duration::from_secs(4)) {
            Ok(thread) => Ok(Some(Self {
                stopped,
                suspended,
                thread,
                worker: Some(worker),
            })),
            Err(_) => {
                stopped.store(true, Ordering::Release);
                Err("Windows could not enable the mouse shortcuts.".into())
            }
        }
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(w) = self.worker.take() {
            if unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) } != 0 {
                let _ = w.join();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn runtime(config: Config) -> Runtime {
        Runtime {
            window: 1,
            stopped: Arc::new(AtomicBool::new(false)),
            suspended: Arc::new(AtomicBool::new(false)),
            tracking: false,
            focus: None,
            pending: VecDeque::new(),
            timer: 0,
            guide: false,
            config,
            target: 0,
            current: Buttons::default(),
            router: Router::default(),
        }
    }
    #[test]
    fn regression_same_click_survives_queue_but_movement_or_another_button_cancels_it() {
        for (msg, pos, keep) in [
            (WM_MBUTTONDOWN, (0, 0), true),
            (WM_MBUTTONDOWN, (9, 0), false),
            (WM_LBUTTONDOWN, (0, 0), false),
            (WM_MOUSEWHEEL, (0, 0), false),
        ] {
            let mut rt = runtime(Config::default());
            rt.router.hold[2] = Binding::preset(5);
            rt.router.event(Event::Down(2), &rt.current, (0, 0), 2, 0);
            let click = rt.router.event(Event::Up(2), &rt.current, (0, 0), 2, 10);
            assert_eq!(click, Decision::Click(2, (0, 0)));
            rt.pending.push_back((click, 2, 10, None));
            rt.pending_changed();
            rt.pointer_change(msg, 0, pos);
            assert_eq!(!rt.pending.is_empty(), keep);
        }
    }
    #[test]
    fn delayed_mouse_actions_require_the_same_focused_control() {
        for focus in [None, Some(11), Some(12)] {
            let mut rt = runtime(Config::default());
            rt.focus = Some(11);
            rt.current[0] = Binding::preset(14);
            rt.router.double[0] = Binding::preset(5);
            rt.router.event(Event::Down(0), &rt.current, (0, 0), 2, 0);
            rt.router.event(Event::Up(0), &rt.current, (0, 0), 2, 10);
            rt.verify_focus(focus);
            let expected = if focus == Some(11) {
                Decision::Send(Binding::preset(14), 1)
            } else {
                Decision::Consume
            };
            assert_eq!(rt.router.tick(0, 310, (0, 0), 2, false), expected);
        }
    }
    #[test]
    fn regression_delayed_shortcuts_cancel_on_an_unrelated_press() {
        for (msg, data, keep) in [
            (WM_LBUTTONDOWN, 0, false),
            (WM_RBUTTONDOWN, 0, false),
            (WM_MBUTTONDOWN, 0, false),
            (WM_XBUTTONDOWN, 0x20000, false),
            (WM_XBUTTONDOWN, 0x10000, true),
            (WM_MOUSEMOVE, 0, true),
            (WM_MOUSEWHEEL, 0, true),
            (WM_MOUSEHWHEEL, 0, true),
        ] {
            let mut rt = runtime(Config::default());
            rt.current[0] = Binding::preset(14);
            rt.router.double[0] = Binding::preset(5);
            rt.router.event(Event::Down(0), &rt.current, (0, 0), 2, 0);
            rt.router.event(Event::Up(0), &rt.current, (0, 0), 2, 10);
            rt.pending_changed();
            rt.pointer_change(msg, data, (0, 0));
            if msg == WM_XBUTTONDOWN && keep {
                rt.router.event(Event::Down(0), &rt.current, (0, 0), 2, 120);
                assert_eq!(
                    rt.router.event(Event::Up(0), &rt.current, (0, 0), 2, 140),
                    Decision::Send(Binding::preset(5), 1)
                );
            }
            let expected = if matches!(msg, WM_MOUSEMOVE | WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
                Decision::Send(Binding::preset(14), 1)
            } else {
                Decision::Consume
            };
            assert_eq!(rt.router.tick(0, 310, (0, 0), 2, false), expected);
        }
    }
    #[test]
    fn a_completed_guarded_press_survives_a_repeat_or_a_wheel_but_not_another_button() {
        for (msg, data, keep) in [
            (WM_XBUTTONDOWN, 0x10000, true),
            (WM_XBUTTONDOWN, 0x20000, false),
            (WM_LBUTTONDOWN, 0, false),
            (WM_MOUSEWHEEL, 0, true),
            (WM_MOUSEHWHEEL, 0, true),
        ] {
            let mut rt = runtime(Config::default());
            rt.pending.push_back((
                Decision::Send(Binding::preset(5), 1),
                2,
                20,
                Some(PressGuard {
                    button: 0,
                    focus: 11,
                }),
            ));
            rt.pending_changed();
            rt.pointer_change(msg, data, (0, 0));
            assert_eq!(rt.pending.len(), usize::from(keep));
        }
    }
    #[test]
    fn free_spinning_wheels_do_not_suppress_mapped_holds() {
        for msg in [WM_MOUSEWHEEL, WM_MOUSEHWHEEL] {
            let mut rt = runtime(Config::default());
            rt.current[0] = Binding::preset(5);
            rt.router.hold[0] = Binding::preset(6);
            rt.router.event(Event::Down(0), &rt.current, (0, 0), 2, 0);
            rt.pending_changed();
            rt.pointer_change(msg, 0, (0, 0));
            assert_eq!(
                rt.router.tick(0, HOLD_MS, (0, 0), 2, true),
                Decision::Send(Binding::preset(6), 1)
            );
        }
    }
    #[test]
    fn pointer_changes_cancel_native_clicks_before_and_after_queueing() {
        for (msg, data, pos) in [
            (WM_MOUSEWHEEL, 0, (0, 0)),
            (WM_MOUSEHWHEEL, 0, (0, 0)),
            (WM_LBUTTONDOWN, 0, (0, 0)),
            (WM_RBUTTONDOWN, 0, (0, 0)),
            (WM_XBUTTONDOWN, 0x10000, (0, 0)),
            (WM_MOUSEMOVE, 0, (0, 9)),
        ] {
            let mut rt = runtime(Config::default());
            rt.router.double[2] = Binding::preset(5);
            for e in [Event::Down(2), Event::Up(2)] {
                rt.router.event(e, &rt.current, (0, 0), 2, 0);
            }
            rt.pending
                .push_back((Decision::Click(2, (0, 0)), 2, 0, None));
            rt.pending_changed();
            rt.pointer_change(msg, data, pos);
            assert!(!rt.tracking && rt.pending.is_empty() && !rt.router.timed());
            assert_eq!(rt.router.tick(2, 301, (0, 0), 2, false), Decision::Consume);
        }
        let mut rt = runtime(Config::default());
        rt.router.hold[2] = Binding::preset(5);
        rt.router.event(Event::Down(2), &rt.current, (0, 0), 2, 0);
        rt.pending_changed();
        rt.pointer_change(WM_MOUSEMOVE, 0, (80, 0));
        assert_eq!(
            rt.router.event(Event::Up(2), &rt.current, (0, 0), 2, 600),
            Decision::Consume
        );
    }
    #[test]
    fn standard_mouse_gestures_switch_together_with_buttons_and_cancel_on_refocus() {
        let mut config = Config::default();
        config.profiles[0].buttons[2] = Binding::preset(GESTURE);
        config.gestures[1] = Binding::preset(5);
        let index = config.add_app(r"C:\Apps\Demo.exe".into()).unwrap();
        config.set_gesture(index, 1, Binding::preset(6));
        config.profiles[index].double[0] = Binding::preset(7);
        config.profiles[index].hold[2] = Binding::preset(GUIDE);
        config.profiles[index].scroll.speed = 150;
        let mut rt = runtime(config);
        let event =
            |rt: &mut Runtime, event, x| rt.router.event(event, &rt.current, (x, 0), rt.target, 0);
        rt.select_profile(2, Some(r"c:\APPS\Demo.exe"));
        assert_eq!(
            event(&mut rt, Event::Vertical(120), 0),
            Decision::Scroll(180)
        );
        assert_eq!(event(&mut rt, Event::Down(0), 0), Decision::Consume);
        assert_eq!(event(&mut rt, Event::Up(0), 0), Decision::Consume);
        assert!(rt.router.timed());
        assert_eq!(event(&mut rt, Event::Down(2), 0), Decision::Consume);
        assert_eq!(
            rt.router.tick(2, HOLD_MS, (-48, 0), 2, true),
            Decision::Consume
        );
        assert!(!rt.router.guide_visible());
        assert_eq!(
            event(&mut rt, Event::Up(2), -48),
            Decision::Send(Binding::preset(6), 1)
        );
        assert_eq!(event(&mut rt, Event::Down(2), 0), Decision::Consume);
        rt.select_profile(3, Some(r"C:\Other\Demo.exe"));
        assert!(!rt.router.timed());
        assert_eq!(event(&mut rt, Event::Vertical(120), 0), Decision::Pass);
        assert_eq!(event(&mut rt, Event::Down(0), 0), Decision::Pass);
        assert_eq!(event(&mut rt, Event::Up(2), -48), Decision::Consume);
        assert_eq!(event(&mut rt, Event::Down(2), 0), Decision::Consume);
        assert_eq!(
            event(&mut rt, Event::Up(2), -48),
            Decision::Send(Binding::preset(5), 1)
        );
        rt.select_profile(4, None);
        assert_eq!(event(&mut rt, Event::Down(2), 0), Decision::Pass);
    }
    #[test]
    fn native_hook_starts_and_exits_in_passthrough_test_mode() {
        let mut config = Config::default();
        assert!(Hooks::start(&config, null_mut()).unwrap().is_none());
        let i = config
            .add_app(r"C:\Fixture\SideKeyExample.exe".into())
            .unwrap();
        config.profiles[i].buttons[0] = Binding::preset(5);
        let hooks = Hooks::start(&config, null_mut()).unwrap().unwrap();
        let flag = hooks.stopped.clone();
        assert!(!flag.load(Ordering::Acquire));
        hooks.cancel_pending();
        assert!(hooks.suspended.load(Ordering::Acquire));
        hooks.resume();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while hooks.suspended.load(Ordering::Acquire) && std::time::Instant::now() < end {
            thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!hooks.suspended.load(Ordering::Acquire));
        drop(hooks);
        assert!(flag.load(Ordering::Acquire));
    }
    #[test]
    fn limits_inputs() {
        for k in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_RBUTTONUP] {
            assert!(decode(k, 0).is_none())
        }
        assert!(matches!(decode(WM_MBUTTONDOWN, 0), Some(Event::Down(2))));
        assert!(matches!(
            decode(WM_MOUSEWHEEL, 0xff880000),
            Some(Event::Vertical(-120))
        ));
        assert!(matches!(
            decode(WM_XBUTTONDOWN, 0x10000),
            Some(Event::Down(0))
        ));
        assert!(matches!(decode(WM_XBUTTONUP, 0x20000), Some(Event::Up(1))));
        assert!(matches!(
            decode(WM_MOUSEHWHEEL, 0xff880000),
            Some(Event::Wheel(-120))
        ));
    }
    #[test]
    fn assistant_buttons_never_generate_keyboard_input() {
        for id in [OPEN_CODEX, OPEN_CHATGPT] {
            let binding = Binding::preset(id);
            assert!(binding.ui_action());
            assert!(keys(binding).is_empty());
        }
    }
    #[test]
    fn balanced_shortcuts() {
        for a in 3..ACTIONS.len() {
            let frames = keys(Binding::preset(a as u8));
            for i in 0..frames.len() / 2 {
                let down = unsafe { frames[i].Anonymous.ki };
                let up = unsafe { frames[frames.len() - 1 - i].Anonymous.ki };
                assert_eq!(down.wVk, up.wVk);
                assert_eq!(down.dwFlags | KEYEVENTF_KEYUP, up.dwFlags);
                assert_eq!(down.dwFlags & KEYEVENTF_KEYUP, 0);
            }
        }
    }
}
