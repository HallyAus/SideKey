//! A separate observer. No sampling code is loaded into the tray application.
use std::{
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::ExitCode,
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{FILETIME, HWND},
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
            Threading::{
                GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
            },
        },
        UI::WindowsAndMessaging::{
            FindWindowW, GetWindowThreadProcessId, IsWindowVisible, SendMessageTimeoutW,
            SMTO_ABORTIFHUNG, WM_APP,
        },
    },
};

const MB: usize = 1_000_000;
const TARGET: usize = 5 * MB;
const ACTIVE_INPUT: u32 = WM_APP + 62; // SideKey's read only listener query.

#[derive(Default)]
struct Metric {
    sum: u128,
    peak: usize,
}
impl Metric {
    fn add(&mut self, bytes: usize) {
        self.sum += bytes as u128;
        self.peak = self.peak.max(bytes);
    }
    fn report(&self, label: &str, count: usize) {
        let avg = self.sum as f64 / count as f64 / MB as f64;
        let peak = self.peak as f64 / MB as f64;
        println!("{label:<22} {avg:7.3} MB avg    {peak:7.3} MB max");
    }
}

const REOPEN: &str =
    "The previous version of SideKey is still running. Exit SideKey and reopen it before measuring.";

fn check_image_path(path: &[u16]) -> Result<(), &'static str> {
    let path = String::from_utf16_lossy(path);
    let name = path
        .rsplit('\\')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name == "sidekey.exe" {
        Ok(())
    } else if name.starts_with("sidekey.") && name.ends_with(".rollback") {
        Err(REOPEN)
    } else {
        Err("Could not confirm the SideKey executable.")
    }
}

fn confirm_image(proc: &OwnedHandle) -> Result<(), &'static str> {
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    // SAFETY: the buffer has the advertised length and proc keeps the handle open.
    if unsafe {
        QueryFullProcessImageNameW(
            proc.as_raw_handle(),
            PROCESS_NAME_WIN32,
            path.as_mut_ptr(),
            &mut len,
        )
    } == 0
    {
        return Err("Could not confirm the SideKey executable.");
    }
    check_image_path(&path[..len as usize])
}

struct Target {
    window: HWND,
    pid: u32,
    proc: OwnedHandle,
    visible: bool,
}
impl Target {
    fn find() -> Result<Self, &'static str> {
        // SAFETY: use only the SideKey window class and keep the process handle
        // open throughout, including the final window and readiness checks.
        unsafe {
            let window = FindWindowW(w!("SideKey.Desktop.1"), w!("SideKey"));
            let mut pid = 0;
            if window.is_null() || GetWindowThreadProcessId(window, &mut pid) == 0 {
                return Err("Start SideKey before measuring it.");
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid);
            if handle.is_null() {
                return Err("Cannot read SideKey process counters.");
            }
            let proc = OwnedHandle::from_raw_handle(handle);
            confirm_image(&proc)?;
            Ok(Self {
                window,
                pid,
                proc,
                visible: IsWindowVisible(window) != 0,
            })
        }
    }
    fn check(&self) -> Result<(), &'static str> {
        let mut pid = 0;
        // SAFETY: if the window no longer exists the query fails.
        unsafe {
            if GetWindowThreadProcessId(self.window, &mut pid) == 0 || pid != self.pid {
                return Err("SideKey stopped or restarted. Run the sample again.");
            }
            if (IsWindowVisible(self.window) != 0) != self.visible {
                return Err("SideKey changed between window and tray. Run the sample again.");
            }
        }
        Ok(())
    }
    fn listener(&self) -> Result<&'static str, &'static str> {
        self.check()?;
        let mut active = 0;
        // SAFETY: this application message takes no pointers or arguments.
        let ok = unsafe {
            SendMessageTimeoutW(
                self.window,
                ACTIVE_INPUT,
                0,
                0,
                SMTO_ABORTIFHUNG,
                1000,
                &mut active,
            )
        };
        Ok(match (ok, active) {
            (0, _) => "unknown",
            (_, 1) => "ready",
            _ => "unconfirmed",
        })
    }
    fn memory(&self) -> Result<PROCESS_MEMORY_COUNTERS_EX2, &'static str> {
        self.check()?;
        let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
            ..Default::default()
        };
        // SAFETY: the local struct has room for all EX2 fields.
        if unsafe {
            K32GetProcessMemoryInfo(
                self.proc.as_raw_handle(),
                (&raw mut counters).cast(),
                counters.cb,
            )
        } == 0
            || counters.PrivateWorkingSetSize == 0
        {
            return Err("Private working set is unavailable on this system.");
        }
        Ok(counters)
    }
    fn ticks(&self) -> Result<u64, &'static str> {
        let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
        // SAFETY: the owned handle is valid and all four outputs are distinct.
        if unsafe {
            GetProcessTimes(
                self.proc.as_raw_handle(),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
        } == 0
        {
            return Err("SideKey CPU time is unavailable.");
        }
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        Ok(ticks(kernel) + ticks(user))
    }
}

fn measure() -> Result<ExitCode, &'static str> {
    let mut args = std::env::args_os().skip(1);
    let seconds = args.next().unwrap_or_else(|| "120".into());
    let Some(seconds @ 1..=1800) = seconds.to_str().and_then(|s| s.parse::<u64>().ok()) else {
        return Err("Choose a duration from 1 to 1800 seconds.");
    };
    if args.next().is_some() {
        return Err("Expected only a duration in seconds.");
    }
    let target = Target::find()?;
    let state = if target.visible {
        "window open"
    } else {
        "tray"
    };
    let before = target.listener()?;
    println!(
        "SideKey PID {} | {state} | {seconds} s | hardware listener {before}",
        target.pid
    );
    let (mut resident, mut commit, mut total) =
        (Metric::default(), Metric::default(), Metric::default());
    let mut count = 0;
    let begin = target.ticks()?;
    let start = Instant::now();
    let duration = Duration::from_secs(seconds);
    loop {
        let m = target.memory()?;
        resident.add(m.PrivateWorkingSetSize);
        commit.add(m.PrivateUsage);
        total.add(m.WorkingSetSize);
        count += 1;
        let left = duration.saturating_sub(start.elapsed());
        if left.is_zero() {
            break;
        }
        sleep(left.min(Duration::from_millis(50)));
    }
    let cpu = target
        .ticks()?
        .checked_sub(begin)
        .ok_or("CPU time went backwards.")?;
    let elapsed = start.elapsed().as_secs_f64();
    // An update can replace the file without changing the running PID.
    confirm_image(&target.proc)?;
    let after = target.listener()?;
    println!("{count} samples over {elapsed:.2} s | hardware listener {after} at finish");
    resident.report("Private resident", count);
    commit.report("Private committed", count);
    total.report("Total working set", count);
    println!("CPU {:.3}% of one core", cpu as f64 / 100_000.0 / elapsed);
    if !target.visible {
        println!(
            "Largest tray sample {} bytes (target below {TARGET})",
            resident.peak
        );
    }
    Ok(budget_status(target.visible, resident.peak))
}

fn budget_status(visible: bool, peak: usize) -> ExitCode {
    if !visible && peak >= TARGET {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    }
}

#[test]
fn the_tray_target_is_strict_and_uses_decimal_bytes() {
    let mut m = Metric::default();
    m.add(4_999_999);
    assert_eq!(budget_status(false, m.peak), ExitCode::SUCCESS);
    m.add(5_000_000);
    m.add(3_000_000);
    assert_eq!(m.sum, 12_999_999);
    assert_eq!(budget_status(false, m.peak), ExitCode::from(2));
    assert_eq!(budget_status(true, m.peak), ExitCode::SUCCESS);
}

#[test]
fn running_a_previous_image_cannot_produce_a_fresh_measurement() {
    let check = |s: &str| check_image_path(&s.encode_utf16().collect::<Vec<_>>());
    assert_eq!(check(r"C:\Sample\SIDEKEY.EXE"), Ok(()));
    assert_eq!(check(r"C:\Sample\SideKey.3.0.0.rollback"), Err(REOPEN));
    assert_eq!(check("SideKey.2.0.0.ROLLBACK"), Err(REOPEN));
    for name in ["Other.exe", "SideKey.exe.tmp", "NotSideKey.exe", ""] {
        assert!(check(name).is_err());
        assert_ne!(check(name), Err(REOPEN));
    }
}

#[test]
fn native_counters_track_a_single_hidden_window_and_reject_changes() {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        System::Threading::GetCurrentProcessId,
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP},
    };
    // SAFETY: the test owns an invisible, built in static control and observes
    // its own PID. It neither looks up nor sends any message to a real app.
    unsafe {
        let pid = GetCurrentProcessId();
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid);
        assert!(!handle.is_null());
        let proc = OwnedHandle::from_raw_handle(handle);
        let window = CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!window.is_null());
        let mut target = Target {
            window,
            pid,
            proc,
            visible: false,
        };
        let start = target.ticks().unwrap();
        let counters = target.memory().unwrap();
        assert!(counters.WorkingSetSize >= counters.PrivateWorkingSetSize);
        assert!(target.ticks().unwrap() >= start);
        target.visible = true;
        assert!(target.check().is_err());
        target.visible = false;
        target.pid = 0;
        assert!(target.check().is_err());
        target.pid = pid;
        assert_ne!(DestroyWindow(window), 0);
        assert!(target.check().is_err());
    }
}

fn main() -> ExitCode {
    measure().unwrap_or_else(|e| {
        eprintln!("{e}");
        ExitCode::FAILURE
    })
}
