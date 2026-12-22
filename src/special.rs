//! Optional, per-device buttons via HID++ 0x1b04. Off until the user explicitly
//! saves a non-default binding. No keyboard or pointer HID collection is opened.
//! Wire format and masks:
//! https://lekensteyn.nl/files/logitech/x1b04_specialkeysmsebuttons.html
//! https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/special_keys.py

mod controls;
mod events;
mod recovery;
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
pub const STATUS: u32 = WM_APP + 68;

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
pub(crate) fn check_owner() -> Result<(), String> {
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
type Action = (Binding, usize, Option<usize>);

#[derive(Default)]
struct Signals {
    stop: AtomicBool,
    wake: AtomicBool,
    cancel_check: AtomicBool,
    // Hints have no authority to arm a control or deliver an action. Each
    // bit requests an earlier check for one device, coalescing duplicates.
    seen: AtomicUsize,
    // One writer (the listener). Odd generations are online. An offline
    // transition invalidates only messages from that particular device.
    generation: [AtomicUsize; 2],
}

impl Signals {
    fn interrupted(&self) -> bool {
        self.stop.load(Ordering::Acquire)
            || self.wake.load(Ordering::Acquire)
            || self.cancel_check.load(Ordering::Acquire)
    }
    fn online(&self, device: usize) -> bool {
        self.generation[device].load(Ordering::Acquire) & 1 != 0
    }
    fn mark_seen(&self, device: usize) -> bool {
        if self.online(device) || self.interrupted() {
            return false;
        }
        let bit = 1 << device;
        self.seen.fetch_or(bit, Ordering::AcqRel) & bit == 0
    }
    fn set(&self, device: usize, online: bool) -> bool {
        if self.online(device) == online {
            return false;
        }
        self.generation[device].fetch_add(1, Ordering::AcqRel);
        true
    }
}

struct Message {
    action: Action,
    device: usize,
    generation: usize,
}

struct Delivery {
    window: usize,
    id: usize,
    tx: mpsc::SyncSender<Message>,
    signals: Arc<Signals>,
}

struct Inbox {
    id: usize,
    rx: mpsc::Receiver<Message>,
    signals: Arc<Signals>,
}

impl Delivery {
    fn status(&self, device: usize, online: bool) {
        if self.signals.set(device, online) && !cfg!(test) {
            // SAFETY: Only the owning listener ID is passed to the UI.
            unsafe {
                PostMessageW(self.window as HWND, STATUS, self.id, 0);
            }
        }
    }
    fn queue(&self, device: usize, action: Action) -> bool {
        let generation = self.signals.generation[device].load(Ordering::Acquire);
        self.tx
            .try_send(Message {
                device,
                generation,
                action,
            })
            .is_ok()
    }
}

impl Inbox {
    fn pair(window: usize) -> (Self, Delivery) {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel(32);
        let signals = Arc::new(Signals::default());
        (
            Self {
                id,
                rx,
                signals: signals.clone(),
            },
            Delivery {
                window,
                id,
                tx,
                signals,
            },
        )
    }
    fn next(&self, id: usize) -> Option<Action> {
        if self.id != id {
            return None;
        }
        let msg = self.rx.try_recv().ok()?;
        (msg.generation & 1 != 0
            && self.signals.generation[msg.device].load(Ordering::Acquire) == msg.generation
            && !self.signals.wake.load(Ordering::Acquire)
            && !self.signals.stop.load(Ordering::Acquire))
        .then_some(msg.action)
    }
}

pub struct Service {
    owner: HWND,
    inbox: Inbox,
    thread: Option<JoinHandle<Result<(), String>>>,
}
impl Service {
    pub fn owns(&self, id: usize) -> bool {
        self.inbox.id == id
    }
    pub fn next_action(&self, id: usize) -> Option<Action> {
        if !self.running() {
            return None;
        }
        self.inbox.next(id)
    }
    pub fn running(&self) -> bool {
        !self.inbox.signals.stop.load(Ordering::Acquire)
            && self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
    pub fn wake(&self) {
        self.inbox.signals.wake.store(true, Ordering::Release);
        if let Some(worker) = &self.thread {
            worker.thread().unpark();
        }
    }
    /// Fresh battery responses can indicate that a sleeping device is back.
    /// Leave the live notification stream and other device untouched.
    pub fn seen_devices(&self, seen: [bool; 2]) {
        let mut added = false;
        for (device, present) in seen.into_iter().enumerate() {
            if present {
                added |= self.inbox.signals.mark_seen(device);
            }
        }
        if added {
            if let Some(worker) = &self.thread {
                worker.thread().unpark();
            }
        }
    }
    pub fn online(&self) -> [bool; 2] {
        if !self.running() || self.inbox.signals.wake.load(Ordering::Acquire) {
            return [false; 2];
        }
        std::array::from_fn(|i| self.inbox.signals.online(i))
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
        let (inbox, delivery) = Inbox::pair(notify as usize);
        let (tx, rx) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("SideKey buttons".into())
            .spawn(move || {
                let mut start = Some(tx);
                let result = recovery::run(cfg, gestures, &delivery, &mut start);
                if let Err(reason) = &result {
                    if let Some(tx) = start {
                        let _ = tx.send(Err(reason.clone()));
                    } else if !delivery.signals.stop.load(Ordering::Acquire) {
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
            thread: Some(worker),
        };
        let started = Instant::now();
        let mut progress = wait::Progress::new(notify, false);
        loop {
            if started.elapsed() >= Duration::from_secs(20) {
                service.inbox.signals.stop.store(true, Ordering::Release);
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
        self.inbox.signals.stop.store(true, Ordering::Release);
        if let Some(worker) = self.thread.take() {
            worker.thread().unpark();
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
        previous.signals.set(0, true);
        current.signals.set(0, true);
        assert!(previous.queue(0, (Binding::preset(3), 42, None)));
        let action = (Binding::preset(4), 43, Some(2));
        assert!(current.queue(0, action));
        drop(old);
        assert_ne!(previous.id, current.id);
        assert!(!previous.queue(0, action));
        assert_eq!(new.next(previous.id), None);
        assert_eq!(new.next(current.id), Some(action));
        assert_eq!(new.next(current.id), None);
    }
    #[test]
    fn reconnect_invalidates_only_the_lost_device_and_wake_discards_pending_events() {
        let (inbox, delivery) = Inbox::pair(1);
        let a = (Binding::preset(3), 42, Some(0));
        let b = (Binding::preset(4), 43, None);
        delivery.signals.set(0, true);
        delivery.signals.set(1, true);
        assert!(delivery.queue(0, a));
        assert!(delivery.queue(1, b));
        delivery.signals.set(0, false);
        delivery.signals.set(0, true);
        assert_eq!(inbox.next(delivery.id), None);
        assert_eq!(inbox.next(delivery.id), Some(b));
        assert!(delivery.queue(0, a));
        delivery.signals.wake.store(true, Ordering::Release);
        assert_eq!(inbox.next(delivery.id), None);
        delivery.signals.wake.store(false, Ordering::Release);
        assert!(delivery.queue(0, a));
        delivery.signals.stop.store(true, Ordering::Release);
        assert_eq!(inbox.next(delivery.id), None);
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
