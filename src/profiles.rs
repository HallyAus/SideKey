//! Local JSON backups and foreground-scoped key maps.
use crate::{
    keyboard::Keyboard,
    model::{self, Config},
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
    pub unsafe fn start(cfg: &Config, h: HWND) -> Result<Option<Self>, String> {
        if !cfg.profiles.iter().any(|p| p.keys.is_some()) {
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
    cfg.profiles
        .iter()
        .find(|p| {
            p.exe
                .as_ref()
                .is_some_and(|exe| exe.eq_ignore_ascii_case(path))
        })
        .and_then(|p| p.keys)
        .unwrap_or(cfg.keyboard)
}
pub unsafe fn current(cfg: &Config, h: HWND) -> Keyboard {
    if !cfg.profiles.iter().any(|p| p.keys.is_some()) {
        return cfg.keyboard;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    if pid == 0 || pid == GetCurrentProcessId() {
        return Keyboard::default();
    }
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if handle.is_null() {
        return Keyboard::default();
    }
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(handle);
    if ok == 0 {
        return Keyboard::default();
    }
    resolve(cfg, &String::from_utf16_lossy(&buf[..len as usize]))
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
    let mut copy = cfg.clone();
    copy.start = false;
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
    cfg.start = current.start;
    Ok(cfg)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Binding;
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
    fn portable_no_overwrites_or_autostart() {
        let p = std::env::temp_dir().join(format!("SideKey-portable-{}.json", std::process::id()));
        let cfg = Config {
            start: true,
            notifications: true,
            ..Default::default()
        };
        export(&p, &cfg).unwrap();
        assert!(export(&p, &cfg).is_err());
        let copy = import(&p, &Config::default()).unwrap();
        assert!(copy.notifications && !copy.start);
        assert_eq!(import(&p, &cfg).unwrap(), cfg);
        std::fs::remove_file(p).unwrap();
    }
}
