//! Live MX telemetry and user-selected controls on a single Logitech Bolt receiver.
//! Only the two vendor HID++ collections are used. No reports from the
//! Windows keyboard or pointing-device collections are opened or sampled.
//!
//! Protocol references (feature lookup, device name, Unified Battery):
//! https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/hidpp20.py
//! https://github.com/torvalds/linux/blob/master/drivers/hid/hid-logitech-hidpp.c

use std::{
    ptr::{null, null_mut},
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Devices::{DeviceAndDriverInstallation::*, HumanInterfaceDevice::*},
        Foundation::*,
        Storage::FileSystem::*,
        System::{Threading::CreateEventW, IO::*},
    },
};

const SLOTS: usize = 6;
const BUDGET: Duration = Duration::from_millis(3600);
static TRANSPORT: Mutex<()> = Mutex::new(());

mod hardware;
mod session;
pub use hardware::{controls, precision, update, Control};
pub(crate) use session::read_pair;
pub use session::{open_notifications, with_device, Notifications, Session};

/// Mouse, then keyboard. An unavailable or unrecognised device has no level.
/// Use on demand, off the UI thread. A sleeping receiver can take a second.
pub fn read() -> [Option<u8>; 2] {
    sample(false).levels
}

pub fn live_settings() -> [Vec<(String, String)>; 2] {
    sample(true).settings
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(isize)]
pub enum Link {
    #[default]
    Unavailable,
    Detected,
    Busy,
}
impl Link {
    pub fn from_message(value: isize) -> Self {
        match value {
            1 => Self::Detected,
            2 => Self::Busy,
            _ => Self::Unavailable,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Detected => "Bolt receiver detected",
            Self::Busy => "Receiver busy",
            Self::Unavailable => "Receiver unavailable",
        }
    }
}
pub fn reading() -> ([Option<u8>; 2], Link) {
    let data = sample(false);
    (data.levels, data.link)
}

#[derive(Default, Clone)]
struct Sample {
    link: Link,
    levels: [Option<u8>; 2],
    settings: [Vec<(String, String)>; 2],
}

fn sample(settings: bool) -> Sample {
    // Even after CancelIoEx, Windows may need time to release the overlapped
    // buffers. Bound the caller's wait without freeing outstanding buffers or
    // letting repeated requests pile up if a driver fails to acknowledge.
    // One receiver status, one partial result and a completed sample at most.
    let (tx, rx) = mpsc::sync_channel(3);
    let deadline = Instant::now() + BUDGET;
    let task = std::thread::Builder::new()
        .name("Bolt battery".into())
        .spawn(move || {
            let Ok(guard) = TRANSPORT.try_lock() else {
                let _ = tx.try_send(Sample {
                    link: Link::Busy,
                    ..Default::default()
                });
                return;
            };
            let Some(receiver) = Receiver::open(false) else {
                return;
            };
            let _ = tx.try_send(Sample {
                link: Link::Detected,
                ..Default::default()
            });
            let data = receiver.sample(deadline, settings, |partial| {
                let _ = tx.try_send(partial.clone());
            });
            drop(receiver);
            drop(guard);
            let _ = tx.send(data);
        });
    if task.is_err() {
        return Sample::default();
    }
    collect(&rx, deadline)
}

// A second device can be asleep long enough for a pending read to outlast
// the caller's budget. Keep the validated result that already arrived.
// No previous sample, estimate or Options+ profile value is substituted.
fn collect(rx: &mpsc::Receiver<Sample>, deadline: Instant) -> Sample {
    let mut latest = Sample::default();
    while let Ok(reading) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        latest = reading;
    }
    latest
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: only valid owned file and event handles reach this guard.
        unsafe { CloseHandle(self.0) };
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Channel {
    Request,
    Response,
}

fn bolt_interface(path: &[u16]) -> bool {
    const PREFIX: &[u8] = br"\\?\hid#vid_046d&pid_c548&mi_02&col";
    path.len() > PREFIX.len()
        && path.iter().zip(PREFIX).all(|(&unit, &expected)| {
            u8::try_from(unit).is_ok_and(|v| v.eq_ignore_ascii_case(&expected))
        })
}

fn channel(handle: &Handle) -> Option<Channel> {
    let mut caps = HIDP_CAPS::default();
    let mut data = 0;
    // SAFETY: query only the descriptor, then release its system allocation.
    unsafe {
        if !HidD_GetPreparsedData(handle.0, &mut data) {
            return None;
        }
        let status = HidP_GetCaps(data, &mut caps);
        HidD_FreePreparsedData(data);
        if status != HIDP_STATUS_SUCCESS
            || caps.UsagePage != 0xff00
            || caps.FeatureReportByteLength != 0
        {
            return None;
        }
    }
    match (
        caps.Usage,
        caps.InputReportByteLength,
        caps.OutputReportByteLength,
    ) {
        (1, 7, 7) => Some(Channel::Request),
        (2, 20, 20) => Some(Channel::Response),
        _ => None,
    }
}

fn open_interface(path: &[u16], access: u32) -> Option<Handle> {
    if !bolt_interface(path) || path.last() != Some(&0) {
        return None;
    }
    // SAFETY: path is a single terminated interface name from Configuration
    // Manager. Sharing is mandatory and OPEN_EXISTING never creates anything.
    let h = unsafe {
        CreateFileW(
            path.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        None
    } else {
        Some(Handle(h))
    }
}

struct Receiver {
    request: Handle,
    response: Handle,
    event: Handle,
}

// HID++ 2.0 feature indices vary by peripheral. Only ROOT.GetFeature for
// DeviceName, UnifiedBattery, AdjustableDpi and Backlight2 uses index zero.
// Other commands are fixed read functions on the resolved feature.
#[derive(Clone, Copy)]
enum Query {
    FindModel,
    Model,
    FindBattery,
    Capabilities,
    Status,
    FindDpi,
    Dpi,
    FindLight,
    Light,
}

impl Query {
    fn packet(self, slot: usize, index: u8) -> Option<[u8; 7]> {
        if slot >= SLOTS || index >= 0x80 {
            return None;
        }
        // High nibble = function, low nibble = nonzero client correlation tag.
        let (function, p0, p1) = match (self, index) {
            (Self::FindModel, 0) => (0x09, 0x00, 0x05),
            (Self::FindBattery, 0) => (0x0a, 0x10, 0x04),
            (Self::Model, 1..) => (0x1b, 0, 0),
            (Self::Capabilities, 1..) => (0x0c, 0, 0),
            (Self::Status, 1..) => (0x1d, 0, 0),
            (Self::FindDpi, 0) => (0x05, 0x22, 0x01),
            (Self::Dpi, 1..) => (0x26, 0, 0), // GetSensorDpi(0)
            (Self::FindLight, 0) => (0x01, 0x19, 0x82),
            (Self::Light, 1..) => (0x02, 0, 0), // Backlight2.GetConfig()
            _ => return None,
        };
        Some([0x10, slot as u8 + 1, index, function, p0, p1, 0])
    }
}

fn model(bytes: &[u8; 16]) -> Option<usize> {
    let name = bytes
        .iter()
        .copied()
        .take_while(|&b| b != 0)
        .filter(|&b| b != b' ')
        .map(|b| b.to_ascii_lowercase());
    if name.clone().eq(b"mxmaster3s".iter().copied()) {
        Some(0)
    } else if name.eq(b"mxkeyss".iter().copied()) {
        Some(1)
    } else {
        None
    }
}

// A read can finish between a timeout and CancelIoEx. Windows has already
// consumed that report. A late write (no read buffer) stays unconfirmed.
fn drained_transfer(
    wait_error: u32,
    completion: Result<u32, u32>,
    read_buffer: Option<[u8; 20]>,
) -> Result<Option<[u8; 20]>, ()> {
    match (wait_error, completion, read_buffer) {
        (WAIT_TIMEOUT, Ok(20), Some(report)) => Ok(Some(report)),
        (WAIT_TIMEOUT, Err(ERROR_OPERATION_ABORTED), Some(_)) => Ok(None),
        _ => Err(()),
    }
}

impl Receiver {
    fn open(allow_long_request: bool) -> Option<Self> {
        let mut guid = GUID::default();
        let mut count = 0;
        let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
        // SAFETY: Windows provides the size in WCHARs, including terminators.
        // A topology change during enumeration safely fails this sample.
        let names = unsafe {
            HidD_GetHidGuid(&mut guid);
            if CM_Get_Device_Interface_List_SizeW(&mut count, &guid, null(), flags) != CR_SUCCESS
                || !(2..=1_048_576).contains(&count)
            {
                return None;
            }
            let mut names = vec![0u16; count as usize];
            if CM_Get_Device_Interface_ListW(&guid, null(), names.as_mut_ptr(), count, flags)
                != CR_SUCCESS
            {
                return None;
            }
            names
        };
        let (mut request, mut response) = (None, None);
        for name in names
            .split_inclusive(|&n| n == 0)
            .filter(|p| bolt_interface(p))
        {
            // Zero access first, then only the direction this usage needs.
            let Some(kind) = open_interface(name, 0).as_ref().and_then(channel) else {
                continue;
            };
            let (dest, access) = match kind {
                Channel::Request => (&mut request, GENERIC_WRITE),
                Channel::Response => (
                    &mut response,
                    GENERIC_READ | if allow_long_request { GENERIC_WRITE } else { 0 },
                ),
            };
            if dest.is_some() {
                return None; // Multiple receivers would make pairing ambiguous.
            }
            let h = open_interface(name, access)?;
            if channel(&h) != Some(kind) {
                return None;
            }
            *dest = Some(h);
        }
        let (request, response) = (request?, response?);
        // SAFETY: unnamed, manual-reset, initially non-signalled event.
        let event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if event.is_null() {
            return None;
        }
        Some(Self {
            request,
            response,
            event: Handle(event),
        })
    }

    // Only vendor short and long reports are allowed. An unavailable or timed
    // out operation does not release its buffers until cancellation completes.
    fn transfer(&self, request: Option<&[u8]>, end: Instant) -> Option<[u8; 20]> {
        self.transfer_io(request, end).ok().flatten()
    }

    fn transfer_io(&self, request: Option<&[u8]>, end: Instant) -> Result<Option<[u8; 20]>, ()> {
        let wait = end.saturating_duration_since(Instant::now()).as_millis() as u32;
        if wait == 0 {
            return Ok(None);
        }
        let mut op = OVERLAPPED {
            hEvent: self.event.0,
            ..Default::default()
        };
        let mut response = [0u8; 20];
        let mut n = 0;
        // SAFETY: all buffers, handles and the OVERLAPPED remain valid until
        // completion, including while waiting for cancellation acknowledgement.
        unsafe {
            let (handle, expected, started) = if let Some(packet) = request {
                let h = match (packet.len(), packet.first()) {
                    (7, Some(0x10)) => self.request.0,
                    (20, Some(0x11)) => self.response.0,
                    _ => return Err(()),
                };
                let size = packet.len() as u32;
                (
                    h,
                    size,
                    WriteFile(h, packet.as_ptr(), size, null_mut(), &mut op),
                )
            } else {
                let h = self.response.0;
                (
                    h,
                    20,
                    ReadFile(h, response.as_mut_ptr(), 20, null_mut(), &mut op),
                )
            };
            if started == 0 && GetLastError() != ERROR_IO_PENDING {
                return Err(());
            }
            if GetOverlappedResultEx(handle, &op, &mut n, wait, 0) == 0 {
                let wait_error = GetLastError();
                CancelIoEx(handle, &op);
                let completion = if GetOverlappedResult(handle, &op, &mut n, 1) != 0 {
                    Ok(n)
                } else {
                    Err(GetLastError())
                };
                return drained_transfer(
                    wait_error,
                    completion,
                    request.is_none().then_some(response),
                );
            }
            if n == expected {
                Ok(Some(response))
            } else {
                Err(())
            }
        }
    }

    fn send(
        &self,
        slot: usize,
        query: Query,
        feature: u8,
        end: Instant,
    ) -> Option<(Query, [u8; 2])> {
        let packet = query.packet(slot, feature)?;
        self.transfer(
            Some(&packet),
            end.min(Instant::now() + Duration::from_millis(60)),
        )?;
        Some((query, [packet[2], packet[3]]))
    }

    fn sample(&self, end: Instant, settings: bool, publish: impl FnOnce(&Sample)) -> Sample {
        use Query::*;
        let mut result = Sample {
            link: Link::Detected,
            ..Default::default()
        };
        let mut partial = Some(publish);
        let mut models = [None; SLOTS];
        // Follow each model's response immediately. Unpaired slots never
        // answer and waiting for them can let a quiet mouse go back to sleep.
        let mut pending = [None; SLOTS];
        for (slot, next) in pending.iter_mut().enumerate() {
            *next = self.send(slot, FindModel, 0, end);
        }
        for _ in 0..96 {
            if pending.iter().all(Option::is_none)
                || result.levels.iter().all(Option::is_some)
                || result.settings.iter().all(|r| !r.is_empty())
            {
                break;
            }
            let Some(reply) = self.transfer(None, end) else {
                break;
            };
            if reply[0] != 0x11 || !(1..=6).contains(&reply[1]) {
                continue;
            }
            let slot = reply[1] as usize - 1;
            let Some((query, header)) = pending[slot] else {
                continue;
            };
            if reply[2..4] != header {
                continue;
            }
            pending[slot] = match query {
                FindModel => self.send(slot, Model, reply[4], end),
                Model => {
                    models[slot] = reply[4..].try_into().ok().and_then(model);
                    models[slot].and_then(|i| {
                        self.send(
                            slot,
                            match (settings, i) {
                                (true, 0) => FindDpi,
                                (true, _) => FindLight,
                                _ => FindBattery,
                            },
                            0,
                            end,
                        )
                    })
                }
                FindDpi => self.send(slot, Dpi, reply[4], end),
                FindLight => self.send(slot, Light, reply[4], end),
                Dpi | Light => {
                    if let Some(index) = models[slot] {
                        result.settings[index] = decode_settings(index, &reply[4..]);
                    }
                    None
                }
                FindBattery => self.send(slot, Capabilities, reply[4], end),
                // The state-of-charge bit distinguishes numeric percentages
                // from coarse levels such as low or full.
                Capabilities if reply[5] & 2 != 0 => self.send(slot, Status, header[0], end),
                Capabilities => None,
                Status => {
                    if let Some(index) = models[slot] {
                        if reply[4] <= 100 && reply[6] < 4 {
                            result.levels[index] = Some(reply[4]);
                        }
                    }
                    None
                }
            };
            if let Some(send) = partial.take_if(|_| {
                result.levels.iter().any(Option::is_some)
                    || result.settings.iter().any(|s| !s.is_empty())
            }) {
                send(&result);
            }
        }
        result
    }
}

// Field layouts: Solaar settings_templates.py AdjustableDpi and
// hidpp20.py Backlight (little-endian timers in five-second units).
fn decode_settings(index: usize, data: &[u8]) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    if data.len() != 16 {
        return rows;
    }
    if index == 0 && data[0] == 0 {
        let mut dpi = u16::from_be_bytes([data[1], data[2]]);
        if dpi == 0 {
            dpi = u16::from_be_bytes([data[3], data[4]]);
        }
        if (200..=8000).contains(&dpi) {
            rows.push(("Pointer speed".into(), format!("{dpi} DPI")));
        }
    } else if index == 1 && data[0] <= 1 {
        let mode = match (data[0], (data[1] >> 3) & 3) {
            (0, _) => "Off",
            (_, 1) if data[2] & 8 != 0 => "Automatic",
            (_, 3) if data[2] & 0x20 != 0 => "Manual",
            _ => "On",
        };
        rows.push(("Backlighting".into(), mode.into()));
        if data[0] == 1 {
            for (offset, label) in [(6, "Hands away"), (8, "Hands near"), (10, "On USB power")] {
                let ticks = u16::from_le_bytes([data[offset], data[offset + 1]]);
                if (1..=360).contains(&ticks) {
                    let timer = if ticks.is_multiple_of(12) {
                        format!("{} min", ticks / 12)
                    } else {
                        format!("{} s", ticks * 5)
                    };
                    rows.push((label.into(), timer));
                }
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sleeping_peer_does_not_hide_a_verified_battery_reading() {
        for levels in [[Some(80), None], [None, Some(54)]] {
            let (tx, rx) = mpsc::sync_channel(3);
            tx.send(Sample {
                link: Link::Detected,
                ..Sample::default()
            })
            .unwrap();
            tx.send(Sample {
                levels,
                link: Link::Detected,
                ..Sample::default()
            })
            .unwrap();
            // The worker is still waiting for the other slot at the deadline.
            let result = collect(&rx, Instant::now());
            assert_eq!(result.levels, levels);
            assert_eq!(result.link, Link::Detected);
            drop(tx);
            assert_eq!(collect(&rx, Instant::now()).levels, [None, None]);
        }
    }
    #[test]
    fn a_full_sample_replaces_a_partial_one_without_waiting_for_the_deadline() {
        let (tx, rx) = mpsc::sync_channel(3);
        for levels in [[None, None], [Some(50), None], [Some(50), Some(82)]] {
            tx.send(Sample {
                levels,
                link: Link::Detected,
                ..Sample::default()
            })
            .unwrap();
        }
        drop(tx);
        let data = collect(&rx, Instant::now() + BUDGET);
        assert_eq!(data.levels, [Some(50), Some(82)]);
        for link in [Link::Busy, Link::Detected, Link::Unavailable] {
            assert_eq!(Link::from_message(link as isize), link);
        }
        assert_eq!(Link::from_message(-1), Link::Unavailable);
    }
    #[test]
    fn timeout_preserves_a_complete_read_and_distinguishes_cancellation() {
        let report = Some([0x11; 20]);
        assert_eq!(drained_transfer(WAIT_TIMEOUT, Ok(20), report), Ok(report));
        assert_eq!(
            drained_transfer(WAIT_TIMEOUT, Err(ERROR_OPERATION_ABORTED), report),
            Ok(None)
        );
        assert!(drained_transfer(WAIT_TIMEOUT, Ok(19), report).is_err());
        assert!(drained_transfer(WAIT_TIMEOUT, Err(ERROR_DEVICE_NOT_CONNECTED), report).is_err());
        assert!(drained_transfer(ERROR_DEVICE_NOT_CONNECTED, Ok(20), report).is_err());
    }

    #[test]
    fn timeout_never_confirms_a_late_write() {
        for completion in [Ok(7), Ok(20), Err(ERROR_OPERATION_ABORTED)] {
            assert!(drained_transfer(WAIT_TIMEOUT, completion, None).is_err());
        }
    }

    #[test]
    fn decodes_only_valid_telemetry() {
        let mut d = [0; 16];
        assert!(decode_settings(0, &d).is_empty());
        d[1..3].copy_from_slice(&1250u16.to_be_bytes());
        assert_eq!(decode_settings(0, &d)[0].1, "1250 DPI");
        d[..12].copy_from_slice(&[1, 8, 8, 0, 0, 2, 6, 0, 6, 0, 60, 0]);
        let rows = decode_settings(1, &d);
        assert_eq!(rows[0].1, "Automatic");
        assert_eq!(rows[1].1, "30 s");
        assert_eq!(rows[3].1, "5 min");
    }

    #[test]
    #[ignore = "optional live DPI and backlight reads"]
    fn live_device_settings() {
        let rows = live_settings();
        println!("Live settings {rows:?}");
        assert!(rows.iter().all(|r| !r.is_empty()));
    }

    #[test]
    fn fixed_read_requests_only() {
        assert_eq!(
            Query::FindModel.packet(0, 0),
            Some([0x10, 1, 0, 9, 0, 5, 0])
        );
        assert_eq!(
            Query::FindBattery.packet(5, 0),
            Some([0x10, 6, 0, 10, 16, 4, 0])
        );
        assert_eq!(
            Query::Status.packet(1, 8),
            Some([0x10, 2, 8, 0x1d, 0, 0, 0])
        );
        assert!(Query::FindBattery.packet(0, 1).is_none());
        assert!(Query::Status.packet(6, 1).is_none());
        assert!(Query::Status.packet(0, 0).is_none());
        assert!(Query::Capabilities.packet(0, 0x80).is_none());
    }

    #[test]
    fn only_recognised_models_match() {
        let padded = |bytes: &[u8]| {
            let mut b = [0; 16];
            b[..bytes.len()].copy_from_slice(bytes);
            model(&b)
        };
        assert_eq!(padded(b"MX Master 3S"), Some(0));
        assert_eq!(padded(b"MX Keys S"), Some(1));
        assert_eq!(padded(b"MX Keys"), None);
        assert_eq!(padded(b"MX Master 3S-X"), None);
    }

    #[test]
    #[ignore = "optional live read on a Logitech Bolt receiver"]
    fn live_battery() {
        let [mouse, keyboard] = read();
        println!("Live mouse % {mouse:?}, keyboard % {keyboard:?}");
        assert!(mouse.is_some() && keyboard.is_some());
    }
}
