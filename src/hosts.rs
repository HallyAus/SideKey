// HOSTS_INFO, CHANGE_HOST, DEVICE_FW_VERSION. Query only slot pairing flags.
// We intentionally don't read, change or broadcast host names.
use crate::battery;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paired {
    pub count: u8,
    pub current: Option<u8>,
    pub paired: [bool; 3],
    pub firmware: Option<String>,
}
impl Paired {
    pub fn can_switch(&self, index: u8) -> bool {
        self.current.is_some()
            && index < self.count
            && self.current != Some(index)
            && self.paired.get(index as usize) == Some(&true)
    }
}
fn channels(
    first: Result<[u8; 16], String>,
    get: &mut impl FnMut(u16, u8, &[u8]) -> Result<[u8; 16], String>,
) -> Paired {
    let mut out = Paired::default();
    if let Ok([n, cur, ..]) = first {
        if (1..=3).contains(&n) && cur < n {
            out.count = n;
            out.current = Some(cur);
            out.paired[cur as usize] = true;
            if let Ok([_, _, total, active, ..]) = get(0x1815, 0, &[]) {
                if total == n && active == cur {
                    for slot in 0..n {
                        if slot != cur {
                            if let Ok([reported, 1, ..]) = get(0x1815, 1, &[slot]) {
                                out.paired[slot as usize] = reported == slot;
                            }
                        }
                    }
                }
            }
        }
    }

    out
}
fn inspect(mut get: impl FnMut(u16, u8, &[u8]) -> Result<[u8; 16], String>) -> Paired {
    let first = get(0x1814, 0, &[]);
    let wake_miss = first.is_err();
    let mut out = channels(first, &mut get);
    if let Ok([count, ..]) = get(3, 0, &[]) {
        for layer in 0..count.min(5) {
            let Ok(info) = get(3, 1, &[layer]) else { break };
            if info[0] & 0xf == 0 && info[1..4].iter().all(|b| b.is_ascii_alphanumeric()) {
                let model = String::from_utf8_lossy(&info[1..4]);
                let build = u16::from_be_bytes([info[6], info[7]]);
                out.firmware = Some(format!(
                    "{model} {:02X}.{:02X}.B{build:04X}",
                    info[4], info[5]
                ));
                break;
            }
        }
    }
    // A sleeping keyboard sometimes answers the firmware GET but misses
    // its first CHANGE_HOST query. Retry only that failed read and rebuild
    // the channel list from a fresh pair of consistent responses.
    if wake_miss && out.firmware.is_some() {
        let firmware = out.firmware.take();
        out = channels(get(0x1814, 0, &[]), &mut get);
        out.firmware = firmware;
    }
    out
}
pub fn both() -> [Paired; 2] {
    battery::read_pair(|s| inspect(|f, n, p| s.get(f, n, p)))
}
pub fn switch(device: usize, seen: &Paired, new: u8) -> Result<(), String> {
    if !seen.can_switch(new) {
        return Err("Select another paired channel.".into());
    }
    let old = seen.current.ok_or("Channel unavailable.")?;
    battery::with_device(device, move |s| s.switch_host(old, new))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn bytes(b: &[u8]) -> Result<[u8; 16], String> {
        let mut data = [0; 16];
        data[..b.len()].copy_from_slice(b);
        Ok(data)
    }
    #[test]
    fn wake_miss_and_firmware_recovery() {
        let mut first = true;
        let p = inspect(|f, n, p| match (f, n, p) {
            (0x1814, 0, []) if first => {
                first = false;
                Err("asleep".into())
            }
            (0x1814, 0, []) => bytes(&[2, 0]),
            (3, 0, []) => bytes(&[1]),
            (3, 1, [0]) => bytes(&[0, b'R', b'B', b'K', 0x81, 1, 0, 0x15]),
            (0x1815, 0, []) => bytes(&[1, 0, 2, 0]),
            (0x1815, 1, [1]) => bytes(&[1, 1]),
            _ => panic!("unexpected request"),
        });
        assert_eq!(p.current, Some(0));
        assert!(p.can_switch(1));
        assert!(!p.can_switch(2));
        assert_eq!(p.firmware.as_deref(), Some("RBK 81.01.B0015"));
    }
    #[test]
    fn channels_and_firmware() {
        let p = inspect(|f, n, p| match (f, n, p) {
            (0x1814, 0, []) => bytes(&[3, 0]),
            (0x1815, 0, []) => bytes(&[1, 0, 3, 0]),
            (0x1815, 1, [1]) => bytes(&[1, 1]),
            (0x1815, 1, [2]) => bytes(&[2, 0]),
            (3, 0, []) => bytes(&[2]),
            (3, 1, [0]) => bytes(&[1]),
            (3, 1, [1]) => bytes(&[0, b'R', b'B', b'M', 0x14, 0x11, 0x01, 0x17]),
            _ => panic!("unexpected request"),
        });
        assert_eq!(p.firmware.as_deref(), Some("RBM 14.11.B0117"));
        for i in 0..=255 {
            assert_eq!(p.can_switch(i), i == 1)
        }
    }
    #[test]
    fn inconsistent_or_missing_information_disables_switches() {
        for other in [[3, 3], [3, 1], [7, 3]] {
            let p = inspect(|f, _, _| match f {
                0x1814 => bytes(&other),
                0x1815 => bytes(&[1, 0, 3, 0]),
                _ => Err("asleep".into()),
            });
            for i in 0..4 {
                assert!(!p.can_switch(i))
            }
        }
    }
    #[test]
    #[ignore = "read-only hardware test"]
    fn inventory() {
        for (d, p) in both().iter().enumerate() {
            println!("Channel and firmware {d} {p:?}");
            assert!(p.current.is_some() || p.firmware.is_some())
        }
    }
}
