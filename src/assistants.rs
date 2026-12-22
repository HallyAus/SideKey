//! Fixed shortcut destinations. A profile can choose one of two IDs, never
//! an executable, command line, workspace, clipboard payload or prompt.
//! https://learn.chatgpt.com/docs/app/commands
use crate::model::{OPEN_CHATGPT, OPEN_CODEX};
use std::{
    path::Path,
    ptr::null_mut,
    sync::Mutex,
    time::{Duration, Instant},
};
use windows::{
    core::HSTRING,
    Foundation::Uri,
    System::{LaunchQuerySupportStatus, LaunchQuerySupportType, Launcher, LauncherOptions},
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, HWND},
    Storage::Packaging::Appx::{
        FindPackagesByPackageFamily, GetPackagePathByFullName, PACKAGE_FILTER_HEAD,
    },
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_APP},
    },
};

pub const FAILED: u32 = WM_APP + 76;
const FAMILY: &str = "OpenAI.Codex_2p2nqsd0c76g0";

// Only used to suggest a profile in the editor. The selected file is never
// executed. Newer combined desktop packages retain the Codex package family
// and include a small Codex.exe compatibility shim beside ChatGPT.exe.
fn gui(root: &Path, exists: impl Fn(&Path) -> bool) -> Option<String> {
    if !root.is_absolute() {
        return None;
    }
    ["ChatGPT.exe", "Codex.exe"]
        .into_iter()
        .map(|name| root.join("app").join(name))
        .find(|path| exists(path))?
        .to_str()
        .map(str::to_owned)
}

pub fn desktop_exe() -> Option<String> {
    let family = HSTRING::from(FAMILY);
    let mut name = null_mut();
    let mut count = 1;
    let mut buffer = [0u16; 256];
    let mut length = buffer.len() as u32;
    // SAFETY: storage is sized for exactly one package pointer and the
    // advertised UTF-16 buffer. Multiple installations require manual review.
    let status = unsafe {
        FindPackagesByPackageFamily(
            family.as_ptr(),
            PACKAGE_FILTER_HEAD,
            &mut count,
            &mut name,
            &mut length,
            buffer.as_mut_ptr(),
            null_mut(),
        )
    };
    if status != ERROR_SUCCESS || count != 1 || name.is_null() {
        return None;
    }
    let mut size = 0;
    // SAFETY: name is a terminated string in buffer, still in scope. First
    // request the required path length, including the terminating zero.
    if unsafe { GetPackagePathByFullName(name, &mut size, null_mut()) } != ERROR_INSUFFICIENT_BUFFER
        || !(2..=32768).contains(&size)
    {
        return None;
    }
    let mut path = vec![0u16; size as usize];
    // SAFETY: path has size writable UTF-16 units.
    if unsafe { GetPackagePathByFullName(name, &mut size, path.as_mut_ptr()) } != ERROR_SUCCESS {
        return None;
    }
    let root = String::from_utf16(path.get(..size as usize)?.strip_suffix(&[0])?).ok()?;
    gui(Path::new(&root), Path::is_file)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Destination {
    Codex,
    ChatGpt,
}

impl Destination {
    fn from_id(action: u8) -> Option<Self> {
        match action {
            OPEN_CODEX => Some(Self::Codex),
            OPEN_CHATGPT => Some(Self::ChatGpt),
            _ => None,
        }
    }
    fn desktop(self) -> &'static str {
        match self {
            Self::Codex => "codex://threads/new",
            Self::ChatGpt => "https://chatgpt.com/",
        }
    }
    fn web(self) -> &'static str {
        match self {
            Self::Codex => "https://chatgpt.com/codex/",
            Self::ChatGpt => "https://chatgpt.com/",
        }
    }
}

struct Apartment;
impl Apartment {
    fn enter() -> Option<Self> {
        // SAFETY: call on this dedicated worker. All WinRT objects are
        // dropped before we balance the successful initialization.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).ok()? };
        Some(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balanced on the same worker as enter().
        unsafe { RoUninitialize() }
    }
}

fn registered(dest: Destination) -> Option<Uri> {
    let uri = Uri::CreateUri(&HSTRING::from(dest.desktop())).ok()?;
    let result = Launcher::QueryUriSupportWithPackageFamilyNameAsync(
        &uri,
        LaunchQuerySupportType::Uri,
        &HSTRING::from(FAMILY),
    )
    .ok()?
    .join()
    .ok()?;
    (result == LaunchQuerySupportStatus::Available).then_some(uri)
}

fn native(dest: Destination) -> Option<bool> {
    // A custom protocol alone cannot identify its owner. Pin both discovery
    // and activation to the registered OpenAI Store package.
    let uri = registered(dest)?;
    let options = LauncherOptions::new().ok()?;
    options
        .SetTargetApplicationPackageFamilyName(&HSTRING::from(FAMILY))
        .ok()?;
    Launcher::LaunchUriWithOptionsAsync(&uri, &options)
        .ok()?
        .join()
        .ok()
}

fn launch(dest: Destination) -> bool {
    let apartment = Apartment::enter();
    if apartment.is_some() && native(dest) == Some(true) {
        return true;
    }
    let web = HSTRING::from(dest.web());
    // SAFETY: only fixed HTTPS URLs can reach the default handler. Never
    // pass a custom URI to the system default handler or search PATH.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            windows_sys::w!("open"),
            web.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

#[derive(Clone, Copy, Default)]
struct Gate {
    busy: bool,
    last: Option<Instant>,
}
impl Gate {
    fn admit(&mut self, now: Instant) -> bool {
        // A burst of wheel notches or a held shortcut opens one window.
        let repeated = self
            .last
            .replace(now)
            .is_some_and(|last| now.saturating_duration_since(last) < Duration::from_millis(850));
        if self.busy || repeated {
            return false;
        }
        self.busy = true;
        true
    }
}

struct Pending(Destination);
static GATES: Mutex<[Gate; 2]> = Mutex::new(
    [Gate {
        busy: false,
        last: None,
    }; 2],
);
impl Drop for Pending {
    fn drop(&mut self) {
        if let Ok(mut gates) = GATES.lock() {
            gates[self.0 as usize].busy = false;
        }
    }
}

pub fn open(action: u8, owner: HWND) -> Result<(), &'static str> {
    let dest = Destination::from_id(action).ok_or("Unknown shortcut.")?;
    if cfg!(test) || owner.is_null() {
        return Err("Shortcut unavailable.");
    }
    let error = "Windows could not open this shortcut.";
    if !GATES.lock().map_err(|_| error)?[dest as usize].admit(Instant::now()) {
        return Ok(());
    }
    let guard = Pending(dest);
    let hwnd = owner as usize;
    std::thread::Builder::new()
        .name("SideKey launcher".into())
        .spawn(move || {
            let _guard = guard;
            if !launch(dest) {
                // SAFETY: the message carries a numeric action ID only. A closed
                // owner may reject the post without affecting the launcher.
                unsafe {
                    PostMessageW(hwnd as HWND, FAILED, action as usize, 0);
                }
            }
        })
        .map_err(|_| error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Binding, Config};

    #[test]
    fn only_known_presets_link_to_fixed_destinations() {
        let ids: Vec<_> = (0..=u8::MAX)
            .filter(|&id| Destination::from_id(id).is_some())
            .collect();
        assert_eq!(ids, [65, 66]);
        let codex = Destination::from_id(65).unwrap();
        let chat = Destination::from_id(66).unwrap();
        assert_eq!(codex.desktop(), "codex://threads/new");
        assert_ne!(codex.desktop(), chat.desktop());
        assert_eq!(codex.web(), "https://chatgpt.com/codex/");
        assert_eq!(chat.web(), "https://chatgpt.com/");
        assert!(open(5, null_mut()).is_err());
        assert!(open(OPEN_CODEX, null_mut()).is_err());
    }

    #[test]
    fn presets_survive_button_gesture_keyboard_and_profile_roundtrip() {
        let mut cfg = Config::default();
        let i = cfg.add_app(r"C:\Apps\Example.exe".into()).unwrap();
        for id in [OPEN_CODEX, OPEN_CHATGPT] {
            let binding = Binding::preset(id);
            cfg.profiles[i].buttons[0] = binding;
            cfg.profiles[i].keys = Some([Binding::default(); 18]);
            cfg.profiles[i].keys.as_mut().unwrap()[1] = binding;
            cfg.special.keys[1] = binding;
            cfg.gestures[2] = binding;
            assert!(cfg.check());
            assert_eq!(
                serde_json::from_slice::<Config>(&serde_json::to_vec(&cfg).unwrap()).unwrap(),
                cfg
            );
            assert!(!Binding {
                action: id,
                hotkey: 7
            }
            .valid(0));
        }
    }

    #[test]
    fn repeated_or_pending_events_cannot_flood_the_launcher() {
        let mut gate = Gate::default();
        let start = Instant::now();
        assert!(gate.admit(start));
        assert!(!gate.admit(start + Duration::from_secs(2)));
        gate.busy = false;
        for ms in (2050..4000).step_by(100) {
            assert!(!gate.admit(start + Duration::from_millis(ms)));
        }
        assert!(gate.admit(start + Duration::from_secs(5)));
    }

    #[test]
    fn profile_prefers_combined_gui_and_never_the_cli() {
        let root = Path::new(r"C:\WindowsApps\Example");
        assert_eq!(
            gui(root, |_| true).unwrap(),
            r"C:\WindowsApps\Example\app\ChatGPT.exe"
        );
        assert_eq!(
            gui(root, |p| p.ends_with("Codex.exe")).unwrap(),
            r"C:\WindowsApps\Example\app\Codex.exe"
        );
        assert_eq!(gui(root, |p| p.ends_with(r"resources\codex.exe")), None);
        assert_eq!(gui(Path::new("relative"), |_| true), None);
    }

    #[test]
    fn desktop_registration() {
        if std::env::var_os("SIDEKEY_LIVE_VIEW").is_none() {
            return;
        }
        let _apartment = Apartment::enter().unwrap();
        let selected = desktop_exe();
        println!("OpenAI desktop executable found {}", selected.is_some());
        for target in [Destination::Codex, Destination::ChatGpt] {
            println!(
                "{target:?} desktop route available {}",
                registered(target).is_some()
            );
        }
    }
}
