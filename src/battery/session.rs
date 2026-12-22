//! Scoped, serialized HID++ sessions. Feature indices come from this
//! receiver connection and never survive a disconnect or reopen.
use super::{model, Query, Receiver, SLOTS, TRANSPORT};
use std::time::{Duration, Instant};

type Reply = [u8; 16];
type Result<T> = std::result::Result<T, String>;
const UNAVAILABLE: &str = "Wake the device and check its Bolt connection.";
const CHANGED: &str = "Device settings changed. Refresh before trying again.";
const TIMEOUT: &str = "The device did not confirm this change. Refresh to check its state.";
const BUDGET: Duration = Duration::from_secs(7);
const ROUND: Duration = Duration::from_millis(400);

#[derive(Clone, Copy)]
struct Feature {
    number: u16,
    index: u8,
    version: u8,
}

pub struct Session<'a> {
    receiver: &'a Receiver,
    pub(super) device: usize,
    slot: u8,
    end: Instant,
    tag: u8,
    features: Vec<Feature>,
}

/// A session executes synchronously on the caller's worker. No detached
/// writer can run after an error or timeout has been returned to the UI.
pub fn with_device<T>(
    device: usize,
    operation: impl FnOnce(&mut Session<'_>) -> Result<T>,
) -> Result<T> {
    if device > 1 {
        return Err("Unknown device.".into());
    }
    let _lock = TRANSPORT
        .try_lock()
        .map_err(|_| "The receiver is busy. Try again.")?;
    let receiver = Receiver::open(true).ok_or(UNAVAILABLE)?;
    let end = Instant::now() + BUDGET;
    let slots = identify(&receiver, end);
    let mut session = Session::new(&receiver, device, slots[device].ok_or(UNAVAILABLE)?, end);
    operation(&mut session)
}

pub(crate) fn read_pair<T: Default>(mut read: impl FnMut(&mut Session<'_>) -> T) -> [T; 2] {
    let Ok(_lock) = TRANSPORT.try_lock() else {
        return Default::default();
    };
    let Some(receiver) = Receiver::open(false) else {
        return Default::default();
    };
    let end = Instant::now() + BUDGET;
    let slots = identify(&receiver, end);
    std::array::from_fn(|device| match slots[device] {
        Some(slot) => read(&mut Session::new(&receiver, device, slot, end)),
        None => T::default(),
    })
}

fn identify(receiver: &Receiver, end: Instant) -> [Option<u8>; 2] {
    let until = end.min(Instant::now() + Duration::from_millis(1850));
    let mut pending =
        std::array::from_fn::<_, SLOTS, _>(|i| receiver.send(i, Query::FindModel, 0, until));
    let mut matches = [None; 2];
    let mut seen = [false; 2];
    for _ in 0..128 {
        let Some(reply) = receiver.transfer(None, until) else {
            break;
        };
        if reply[0] != 0x11 || !(1..=6).contains(&reply[1]) {
            continue;
        }
        let i = reply[1] as usize - 1;
        let Some((q, expected)) = pending[i] else {
            continue;
        };
        if reply[2..4] != expected {
            continue;
        }
        pending[i] = match q {
            Query::FindModel => receiver.send(i, Query::Model, reply[4], until),
            Query::Model => {
                if let Some(device) = reply[4..].try_into().ok().and_then(model) {
                    // Two indistinguishable models must not receive edits.
                    matches[device] = (!seen[device]).then_some(reply[1]);
                    seen[device] = true;
                }
                None
            }
            _ => None,
        };
        if pending.iter().all(Option::is_none) {
            break;
        }
    }
    matches
}

fn permitted(device: usize, feature: u16) -> bool {
    match feature {
        0x0003 | 0x0005 | 0x1004 | 0x1814 | 0x1815 | 0x1b04 => device < 2,
        0x2110 | 0x2111 | 0x2121 | 0x2150 | 0x2201 => device == 0,
        0x1982 | 0x40a0 | 0x40a2 | 0x40a3 => device == 1,
        _ => false,
    }
}

fn allowed_read(feature: u16, function: u8, args: &[u8]) -> bool {
    matches!(
        (feature, function, args),
        (0x0003, 0, [])
            | (0x0003, 1, [0..=15])
            | (0x0005, 1, [])
            | (0x1004, 0..=1, [])
            | (0x1814 | 0x1815, 0, [])
            | (0x1815, 1, [0..=2])
            | (0x1b04, 0, [])
            | (0x1b04, 1, [0..=63])
            | (0x1b04, 2, [_, _])
            | (0x2110, 0, [])
            | (0x2111, 0..=1, [])
            | (0x2121, 0 | 1 | 3, [])
            | (0x2150, 0..=1, [])
            | (0x2201, 0, [])
            | (0x2201, 1 | 2, [0])
            | (0x1982, 0 | 2, [])
            | (0x40a0 | 0x40a2, 0, [])
            | (0x40a3, 0, [0..=2])
    )
}

impl<'a> Session<'a> {
    fn new(receiver: &'a Receiver, device: usize, slot: u8, end: Instant) -> Self {
        Self {
            receiver,
            device,
            slot,
            end,
            tag: 0,
            features: Vec::new(),
        }
    }

    pub fn slot(&self) -> u8 {
        self.slot
    }

    #[cfg(test)]
    pub(crate) fn reporting_may_have_changed(error: &str) -> bool {
        error == TIMEOUT
    }
    #[cfg(test)]
    pub(crate) fn reserve_restore_time(&mut self) {
        self.end = Instant::now() + Duration::from_secs(10);
    }

    fn request(
        &mut self,
        index: u8,
        function: u8,
        args: &[u8],
        expect_reply: bool,
    ) -> Result<Reply> {
        if function > 15 || args.len() > 16 || index >= 128 || self.end <= Instant::now() {
            return Err(UNAVAILABLE.into());
        }
        self.tag = self.tag % 15 + 1;
        let mut packet = [0u8; 20];
        let len = if args.len() <= 3 { 7 } else { 20 };
        packet[..4].copy_from_slice(&[
            if len == 7 { 0x10 } else { 0x11 },
            self.slot,
            index,
            (function << 4) | self.tag,
        ]);
        packet[4..4 + args.len()].copy_from_slice(args);
        let end = self.end.min(Instant::now() + ROUND);
        self.receiver
            .transfer(Some(&packet[..len]), end)
            .ok_or(UNAVAILABLE)?;
        if !expect_reply {
            return Ok([0; 16]);
        }
        for _ in 0..96 {
            let Some(reply) = self.receiver.transfer(None, end) else {
                break;
            };
            if reply[0] != 0x11 || reply[1] != self.slot {
                continue;
            }
            if reply[2..4] == packet[2..4] {
                return reply[4..].try_into().map_err(|_| UNAVAILABLE.into());
            }
            if reply[2] == 0xff && reply[3..5] == packet[2..4] {
                return Err("The device rejected this request.".into());
            }
        }
        Err(UNAVAILABLE.into())
    }

    // The first GET after a quiet receiver interval can miss its reply.
    // A retry uses a fresh HID++ tag. Never retry changes or device switches.
    fn query(&mut self, index: u8, function: u8, args: &[u8]) -> Result<Reply> {
        match self.request(index, function, args, true) {
            Err(e)
                if e == UNAVAILABLE
                    && self.end.saturating_duration_since(Instant::now()) >= ROUND =>
            {
                self.request(index, function, args, true)
            }
            result => result,
        }
    }

    fn find(&mut self, number: u16) -> Result<Feature> {
        if !permitted(self.device, number) {
            return Err("Unknown feature for this device.".into());
        }
        let info = self.query(0, 0, &number.to_be_bytes())?;
        if !(1..128).contains(&info[0]) {
            return Err("This feature is unavailable on this device.".into());
        }
        Ok(Feature {
            number,
            index: info[0],
            version: info[2],
        })
    }

    fn feature(&mut self, number: u16) -> Result<Feature> {
        if let Some(f) = self.features.iter().find(|f| f.number == number) {
            return Ok(*f);
        }
        let f = self.find(number)?;
        self.features.push(f);
        Ok(f)
    }

    pub fn feature_index(&mut self, number: u16) -> Result<u8> {
        Ok(self.feature(number)?.index)
    }
    pub(super) fn version(&mut self, number: u16) -> Result<u8> {
        Ok(self.feature(number)?.version)
    }

    /// Function numbers are 0..15, without the client tag. No raw caller-
    /// supplied report, host name, identity or firmware command is accepted.
    pub fn get(&mut self, feature: u16, function: u8, args: &[u8]) -> Result<Reply> {
        if !allowed_read(feature, function, args) {
            return Err("Unsupported telemetry request.".into());
        }
        let index = self.feature_index(feature)?;
        let mut data = self.query(index, function, args)?;
        if (feature, function) == (0x0003, 0) {
            data[1..].fill(0);
        } // entity count only
        if (feature, function) == (0x1815, 1) {
            data[2..].fill(0);
        } // paired state only
        Ok(data)
    }

    // A write always resolves its own feature again and checks the selected
    // public model, including when the session just used a cached feature.
    fn confirm(&mut self, number: u16) -> Result<u8> {
        if self.end.saturating_duration_since(Instant::now()) < Duration::from_millis(950) {
            return Err("The device check expired. Refresh before applying a change.".into());
        }
        let name = self.find(0x0005)?;
        if model(&self.query(name.index, 1, &[])?) != Some(self.device) {
            return Err(CHANGED.into());
        }
        let previous = self.feature(number)?;
        let active = self.find(number)?;
        if active.index != previous.index || active.version != previous.version {
            return Err(CHANGED.into());
        }
        Ok(active.index)
    }

    pub(super) fn configure(
        &mut self,
        feature: u16,
        func: u8,
        args: &[u8],
        validate: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let allowed = matches!(
            (feature, func, args),
            (0x2110, 1, [1 | 2, _])
                | (0x2111, 2, [1 | 2, _, _])
                | (0x2121, 2, [_])
                | (0x2150, 2, [_, _])
                | (0x2201, 3, [0, _, _])
                | (0x40a3, 1, [0..=2, 0 | 1])
                | (0x40a0 | 0x40a2, 1, [0 | 1])
                | (0x1982, 1, [0 | 1, _, 0xff, _, _, _, _, _, _, _])
        );
        if !allowed {
            return Err("Unsupported control change.".into());
        }
        let index = self.confirm(feature)?;
        validate(self)?;
        if self.end.saturating_duration_since(Instant::now()) < Duration::from_millis(1200) {
            return Err("The device check expired before sending a change.".into());
        }
        // Some devices omit the acknowledgment. The caller must perform
        // the authoritative readback, even when the response is missing.
        let _ack = self.request(index, func, args, true);
        Ok(())
    }

    /// The device leaves this host, so a successful send is not evidence
    /// that the destination host is connected. No pairing or name changes.
    pub fn switch_host(&mut self, expected: u8, desired: u8) -> Result<()> {
        if desired > 2 || expected > 2 || expected == desired {
            return Err("Choose a different paired host.".into());
        }
        let info = self.get(0x1815, 0, &[])?;
        let active = self.get(0x1814, 0, &[])?;
        if !(1..=3).contains(&info[2])
            || desired >= info[2]
            || expected >= info[2]
            || info[3] != expected
            || active[..2] != info[2..4]
        {
            return Err(CHANGED.into());
        }
        let target = self.get(0x1815, 1, &[desired])?;
        if target[0] != desired || target[1] == 0 {
            return Err("The selected host is not paired.".into());
        }
        let index = self.confirm(0x1814)?;
        let latest = self.get(0x1814, 0, &[])?;
        if latest[..2] != active[..2] {
            return Err(CHANGED.into());
        }
        self.request(index, 1, &[desired], false).map(|_| ())
    }

    /// Set only volatile diversion flags on named special controls. A zero
    /// remap field leaves the device's existing control assignment intact.
    pub fn temporary_reporting(&mut self, cid: u16, snapshot: [u8; 6], mask: u8) -> Result<()> {
        let expected = snapshot[2];
        if !temporary_allowed(self.device, cid, mask) || expected & 4 != 0 {
            return Err("Unsupported or persistent button assignment.".into());
        }
        let id = cid.to_be_bytes();
        if mask & 1 != 0 {
            let count = self.get(0x1b04, 0, &[])?[0];
            if !(1..=48).contains(&count) {
                return Err(UNAVAILABLE.into());
            }
            let mut capable = false;
            for i in 0..count {
                let desc = self.get(0x1b04, 1, &[i])?;
                if desc[..2] == id {
                    capable = desc[4] & 0x20 != 0 && (mask & 0x10 == 0 || desc[8] & 1 != 0);
                    break;
                }
            }
            if !capable {
                return Err("This button does not support the requested reporting mode.".into());
            }
        }
        let before = self.get(0x1b04, 2, &id)?;
        if before[..2] != id
            || before[..6] != snapshot
            || (before[5] != 0
                && !(self.device == 0
                    && cid == 0xc3
                    && matches!(snapshot, [0, 0xc3, 0 | 0x11, 0, 0xc3, 1])
                    && matches!(mask, 0x33 | 0x22)))
            || (before[3..5] != [0, 0] && before[3..5] != id)
        {
            return Err(CHANGED.into());
        }
        let desired = (expected & !(mask >> 1 & 0x11)) | (mask & 0x11);
        if desired == expected {
            return Ok(());
        }
        let index = self.confirm(0x1b04)?;
        let latest = self.get(0x1b04, 2, &id)?;
        if latest[..6] != before[..6] {
            return Err(CHANGED.into());
        }
        let ack = self.request(index, 3, &[id[0], id[1], mask, 0, 0], true);
        let after = self.get(0x1b04, 2, &id).map_err(|_| TIMEOUT)?;
        if after[..2] != id || after[2] != desired || after[3..6] != before[3..6] || ack.is_err() {
            return Err(TIMEOUT.into());
        }
        Ok(())
    }
}

fn temporary_allowed(device: usize, cid: u16, mask: u8) -> bool {
    match device {
        0 => matches!(cid, 0xc3 | 0xc4) && matches!(mask, 2 | 3 | 0x22 | 0x33),
        1 => {
            matches!(
                cid,
                0xc7 | 0xc8 | 0xe2..=0xea | 0x103 | 0x108 | 0x11c | 0xa | 0x10a | 0x6f
            ) && matches!(mask, 2 | 3)
        }
        _ => false,
    }
}

/// This separate shared handle never competes with a command's responses.
/// It can receive only vendor long reports, never keyboard input reports.
pub struct Notifications(Receiver);
// SAFETY: handles are kernel objects valid across threads. Ownership moves
// as a unit and a read requires an exclusive mutable borrow.
unsafe impl Send for Notifications {}

pub fn open_notifications() -> Result<Notifications> {
    Receiver::open(false)
        .map(Notifications)
        .ok_or_else(|| UNAVAILABLE.to_owned())
}

impl Notifications {
    pub fn read(&mut self, timeout: Duration) -> Result<Option<[u8; 20]>> {
        let end = Instant::now() + timeout.min(Duration::from_secs(1));
        for _ in 0..64 {
            let Some(report) = self
                .0
                .transfer_io(None, end)
                .map_err(|_| "The Bolt receiver disconnected.")?
            else {
                return Ok(None);
            };
            if report[0] == 0x11
                && (1..=6).contains(&report[1])
                && (1..128).contains(&report[2])
                && report[3] & 15 == 0
            {
                return Ok(Some(report));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writes_cannot_be_issued_as_reads() {
        for (id, func) in [
            (0x2201, 3),
            (0x1814, 1),
            (0x1b04, 3),
            (0x1982, 1),
            (0x40a3, 1),
            (0x2121, 2),
            (0x2150, 2),
        ] {
            assert!(!allowed_read(id, func, &[]));
            assert!(!allowed_read(id, func, &[0]));
        }
        assert!(!permitted(1, 0x2201));
        assert!(!permitted(0, 0x1982));
        assert!(!allowed_read(0x1815, 3, &[0]));
        assert!(allowed_read(0x1815, 1, &[2]));
    }
    #[test]
    fn temporary_reporting_excludes_persistent_and_text_keys() {
        assert!(temporary_allowed(0, 0xc3, 0x33));
        assert!(temporary_allowed(1, 0x103, 2));
        assert!(temporary_allowed(0, 0xc4, 0x33));
        assert!(!temporary_allowed(1, 0x103, 0x33));
        assert!(!temporary_allowed(1, 0x103, 0x0f));
        assert!(!temporary_allowed(1, 0x41, 3));
    }
}
