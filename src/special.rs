//! Optional, per-device buttons via HID++ 0x1b04. Off until the user explicitly
//! saves a non-default binding. No keyboard or pointer HID collection is opened.
//! Wire format and masks:
//! https://lekensteyn.nl/files/logitech/x1b04_specialkeysmsebuttons.html
//! https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/special_keys.py

mod controls;
mod events;
#[cfg(test)]
mod verify;
mod wait;

use crate::{
    battery,
    model::{Binding, Buttons, CUSTOM},
};
use controls::{Assignments, Lease};
use serde::{Deserialize, Serialize};
use std::{
    mem::size_of,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, Threading::GetCurrentProcessId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub const EVENT: u32 = WM_APP + 53;
pub const FAILED: u32 = WM_APP + 54;

// Stable ordering for settings.json, independent of the firmware's row ordering.
pub const KEYS: [&str; 17] = [
    "Brightness down",
    "Brightness up",
    "Backlight down",
    "Backlight up",
    "Dictation",
    "Emoji",
    "Mute microphone",
    "Previous track",
    "Play / pause",
    "Next track",
    "Mute",
    "Volume down",
    "Volume up",
    "Calculator",
    "Screen capture",
    "Context menu",
    "Screen lock",
];
const KEY_IDS: [u16; KEYS.len()] = [
    0xc7, 0xc8, 0xe2, 0xe3, 0x103, 0x108, 0x11c, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0x0a, 0x10a,
    0xea, 0x6f,
];

#[derive(Clone, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Special {
    pub thumb: Binding,
    pub top: Binding,
    pub keys: [Binding; KEYS.len()],
}
impl Special {
    pub fn valid(&self) -> bool {
        self.thumb.valid(0)
            && self.top.valid(0)
            && self
                .keys
                .iter()
                .all(|b| b.valid(3) && (b.action != CUSTOM || b.hotkey & 0x0700 != 0))
    }
    pub fn active(&self) -> bool {
        self.thumb.action != 0 || self.top.action != 0 || self.keys.iter().any(|b| b.action != 0)
    }
}

fn conflicting(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "logioptionsplus_agent.exe"
            | "logioptionsplus.exe"
            | "logioptionsplus_appbroker.exe"
            | "logioptions.exe"
            | "logioptionsmgr.exe"
            | "logioptionsmanager.exe"
            | "logioptionsui.exe"
            | "logioptionsservice.exe"
            | "lghub_agent.exe"
            | "setpoint.exe"
            | "openlogi.exe"
    )
}

// Inspect just the image names. Never stop, suspend, or change the vendor software.
fn check_owner() -> Result<(), String> {
    const UNKNOWN: &str = "Windows could not check for competing button software.";
    // SAFETY: PROCESSENTRY32W is sized for the W APIs. Only the snapshot owns a handle.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(UNKNOWN.into());
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as _,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snapshot, &mut entry);
        let mut running = false;
        while ok != 0 {
            let n = entry
                .szExeFile
                .iter()
                .position(|&ch| ch == 0)
                .unwrap_or(entry.szExeFile.len());
            if conflicting(&String::from_utf16_lossy(&entry.szExeFile[..n])) {
                running = true;
                break;
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        let complete = GetLastError() == ERROR_NO_MORE_FILES;
        CloseHandle(snapshot);
        if running {
            return Err("Quit Options+ or other Logitech button software before assigning these hardware controls.".into());
        }
        if !complete {
            return Err(UNKNOWN.into());
        }
    }
    Ok(())
}

fn target() -> usize {
    // SAFETY: only inspect foreground identity and the five modifier states
    // for an assigned hardware event. No keyboard stream is captured.
    unsafe {
        let window = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if pid == 0
            || pid == GetCurrentProcessId()
            || [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
                .into_iter()
                .any(|vk| GetAsyncKeyState(vk as i32) < 0)
        {
            return 0;
        }
        window as usize
    }
}

// A save or a resume can replace the listener while Windows still has
// messages queued for its predecessor. Keep actions in the owning listener,
// and let Windows messages wake only that instance of the receiver.
struct Delivery {
    window: usize,
    id: usize,
    tx: mpsc::SyncSender<(Binding, usize)>,
}

struct Inbox {
    id: usize,
    rx: mpsc::Receiver<(Binding, usize)>,
}

impl Inbox {
    fn pair(window: usize) -> (Self, Delivery) {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel(32);
        (Self { id, rx }, Delivery { window, id, tx })
    }
    fn next(&self, id: usize) -> Option<(Binding, usize)> {
        if self.id != id {
            return None;
        }
        self.rx.try_recv().ok()
    }
}

fn listen(
    mut stream: battery::Notifications,
    plans: &[Lease],
    gestures: Buttons,
    notify: &Delivery,
    stop: &AtomicBool,
) -> Result<(), String> {
    let mut state = events::Buttons::default();
    let mut checked = Instant::now();
    let mut early_timeouts = 0;
    while !stop.load(Ordering::Acquire) {
        if checked.elapsed() >= Duration::from_secs(2) {
            check_owner()?;
            checked = Instant::now();
        }
        let before = Instant::now();
        let frame = stream.read(Duration::from_millis(200))?;
        if frame.is_none() && before.elapsed() < Duration::from_millis(5) {
            // A disconnected receiver must never turn into a hot polling loop.
            early_timeouts += 1;
            if early_timeouts >= 3 {
                return Err("The Bolt receiver stopped responding.".into());
            }
            thread::sleep(Duration::from_millis(40));
        } else {
            early_timeouts = 0;
        }
        let Some(frame) = frame else {
            continue;
        };
        let Some(plan) = plans.iter().find(|p| p.address().matches(&frame)) else {
            continue;
        };
        if frame[3] != 0 && frame[3] != 0x10 {
            continue;
        }
        if let Some((binding, hwnd)) =
            state.process(plan, frame, gestures, target(), Instant::now())
        {
            // Do not send even one duplicate action if the vendor agent starts
            // in the interval between periodic ownership checks.
            check_owner()?;
            checked = Instant::now();
            if stop.load(Ordering::Acquire) || target() != hwnd {
                continue;
            }
            // Never block shutdown waiting for a busy UI to drain the queue.
            if notify.tx.try_send((binding, hwnd)).is_err()
                || unsafe { PostMessageW(notify.window as HWND, EVENT, notify.id, 0) } == 0
            {
                return Err("SideKey could not deliver the device action.".into());
            }
        }
    }
    Ok(())
}

fn run(
    cfg: Special,
    gestures: Buttons,
    notify: &Delivery,
    stop: Arc<AtomicBool>,
    started: &mut Option<mpsc::Sender<Result<(), String>>>,
) -> Result<(), String> {
    check_owner()?;
    let mut plans = Vec::new();
    // Complete *all* read-only capability checks before changing either peripheral.
    for assignment in Assignments::requested(&cfg) {
        if stop.load(Ordering::Acquire) {
            return Err("Startup cancelled.".into());
        }
        let plan = Lease::prepare(assignment)?;
        if plans
            .iter()
            .any(|other: &Lease| other.address().slot == plan.address().slot)
        {
            return Err("Two devices resolved to the same Bolt slot.".into());
        }
        plans.push(plan);
    }
    let stream = battery::open_notifications()?;
    let result = (|| {
        for plan in &plans {
            plan.enable(stop.clone())?;
        }
        check_owner()?;
        started
            .take()
            .unwrap()
            .send(Ok(()))
            .map_err(|_| "Startup cancelled.".to_string())?;
        listen(stream, &plans, gestures, notify, &stop)
    })();
    // Restore only temporary flags we actually set, and only if ownership
    // still matches. Attempt every device even if one has gone to sleep.
    let mut restored = true;
    for plan in plans.iter_mut().rev() {
        if plan.restore().is_err() {
            restored = false;
        }
    }
    if !restored {
        return Err("SideKey couldn’t verify button recovery. Power-cycle any affected device if its normal actions haven’t returned.".into());
    }
    result
}

pub struct Service {
    owner: HWND,
    inbox: Inbox,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), String>>>,
}
impl Service {
    pub fn owns(&self, id: usize) -> bool {
        self.inbox.id == id
    }
    pub fn next_action(&self, id: usize) -> Option<(Binding, usize)> {
        if !self.running() {
            return None;
        }
        self.inbox.next(id)
    }
    pub fn running(&self) -> bool {
        !self.stop.load(Ordering::Acquire) && self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
    pub fn start_with_gestures(
        cfg: &Special,
        gestures: Buttons,
        notify: HWND,
    ) -> Result<Option<Self>, String> {
        if !cfg.active() {
            return Ok(None);
        }
        if !cfg.valid() || !gestures.iter().all(|b| b.valid(3)) {
            return Err(
                "Choose valid actions. Custom keyboard shortcuts need Ctrl, Alt or Shift.".into(),
            );
        }
        if notify.is_null() || cfg!(test) {
            return Err("Device assignments require an active SideKey window.".into());
        }
        let cfg = cfg.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let (inbox, delivery) = Inbox::pair(notify as usize);
        let (tx, rx) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("SideKey buttons".into())
            .spawn(move || {
                let mut start = Some(tx);
                let result = run(cfg, gestures, &delivery, cancelled.clone(), &mut start);
                if let Err(reason) = &result {
                    if let Some(tx) = start {
                        let _ = tx.send(Err(reason.clone()));
                    } else if !cancelled.load(Ordering::Acquire) {
                        // SAFETY: message carries no pointer. The window owns this service.
                        unsafe {
                            PostMessageW(delivery.window as HWND, FAILED, delivery.id, 0);
                        }
                    }
                }
                result
            })
            .map_err(|e| e.to_string())?;
        let service = Service {
            owner: notify,
            inbox,
            stop,
            thread: Some(worker),
        };
        let started = Instant::now();
        let mut progress = wait::Progress::new(notify, false);
        loop {
            if started.elapsed() >= Duration::from_secs(20) {
                service.stop.store(true, Ordering::Release);
                return Err("Timed out while checking the Logitech controls.".into());
            }
            match rx.try_recv() {
                Ok(result) => {
                    result?;
                    break;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("The device worker stopped before connecting.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
            progress.idle();
        }
        Ok(Some(service))
    }
    pub fn stop(mut self) -> Result<(), String> {
        self.shutdown()
    }
    fn shutdown(&mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.thread.take() {
            let mut progress = wait::Progress::new(self.owner, true);
            while !worker.is_finished() {
                progress.idle();
            }
            return worker.join().map_err(|_| {
                "The device worker ended unexpectedly. Check your buttons.".to_string()
            })?;
        }
        Ok(())
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::GESTURE;

    #[test]
    fn a_retired_listener_cannot_dispatch_or_consume_a_replacement_action() {
        let (old, previous) = Inbox::pair(1);
        let (new, current) = Inbox::pair(1);
        previous.tx.try_send((Binding::preset(3), 42)).unwrap();
        let action = (Binding::preset(4), 43);
        current.tx.try_send(action).unwrap();
        drop(old);
        assert_ne!(previous.id, current.id);
        assert!(previous.tx.try_send(action).is_err());
        assert_eq!(new.next(previous.id), None);
        assert_eq!(new.next(current.id), Some(action));
        assert_eq!(new.next(current.id), None);
    }
    #[test]
    fn opt_in_only() {
        let mut cfg: Special = serde_json::from_str("{}").unwrap();
        assert!(!cfg.active() && cfg.valid());
        assert!(
            Service::start_with_gestures(&cfg, Buttons::default(), std::ptr::null_mut())
                .unwrap()
                .is_none()
        );
        cfg.thumb = Binding::preset(GESTURE);
        assert!(cfg.active() && cfg.valid());
        assert!(
            Service::start_with_gestures(&cfg, Buttons::default(), std::ptr::null_mut()).is_err()
        );
        cfg.keys[4] = Binding::preset(GESTURE);
        assert!(!cfg.valid());
        cfg.keys[4] = Binding {
            action: CUSTOM,
            hotkey: 0x41,
        };
        assert!(!cfg.valid());
        cfg.keys[4].hotkey = 0x0241;
        assert!(cfg.valid());
        assert_eq!(
            serde_json::from_str::<Special>(&serde_json::to_string(&cfg).unwrap()).unwrap(),
            cfg
        );
        assert!(conflicting("LogiOptionsPlus_Agent.EXE"));
        assert!(conflicting("logioptionsplus.exe"));
        assert!(!conflicting("someapp.exe"));
    }
}
