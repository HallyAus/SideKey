use crate::model::*;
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
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

// One independent message loop. Neither window painting nor file I/O runs
// inside the low-level mouse procedure. No keyboard capture is installed.
const DISPATCH: u32 = WM_APP + 47;
pub const FAILED: u32 = WM_APP + 48;
pub const UI_ACTION: u32 = WM_APP + 49;
struct Runtime {
    window: usize,
    stopped: Arc<AtomicBool>,
    pending: VecDeque<(Binding, u32, usize)>,
    config: Config,
    target: usize,
    current: Buttons,
    router: Router,
}
impl Runtime {
    fn select_profile(&mut self, window: usize, path: Option<&str>) {
        self.pending.clear();
        self.router.cancel();
        self.target = window;
        if let Some(path) = path {
            let profile = self.config.resolve(path);
            self.current = profile.buttons;
            self.router.gestures = profile.effective_gestures(&self.config.gestures);
        } else {
            self.current = Buttons::default();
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
    let Some(event) = decode(msg as u32, m.mouseData) else {
        return next();
    };
    let focus = GetForegroundWindow() as usize;
    let wheel = matches!(event, Event::Wheel(_));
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
        let target = if focus != r.target || skip || under_cursor == r.window {
            0
        } else {
            focus
        };
        let buttons = if target == 0 {
            Buttons::default()
        } else {
            r.current
        };
        let decision = r
            .router
            .event(event, &buttons, (m.pt.x, m.pt.y), target, m.time);
        if let Decision::Send(b, count) = decision {
            if r.pending.len() >= 64
                || PostThreadMessageW(GetCurrentThreadId(), DISPATCH, 0, 0) == 0
            {
                blocked = Some(r.window);
                if wheel {
                    return Decision::Pass;
                }
            } else {
                r.pending.push_back((b, count, target));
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
        Decision::Consume | Decision::Send(..) => 1,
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
    thread: u32,
    worker: Option<JoinHandle<()>>,
}
impl Hooks {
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
                        pending: VecDeque::with_capacity(64),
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
                        if m.message == DISPATCH {
                            let action = ACTIVE.with(|s| {
                                s.borrow_mut().as_mut().and_then(|r| r.pending.pop_front())
                            });
                            if let Some((binding, count, target)) = action {
                                for _ in 0..count {
                                    if quit.load(Ordering::Acquire)
                                        || GetForegroundWindow() as usize != target
                                    {
                                        break;
                                    }
                                    if binding.ui_action() {
                                        PostMessageW(
                                            window as HWND,
                                            UI_ACTION,
                                            binding.action as usize,
                                            target as isize,
                                        );
                                        break;
                                    }
                                    if !emit(binding, target) {
                                        PostMessageW(window as HWND, FAILED, 0, 0);
                                        break;
                                    }
                                }
                            }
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
                ACTIVE.with(|s| s.replace(None));
            })
            .map_err(|e| e.to_string())?;
        match rx.recv_timeout(std::time::Duration::from_secs(4)) {
            Ok(thread) => Ok(Some(Self {
                stopped,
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
    #[test]
    fn standard_mouse_gestures_switch_together_with_buttons_and_cancel_on_refocus() {
        let mut config = Config::default();
        config.profiles[0].buttons[2] = Binding::preset(GESTURE);
        config.gestures[1] = Binding::preset(5);
        let index = config.add_app(r"C:\Apps\Demo.exe".into()).unwrap();
        config.set_gesture(index, 1, Binding::preset(6));
        let mut rt = Runtime {
            window: 1,
            stopped: Arc::new(AtomicBool::new(false)),
            pending: VecDeque::new(),
            config,
            target: 0,
            current: Buttons::default(),
            router: Router::default(),
        };
        let event =
            |rt: &mut Runtime, event, x| rt.router.event(event, &rt.current, (x, 0), rt.target, 0);
        rt.select_profile(2, Some(r"c:\APPS\Demo.exe"));
        assert_eq!(event(&mut rt, Event::Down(2), 0), Decision::Consume);
        assert_eq!(
            event(&mut rt, Event::Up(2), -48),
            Decision::Send(Binding::preset(6), 1)
        );
        assert_eq!(event(&mut rt, Event::Down(2), 0), Decision::Consume);
        rt.select_profile(3, Some(r"C:\Other\Demo.exe"));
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
        drop(hooks);
        assert!(flag.load(Ordering::Acquire));
    }
    #[test]
    fn limits_inputs() {
        for k in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_RBUTTONUP, WM_MOUSEWHEEL] {
            assert!(decode(k, 0).is_none())
        }
        assert!(matches!(decode(WM_MBUTTONDOWN, 0), Some(Event::Down(2))));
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
