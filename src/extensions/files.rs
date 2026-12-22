use super::{Pack, Result, LIMIT};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{Read, Write},
    mem::size_of,
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::{
    core::w,
    Win32::{Foundation::HWND, Storage::FileSystem::*, UI::Controls::Dialogs::*},
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Pick {
    Import,
    Export,
    Application,
}
fn location(path: &Path, ext: &str) -> Result<()> {
    let bad = "Choose a file on a local drive outside linked or online folders.";
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(bad.into());
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return Err(bad.into());
    };
    if !path.is_absolute()
        || path.components().skip(1).any(|component| match component {
            Component::RootDir => false,
            Component::Normal(name) => {
                let Some(s) = name.to_str() else { return true };
                let stem = s
                    .split('.')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_uppercase();
                s.contains([':', '\0'])
                    || s.ends_with(['.', ' '])
                    || matches!(
                        stem.as_str(),
                        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                    )
                    || (stem.len() == 4
                        && (stem.starts_with("COM") || stem.starts_with("LPT"))
                        && stem.as_bytes()[3].is_ascii_digit())
            }
            _ => true,
        })
    {
        return Err(bad.into());
    }
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case(ext))
    {
        return Err(format!("Choose a .{ext} file."));
    }
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // DRIVE_REMOVABLE, DRIVE_FIXED and DRIVE_RAMDISK only.
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) {
        return Err(bad.into());
    }
    let mut parent = path.parent().ok_or(bad)?;
    let mut chain = Vec::new();
    while let Some(next) = parent.parent() {
        chain.push(parent);
        parent = next;
    }
    for folder in chain.into_iter().rev() {
        let m = fs::symlink_metadata(folder).map_err(|e| e.to_string())?;
        if !m.is_dir() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(bad.into());
        }
    }
    Ok(())
}

pub(super) fn read(path: &Path) -> Result<Pack> {
    location(path, "json")?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|e| e.to_string())?;
    let m = file.metadata().map_err(|e| e.to_string())?;
    if !m.is_file()
        || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || m.len() > LIMIT as u64
    {
        return Err("Choose a regular local SideKey pack up to 8 KiB.".into());
    }
    let mut data = Vec::new();
    file.take(LIMIT as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    Pack::decode(&data)
}
pub(super) fn write(path: &Path, pack: Pack) -> Result<()> {
    let data = pack.encode()?;
    location(path, "json")?;
    let mut out = OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .open(path)
        .map_err(|e| format!("Use a new file name in a writable local folder.\n{e}"))?;
    out.write_all(&data)
        .and_then(|_| out.sync_all())
        .map_err(|e| format!("Export incomplete. Choose a new file and retry.\n{e}"))
}
pub(super) unsafe fn pick(owner: HWND, mode: Pick) -> Result<Option<PathBuf>> {
    let mut file = vec![0u16; 32768];
    if mode == Pick::Export {
        for (d, c) in file.iter_mut().zip("SideKey actions.json".encode_utf16()) {
            *d = c
        }
    }
    let mut ofn = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: owner,
        lpstrFilter: if mode == Pick::Application {
            w!("Windows application (*.exe)\0*.exe\0")
        } else {
            w!("SideKey action pack (*.json)\0*.json\0")
        },
        lpstrDefExt: if mode == Pick::Application {
            w!("exe")
        } else {
            w!("json")
        },
        lpstrTitle: match mode {
            Pick::Application => w!("Identify the app for this draft. The app will not be opened."),
            Pick::Import => w!("Review a local SideKey pack"),
            Pick::Export => w!("Export to a new local file"),
        },
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        Flags: OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_PATHMUSTEXIST
            | OFN_NODEREFERENCELINKS
            | OFN_NONETWORKBUTTON
            | OFN_HIDEREADONLY
            | if mode == Pick::Export {
                0
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let result = if mode == Pick::Export {
        GetSaveFileNameW(&mut ofn)
    } else {
        GetOpenFileNameW(&mut ofn)
    };
    if result == 0 {
        let code = CommDlgExtendedError();
        if code != 0 {
            return Err(format!("The file dialog could not open ({code})."));
        }
        return Ok(None);
    }
    let end = file
        .iter()
        .position(|&x| x == 0)
        .ok_or("The path is too long.")?;
    let path = PathBuf::from(OsString::from_wide(&file[..end]));
    if mode == Pick::Application {
        location(&path, "exe")?;
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("Choose the actual local executable.".into());
        }
    }
    Ok(Some(path))
}
