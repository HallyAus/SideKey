//! Per-user sign-in preference. Only an explicit toggle should call `set`.
//! Never create Run keys or change Windows' separate StartupApproved settings.

use std::{os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS},
        System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
            HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
        },
    },
};

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("SideKey");
const MAX_UNITS: usize = 260;
const CONFLICT: &str = "Another command uses the SideKey sign-in entry. It was left unchanged.";

fn command(path: &Path) -> Result<Vec<u16>, String> {
    let mut value = vec![b'"' as u16];
    value.extend(path.as_os_str().encode_wide());
    if !path.is_absolute() || value[1..].iter().any(|&c| c < 32 || c == b'"' as u16) {
        return Err("Windows did not supply a valid SideKey path.".into());
    }
    value.extend("\" --tray\0".encode_utf16());
    if value.len() > MAX_UNITS {
        return Err("The SideKey path is too long for a Windows sign-in command.".into());
    }
    Ok(value)
}

fn current_command() -> Result<Vec<u16>, String> {
    let exe = std::env::current_exe().map_err(|_| "Cannot locate the running SideKey app.")?;
    command(&exe)
}

fn failure(code: u32) -> String {
    match code {
        ERROR_ACCESS_DENIED => {
            "Windows denied access to the current user's sign-in settings.".into()
        }
        _ => format!("Cannot access the SideKey sign-in entry (Windows error {code})."),
    }
}

// A present value must match the entire raw REG_SZ, including its sole NUL.
// A different install, extra argument, malformed string or oversized value
// must never be treated as absent or eligible for deletion.
fn matches_entry(
    status: u32,
    kind: u32,
    bytes: u32,
    raw: &[u16],
    wanted: &[u16],
) -> Result<bool, String> {
    match status {
        ERROR_FILE_NOT_FOUND => Ok(false),
        ERROR_SUCCESS
            if kind == REG_SZ
                && bytes as usize == std::mem::size_of_val(wanted)
                && raw.starts_with(wanted) =>
        {
            Ok(true)
        }
        ERROR_SUCCESS | ERROR_MORE_DATA => Err(CONFLICT.into()),
        code => Err(failure(code)),
    }
}

struct RunKey(HKEY);

impl Drop for RunKey {
    fn drop(&mut self) {
        // SAFETY: only a successfully opened handle is stored in RunKey.
        unsafe { RegCloseKey(self.0) };
    }
}

impl RunKey {
    fn open(write: bool) -> Result<Option<Self>, String> {
        let access = KEY_QUERY_VALUE | if write { KEY_SET_VALUE } else { 0 };
        let mut key = ptr::null_mut();
        // SAFETY: RUN is constant UTF-16 with a terminator, key is an out pointer.
        match unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN, 0, access, &mut key) } {
            ERROR_SUCCESS => Ok(Some(Self(key))),
            ERROR_FILE_NOT_FOUND => Ok(None),
            code => Err(failure(code)),
        }
    }

    fn registered(&self, wanted: &[u16]) -> Result<bool, String> {
        let mut raw = [0u16; MAX_UNITS];
        let mut bytes = std::mem::size_of_val(&raw) as u32;
        let mut kind = 0;
        // SAFETY: one query reads the type, length, and bounded bytes together.
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                NAME,
                ptr::null(),
                &mut kind,
                raw.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        matches_entry(status, kind, bytes, &raw, wanted)
    }
}

/// Whether this copy has a Run entry. Windows may separately block startup.
pub fn enabled() -> Result<bool, String> {
    match RunKey::open(false)? {
        Some(key) => key.registered(&current_command()?),
        None => Ok(false),
    }
}

/// Called only after the user changes the sign-in checkbox.
pub fn set(enabled: bool) -> Result<(), String> {
    let value = current_command()?;
    let Some(key) = RunKey::open(true)? else {
        return if enabled {
            Err("The current user's Windows Run key is unavailable.".into())
        } else {
            Ok(())
        };
    };
    if key.registered(&value)? == enabled {
        return Ok(());
    }
    // SAFETY: the same handle and fixed value name were checked above.
    // The REG_SZ length includes the NUL and is bounded by MAX_UNITS.
    let status = unsafe {
        if enabled {
            RegSetValueExW(
                key.0,
                NAME,
                0,
                REG_SZ,
                value.as_ptr().cast(),
                std::mem::size_of_val(value.as_slice()) as u32,
            )
        } else {
            RegDeleteValueW(key.0, NAME)
        }
    };
    if status != ERROR_SUCCESS {
        return Err(failure(status));
    }
    if key.registered(&value)? != enabled {
        return Err("Windows could not confirm the SideKey sign-in change.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_preserves_unicode_and_quotes_the_executable_only() {
        let path = Path::new(r"C:\Apps 例\SideKey.exe");
        let expected: Vec<_> = "\"C:\\Apps 例\\SideKey.exe\" --tray\0"
            .encode_utf16()
            .collect();
        assert_eq!(command(path).unwrap(), expected);
        assert!(command(Path::new("SideKey.exe")).is_err());
        assert!(command(Path::new("C:\\bad\"path.exe")).is_err());
        assert!(command(Path::new(&format!("C:\\{}\\SideKey.exe", "a".repeat(260)))).is_err());
    }

    #[test]
    fn only_exact_registration_counts_as_owned() {
        let wanted = command(Path::new(r"C:\Apps\SideKey.exe")).unwrap();
        let bytes = std::mem::size_of_val(wanted.as_slice()) as u32;
        let query = |kind, n, data: &[u16]| matches_entry(ERROR_SUCCESS, kind, n, data, &wanted);
        assert_eq!(query(REG_SZ, bytes, &wanted), Ok(true));
        assert!(query(
            REG_SZ,
            bytes,
            &command(Path::new(r"D:\Apps\SideKey.exe")).unwrap()
        )
        .is_err());
        assert!(query(2, bytes, &wanted).is_err());
        assert!(query(REG_SZ, bytes - 1, &wanted).is_err());
        assert!(query(REG_SZ, bytes - 2, &wanted).is_err());
        let mut extra = wanted.clone();
        extra.extend("more\0".encode_utf16());
        assert!(query(REG_SZ, bytes + 10, &extra).is_err());
    }

    #[test]
    fn errors_are_never_mistaken_for_a_free_slot() {
        let wanted = command(Path::new(r"C:\Apps\SideKey.exe")).unwrap();
        let query = |code| matches_entry(code, 0, 0, &[], &wanted);
        assert_eq!(query(ERROR_FILE_NOT_FOUND), Ok(false));
        assert!(query(ERROR_MORE_DATA).is_err());
        assert!(query(ERROR_ACCESS_DENIED).is_err());
        assert!(query(12345).is_err());
    }
}
