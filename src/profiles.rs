//! Local JSON backups and foreground-scoped key and gesture maps.
use crate::{
    keyboard::Keyboard,
    model::{self, Binding, Config},
};
use std::{
    cell::Cell,
    io::Write,
    mem::size_of,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::Threading::*,
        UI::{Accessibility::*, Controls::Dialogs::*, WindowsAndMessaging::*},
    },
};
pub const CHANGED: u32 = WM_APP + 55;
thread_local! {static OWNER:Cell<HWND>=const{Cell::new(null_mut())};}
pub struct Watch(HWINEVENTHOOK);
unsafe extern "system" fn focus(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let h = OWNER.get();
    if !h.is_null() {
        PostMessageW(h, CHANGED, 0, 0);
    }
}
impl Watch {
    pub fn needed(cfg: &Config) -> bool {
        cfg.indicators && cfg.profiles.len() > 1 || cfg.profiles.iter().any(|p| p.keys.is_some())
    }
    pub unsafe fn start(cfg: &Config, h: HWND) -> Result<Option<Self>, String> {
        if !Self::needed(cfg) {
            return Ok(None);
        }
        let watch = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(focus),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        if watch.is_null() {
            return Err("Windows cannot follow the foreground app.".into());
        }
        OWNER.set(h);
        Ok(Some(Self(watch)))
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            OWNER.set(null_mut());
            UnhookWinEvent(self.0);
        }
    }
}
pub fn keys(cfg: &Config, index: usize) -> Keyboard {
    cfg.profiles[index].keys.unwrap_or(cfg.keyboard)
}
fn resolve(cfg: &Config, path: &str) -> Keyboard {
    cfg.resolve(path).keys.unwrap_or(cfg.keyboard)
}
pub unsafe fn current(cfg: &Config, h: HWND) -> Keyboard {
    if !cfg.profiles.iter().any(|p| p.keys.is_some()) {
        return cfg.keyboard;
    }
    executable(h)
        .map(|path| resolve(cfg, &path))
        .unwrap_or_default()
}

pub unsafe fn current_name(cfg: &Config, h: HWND) -> Option<String> {
    executable(h).map(|path| cfg.resolve(&path).name())
}

/// Only called for a completed Bolt gesture. Avoid looking up any process
/// if this direction has no app overrides. An inaccessible target is skipped.
pub fn gesture_for_target(
    cfg: &Config,
    direction: Option<usize>,
    fallback: Binding,
    read_path: impl FnOnce() -> Option<String>,
) -> Option<Binding> {
    let Some(direction) = direction else {
        return Some(fallback);
    };
    if direction >= cfg.gestures.len() {
        return None;
    }
    if !cfg
        .profiles
        .iter()
        .filter_map(|p| p.gestures.as_ref())
        .any(|local| local[direction].action != 0)
    {
        return Some(fallback);
    }
    let profile = cfg.resolve(&read_path()?);
    let gestures = profile.effective_gestures(&cfg.gestures);
    Some(model::gesture_action(&gestures, direction))
}

pub unsafe fn executable(h: HWND) -> Option<String> {
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    if pid == 0 || pid == GetCurrentProcessId() {
        return None;
    }
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if handle.is_null() {
        return None;
    }
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(handle);
    if ok == 0 || len == 0 {
        return None;
    }
    String::from_utf16(&buf[..len as usize]).ok()
}
pub unsafe fn choose(owner: HWND, save: bool) -> Option<PathBuf> {
    let mut name = vec![0u16; 32768];
    if save {
        let text: Vec<_> = "SideKey profiles.json".encode_utf16().collect();
        name[..text.len()].copy_from_slice(&text);
    }
    let mut ofn = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: owner,
        lpstrFilter: w!("SideKey profiles (*.json)\0*.json\0"),
        lpstrDefExt: w!("json"),
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as _,
        lpstrTitle: if save {
            w!("Export profiles to a new file")
        } else {
            w!("Import SideKey profiles for review")
        },
        Flags: OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_PATHMUSTEXIST
            | if save { 0 } else { OFN_FILEMUSTEXIST },
        ..Default::default()
    };
    let ok = if save {
        GetSaveFileNameW(&mut ofn)
    } else {
        GetOpenFileNameW(&mut ofn)
    };
    if ok == 0 {
        return None;
    }
    Some(PathBuf::from(std::ffi::OsString::from_wide(
        &name[..name.iter().position(|&c| c == 0)?],
    )))
}
fn check(path: &Path) -> Result<(), String> {
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
        && path
            .file_name()
            .is_some_and(|n| !n.to_string_lossy().contains(':'))
    {
        Ok(())
    } else {
        Err("Choose a .json file.".into())
    }
}
pub fn export(path: &Path, cfg: &Config) -> Result<(), String> {
    check(path)?;
    if !cfg.check() {
        return Err("Correct the invalid shortcuts before exporting.".into());
    }
    let copy = cfg.portable();
    let bytes = serde_json::to_vec_pretty(&copy).map_err(|e| e.to_string())?;
    if bytes.len() > 512 * 1024 {
        return Err("Backup exceeds 512 KiB.".into());
    }
    let mut file = std::fs::File::create_new(path)
        .map_err(|e| format!("Choose a new, writable file.\n{e}"))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("Backup incomplete.\n{e}"))
}
pub fn import(path: &Path, current: &Config) -> Result<Config, String> {
    check(path)?;
    let (mut cfg, raw) =
        model::load(path).map_err(|e| format!("Could not load these SideKey profiles.\n{e}"))?;
    if raw.is_none() {
        return Err("This file no longer exists.".into());
    }
    cfg.retain_local(current);
    Ok(cfg)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inherited_and_local_keys() {
        let mut cfg = Config::default();
        cfg.keyboard[1] = Binding::preset(42);
        cfg.add_app(r"C:\Demo.exe".into());
        assert_eq!(resolve(&cfg, r"C:\DEMO.EXE"), cfg.keyboard);
        cfg.profiles[1].keys = Some(Keyboard::default());
        assert_eq!(resolve(&cfg, r"c:\DEMO.exe"), Keyboard::default());
        assert_eq!(resolve(&cfg, r"C:\other\Demo.exe"), cfg.keyboard);
        assert!(cfg.check());
    }
    #[test]
    fn resolve_only_gesture_directions_with_overrides_for_the_exact_target() {
        let mut cfg = Config::default();
        let fallback = Binding::preset(5);
        cfg.gestures[0] = fallback;
        let i = cfg.add_app(r"C:\Apps\Demo.exe".into()).unwrap();
        let no_lookup = || -> Option<String> { panic!("unneeded process lookup") };
        assert_eq!(
            gesture_for_target(&cfg, Some(0), fallback, no_lookup),
            Some(fallback)
        );
        cfg.set_gesture(i, 0, Binding::preset(6));
        assert_eq!(
            gesture_for_target(&cfg, None, fallback, no_lookup),
            Some(fallback)
        );
        assert_eq!(
            gesture_for_target(&cfg, Some(3), fallback, no_lookup),
            Some(fallback)
        );
        assert_eq!(gesture_for_target(&cfg, Some(5), fallback, no_lookup), None);
        assert_eq!(gesture_for_target(&cfg, Some(0), fallback, || None), None);
        let lookup = |path: &str| gesture_for_target(&cfg, Some(0), fallback, || Some(path.into()));
        assert_eq!(lookup(r"c:\apps\DEMO.EXE"), Some(Binding::preset(6)));
        assert_eq!(lookup(r"C:\Other\Demo.exe"), Some(fallback));
    }
    #[test]
    fn portable_no_overwrites_or_autostart() {
        let p = std::env::temp_dir().join(format!("SideKey-portable-{}.json", std::process::id()));
        let cfg = Config {
            start: true,
            notifications: true,
            precision: true,
            indicators: true,
            battery_history: true,
            ..Default::default()
        };
        export(&p, &cfg).unwrap();
        assert!(export(&p, &cfg).is_err());
        let copy = import(&p, &Config::default()).unwrap();
        assert!(copy.notifications && !copy.start);
        assert!(!copy.precision && !copy.indicators && !copy.battery_history);
        assert_eq!(model::load(&p).unwrap().0, cfg.portable());
        assert_eq!(import(&p, &cfg).unwrap(), cfg);
        std::fs::write(&p, serde_json::to_vec(&cfg).unwrap()).unwrap();
        assert_eq!(import(&p, &Config::default()).unwrap(), copy);
        std::fs::remove_file(p).unwrap();
    }
}
