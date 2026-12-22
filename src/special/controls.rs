//! The only writable field is temporary reporting. Never touch the remap,
//! persistent bit, host, pairing, firmware, or other controls.

use super::{check_owner, Signals, Special, KEYS, KEY_IDS};
use crate::{
    battery,
    model::{Binding, GESTURE},
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

const FEATURE: u16 = 0x1b04;
const THUMB: u16 = 0x00c3;
const TOP: u16 = 0x00c4;
// Observed on MX Master 3S after Options+ exits. Already reporting raw
// gestures to this host, with the hardware control still mapped to itself.
const THUMB_STREAM: [u8; 6] = [0, 0xc3, 0x11, 0, 0xc3, 1];

// A closed Options+ agent may leave these four MX Keys S keys sending
// transient events. Only listen when the device maps the key to itself.
fn keyboard_stream(cid: u16, flags: u8, extra: u8, original: [u8; 6]) -> bool {
    let [h, l] = cid.to_be_bytes();
    let expected = match cid {
        0x103 | 0x108 | 0x11c => 0x3a,
        0x10a => 0x34,
        _ => return false,
    };
    flags == expected && extra == 4 && original == [h, l, 1, h, l, 0]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Address {
    pub slot: u8,
    feature: u8,
}
impl Address {
    pub fn matches(self, frame: &[u8; 20]) -> bool {
        frame[0] == 0x11
            && frame[1] == self.slot
            && frame[2] == self.feature
            && (frame[3] & 0x0f) == 0
    }
}

#[derive(Clone, Copy, Debug)]
struct Request {
    cid: u16,
    name: &'static str,
    position: u8,
    binding: Binding,
}
impl Request {
    fn reporting(self) -> u8 {
        if self.binding.action == GESTURE {
            0x11
        } else {
            1
        }
    }
    fn mask(self, enable: bool) -> u8 {
        // Every value bit is preceded by its own update bit. Both the
        // persistent value and persistent update bit remain zero.
        let flags = self.reporting();
        (flags << 1) | if enable { flags } else { 0 }
    }
}

#[derive(Clone)]
pub(super) struct Assignments {
    pub device: usize,
    requested: Vec<Request>,
}
impl Assignments {
    pub fn requested(config: &Special) -> impl Iterator<Item = Self> {
        let mouse = Self {
            device: 0,
            requested: [
                Request {
                    cid: THUMB,
                    name: "Thumb button",
                    position: 0,
                    binding: config.thumb,
                },
                Request {
                    cid: TOP,
                    name: "Wheel mode button",
                    position: 0,
                    binding: config.top,
                },
            ]
            .into_iter()
            .filter(|item| item.binding.action != 0)
            .collect(),
        };
        let keyboard = Self {
            device: 1,
            requested: config
                .keys
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, b)| b.action != 0)
                .map(|(i, binding)| Request {
                    cid: KEY_IDS[i],
                    name: KEYS[i],
                    position: if i < 12 { i as u8 + 1 } else { 0 },
                    binding,
                })
                .collect(),
        };
        [mouse, keyboard]
            .into_iter()
            .filter(|d| !d.requested.is_empty())
    }
}

trait Device {
    fn address(&mut self) -> Result<Address, String>;
    fn get(&mut self, function: u8, args: &[u8]) -> Result<[u8; 16], String>;
    fn temporary(&mut self, cid: u16, expected: [u8; 6], mask: u8) -> Result<(), String>;
}
impl Device for battery::Session<'_> {
    fn address(&mut self) -> Result<Address, String> {
        Ok(Address {
            slot: self.slot(),
            feature: self.feature_index(FEATURE)?,
        })
    }
    fn get(&mut self, function: u8, args: &[u8]) -> Result<[u8; 16], String> {
        self.get(FEATURE, function, args)
    }
    fn temporary(&mut self, cid: u16, expected: [u8; 6], mask: u8) -> Result<(), String> {
        if cfg!(test) {
            return Err("Device changes are disabled in tests.".into());
        }
        self.temporary_reporting(cid, expected, mask)
    }
}

#[derive(Clone)]
struct Verified {
    key: Request,
    index: u8,
    info: [u8; 9],
    original: [u8; 6],
}
fn word(bytes: &[u8]) -> u16 {
    u16::from_be_bytes([bytes[0], bytes[1]])
}
fn reporting(link: &mut impl Device, cid: u16) -> Result<[u8; 6], String> {
    let response = link.get(2, &cid.to_be_bytes())?;
    if word(&response) != cid {
        return Err("Control reporting reply did not match the requested button.".into());
    }
    Ok(response[..6].try_into().unwrap())
}
impl Verified {
    fn check(
        link: &mut impl Device,
        key: Request,
        index: u8,
        data: [u8; 16],
        device: usize,
        allow_stream: bool,
    ) -> Result<Self, String> {
        let flags = data[4];
        let kind = if device == 0 {
            1
        } else if key.position > 0 {
            2
        } else {
            4
        };
        // Exclude virtual entries. Require both reprogrammable and divertible
        // plus the expected physical category and the correct Fn-key position.
        if word(&data) != key.cid
            || (flags & 0xb7) != (0x30 | kind)
            || data[5] != key.position
            || (key.binding.action == GESTURE && (device != 0 || data[8] & 1 == 0))
        {
            return Err(format!(
                "{} does not advertise the required hardware support.",
                key.name
            ));
        }
        let original = reporting(link, key.cid)?;
        let remap = word(&original[3..5]);
        let existing = allow_stream
            && device == 0
            && key.cid == THUMB
            && key.binding.action == GESTURE
            && flags == 0x31
            && data[8] == 5
            && matches!(original, THUMB_STREAM | [0, 0xc3, 0, 0, 0xc3, 1]);
        let existing = existing
            || (allow_stream && device == 1 && keyboard_stream(key.cid, flags, data[8], original));
        if !existing && (original[2] != 0 || original[5] != 0 || (remap != 0 && remap != key.cid)) {
            return Err(format!(
                "{} already has a hardware assignment. SideKey left it alone.",
                key.name
            ));
        }
        Ok(Self {
            key,
            index,
            info: data[..9].try_into().unwrap(),
            original,
        })
    }
    fn current(&self, link: &mut impl Device) -> Result<[u8; 6], String> {
        if link.get(1, &[self.index])?[..9] != self.info {
            return Err(format!("The hardware entry for {} changed.", self.key.name));
        }
        reporting(link, self.key.cid)
    }
    fn enabled(&self) -> [u8; 6] {
        let mut flags = self.original;
        flags[2] = self.key.reporting();
        flags
    }
    fn idle(&self) -> [u8; 6] {
        let mut flags = self.original;
        flags[2] = 0;
        flags
    }
    fn restore(&self, link: &mut impl Device, rearmed: bool) -> Result<(), String> {
        // A borrowed stream may have gone idle on a device power cycle. If
        // we subsequently enabled it ourselves we owe the device that idle state.
        let baseline = if rearmed { self.idle() } else { self.original };
        let current = self.current(link)?;
        if current == baseline {
            return Ok(());
        }
        if baseline[2] != 0 || current != self.enabled() {
            return Err("The assignment now belongs to another application.".into());
        }
        link.temporary(self.key.cid, current, self.key.mask(false))?;
        if reporting(link, self.key.cid)? != baseline {
            return Err("The original button state could not be verified.".into());
        }
        Ok(())
    }
}

struct Plan {
    device: usize,
    address: Address,
    controls: Vec<Verified>,
    checked: AtomicUsize,
    rearmed: AtomicUsize,
}
impl Plan {
    fn prepare(link: &mut impl Device, selection: Assignments) -> Result<Self, String> {
        Self::inspect(link, selection, false)
    }
    fn connect(link: &mut impl Device, selection: Assignments) -> Result<Self, String> {
        if selection.device == 1
            || (selection.device == 0
                && selection
                    .requested
                    .iter()
                    .any(|k| k.cid == THUMB && k.binding.action == GESTURE))
        {
            Self::inspect(link, selection, true)
        } else {
            Self::prepare(link, selection)
        }
    }
    fn inspect(
        link: &mut impl Device,
        selection: Assignments,
        allow_stream: bool,
    ) -> Result<Self, String> {
        let address = link.address()?;
        if !(1..=6).contains(&address.slot) || !(1..0x80).contains(&address.feature) {
            return Err("Invalid Bolt button endpoint.".into());
        }
        let count = link.get(0, &[])?[0];
        if !(1..=48).contains(&count) {
            return Err("The device returned an invalid button table.".into());
        }
        let mut requested = selection.requested;
        let mut controls = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for index in 0..count {
            let data = link.get(1, &[index])?;
            let cid = word(&data);
            if !seen.insert(cid) {
                return Err("The device returned duplicate button identities.".into());
            }
            if let Some(i) = requested.iter().position(|item| item.cid == cid) {
                let key = requested.remove(i);
                controls.push(Verified::check(
                    link,
                    key,
                    index,
                    data,
                    selection.device,
                    allow_stream,
                )?);
            }
        }
        if let Some(key) = requested.first() {
            return Err(format!("{} isn't available on this device.", key.name));
        }
        Ok(Self {
            device: selection.device,
            address,
            controls,
            checked: AtomicUsize::new(0),
            rearmed: AtomicUsize::new(0),
        })
    }
    fn confirm(&self, link: &mut impl Device) -> Result<(), String> {
        if link.address()? != self.address {
            return Err("The Bolt device changed. Check its connection.".into());
        }
        Ok(())
    }
    fn enable(
        &self,
        link: &mut impl Device,
        ready: impl Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        self.confirm(link)?;
        for (index, control) in self.controls.iter().enumerate() {
            if control.current(link)? != control.original {
                return Err(format!("{} changed while connecting.", control.key.name));
            }
            ready()?;
            // Keep the whole verified prefix, including borrowed controls.
            // An owned write counts even if its acknowledgement is lost.
            self.checked.store(index + 1, Ordering::Release);
            if control.original[2] != 0 {
                continue;
            }
            link.temporary(control.key.cid, control.original, control.key.mask(true))?;
            if reporting(link, control.key.cid)? != control.enabled() {
                return Err(format!("{} could not be verified.", control.key.name));
            }
        }
        Ok(())
    }
    // Re-discover the model and feature on a fresh session. A normal health
    // check is read-only. While suspended only an exact return to idle can
    // be repaired. A different mapping, slot or metadata is a conflict.
    fn recheck(
        &self,
        link: &mut impl Device,
        resume: bool,
        mut before_write: impl FnMut() -> Result<(), String>,
    ) -> Result<bool, String> {
        self.confirm(link)?;
        let mut idle = 0usize;
        for (i, control) in self.controls.iter().enumerate() {
            let current = control.current(link)?;
            if current == control.enabled() {
                continue;
            }
            if current != control.idle() {
                return Err(format!("The assignment for {} changed.", control.key.name));
            }
            idle |= 1 << i;
        }
        if !resume {
            return Ok(idle == 0);
        }
        // Validate the whole device before touching a single control.
        for (i, control) in self.controls.iter().enumerate() {
            if idle & (1 << i) == 0 {
                continue;
            }
            if control.current(link)? != control.idle() {
                return Err(format!("{} changed while reconnecting.", control.key.name));
            }
            before_write()?;
            self.rearmed.fetch_or(1 << i, Ordering::Release);
            link.temporary(control.key.cid, control.idle(), control.key.mask(true))?;
            if reporting(link, control.key.cid)? != control.enabled() {
                return Err(format!("{} could not be verified.", control.key.name));
            }
        }
        Ok(true)
    }
    fn needs_restore(&self) -> bool {
        self.rearmed.load(Ordering::Acquire) != 0
            || self.controls[..self.checked.load(Ordering::Acquire)]
                .iter()
                .any(|control| control.original[2] == 0)
    }
    fn restore(&self, link: &mut impl Device) -> Result<(), String> {
        self.confirm(link)?;
        let mut status = Ok(());
        let rearmed = self.rearmed.load(Ordering::Acquire);
        for (i, control) in self.controls[..self.checked.load(Ordering::Acquire)]
            .iter()
            .enumerate()
            .rev()
        {
            if let Err(error) = control.restore(link, rearmed & (1 << i) != 0) {
                status = Err(error);
            }
        }
        if status.is_ok() {
            self.checked.store(0, Ordering::Release);
            self.rearmed.store(0, Ordering::Release);
        }
        status
    }
}

pub(super) struct Lease(Arc<Plan>);
impl Lease {
    pub fn needs_restore(&self) -> bool {
        self.0.needs_restore()
    }
    pub fn prepare(selection: Assignments) -> Result<Self, String> {
        let first = battery::with_device(selection.device, |link| {
            Plan::connect(link, selection.clone())
        });
        let plan = match first {
            Err(e) if e == "Wake the device and check its Bolt connection." => {
                check_owner()?;
                std::thread::sleep(std::time::Duration::from_millis(400));
                battery::with_device(selection.device, move |link| Plan::connect(link, selection))?
            }
            other => other?,
        };
        Ok(Self(Arc::new(plan)))
    }
    pub fn address(&self) -> Address {
        self.0.address
    }
    pub fn device(&self) -> usize {
        self.0.device
    }
    #[cfg(test)]
    pub fn existing_stream(&self, cid: u16) -> Option<[u8; 6]> {
        self.0
            .controls
            .iter()
            .find(|c| c.key.cid == cid && c.original[2] != 0)
            .map(|c| c.original)
    }
    pub fn binding(&self, cid: u16) -> Option<Binding> {
        self.0
            .controls
            .iter()
            .find(|item| item.key.cid == cid)
            .map(|item| item.key.binding)
    }
    pub fn enable(&self, signals: &Signals) -> Result<(), String> {
        let plan = &self.0;
        battery::with_device(plan.device, |link| plan.enable(link, || ready(signals)))
    }
    pub fn recheck(&self, resume: bool, signals: &Signals) -> Result<bool, String> {
        let mut attempted = false;
        let result = battery::with_device(self.device(), |link| {
            self.0.recheck(link, resume, || {
                ready(signals)?;
                attempted = true;
                Ok(())
            })
        });
        // An uncertain change must never be treated as a missed read.
        if attempted {
            result.map_err(|e| format!("Could not restore device controls. {e}"))
        } else {
            result
        }
    }
    pub fn restore(&self) -> Result<(), String> {
        // A purely borrowed stream has no temporary changes to undo. It
        // may be asleep or unplugged by the time SideKey is paused.
        if !self.needs_restore() {
            return Ok(());
        }
        // A battery refresh may hold the transport just as the user pauses.
        // Retry only reservation failures, never a submitted restore command.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(7);
        loop {
            let result = battery::with_device(self.0.device, |link| self.0.restore(link));
            if !matches!(&result, Err(error) if error.starts_with("The receiver is busy"))
                || std::time::Instant::now() >= until
            {
                return result;
            }
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
    }
    #[cfg(test)]
    pub fn fixture(cfg: &Special, device: usize) -> Self {
        let assignments = Assignments::requested(cfg)
            .find(|a| a.device == device)
            .unwrap();
        let controls = assignments
            .requested
            .into_iter()
            .map(|key| Verified {
                key,
                index: 0,
                info: [0; 9],
                original: [0; 6],
            })
            .collect();
        Self(Arc::new(Plan {
            device,
            address: Address {
                slot: device as u8 + 1,
                feature: 9,
            },
            controls,
            checked: AtomicUsize::new(0),
            rearmed: AtomicUsize::new(0),
        }))
    }
}
fn ready(signals: &Signals) -> Result<(), String> {
    check_owner()?;
    if signals.interrupted() {
        return Err("Startup cancelled.".into());
    }
    Ok(())
}
impl Drop for Lease {
    fn drop(&mut self) {
        // Fallback for unwinding or an interrupted startup. Normal shutdown
        // performs the same verification explicitly before reporting success.
        if std::thread::panicking() && self.needs_restore() && !cfg!(test) {
            let _ = self.restore();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    #[ignore = "Read-only Bolt button capability probe. Devices must be awake."]
    fn live_metadata() {
        for device in [0, 1] {
            battery::with_device(device,|session|{
                let feature=session.feature_index(FEATURE)?;
                let count=session.get(FEATURE,0,&[])?[0];
                assert!((1..=48).contains(&count));
                println!("Hardware {device} feature {feature}, {count} controls");
                let mut matched=Vec::new();
                for index in 0..count {
                    let info=session.get(FEATURE,1,&[index])?;
                    let cid=word(&info);
                    let allowed=if device==0{matches!(cid,THUMB|TOP)}else{KEY_IDS.contains(&cid)};
                    if !allowed {continue;}
                    let flags=session.get(FEATURE,2,&cid.to_be_bytes())?;
                    assert_eq!(word(&flags),cid);
                    println!("Control {cid:04x}, capabilities {:02x}, position {}, extra {:02x}, reporting {:02x}/{:02x}, remap {:04x}",info[4],info[5],info[8],flags[2],flags[5],word(&flags[3..]));
                    assert_eq!(info[4]&0xb0,0x30);
                    if device==0{assert_eq!(info[8]&1,1);}
                    assert!(!matched.contains(&cid));
                    matched.push(cid);
                }
                assert_eq!(matched.len(),if device==0{2}else{KEY_IDS.len()});
                Ok(())
            }).unwrap();
        }
    }

    struct Mock {
        address: Address,
        table: Vec<[u8; 16]>,
        state: BTreeMap<u16, [u8; 16]>,
        writes: Vec<(u16, u8)>,
        lose_ack: Option<u16>,
    }
    impl Mock {
        fn new(requests: &Assignments) -> Self {
            let mut table = vec![];
            let mut state = BTreeMap::new();
            for entry in &requests.requested {
                let mut info = [0; 16];
                info[..2].copy_from_slice(&entry.cid.to_be_bytes());
                info[4] = if requests.device == 0 {
                    0x31
                } else if entry.position > 0 {
                    0x3a
                } else {
                    0x34
                };
                info[5] = entry.position;
                info[8] = if requests.device == 0 { 5 } else { 4 };
                table.push(info);
                let mut current = [0; 16];
                current[..2].copy_from_slice(&entry.cid.to_be_bytes());
                state.insert(entry.cid, current);
            }
            Self {
                address: Address {
                    slot: requests.device as u8 + 1,
                    feature: 9,
                },
                table,
                state,
                writes: vec![],
                lose_ack: None,
            }
        }
    }
    impl Device for Mock {
        fn address(&mut self) -> Result<Address, String> {
            Ok(self.address)
        }
        fn get(&mut self, function: u8, args: &[u8]) -> Result<[u8; 16], String> {
            match (function, args) {
                (0, []) => {
                    let mut count = [0; 16];
                    count[0] = self.table.len() as u8;
                    Ok(count)
                }
                (1, [index]) => Ok(self.table[*index as usize]),
                (2, [_, _]) => Ok(self.state[&word(args)]),
                _ => panic!("Unsupported command"),
            }
        }
        fn temporary(&mut self, cid: u16, expected: [u8; 6], mask: u8) -> Result<(), String> {
            assert!(matches!(mask, 2 | 3 | 0x22 | 0x33));
            let state = self.state.get_mut(&cid).unwrap();
            assert_eq!(state[..6], expected);
            self.writes.push((cid, mask));
            state[2] = (state[2] & !(mask >> 1 & 0x11)) | (mask & 0x11);
            if self.lose_ack == Some(cid) {
                self.lose_ack = None;
                return Err("Synthetic timeout".into());
            }
            Ok(())
        }
    }

    fn mouse() -> Assignments {
        Assignments::requested(&Special {
            thumb: Binding::preset(GESTURE),
            top: Binding::preset(4),
            ..Default::default()
        })
        .next()
        .unwrap()
    }

    #[test]
    fn bolt_self_remaps_preserve_neutral_keys_and_refuse_existing_diversion() {
        // Exercise each observed button separately so one busy button can't
        // hide a capability or position mismatch on another.
        let cfg = Special {
            thumb: Binding::preset(GESTURE),
            top: Binding::preset(4),
            keys: [Binding::preset(5); KEYS.len()],
        };
        let function_row = [
            0xc7, 0xc8, 0xe2, 0xe3, 0x103, 0x108, 0x11c, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8,
        ];
        for selection in Assignments::requested(&cfg) {
            for key in selection.requested {
                let single = || Assignments {
                    device: selection.device,
                    requested: vec![key],
                };
                let mut link = Mock::new(&single());
                let cid = key.cid;
                let (caps, position, extra, flags, extended) = match cid {
                    0xc3 => (0x31, 0, 5, 0x11, 1),
                    0xc4 => (0x31, 0, 5, 1, 1),
                    0xe9 | 0x0a | 0x10a | 0xea | 0x6f => (0x34, 0, 4, 1, 0),
                    _ => {
                        let i = function_row.iter().position(|&id| id == cid).unwrap();
                        let busy = !matches!(cid, 0xe2 | 0xe3);
                        (0x3a, i as u8 + 1, 4, u8::from(busy), 0)
                    }
                };
                let info = &mut link.table[0];
                info[4] = caps;
                info[5] = position;
                info[8] = extra;
                let report = link.state.get_mut(&cid).unwrap();
                report[3..5].copy_from_slice(&cid.to_be_bytes());
                let neutral = *report;
                report[2] = flags;
                report[5] = extended;
                let observed = *report;
                let result = Plan::prepare(&mut link, single());
                if flags == 0 {
                    assert!(result.is_ok());
                } else {
                    assert!(
                        matches!(result, Err(e) if e.contains("already has a hardware assignment"))
                    );
                }
                assert_eq!(link.state[&cid], observed);
                assert!(link.writes.is_empty());

                link.state.insert(cid, neutral);
                let plan = Plan::prepare(&mut link, single()).unwrap();
                plan.enable(&mut link, || Ok(())).unwrap();
                assert_eq!(word(&link.state[&cid][3..5]), cid);
                assert_eq!(link.state[&cid][2], if cid == 0xc3 { 0x11 } else { 1 });
                plan.restore(&mut link).unwrap();
                assert_eq!(link.state[&cid], neutral);
            }
        }
    }

    #[test]
    fn checks_before_acquiring_and_preserves_remaps() {
        for mutate in [
            (0, 0x01),
            (0, 0x21),
            (0, 0xb1),
            (1, 0),
            (2, 1),
            (2, 4),
            (2, 0x10),
            (3, 1),
            (4, 1),
            (5, 1),
        ] {
            let assignments = mouse();
            let mut link = Mock::new(&assignments);
            let (field, value) = mutate;
            match field {
                0 => link.table[0][4] = value,
                1 => link.table[0][8] = value,
                2 => link.state.get_mut(&THUMB).unwrap()[2] = value,
                3 => link.state.get_mut(&TOP).unwrap()[4] = value,
                4 => link.state.get_mut(&TOP).unwrap()[5] = value,
                _ => link.table[1][1] = THUMB as u8,
            }
            assert!(Plan::prepare(&mut link, assignments).is_err());
            assert!(link.writes.is_empty());
        }
    }
    #[test]
    fn borrowed_thumb_only_owes_restoration_after_a_verified_idle_reset() {
        let mut selection = mouse();
        selection.requested.retain(|key| key.cid == THUMB);
        let mut link = Mock::new(&selection);
        link.state.get_mut(&THUMB).unwrap()[..6].copy_from_slice(&THUMB_STREAM);
        let plan = Plan::connect(&mut link, selection).unwrap();
        plan.enable(&mut link, || Ok(())).unwrap();
        assert!(!plan.needs_restore());
        assert!(link.writes.is_empty());
        assert!(plan.recheck(&mut link, true, || panic!()).unwrap());
        link.state.get_mut(&THUMB).unwrap()[2] = 0;
        assert!(!plan.recheck(&mut link, false, || panic!()).unwrap());
        assert!(!plan.needs_restore());
        link.lose_ack = Some(THUMB);
        assert!(plan.recheck(&mut link, true, || Ok(())).is_err());
        assert!(plan.needs_restore());
        plan.restore(&mut link).unwrap();
        assert!(!plan.needs_restore());
        assert_eq!(link.writes, [(THUMB, 0x33), (THUMB, 0x22)]);
    }

    #[test]
    fn recheck_only_rearms_idle_controls_and_restores_newly_owned_streams() {
        let mut link = Mock::new(&mouse());
        link.state.get_mut(&THUMB).unwrap()[..6].copy_from_slice(&THUMB_STREAM);
        let plan = Plan::connect(&mut link, mouse()).unwrap();
        plan.enable(&mut link, || Ok(())).unwrap();
        assert!(plan.recheck(&mut link, true, || panic!()).unwrap());
        assert_eq!(link.writes, [(TOP, 3)]);

        // Simulate a power cycle that clears a borrowed thumb diversion only.
        link.state.get_mut(&THUMB).unwrap()[2] = 0;
        assert!(!plan.recheck(&mut link, false, || panic!()).unwrap());
        assert!(plan
            .recheck(&mut link, true, || Err("Paused".into()))
            .is_err());
        assert_eq!(link.writes, [(TOP, 3)]);
        assert!(plan.recheck(&mut link, true, || Ok(())).unwrap());
        assert!(plan.recheck(&mut link, true, || panic!()).unwrap());
        assert_eq!(link.writes, [(TOP, 3), (THUMB, 0x33)]);
        plan.restore(&mut link).unwrap();
        assert_eq!(
            link.writes,
            [(TOP, 3), (THUMB, 0x33), (TOP, 2), (THUMB, 0x22)]
        );
        assert_eq!(link.state[&THUMB][2], 0);
        assert_eq!(link.state[&THUMB][5], 1);
    }

    #[test]
    fn reconnect_refuses_slot_and_mapping_drift_before_any_write() {
        let mut link = Mock::new(&mouse());
        let plan = Plan::connect(&mut link, mouse()).unwrap();
        plan.enable(&mut link, || Ok(())).unwrap();
        link.writes.clear();
        link.state.get_mut(&THUMB).unwrap()[2] = 0;
        link.address.slot += 1;
        assert!(plan.recheck(&mut link, true, || panic!()).is_err());
        link.address.slot -= 1;
        link.state.get_mut(&TOP).unwrap()[2] = 5;
        assert!(plan.recheck(&mut link, true, || panic!()).is_err());
        assert!(link.writes.is_empty());
        assert!(plan.restore(&mut link).is_err());
        assert!(link.writes.is_empty());
    }

    #[test]
    fn reconnect_tracks_an_unacknowledged_change_for_shutdown() {
        let mut link = Mock::new(&mouse());
        let plan = Plan::connect(&mut link, mouse()).unwrap();
        let original = link.state.clone();
        plan.enable(&mut link, || Ok(())).unwrap();
        link.writes.clear();
        link.state.get_mut(&TOP).unwrap()[2] = 0;
        link.lose_ack = Some(TOP);
        assert!(plan.recheck(&mut link, true, || Ok(())).is_err());
        plan.restore(&mut link).unwrap();
        assert_eq!(link.writes, [(TOP, 3), (TOP, 2), (THUMB, 0x22)]);
        assert_eq!(link.state, original);
    }

    #[test]
    fn idle_thumb_preserves_extended_byte_on_enable_and_restore() {
        let mut link = Mock::new(&mouse());
        link.state.get_mut(&THUMB).unwrap()[..6].copy_from_slice(&[0, 0xc3, 0, 0, 0xc3, 1]);
        let original = link.state.clone();
        let plan = Plan::connect(&mut link, mouse()).unwrap();
        plan.enable(&mut link, || Ok(())).unwrap();
        assert_eq!(link.state[&THUMB][..6], THUMB_STREAM);
        plan.restore(&mut link).unwrap();
        assert_eq!(link.state, original);
        link.state.get_mut(&THUMB).unwrap()[5] = 2;
        assert!(Plan::connect(&mut link, mouse()).is_err());
    }

    #[test]
    fn borrowed_keyboard_reports_are_read_only_and_strictly_scoped() {
        let keys = || {
            let mut cfg = Special::default();
            for i in [4, 5, 6, 14] {
                cfg.keys[i] = Binding::preset(5)
            }
            Assignments::requested(&cfg).next().unwrap()
        };
        let mut link = Mock::new(&keys());
        for &cid in &[0x103u16, 0x108, 0x11c, 0x10a] {
            let [h, l] = cid.to_be_bytes();
            link.state.get_mut(&cid).unwrap()[..6].copy_from_slice(&[h, l, 1, h, l, 0]);
        }
        let old = link.state.clone();
        assert!(Plan::prepare(&mut link, keys()).is_err());
        let plan = Plan::connect(&mut link, keys()).unwrap();
        assert!(plan.enable(&mut link, || Err("Owner".into())).is_err());
        plan.enable(&mut link, || Ok(())).unwrap();
        assert!(!plan.needs_restore());
        plan.restore(&mut link).unwrap();
        assert_eq!(link.state, old);
        plan.enable(&mut link, || Ok(())).unwrap();
        link.state.get_mut(&0x10a).unwrap()[2] = 5;
        assert!(plan.restore(&mut link).is_err());
        assert!(Plan::connect(&mut link, keys()).is_err());
        assert!(link.writes.is_empty());
        assert!(!keyboard_stream(0xc7, 0x3a, 4, [0, 0xc7, 1, 0, 0xc7, 0]));
        assert!(!keyboard_stream(0x103, 0x3a, 4, [1, 3, 1, 1, 8, 0]));
        assert!(!keyboard_stream(0x103, 0x3a, 4, [1, 3, 1, 1, 3, 1]));
    }
    #[test]
    fn existing_thumb_is_read_only_during_mixed_rollback() {
        for lose in [None, Some(TOP)] {
            let mut link = Mock::new(&mouse());
            link.state.get_mut(&THUMB).unwrap()[..6].copy_from_slice(&THUMB_STREAM);
            link.lose_ack = lose;
            let old = link.state.clone();
            let plan = Plan::connect(&mut link, mouse()).unwrap();
            assert!(plan
                .enable(&mut link, || Err("Competing owner".into()))
                .is_err());
            assert!(link.writes.is_empty());
            assert_eq!(plan.enable(&mut link, || Ok(())).is_err(), lose.is_some());
            plan.restore(&mut link).unwrap();
            assert_eq!(link.state, old);
            assert_eq!(link.writes, [(TOP, 3), (TOP, 2)]);
        }
    }
    #[test]
    fn existing_thumb_requires_exact_report_and_rejects_drift() {
        let mut link = Mock::new(&mouse());
        for field in 0..6 {
            let state = link.state.get_mut(&THUMB).unwrap();
            state[..6].copy_from_slice(&THUMB_STREAM);
            state[field] ^= 1;
            assert!(Plan::connect(&mut link, mouse()).is_err());
        }
        link.state.get_mut(&THUMB).unwrap()[..6].copy_from_slice(&THUMB_STREAM);
        let plan = Plan::connect(&mut link, mouse()).unwrap();
        link.state.get_mut(&THUMB).unwrap()[5] = 0;
        assert!(plan.enable(&mut link, || Ok(())).is_err());
        assert!(link.writes.is_empty());
        link.state.get_mut(&THUMB).unwrap()[5] = 1;
        plan.enable(&mut link, || Ok(())).unwrap();
        link.state.get_mut(&THUMB).unwrap()[5] = 0;
        assert!(plan.restore(&mut link).is_err());
        assert_eq!(link.writes, [(TOP, 3), (TOP, 2)]);
    }
    #[test]
    fn temporary_reporting_round_trip_and_lost_ack_recovery() {
        for failure in [None, Some(TOP), Some(THUMB)] {
            let assignments = mouse();
            let mut link = Mock::new(&assignments);
            link.state.get_mut(&TOP).unwrap()[4] = TOP as u8;
            link.lose_ack = failure;
            let old = link.state.clone();
            let plan = Plan::prepare(&mut link, assignments).unwrap();
            assert!(link.writes.is_empty());
            assert_eq!(
                plan.enable(&mut link, || Ok(())).is_err(),
                failure.is_some()
            );
            plan.restore(&mut link).unwrap();
            assert_eq!(link.state, old);
            if failure == Some(THUMB) {
                assert_eq!(link.writes, [(THUMB, 0x33), (THUMB, 0x22)]);
            } else {
                assert_eq!(
                    link.writes,
                    [(THUMB, 0x33), (TOP, 3), (TOP, 2), (THUMB, 0x22)]
                );
            }
            let n = link.writes.len();
            plan.restore(&mut link).unwrap();
            assert_eq!(link.writes.len(), n);
        }
    }
    #[test]
    fn restore_never_overwrites_external_changes() {
        let assignments = mouse();
        let mut link = Mock::new(&assignments);
        let plan = Plan::prepare(&mut link, assignments).unwrap();
        assert!(plan
            .enable(&mut link, || Err("Another client is running".into()))
            .is_err());
        assert!(link.writes.is_empty());
        plan.enable(&mut link, || Ok(())).unwrap();
        link.address.slot = 4;
        assert!(plan.restore(&mut link).is_err());
        assert_eq!(link.writes.len(), 2);
        link.address.slot = 1;
        link.state.get_mut(&TOP).unwrap()[4] = 0xc3;
        assert!(plan.restore(&mut link).is_err());
        assert_eq!(link.writes, [(THUMB, 0x33), (TOP, 3), (THUMB, 0x22)]);
        assert_eq!(link.state[&TOP][4], 0xc3);
    }
    #[test]
    fn all_keyboard_controls_use_temporary_click_only() {
        let cfg = Special {
            keys: [Binding::preset(5); KEYS.len()],
            ..Default::default()
        };
        let requested = Assignments::requested(&cfg).next().unwrap();
        let mut link = Mock::new(&requested);
        let initial = link.state.clone();
        let plan = Plan::prepare(&mut link, requested).unwrap();
        plan.enable(&mut link, || Ok(())).unwrap();
        plan.restore(&mut link).unwrap();
        assert_eq!(link.state, initial);
        assert_eq!(link.writes.len(), KEYS.len() * 2);
        for (i, (cid, mask)) in link.writes.iter().enumerate() {
            assert!(KEY_IDS.contains(cid));
            assert_eq!(*mask, if i < KEYS.len() { 3 } else { 2 });
        }
    }
}
