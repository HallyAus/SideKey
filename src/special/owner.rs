//! Check only executable names. Never pause or change a competing input manager.
//! Keep the same checks before hardware actions and every two seconds at idle.
use std::{ffi::c_void, mem::size_of};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::{
            Diagnostics::ToolHelp::*,
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            Memory::{
                VirtualAlloc, VirtualFree, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
            },
            Threading::GetCurrentProcessId,
        },
    },
};

const MANAGERS: &[&[u8]] = &[
    b"logioptionsplus_agent.exe",
    b"logioptionsplus.exe",
    b"logioptionsplus_appbroker.exe",
    b"logioptions.exe",
    b"logioptionsmgr.exe",
    b"logioptionsmanager.exe",
    b"logioptionsui.exe",
    b"logioptionsservice.exe",
    b"lghub_agent.exe",
    b"setpoint.exe",
    b"openlogi.exe",
];

fn conflicting(name: &[u16]) -> bool {
    MANAGERS.iter().any(|manager| {
        name.len() == manager.len()
            && name
                .iter()
                .zip(*manager)
                .all(|(&c, b)| c < 128 && (c as u8).eq_ignore_ascii_case(b))
    })
}

pub(crate) fn check_owner() -> Result<(), String> {
    match basic().or_else(snapshot) {
        Some(false) => Ok(()),
        Some(true) => Err(
            "Quit Options+ or other Logitech button software before assigning these hardware controls."
                .into(),
        ),
        None => Err("Windows could not check for competing button software.".into()),
    }
}

// Windows SDK winternl.h, SYSTEM_BASICPROCESS_INFORMATION. Keep the data local
// to this check. Only the current PID and image names are inspected.
// https://learn.microsoft.com/windows/win32/api/winternl/nf-winternl-ntquerysysteminformation
#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    next: u32,
    pid: usize,
    parent: usize,
    sequence: u64,
    name: UNICODE_STRING,
}

fn inspect(data: &[u16], pid: usize) -> Option<bool> {
    let mut offset = 0usize;
    let mut seen_self = false;
    let header = size_of::<Entry>();
    let len = std::mem::size_of_val(data);
    loop {
        let minimum = offset.checked_add(header)?;
        if minimum > len {
            return None;
        }
        // SAFETY: a complete header fits. All fields allow arbitrary bit
        // patterns. Never dereference a pointer returned in the structure.
        let entry = unsafe {
            data.as_ptr()
                .add(offset / 2)
                .cast::<Entry>()
                .read_unaligned()
        };
        let end = if entry.next == 0 {
            len
        } else {
            offset.checked_add(entry.next as usize)?
        };
        if end < minimum || end > len || !end.is_multiple_of(2) {
            return None;
        }
        let n = entry.name.Length as usize;
        if n > 0 {
            let start = (entry.name.Buffer as usize).checked_sub(data.as_ptr() as usize)?;
            let stop = start.checked_add(n)?;
            if !n.is_multiple_of(2)
                || !start.is_multiple_of(2)
                || start < minimum
                || stop > end
                || entry.name.Length > entry.name.MaximumLength
            {
                return None;
            }
            let name = &data[start / 2..stop / 2];
            if conflicting(name) {
                return Some(true);
            }
            seen_self |= entry.pid == pid;
        } else if entry.pid != 0 {
            return None;
        }
        if entry.next == 0 {
            return seen_self.then_some(false);
        }
        offset = end;
    }
}

// The Windows heap can retain the last process list between checks.
// Return the whole scratch region as soon as this one query is finished.
struct Scratch(std::ptr::NonNull<c_void>);

impl Drop for Scratch {
    fn drop(&mut self) {
        // SAFETY: self owns an entire VirtualAlloc region, never a subrange.
        unsafe {
            VirtualFree(self.0.as_ptr(), 0, MEM_RELEASE);
        }
    }
}

fn basic() -> Option<bool> {
    // Windows 11 builds with SystemBasicProcessInformation avoid collecting
    // per thread timing data. Unsupported calls and unfamiliar record layouts
    // use the original Tool Help path. An incomplete scan never means clear.
    const BASIC_PROCESS_INFORMATION: u32 = 252;
    type Query = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> NTSTATUS;
    // SAFETY: the process already has ntdll loaded. The signature is from
    // winternl.h. The DWORD sized byte count cannot exceed our aligned buffer.
    unsafe {
        let module = GetModuleHandleW(w!("ntdll.dll"));
        if module.is_null() {
            return None;
        }
        let symbol = GetProcAddress(module, c"NtQuerySystemInformation".as_ptr().cast())?;
        let query: Query = std::mem::transmute(symbol);
        let mut bytes = 128 * 1024u32;
        for _ in 0..2 {
            let data = Scratch(std::ptr::NonNull::new(VirtualAlloc(
                std::ptr::null(),
                bytes as usize,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            ))?);
            let mut written = 0;
            let status = query(
                BASIC_PROCESS_INFORMATION,
                data.0.as_ptr(),
                bytes,
                &mut written,
            );
            if status == STATUS_INFO_LENGTH_MISMATCH && written > bytes && written <= 512 * 1024 {
                bytes = (written + 16384).min(512 * 1024).next_multiple_of(8);
                continue;
            }
            if status != 0 || written > bytes || !written.is_multiple_of(2) {
                return None;
            }
            // The buffer is zero initialised, aligned for u16 and still owned.
            let words =
                std::slice::from_raw_parts(data.0.as_ptr().cast::<u16>(), written as usize / 2);
            return inspect(words, GetCurrentProcessId() as usize);
        }
    }
    None
}

fn snapshot() -> Option<bool> {
    // SAFETY: entry is sized for Process32FirstW and Process32NextW. The
    // snapshot is closed on every path after a successful creation.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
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
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            if conflicting(&entry.szExeFile[..n]) {
                running = true;
                break;
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        let complete = GetLastError() == ERROR_NO_MORE_FILES;
        CloseHandle(snapshot);
        (running || complete).then_some(running)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_image_names_only() {
        for name in MANAGERS {
            let uppercase = std::str::from_utf8(name).unwrap().to_ascii_uppercase();
            assert!(conflicting(&uppercase.encode_utf16().collect::<Vec<_>>()));
        }
        for name in [
            "someapp.exe",
            "logioptionsplus.exe.old",
            "łogioptions.exe",
            "openlogi",
            "",
        ] {
            assert!(!conflicting(&name.encode_utf16().collect::<Vec<_>>()));
        }
    }
    #[test]
    fn incomplete_compact_data_falls_back() {
        let mut data = vec![0u16; 128];
        let mut entry = Entry {
            next: 128,
            pid: 10,
            parent: 0,
            sequence: 42,
            name: UNICODE_STRING::default(),
        };
        let put = |data: &mut [u16], i: usize, mut e: Entry, name: &str| {
            let start = i + size_of::<Entry>() / 2;
            for (dst, ch) in data[start..].iter_mut().zip(name.encode_utf16()) {
                *dst = ch;
            }
            e.name.Length = (name.encode_utf16().count() * 2) as u16;
            e.name.MaximumLength = e.name.Length + 2;
            e.name.Buffer = data[start..].as_mut_ptr();
            // Set individual fields to keep every padding byte initialised.
            use std::mem::offset_of;
            let mut set = |at: usize, bytes: &[u8]| {
                for (word, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
                    data[i + at / 2 + word] = u16::from_ne_bytes(*pair);
                }
            };
            set(offset_of!(Entry, next), &e.next.to_ne_bytes());
            set(offset_of!(Entry, pid), &e.pid.to_ne_bytes());
            let base = offset_of!(Entry, name);
            set(
                base + offset_of!(UNICODE_STRING, Length),
                &e.name.Length.to_ne_bytes(),
            );
            set(
                base + offset_of!(UNICODE_STRING, MaximumLength),
                &e.name.MaximumLength.to_ne_bytes(),
            );
            set(
                base + offset_of!(UNICODE_STRING, Buffer),
                &(e.name.Buffer as usize).to_ne_bytes(),
            );
        };
        put(&mut data, 0, entry, "sidekey.exe");
        entry.next = 0;
        entry.pid = 11;
        put(&mut data, 64, entry, "example.exe");
        assert_eq!(inspect(&data, 10), Some(false));
        assert_eq!(inspect(&data, 12), None);
        assert_eq!(inspect(&data[..63], 10), None);
        put(&mut data, 64, entry, "LogiOptionsPlus_Agent.EXE");
        assert_eq!(inspect(&data, 10), Some(true));
        let duplicate = data.clone();
        assert_eq!(inspect(&duplicate, 10), None);
        entry.next = 3;
        put(&mut data, 0, entry, "sidekey.exe");
        assert_eq!(inspect(&data, 10), None);
    }
    #[test]
    fn available_queries_agree_on_a_stable_result() {
        let first = snapshot().expect("Tool Help snapshot");
        if let Some(result) = basic() {
            if snapshot() == Some(first) {
                assert_eq!(first, result);
            }
        }
    }
}
