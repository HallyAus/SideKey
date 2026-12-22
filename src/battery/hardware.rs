//! HID++ controls. Protocol descriptions and encodings cross-checked with:
//! https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/settings_templates.py
//! https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/hidpp20.py
//! No setting is applied during startup, device discovery, or a refresh.
use super::{session::read_pair, with_device, Session};

#[derive(Clone, Debug)]
pub struct Control {
    pub id: String,
    pub label: String,
    pub value: i32,
    pub choices: Vec<(i32, String)>,
}

type Result<T> = std::result::Result<T, String>;
const UNSUPPORTED: &str = "This control is unavailable on this device.";
const STALE: &str = "The device setting changed. Refresh before applying your change.";
const VERIFY: &str = "Could not confirm the new setting. Refresh to check the device.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Dpi,
    Smart,
    Wheel,
    Thumb,
    Fn,
    Light,
}
use Group::*;
const MOUSE: &[Group] = &[Dpi, Smart, Wheel, Thumb];
const KEYBOARD: &[Group] = &[Light, Fn];

fn group(device: usize, id: &str) -> Option<Group> {
    match (device, id) {
        (0, "dpi") => Some(Dpi),
        (0, "wheel_mode" | "smartshift" | "torque") => Some(Smart),
        (0, "high_resolution" | "scroll_reverse") => Some(Wheel),
        (0, "thumb_reverse") => Some(Thumb),
        (1, "fn_swap") => Some(Fn),
        (1, "backlight_mode" | "backlight_level" | "hands_away" | "hands_near" | "usb_timeout") => {
            Some(Light)
        }
        _ => None,
    }
}

/// The choices come from this device's advertised capabilities.
pub fn controls() -> [Vec<Control>; 2] {
    read_pair(|s| {
        let groups = if s.device == 0 { MOUSE } else { KEYBOARD };
        discover(groups, |g| snapshot(s, g).ok())
    })
}

// When a device wakes, its first feature can be unavailable until a
// subsequent GET succeeds. Retry only missing read groups, at most once,
// within the same deadline. Never merge cached data into fresh controls.
fn discover(groups: &[Group], mut read: impl FnMut(Group) -> Option<State>) -> Vec<Control> {
    let mut states: Vec<_> = groups.iter().copied().map(&mut read).collect();
    for (&group, slot) in groups.iter().zip(&mut states) {
        if slot.is_none() {
            *slot = read(group)
        }
    }
    states
        .into_iter()
        .flatten()
        .flat_map(|state| state.rows)
        .collect()
}

/// Only for a deliberate control change. A failed acknowledgment never
/// triggers a blind retry. A fresh device query checks the resulting state.
pub fn update(device: usize, id: &str, expected: i32, desired: i32) -> Result<()> {
    let g = group(device, id).ok_or(UNSUPPORTED)?;
    with_device(device, |s| {
        let state = snapshot(s, g)?;
        if expected == desired {
            state.change(id, expected, desired)?;
            return Ok(());
        }
        send_change(s, &state, g, id, expected, desired)?;
        let after = snapshot(s, g).map_err(|_| VERIFY)?;
        if after.feature != state.feature || !after.has(id, desired) || !state.preserved(&after, id)
        {
            return Err(VERIFY.into());
        }
        Ok(())
    })
}

// A temporary DPI override stays on the same exclusive receiver session.
// If another controller has changed anything relevant, never overwrite it.
fn precision_value(state: &State) -> Option<(i32, i32)> {
    let row = state.rows.first()?;
    if row.id != "dpi" || state.data[1..3] == [0, 0] {
        return None;
    }
    let lower = row
        .choices
        .iter()
        .map(|v| v.0)
        .filter(|v| *v < row.value)
        .min_by_key(|v| (v - row.value / 2).unsigned_abs())?;
    Some((row.value, lower))
}

fn same_sensor(before: &State, now: &State) -> bool {
    before.feature == now.feature
        && before.data[0] == now.data[0]
        && before.data[3..5] == now.data[3..5]
        && before
            .rows
            .first()
            .zip(now.rows.first())
            .is_some_and(|(a, b)| a.choices == b.choices && b.id == "dpi")
}

pub fn precision(
    held: impl std::ops::Fn() -> bool,
    changed: impl FnOnce(i32),
    remember: impl FnOnce(i32) -> Result<()>,
    clear: impl FnOnce() -> Result<()>,
) -> Result<Option<i32>> {
    with_device(0, |s| {
        if !held() {
            return Ok(None);
        }
        let before = snapshot(s, Dpi)?;
        let (original, lower) = precision_value(&before)
            .ok_or("Choose an explicit DPI above the minimum in Mouse settings first.")?;
        let (func, args) = before.change("dpi", original, lower)?;
        if !held() {
            return Ok(None);
        }
        // Save the baseline before any write. A crash or a failed readback
        // leaves it available to the user on the next precision request.
        remember(original)?;
        let prepared = s.configure(before.feature, func, &args, |s| {
            let fresh = snapshot(s, Dpi)?;
            if !same_sensor(&before, &fresh)
                || fresh.data[..5] != before.data[..5]
                || fresh.change("dpi", original, lower)? != (func, args.clone())
            {
                return Err(STALE.into());
            }
            if !held() {
                return Err("Precision hold ended before activation.".into());
            }
            Ok(())
        });
        if let Err(e) = prepared {
            // configure returns Err only before the first write attempt.
            clear()?;
            return Err(e);
        }
        // A lost acknowledgement is not proof of failure. Always read back
        // and attempt recovery, even if the key was released during the write.
        let mut confirmed = false;
        if let Ok(current) = snapshot(s, Dpi) {
            if same_sensor(&before, &current)
                && current.has("dpi", lower)
                && current.data[1..3] != [0, 0]
            {
                confirmed = true;
                changed(lower);
                let start = std::time::Instant::now();
                while held() && start.elapsed() < std::time::Duration::from_secs(30) {
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
            }
        }
        s.reserve_restore_time();
        let recovery = format!(
            "Check Mouse settings. SideKey could not verify restoration to {original} DPI."
        );
        let read = |s: &mut Session<'_>| (0..3).find_map(|_| snapshot(s, Dpi).ok());
        let current = read(s).ok_or_else(|| recovery.clone())?;
        if !same_sensor(&before, &current) || current.data[1..3] == [0, 0] {
            return Err(recovery);
        }
        if current.has("dpi", lower) {
            send_change(s, &current, Dpi, "dpi", lower, original).map_err(|_| recovery.clone())?;
            let after = read(s).ok_or_else(|| recovery.clone())?;
            if !same_sensor(&before, &after) || before.data[..5] != after.data[..5] {
                return Err(recovery);
            }
        } else if !current.has("dpi", original) {
            return Err("DPI changed externally. SideKey left the new value alone.".into());
        }
        clear()?;
        if confirmed {
            Ok(Some(original))
        } else {
            Err(format!(
                "Precision mode was not confirmed. Mouse is at {original} DPI."
            ))
        }
    })
}

#[cfg(test)]
#[test]
fn precision_requires_explicit_supported_dpi_and_matching_sensor() {
    fn fixture(value: i32) -> State {
        let mut s = State::new(0x2201, [0; 16]);
        s.data[1..3].copy_from_slice(&(value as u16).to_be_bytes());
        s.add(
            "dpi",
            "DPI",
            value,
            [400, 600, 800, 1200].map(|v| (v, v.to_string())).to_vec(),
        );
        s
    }
    let a = fixture(1200);
    assert_eq!(precision_value(&a), Some((1200, 600)));
    assert_eq!(precision_value(&fixture(400)), None);
    let mut b = fixture(600);
    assert!(same_sensor(&a, &b));
    b.data[4] = 42;
    assert!(!same_sensor(&a, &b));
    b.data[1..3].fill(0);
    assert_eq!(precision_value(&b), None);
    b.rows[0].choices.pop();
    assert!(!same_sensor(&fixture(600), &b));
}

fn send_change(
    s: &mut Session<'_>,
    state: &State,
    g: Group,
    id: &str,
    expected: i32,
    desired: i32,
) -> Result<()> {
    let (func, args) = state.change(id, expected, desired)?;
    s.configure(state.feature, func, &args, |s| {
        let fresh = snapshot(s, g)?;
        if fresh.feature != state.feature
            || fresh.change(id, expected, desired)? != (func, args.clone())
            || (g == Dpi
                && (fresh.data[..5] != state.data[..5]
                    || fresh.rows[0].choices != state.rows[0].choices))
        {
            return Err(STALE.into());
        }
        Ok(())
    })
}

struct State {
    feature: u16,
    data: [u8; 16],
    rows: Vec<Control>,
}

impl State {
    fn new(feature: u16, data: [u8; 16]) -> Self {
        Self {
            feature,
            data,
            rows: Vec::new(),
        }
    }
    fn add(&mut self, id: &str, label: &str, value: i32, choices: Vec<(i32, String)>) {
        if choices.len() >= 2 && choices.iter().any(|(v, _)| *v == value) {
            self.rows.push(Control {
                id: id.into(),
                label: label.into(),
                value,
                choices,
            });
        }
    }
    fn toggle(&mut self, id: &str, label: &str, on: bool) {
        self.add(
            id,
            label,
            on as i32,
            vec![(0, "Off".into()), (1, "On".into())],
        );
    }
    fn has(&self, id: &str, value: i32) -> bool {
        self.rows.iter().any(|r| r.id == id && r.value == value)
    }
    fn change(&self, id: &str, expected: i32, desired: i32) -> Result<(u8, Vec<u8>)> {
        let row = self.rows.iter().find(|r| r.id == id).ok_or(UNSUPPORTED)?;
        if row.value != expected {
            return Err(STALE.into());
        }
        if !row.choices.iter().any(|(v, _)| *v == desired) {
            return Err("Choose a supported value from the list.".into());
        }
        let d = &self.data;
        let value = desired as u8;
        let result = match self.feature {
            0x2201 => {
                let [hi, lo] = (desired as u16).to_be_bytes();
                (3, vec![0, hi, lo])
            }
            0x2110 | 0x2111 => {
                let mut args = d[..if self.feature == 0x2110 { 2 } else { 3 }].to_vec();
                let index = match id {
                    "wheel_mode" => 0,
                    "smartshift" => 1,
                    "torque" => 2,
                    _ => return Err(UNSUPPORTED.into()),
                };
                *args.get_mut(index).ok_or(UNSUPPORTED)? = value;
                (if self.feature == 0x2110 { 1 } else { 2 }, args)
            }
            0x2121 => {
                let mask = if id == "high_resolution" { 2 } else { 4 };
                (2, vec![(d[0] & !mask) | if value != 0 { mask } else { 0 }])
            }
            0x2150 => (2, vec![d[0], (d[1] & !1) | value]),
            0x40a3 => (1, vec![d[0], value]),
            0x40a0 | 0x40a2 => (1, vec![value]),
            0x1982 => {
                // Enabled, options, unchanged effect, manual brightness, then
                // the three five-second timers. Preserve unrelated option bits.
                let mut args = vec![d[0], d[1], 0xff, d[5]];
                args.extend_from_slice(&d[6..12]);
                match id {
                    "backlight_mode" => {
                        args[0] = (value != 0) as u8;
                        if value != 0 {
                            args[1] = (d[1] & !0x18) | (value << 3);
                        }
                    }
                    "backlight_level" => args[3] = value,
                    _ => {
                        let offset = match id {
                            "hands_away" => 4,
                            "hands_near" => 6,
                            "usb_timeout" => 8,
                            _ => return Err(UNSUPPORTED.into()),
                        };
                        args[offset..offset + 2]
                            .copy_from_slice(&((desired / 5) as u16).to_le_bytes());
                    }
                }
                if args[1] & 0x18 != 0x18 {
                    args[3] = 0
                }
                (1, args)
            }
            _ => return Err(UNSUPPORTED.into()),
        };
        Ok(result)
    }
    fn preserved(&self, other: &Self, id: &str) -> bool {
        let (a, b) = (&self.data, &other.data);
        match self.feature {
            0x2201 => a[0] == b[0],
            0x2121 => (a[0] ^ b[0]) & !(if id == "high_resolution" { 2 } else { 4 }) == 0,
            0x2150 => a[0] == b[0] && (a[1] ^ b[1]) & !1 == 0,
            0x40a3 => a[0] == b[0],
            0x1982 => {
                (a[1] ^ b[1]) & !0x18 == 0
                    && self.rows.iter().all(|r| {
                        r.id == id
                            || (id == "backlight_mode" && r.id == "backlight_level")
                            || other.has(&r.id, r.value)
                    })
            }
            _ => self
                .rows
                .iter()
                .all(|r| r.id == id || other.has(&r.id, r.value)),
        }
    }
}

fn snapshot(s: &mut Session<'_>, g: Group) -> Result<State> {
    let state = match g {
        Dpi => {
            let choices = dpi_choices(&s.get(0x2201, 1, &[0])?).ok_or(UNSUPPORTED)?;
            let d = s.get(0x2201, 2, &[0])?;
            if d[0] != 0 {
                return Err(UNSUPPORTED.into());
            }
            let raw = u16::from_be_bytes([d[1], d[2]]);
            let dpi = if raw == 0 {
                u16::from_be_bytes([d[3], d[4]])
            } else {
                raw
            };
            let mut st = State::new(0x2201, d);
            st.add("dpi", "Pointer speed", dpi.into(), choices);
            st
        }
        Smart => {
            let enhanced = s.feature_index(0x2111).is_ok();
            let (feature, torque, d) = if enhanced {
                let capable = s.get(0x2111, 0, &[])?[0] & 1 != 0;
                (0x2111, capable, s.get(0x2111, 1, &[])?)
            } else {
                (0x2110, false, s.get(0x2110, 0, &[])?)
            };
            smart_state(feature, d, torque)
        }
        Wheel => {
            let caps = s.get(0x2121, 0, &[])?;
            let d = s.get(0x2121, 1, &[])?;
            let mut st = State::new(0x2121, d);
            if caps[0] > 1 {
                st.toggle("high_resolution", "High-resolution scroll", d[0] & 2 != 0);
            }
            if caps[1] & 8 != 0 {
                st.toggle("scroll_reverse", "Reverse scrolling", d[0] & 4 != 0);
            }
            st
        }
        Thumb => {
            let d = s.get(0x2150, 1, &[])?;
            let mut st = State::new(0x2150, d);
            st.toggle("thumb_reverse", "Reverse thumb wheel", d[1] & 1 != 0);
            st
        }
        Fn => {
            // Ask the keyboard for the active host before probing its host-specific setting.
            let host_info = s.get(0x1815, 0, &[]);
            let mut st = if s.feature_index(0x40a3).is_ok() {
                // MX Keys S requires the actual host number. A wildcard
                // applies unreliably and must never be used for a write.
                let host = host_info?;
                if !(1..=3).contains(&host[2]) || host[3] >= host[2] {
                    return Err(UNSUPPORTED.into());
                }
                let d = s.get(0x40a3, 0, &[host[3]])?;
                if d[0] != host[3] || d[1] > 1 {
                    return Err(UNSUPPORTED.into());
                }
                State::new(0x40a3, d)
            } else {
                let f = if s.feature_index(0x40a2).is_ok() {
                    0x40a2
                } else {
                    0x40a0
                };
                State::new(f, s.get(f, 0, &[])?)
            };
            let v = st.data[usize::from(st.feature == 0x40a3)];
            st.toggle("fn_swap", "Swap Fn keys", v == 1);
            if v > 1 {
                return Err(UNSUPPORTED.into());
            }
            st
        }
        Light => {
            if s.version(0x1982)? < 3 {
                return Err(UNSUPPORTED.into());
            }
            let levels = s.get(0x1982, 2, &[])?[0];
            lighting_state(s.get(0x1982, 0, &[])?, levels)
        }
    };
    if state.rows.is_empty() {
        Err(UNSUPPORTED.into())
    } else {
        Ok(state)
    }
}

fn dpi_choices(d: &[u8; 16]) -> Option<Vec<(i32, String)>> {
    if d[0] != 0 {
        return None;
    }
    let mut values = Vec::<u16>::new();
    let mut fields = d[1..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_be_bytes([p[0], p[1]]));
    loop {
        let v = fields.next()?;
        if v == 0 {
            break;
        }
        if v & 0xe000 == 0xe000 {
            let step = v & 0x1fff;
            let last = fields.next()?;
            let start = *values.last()?;
            if step == 0
                || last <= start
                || last > 8000
                || !(last - start).is_multiple_of(step)
                || (last - start) / step > 512
            {
                return None;
            }
            values.extend((start + step..=last).step_by(step as usize));
        } else {
            if !(100..=8000).contains(&v) || values.last().is_some_and(|&x| x >= v) {
                return None;
            }
            values.push(v);
        }
    }
    Some(
        values
            .into_iter()
            .map(|v| (i32::from(v), format!("{v} DPI")))
            .collect(),
    )
}

fn smart_state(feature: u16, d: [u8; 16], torque: bool) -> State {
    let mut st = State::new(feature, d);
    if !matches!(d[0], 1 | 2) || (torque && !(1..=100).contains(&d[2])) {
        return st;
    }
    st.add(
        "wheel_mode",
        "Scroll wheel",
        d[0].into(),
        vec![(1, "Free spin".into()), (2, "Ratchet".into())],
    );
    let mut thresholds: Vec<_> = (1..=49).map(|v| (v, v.to_string())).collect();
    thresholds.push((255, "Always ratchet".into()));
    st.add(
        "smartshift",
        "SmartShift threshold",
        d[1].into(),
        thresholds,
    );
    if torque {
        st.add(
            "torque",
            "Ratchet strength",
            d[2].into(),
            (1..=100).map(|v| (v, format!("{v}%"))).collect(),
        );
    }
    st
}

fn lighting_state(d: [u8; 16], levels: u8) -> State {
    let mut st = State::new(0x1982, d);
    if d[0] > 1 || !(2..=64).contains(&levels) || d[5] >= levels {
        return st;
    }
    let mode = if d[0] == 0 { 0 } else { (d[1] >> 3) & 3 };
    let mut modes = vec![(0, "Off".into())];
    if d[2] & 8 != 0 {
        modes.push((1, "Automatic".into()));
    }
    if d[2] & 32 != 0 {
        modes.push((3, "Manual".into()));
    }
    if d[0] == 1 && !matches!(mode, 1 | 3) {
        return st;
    }
    st.add("backlight_mode", "Backlighting", mode.into(), modes);
    if mode == 3 && d[2] & 32 != 0 {
        st.add(
            "backlight_level",
            "Brightness",
            d[5].into(),
            (0..i32::from(levels))
                .map(|v| (v, format!("Level {v}")))
                .collect(),
        );
    }
    for (id, label, offset) in [
        ("hands_away", "Hands away", 6),
        ("hands_near", "Hands near", 8),
        ("usb_timeout", "On USB power", 10),
    ] {
        let seconds = i32::from(u16::from_le_bytes([d[offset], d[offset + 1]])) * 5;
        let choices = (5..=1800)
            .step_by(5)
            .map(|v| {
                (
                    v,
                    if v % 60 == 0 {
                        format!("{} min", v / 60)
                    } else {
                        format!("{v} s")
                    },
                )
            })
            .collect();
        st.add(id, label, seconds, choices);
    }
    st
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "explicit one-step mouse DPI hardware test with immediate restoration"]
    fn dpi_one_step_and_restore() -> Result<()> {
        // A wildcard --ignored run must never exercise a live setter.
        if !std::env::args_os()
            .any(|arg| arg.to_string_lossy().ends_with("dpi_one_step_and_restore"))
        {
            return Err("This live test must be selected by its exact name.".into());
        }
        with_device(0, |s| {
            let before = snapshot(s, Dpi)?;
            let row = &before.rows[0];
            let original = row.value;
            if before.data[1..3] == [0, 0] {
                return Err("No change. The mouse reported an implicit default DPI.".into());
            }
            let i = row
                .choices
                .iter()
                .position(|c| c.0 == original)
                .ok_or(UNSUPPORTED)?;
            let adjacent = if i + 1 < row.choices.len() {
                i + 1
            } else {
                i.checked_sub(1).ok_or(UNSUPPORTED)?
            };
            let desired = row.choices[adjacent].0;
            s.reserve_restore_time();
            println!("Original {original} DPI. Adjacent supported value {desired} DPI.");
            // Only this call can send the temporary value. All fallible
            // operations inside send_change precede the attempted write.
            send_change(s, &before, Dpi, "dpi", original, desired)?;
            let mut observed = false;
            let mut attempts = 0;
            // Never return on a missed acknowledgment or transient read.
            // Retry only restoration, and only after a fresh exact match.
            while let Some(current) = (0..5).find_map(|_| snapshot(s, Dpi).ok()) {
                // Every attempted restore, including the last permitted
                // retry, has its own readback budget. A failed GET does
                // not count as an attempt or authorize another write.

                if current.rows[0].choices != row.choices
                    || current.data[0] != before.data[0]
                    || current.data[3..5] != before.data[3..5]
                {
                    return Err("Mouse capabilities changed. No further write. Check DPI.".into());
                }
                if current.data[..5] == before.data[..5] {
                    if observed {
                        println!("Confirmed adjacent {desired} DPI.");
                    }
                    println!("Original {original} DPI verified. Restoration attempts {attempts}.");
                    return if observed {
                        Ok(())
                    } else {
                        Err("Original verified, but no temporary change was observed.".into())
                    };
                }
                if !current.has("dpi", desired)
                    || current.data[1..3] != (desired as u16).to_be_bytes()
                {
                    return Err(
                        "Unexpected external DPI change. No further write. Check DPI.".into(),
                    );
                }
                if attempts == 2 {
                    break;
                }
                observed = true;
                attempts += 1;
                let _ = send_change(s, &current, Dpi, "dpi", desired, original);
            }
            Err(format!(
                "RESTORATION UNCONFIRMED. Check that the mouse is at {original} DPI."
            ))
        })
    }
    #[test]
    fn partial_wake_queries_only_missing_features() {
        let mut calls = Vec::new();
        let rows = discover(KEYBOARD, |g| {
            calls.push(g);
            if calls.len() == 1 {
                return None;
            }
            let mut state = State::new(0, [0; 16]);
            state.toggle(
                if g == Light {
                    "backlight_mode"
                } else {
                    "fn_swap"
                },
                "Toggle",
                true,
            );
            Some(state)
        });
        assert_eq!(calls, [Light, Fn, Light]);
        assert_eq!(
            rows.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["backlight_mode", "fn_swap"]
        );
        let mut n = 0;
        assert!(discover(KEYBOARD, |_| {
            n += 1;
            None
        })
        .is_empty());
        assert_eq!(n, 4)
    }
    #[test]
    fn checks_ranges_and_stale_values() {
        let mut d = [0; 16];
        d[1..7].copy_from_slice(&[0, 200, 0xe0, 50, 0x1f, 0x40]);
        let mut st = State::new(0x2201, d);
        st.add("dpi", "DPI", 1000, dpi_choices(&d).unwrap());
        assert!(st.change("dpi", 999, 1100).is_err());
        assert!(st.change("dpi", 1000, 1025).is_err());
        assert_eq!(st.change("dpi", 1000, 1200), Ok((3, vec![0, 4, 176])));
        d[4] = 0;
        assert!(dpi_choices(&d).is_none());
        assert_eq!(group(1, "dpi"), None);
    }
    #[test]
    fn light_preserves_other_fields() {
        let mut d = [0; 16];
        d[..12].copy_from_slice(&[1, 0x8d, 0x28, 0, 0, 4, 6, 0, 6, 0, 60, 0]);
        let st = lighting_state(d, 8);
        assert_eq!(
            st.change("backlight_mode", 1, 3),
            Ok((1, vec![1, 0x9d, 255, 4, 6, 0, 6, 0, 60, 0]))
        );
        assert!(st.change("backlight_level", 4, 7).is_err());
        d[1] = 0x9d;
        let manual = lighting_state(d, 8);
        assert_eq!(
            manual.change("hands_away", 30, 1800),
            Ok((1, vec![1, 0x9d, 255, 4, 104, 1, 6, 0, 60, 0]))
        );
        assert!(manual.change("backlight_level", 4, 8).is_err());
        assert!(manual.change("usb_timeout", 300, 0).is_err());
    }
    #[test]
    fn independent_wheel_controls_keep_other_bits() {
        let mut d = [0; 16];
        d[..3].copy_from_slice(&[2, 17, 60]);
        let st = smart_state(0x2111, d, true);
        assert_eq!(st.change("torque", 60, 99), Ok((2, vec![2, 17, 99])));
        assert_eq!(st.change("wheel_mode", 2, 1), Ok((2, vec![1, 17, 60])));
        assert_eq!(st.change("smartshift", 17, 255), Ok((2, vec![2, 255, 60])));
        let old = smart_state(0x2110, d, false);
        assert_eq!(old.change("smartshift", 17, 18), Ok((1, vec![2, 18])));
        assert!(old.change("torque", 60, 20).is_err());
        d[0] = 0x85;
        let mut wheel = State::new(0x2121, d);
        wheel.toggle("high_resolution", "Resolution", false);
        assert_eq!(wheel.change("high_resolution", 0, 1), Ok((2, vec![0x87])));
    }
    #[test]
    #[ignore = "optional live GET-only inspection"]
    fn live_controls() {
        let rows = controls();
        for values in &rows {
            for item in values {
                println!(
                    "{} = {} ({} choices)",
                    item.label,
                    item.value,
                    item.choices.len()
                );
            }
        }
        assert!(rows.iter().all(|r| !r.is_empty()));
    }
}
