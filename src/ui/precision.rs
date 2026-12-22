use super::*;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread::JoinHandle,
};

pub(super) const ID: i32 = 0x0b84;
pub(super) const LOWERED: u32 = WM_APP + 71;
pub(super) const DONE: u32 = WM_APP + 72;
pub(super) const REAP: usize = 79;
type Outcome = Result<Option<i32>, String>;

fn remember(path: &std::path::Path, original: i32) -> Result<(), String> {
    use std::io::Write;
    let result = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| {
            file.write_all(&original.to_le_bytes())?;
            file.sync_data()
        });
    result.map_err(|_| "Could not save the original DPI. No change was made.".into())
}

fn baseline(path: &std::path::Path) -> std::io::Result<i32> {
    use std::io::Read;
    let mut bytes = [0u8; 4];
    std::fs::File::open(path)?.read_exact(&mut bytes)?;
    Ok(i32::from_le_bytes(bytes))
}

fn clear(path: &std::path::Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|_| "Could not clear the pending DPI check.".into())
}

fn held() -> bool {
    [VK_CONTROL, VK_MENU, VK_P]
        .iter()
        .all(|key| unsafe { GetAsyncKeyState(*key as i32) < 0 })
}

pub(super) struct Precision {
    owner: HWND,
    active: Option<JoinHandle<Outcome>>,
    stop: Arc<AtomicBool>,
    generation: usize,
}

impl Precision {
    pub(super) fn register(owner: HWND) -> Result<Self, String> {
        if cfg!(test)
            || unsafe {
                RegisterHotKey(owner, ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_P.into())
            } == 0
        {
            return Err(
                "Ctrl + Alt + P is already in use. Turn off precision mode or free that shortcut."
                    .into(),
            );
        }
        Ok(Self {
            owner,
            active: None,
            stop: Arc::new(AtomicBool::new(false)),
            generation: 0,
        })
    }
    fn start(&mut self, marker: PathBuf) -> Result<(), String> {
        if self.active.is_some() || !held() {
            return Ok(());
        }
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        self.generation = NEXT.fetch_add(1, Ordering::Relaxed);
        let id = self.generation;
        let hwnd = self.owner as usize;
        self.stop.store(false, Ordering::Release);
        let stop = self.stop.clone();
        // Only run the fallback timer while there is a hold in progress.
        if unsafe { SetTimer(self.owner, REAP, 500, None) } == 0 {
            return Err("Could not monitor the precision hold.".into());
        }
        let worker = std::thread::Builder::new()
            .name("SideKey precision".into())
            .spawn(move || {
                let outcome = special::check_owner().and_then(|()| {
                    battery::precision(
                        || !stop.load(Ordering::Acquire) && held(),
                        |dpi| unsafe {
                            PostMessageW(hwnd as HWND, LOWERED, id, dpi as isize);
                        },
                        |dpi| remember(&marker, dpi),
                        || clear(&marker),
                    )
                });
                unsafe {
                    PostMessageW(hwnd as HWND, DONE, id, 0);
                }
                outcome
            })
            .map_err(|e| {
                unsafe {
                    KillTimer(self.owner, REAP);
                }
                e.to_string()
            })?;
        self.active = Some(worker);
        Ok(())
    }
    pub(super) fn finish(&mut self) -> Outcome {
        unsafe {
            KillTimer(self.owner, REAP);
        }
        self.stop.store(true, Ordering::Release);
        match self.active.take() {
            Some(worker) => worker
                .join()
                .map_err(|_| "Check the mouse DPI. The precision worker stopped.".to_owned())?,
            None => Ok(None),
        }
    }
}

impl Drop for Precision {
    fn drop(&mut self) {
        unsafe {
            UnregisterHotKey(self.owner, ID);
        }
        let _ = self.finish();
    }
}

impl App {
    pub(super) unsafe fn reap_precision(&self) {
        let id = self
            .precision
            .borrow()
            .as_ref()
            .filter(|p| p.active.as_ref().is_some_and(JoinHandle::is_finished))
            .map(|p| p.generation);
        if let Some(id) = id {
            self.precision_event(DONE, id, 0);
        }
    }
    pub(super) fn holding_dpi(&self) -> bool {
        self.precision
            .borrow()
            .as_ref()
            .is_some_and(|v| v.active.is_some())
    }
    pub(super) unsafe fn precision_start(&self) {
        if self.paused.get()
            || self.insights.ending_session.get()
            || self.insights.suspending.get()
            || self.precision.borrow().is_none()
        {
            return;
        }
        if self.reading.get() || self.edge.borrow().is_some() {
            self.announce("Precision unavailable while the receiver is busy", true);
            return;
        }
        if self.holding_dpi() || self.path.as_os_str().is_empty() {
            return;
        }
        let marker = self.path.with_file_name("pending-dpi.bin");
        // A warning never authorises a write. The next hold requires a new key press.
        if !matches!(marker.try_exists(), Ok(false)) {
            let previous = baseline(&marker).map_or_else(
                |_| "The original DPI is unknown.".to_owned(),
                |dpi| format!("The original setting was {dpi} DPI."),
            );
            if msg(self.h,&format!("A previous precision hold may have been interrupted. {previous}\n\nCheck Mouse settings and restore your preferred speed. Have you verified the current setting and want to clear this warning?"), MB_YESNO|MB_ICONWARNING|MB_DEFBUTTON2)==IDYES {
                if let Err(e) = clear(&marker) { self.prompt(&e); }
            }
            return;
        }
        let result = self
            .precision
            .borrow_mut()
            .as_mut()
            .map(|p| p.start(marker));
        if let Some(Err(e)) = result {
            self.prompt(&e)
        }
    }
    pub(super) unsafe fn precision_event(&self, event: u32, id: usize, dpi: isize) {
        let mut slot = self.precision.borrow_mut();
        let Some(p) = slot
            .as_mut()
            .filter(|p| p.active.is_some() && p.generation == id)
        else {
            return;
        };
        if event == LOWERED {
            drop(slot);
            self.announce(&format!("Precision   •   {dpi} DPI"), true);
            return;
        }
        let outcome = p.finish();
        drop(slot);
        match outcome {
            Ok(Some(original)) => self.announce(&format!("Restored   •   {original} DPI"), true),
            Ok(None) => {}
            Err(e) => self.prompt(&e),
        }
        if self.queued.replace(false) {
            self.refresh_battery()
        }
    }
}

#[cfg(test)]
#[test]
fn an_interrupted_hold_retains_the_first_baseline_until_reviewed() {
    let file = std::env::temp_dir().join(format!(
        "sidekey-precision-{}-{}.bin",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    remember(&file, 1200).unwrap();
    assert!(remember(&file, 600).is_err());
    assert_eq!(baseline(&file).unwrap(), 1200);
    clear(&file).unwrap();
    assert!(!file.exists());
}
