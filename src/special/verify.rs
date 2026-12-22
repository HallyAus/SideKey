//! Ignored hardware check. Ordinary tests, the app, and wildcard --ignored
//! runs cannot enter the live path. No settings file, UI or action dispatcher.

use super::{battery, check_owner, events, Assignments, Binding, Buttons, Lease, Special, KEY_IDS};
use crate::model::{GESTURE, TASKVIEW};
use std::{
    env,
    panic::{catch_unwind, AssertUnwindSafe},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
type Report = [u8; 6];
const FEATURE: u16 = 0x1b04;
const THUMB: u16 = 0x00c3;
const TOP: u16 = 0x00c4;
const BACKLIGHT: u16 = 0x00e2;
const CHANGED: &str = "Another assignment appeared. No further write will be attempted.";

fn selection() -> Result<(Special, bool)> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    for required in [
        "special::verify::temporary_reporting_and_restore",
        "--exact",
        "--ignored",
        "--test-threads=1",
        "--nocapture",
    ] {
        if !args.iter().any(|arg| arg == required) {
            return Err(format!("Hardware test requires {required}."));
        }
    }
    let mut cfg = Special::default();
    let target = env::var("SIDEKEY_VERIFY_BUTTONS").unwrap_or_default();
    match target.as_str() {
        "thumb" | "thumb+backlight" => cfg.thumb = Binding::preset(GESTURE),
        "top" | "top+backlight" => cfg.top = Binding::preset(TASKVIEW),
        "backlight" => {}
        _ => return Err("Select thumb, top, backlight, thumb+backlight or top+backlight.".into()),
    }
    if target.ends_with("backlight") {
        let index = KEY_IDS
            .iter()
            .position(|&id| id == BACKLIGHT)
            .ok_or("Missing backlight key.")?;
        cfg.keys[index] = Binding::preset(TASKVIEW);
    }
    let press = match env::var("SIDEKEY_VERIFY_PRESS").as_deref() {
        Err(env::VarError::NotPresent) => false,
        Ok("single-press") => true,
        _ => return Err("Unexpected press-test permission.".into()),
    };
    Ok((cfg, press))
}

struct Control {
    lease: Lease,
    name: &'static str,
    cid: u16,
    flags: u8,
}

impl Control {
    fn prepare(assignment: Assignments) -> Result<Self> {
        // Reuse the complete production capability, position, remap and
        // reporting checks. Lease::enable stays disabled in every test.
        let lease = Lease::prepare(assignment)?;
        let (name, cid, flags) = match lease.device() {
            0 if lease.binding(THUMB).is_some() => ("thumb paddle", THUMB, 0x11),
            0 if lease.binding(TOP).is_some() => ("wheel mode", TOP, 1),
            1 if lease.binding(BACKLIGHT).is_some() => ("backlight down", BACKLIGHT, 1),
            _ => return Err("Unexpected special control.".into()),
        };
        Ok(Self {
            lease,
            name,
            cid,
            flags,
        })
    }

    fn read(&self, session: &mut battery::Session<'_>) -> Result<Report> {
        let mut header = [0; 20];
        header[..3].copy_from_slice(&[0x11, session.slot(), session.feature_index(FEATURE)?]);
        if !self.lease.address().matches(&header) {
            return Err("Receiver slot or feature changed.".into());
        }
        let id = self.cid.to_be_bytes();
        let data = session.get(FEATURE, 2, &id)?;
        if data[..2] != id {
            return Err("Unexpected control in reporting reply.".into());
        }
        Ok(data[..6].try_into().unwrap())
    }

    fn press(&self) -> Result<()> {
        // Only the vendor event for this slot, feature and single control
        // reaches the production decoder. Its return value stays in memory.
        let mut stream = battery::open_notifications()?;
        let mut decoder = events::Buttons::default();
        let mut held = false;
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut checked = Instant::now();
        println!("Press and release {} once within 12 seconds.", self.name);
        while Instant::now() < deadline {
            if checked.elapsed() >= Duration::from_millis(350) {
                check_owner()?;
                checked = Instant::now();
            }
            let Some(frame) = stream.read(Duration::from_millis(100))? else {
                continue;
            };
            if !self.lease.address().matches(&frame) || frame[3] != 0 {
                continue;
            }
            if frame[6..12] != [0; 6] {
                return Err("Ambiguous special-button press.".into());
            }
            let down = frame[4..6] == self.cid.to_be_bytes();
            if !down && frame[4..6] != [0; 2] {
                return Err("Unexpected diverted control.".into());
            }
            if !down && !held {
                continue;
            }
            // A marker for the decoder's focus check. Never an actual HWND.
            let output = decoder.process(&self.lease, frame, Buttons::default(), 1, Instant::now());
            if !down {
                return if output == Some((Binding::preset(TASKVIEW), 1)) {
                    Ok(())
                } else {
                    Err("The press and release did not route correctly.".into())
                };
            }
            held = true;
        }
        Err("No matching physical press and release before timeout.".into())
    }

    fn restore(
        &self,
        session: &mut battery::Session<'_>,
        before: Report,
        enabled: Report,
    ) -> Result<Report> {
        session.reserve_restore_time();
        let current = self.read(session)?;
        if current == before {
            return Ok(current);
        }
        if current != enabled {
            return Err(CHANGED.into());
        }
        // Even a missing acknowledgement can mean that the device applied
        // the change. A new GET is the authority on restoration.
        let ack = session.temporary_reporting(self.cid, current, self.flags << 1);
        let after = self.read(session)?;
        if after != before && after != enabled {
            return Err(CHANGED.into());
        }
        if after != before {
            return Err(ack
                .err()
                .unwrap_or_else(|| "Original state not restored.".into()));
        }
        Ok(after)
    }

    fn verify(&self, press: bool) -> Result<()> {
        let device = self.lease.device();
        let mut recovery = None;
        let mut observed = None;
        let result = battery::with_device(device, |session| {
            let before = self.read(session)?;
            if let Some(expected) = self.lease.existing_stream(self.cid) {
                if before != expected || !press {
                    return Err("Existing gesture stream requires a physical press and an unchanged report.".into());
                }
                check_owner()?;
                let outcome = self.press();
                session.reserve_restore_time();
                let after = self.read(session)?;
                if after != before {
                    return Err(CHANGED.into());
                }
                println!("{} CID {:04x} read-only mapping, original GET {:02x?}, final GET {:02x?}. No device writes.",self.name,self.cid,before,after);
                outcome?;
                return check_owner();
            }
            if before[2] != 0
                || before[5] != 0
                || (before[3..5] != [0, 0] && before[3..5] != self.cid.to_be_bytes())
            {
                return Err("Control is no longer neutral. No change made.".into());
            }
            let mut enabled = before;
            enabled[2] = self.flags;
            session.reserve_restore_time();
            check_owner()?;
            recovery = Some((before, enabled));
            // Keep the transport mutex unpoisoned even if the optional
            // listener or console panics, then recover before propagating.
            let trial = catch_unwind(AssertUnwindSafe(|| {
                let mask = self.flags | (self.flags << 1);
                let ack = session.temporary_reporting(self.cid, before, mask);
                if let Err(error) = &ack {
                    if !battery::Session::reporting_may_have_changed(error) {
                        // The transport refused before the setter. Never
                        // roll back an assignment made by somebody else.
                        recovery = None;
                        return Err(error.clone());
                    }
                }
                observed = Some(self.read(session)?);
                ack?;
                if observed != Some(enabled) {
                    return Err("Temporary reporting did not match the requested flags.".to_owned());
                }
                check_owner()?;
                if press {
                    self.press()?;
                }
                check_owner()
            }))
            .unwrap_or_else(|_| Err("Hardware check interrupted.".into()));
            if recovery.is_some() {
                match self.restore(session, before, enabled) {
                    Ok(after) => {
                        recovery = None;
                        self.evidence(before, observed, after);
                    }
                    Err(e) if e == CHANGED => {
                        recovery = None;
                        return Err(e);
                    }
                    Err(_) => {}
                }
            }
            trial
        });
        // A timed-out session, lost acknowledgement or transient disconnect
        // gets a fresh device identification and exact-state check. Never
        // retry the activation or reset a different reporting state.
        if let Some((before, enabled)) = recovery {
            let after =
                battery::with_device(device, |session| self.restore(session, before, enabled))
                    .map_err(|e| {
                        format!("{} recovery unverified. Check the device. {e}", self.name)
                    })?;
            self.evidence(before, observed, after);
        }
        result?;
        check_owner()?;
        if press {
            println!(
                "{} physical press and release decoded. No action delivered.",
                self.name
            );
        }
        Ok(())
    }

    fn evidence(&self, before: Report, observed: Option<Report>, after: Report) {
        println!(
            "{} CID {:04x} original GET {:02x?}, trial GET {:02x?}, restored GET {:02x?}",
            self.name, self.cid, before, observed, after
        );
    }
}

#[test]
#[ignore = "Explicit hardware test. Temporarily divert selected special buttons, then restore."]
fn temporary_reporting_and_restore() -> Result<()> {
    let (cfg, press) = selection()?;
    check_owner()?;
    let controls = Assignments::requested(&cfg)
        .map(Control::prepare)
        .collect::<Result<Vec<_>>>()?;
    if controls.is_empty()
        || (controls.len() == 2
            && controls[0].lease.address().slot == controls[1].lease.address().slot)
    {
        return Err("Missing or ambiguous Bolt target.".into());
    }
    for control in controls {
        check_owner()?;
        control.verify(press)?;
    }
    Ok(())
}
