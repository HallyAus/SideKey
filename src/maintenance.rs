//! User-requested hand-offs only. SideKey never chooses a firmware image,
//! performs a pairing operation or asks an updater to run in the background.
use std::{
    fs::{File, OpenOptions},
    mem::size_of,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    process::{Command, Stdio},
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Security::{
            Cryptography::{
                szOID_COMMON_NAME, szOID_ORGANIZATION_NAME, CertGetNameStringW, CERT_CONTEXT,
                CERT_NAME_ATTR_TYPE,
            },
            WinTrust::{
                WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain,
                WTHelperProvDataFromStateData, WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2,
                WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
                WTD_CHOICE_FILE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
            },
        },
        Storage::FileSystem::{
            GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED, FILE_SHARE_READ, VOLUME_NAME_DOS,
        },
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
};

// This is the machine-wide installation on the target computer. Do not
// resolve a program from the process environment, registry or working folder.
const APP: &str = r"C:\Program Files\LogiOptionsPlus\logioptionsplus.exe";
const DIRECTORY: &str = r"C:\Program Files\LogiOptionsPlus";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    OptionsPlus,
    Bolt,
    Bluetooth,
    Firmware,
    Recovery,
    Download,
    MouseRelease,
    KeyboardRelease,
}

// Offline references from the two model-specific Logitech pages below.
// Compare decimal major/minor releases only within the same model and
// major branch. Raw build digits above nine are left to the vendor updater.
pub fn release_note(index: usize, installed: Option<&str>) -> String {
    let (family, branch, minor, published, date) = match index {
        0 => ("RBM", 22, 2, "22.2.9", "Feb 2025"),
        1 => ("RBK", 81, 2, "81.2.17", "Apr 2026"),
        _ => return "Check in Options+".into(),
    };
    let read = || {
        let (model, version) = installed?.split_once(' ')?;
        let (version, build) = version.split_once(".B")?;
        let (major, point) = version.split_once('.')?;
        if model != family
            || major.len() != 2
            || point.len() != 2
            || build.len() != 4
            || !build.bytes().all(|b| b.is_ascii_hexdigit())
            || !major
                .bytes()
                .chain(point.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        Some((major.parse::<u8>().ok()?, point.parse::<u8>().ok()?, build))
    };
    match read() {
        Some((m, n, _)) if m == branch && n < minor => {
            format!("Newer release {published}   ·   Check in Options+")
        }
        Some((m, n, "0009")) if m == branch && n == minor && index == 0 => {
            format!("Matches the {published} release")
        }
        _ => format!("Published version {published}   ·   {date}"),
    }
}

impl Destination {
    // Windows Bolt pairing uses Options+ > Add Device. Logitech documents
    // Web Connect for ChromeOS. These pages are guidance, never payload URLs.
    fn uri(self) -> Option<&'static str> {
        match self {
            Self::OptionsPlus => None,
            Self::Bolt => Some("https://support.logi.com/hc/en-us/articles/39880667783063-How-do-I-pair-my-mouse-or-keyboard-to-a-new-Logi-Bolt-receiver"),
            Self::Bluetooth => Some("ms-settings:bluetooth"),
            Self::MouseRelease => Some("https://support.logi.com/hc/en-us/articles/30414245927063-Firmware-Release-Notes-MX-Master-3S"),
            Self::KeyboardRelease => Some("https://support.logi.com/hc/en-us/articles/39066494614423-MX-Keys-S-Firmware-Release-Notes"),
            Self::Firmware => Some("https://support.logi.com/hc/en-us/articles/35063371287319-Troubleshoot-the-Background-Device-Firmware-Update"),
            Self::Recovery => Some("https://support.logi.com/hc/en-us/articles/31423137031191-Mouse-or-keyboard-stopped-working-during-firmware-update-and-blinks-red-and-green"),
            Self::Download => Some("https://www.logitech.com/en-au/software/logi-options-plus"),
        }
    }
}

fn expected_location(path: &str) -> bool {
    path.strip_prefix(r"\\?\")
        .is_some_and(|s| s.eq_ignore_ascii_case(APP))
}

fn publisher(cn: &str, organization: &str) -> bool {
    cn == "Logitech Inc" && organization == "Logitech Inc"
}

// Read a single subject attribute, never an unverified file version string.
unsafe fn subject(cert: *const CERT_CONTEXT, oid: *const u8) -> Option<String> {
    let mut buf = [0u16; 128];
    let n = CertGetNameStringW(
        cert,
        CERT_NAME_ATTR_TYPE,
        0,
        oid.cast(),
        buf.as_mut_ptr(),
        buf.len() as u32,
    ) as usize;
    if !(2..buf.len()).contains(&n) || buf[n - 1] != 0 {
        return None;
    }
    String::from_utf16(&buf[..n - 1]).ok()
}

unsafe fn trusted_publisher(data: &WINTRUST_DATA) -> Option<bool> {
    if data.hWVTStateData.is_null() {
        return None;
    }
    // The trust provider owns these objects until WTD_STATEACTION_CLOSE.
    let chain = WTHelperProvDataFromStateData(data.hWVTStateData);
    if chain.is_null() {
        return None;
    }
    let signer = WTHelperGetProvSignerFromChain(chain, 0, 0, 0);
    if signer.is_null() {
        return None;
    }
    let cert = WTHelperGetProvCertFromChain(signer, 0).as_ref()?.pCert;
    if cert.is_null() {
        return None;
    }
    Some(publisher(
        &subject(cert, szOID_COMMON_NAME)?,
        &subject(cert, szOID_ORGANIZATION_NAME)?,
    ))
}

fn verified_install() -> Option<File> {
    // Keep a non-write, non-delete shared handle through process creation.
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(APP)
        .ok()?;
    let handle = file.as_raw_handle();
    let mut path = [0u16; 512];
    // SAFETY: The output buffer is sized in WCHARs and the file is live.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            handle,
            path.as_mut_ptr(),
            path.len() as u32,
            FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
        )
    } as usize;
    if len == 0 || len >= path.len() || !expected_location(&String::from_utf16(&path[..len]).ok()?)
    {
        return None;
    }
    let name: Vec<u16> = APP.encode_utf16().chain(Some(0)).collect();
    let mut object = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: name.as_ptr(),
        hFile: handle,
        pgKnownSubject: null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut object },
        dwStateAction: WTD_STATEACTION_VERIFY,
        // Use Windows' cached trust data without a network request.
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut policy = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: The file, name and file-description record remain alive for
    // both calls. Only inspect signer data for an exact trust success.
    let trusted = unsafe {
        let status = WinVerifyTrust(INVALID_HANDLE_VALUE, &mut policy, (&raw mut data).cast());
        let accepted = status == 0 && trusted_publisher(&data) == Some(true);
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(INVALID_HANDLE_VALUE, &mut policy, (&raw mut data).cast());
        accepted
    };
    trusted.then_some(file)
}

/// A display hint when entering Device Tools. File presence never authorises launch.
pub fn installed() -> bool {
    std::path::Path::new(APP).is_file()
}

/// Verify the installed app on demand. Avoid calling from a paint handler.
pub fn available() -> bool {
    verified_install().is_some()
}

/// Only call after an explicit user action. Success means that Windows
/// accepted the hand-off. Logitech manages its own update preferences.
pub fn open(target: Destination) -> Result<(), String> {
    if let Some(uri) = target.uri() {
        let text: Vec<u16> = uri.encode_utf16().chain(Some(0)).collect();
        // SAFETY: A fixed, terminated destination, with no arguments or
        // elevation verb. ShellExecuteW returns a status, not a real handle.
        let result = unsafe {
            ShellExecuteW(
                null_mut(),
                w!("open"),
                text.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if result as isize <= 32 {
            return Err("Windows could not open the selected page.".into());
        }
        return Ok(());
    }
    // Recheck on every launch, including after an earlier availability check.
    let _verified = verified_install().ok_or_else(|| {
        "Could not verify the installed Logi Options+ app. Use Logitech’s official download page.".to_string()
    })?;
    let _app = Command::new(APP)
        .current_dir(DIRECTORY)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Windows could not open Logi Options+.".to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_labels_are_scoped_to_verified_models_and_builds() {
        assert!(release_note(0, Some("RBM 22.02.B0009")).starts_with("Matches"));
        assert!(release_note(1, Some("RBK 81.01.B0015")).starts_with("Newer"));
        for unknown in [
            None,
            Some("RBK 81.00.B0"),
            Some("RBK 81.01.B123G"),
            Some("RBK 80.00.B0009"),
            Some("RBM 22.02.B0009"),
            Some("RBK 82.00.B0020"),
            Some("RBK 81.02.B00FF"),
        ] {
            assert!(release_note(1, unknown).starts_with("Published"));
        }
    }

    #[test]
    fn destinations_are_fixed_and_never_accept_arguments() {
        assert_eq!(Destination::OptionsPlus.uri(), None);
        assert_eq!(Destination::Bluetooth.uri(), Some("ms-settings:bluetooth"));
        assert_eq!(
            Destination::Download.uri(),
            Some("https://www.logitech.com/en-au/software/logi-options-plus")
        );
        for (item, article) in [
            (Destination::Bolt, "39880667783063"),
            (Destination::MouseRelease, "30414245927063"),
            (Destination::KeyboardRelease, "39066494614423"),
            (Destination::Firmware, "35063371287319"),
            (Destination::Recovery, "31423137031191"),
        ] {
            let uri = item.uri().unwrap();
            let prefix = format!("https://support.logi.com/hc/en-us/articles/{article}-");
            let title = uri.strip_prefix(prefix.as_str()).unwrap();
            assert!(
                !title.is_empty()
                    && title
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            );
        }
    }

    #[test]
    fn rejects_other_installations_or_redirected_targets() {
        assert!(expected_location(&format!(r"\\?\{APP}")));
        assert!(!expected_location("logioptionsplus.exe"));
        assert!(!expected_location(r"\\?\C:\Temp\logioptionsplus.exe"));
        assert!(!expected_location(&format!(r"\\?\{APP}.old")));
        assert!(!expected_location(&format!(
            r"\\?\{DIRECTORY}\logioptionsplus_updater.exe"
        )));
    }

    #[test]
    fn both_subject_fields_must_match_the_known_publisher() {
        assert!(publisher("Logitech Inc", "Logitech Inc"));
        assert!(!publisher("Logitech Inc", "Other"));
        assert!(!publisher("Logitech Inc Test", "Logitech Inc"));
        assert!(!publisher("Logitech Inc\0", "Logitech Inc"));
    }
}
