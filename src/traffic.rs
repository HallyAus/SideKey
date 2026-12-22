//! On-demand Windows data-usage counters for SideKey.exe. No packet capture,
//! application lists, network identifiers, sockets or history files.
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::{
    Foundation::DateTime,
    Networking::Connectivity::{NetworkInformation, NetworkUsageStates, TriStates},
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Usage {
    #[default]
    Unavailable,
    /// Every profile was readable, but Windows had no matching row.
    NoRecord,
    Recorded {
        sent: u64,
        received: u64,
    },
}

/// Call on the existing worker, never on the UI thread. An incomplete profile
/// set cannot establish a total, including when the available rows total zero.
pub fn read() -> Usage {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: only constructed following a successful RoInitialize
            // on this thread. All WinRT objects have already been dropped.
            unsafe { RoUninitialize() }
        }
    }
    // SAFETY: the calling worker uses MTA. A conflicting apartment fails here.
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
        return Usage::Unavailable;
    }
    let _apartment = Apartment;
    query().unwrap_or_default()
}

// A rolling 30-day window ending at the last complete half hour. Use UTC for
// every profile so that moving across time zones or DST cannot change the span.
fn window(now: SystemTime) -> Option<(DateTime, DateTime)> {
    const HALF_HOUR: u64 = 30 * 60;
    const SPAN: i64 = 30 * 86_400;
    const EPOCH: i64 = 11_644_473_600; // Seconds from 1601 to 1970.
    let seconds = now.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let end = i64::try_from(seconds - seconds % HALF_HOUR).ok()?;
    let stamp = |t: i64| {
        Some(DateTime {
            UniversalTime: t.checked_add(EPOCH)?.checked_mul(10_000_000)?,
        })
    };
    Some((stamp(end.checked_sub(SPAN)?)?, stamp(end)?))
}

fn sidekey(id: &str) -> bool {
    id.rsplit(['\\', '/'])
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("SideKey.exe"))
}

impl Usage {
    fn add(self, sent: u64, received: u64) -> Option<Self> {
        match self {
            Self::Recorded {
                sent: tx,
                received: rx,
            } => Some(Self::Recorded {
                sent: tx.checked_add(sent)?,
                received: rx.checked_add(received)?,
            }),
            Self::NoRecord => Some(Self::Recorded { sent, received }),
            Self::Unavailable => None,
        }
    }
}

fn query() -> Option<Usage> {
    let (start, end) = window(SystemTime::now())?;
    let states = NetworkUsageStates {
        Roaming: TriStates::DoNotCare,
        Shared: TriStates::DoNotCare,
    };
    let deadline = Instant::now() + Duration::from_secs(8);
    let profiles = NetworkInformation::GetConnectionProfiles().ok()?;
    let count = profiles.Size().ok()?;
    if count == 0 {
        return None;
    }

    // Indexed access propagates errors that the WinRT iterator would treat as
    // end-of-list. Never present a partial total as a successful measurement.
    let mut total = Usage::NoRecord;
    for i in 0..count {
        if Instant::now() >= deadline {
            return None;
        }
        let profile = profiles.GetAt(i).ok()?;
        let op = profile
            .GetAttributedNetworkUsageAsync(start, end, states)
            .ok()?;
        // AsyncStatus::Started is 0. Bound the wait across all profiles and
        // let GetResults propagate cancellation and Windows reporting errors.
        while op.Status().ok()?.0 == 0 {
            if Instant::now() >= deadline {
                let _ = op.Cancel();
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let rows = op.GetResults().ok()?;
        for j in 0..rows.Size().ok()? {
            let row = rows.GetAt(j).ok()?;
            let id = row.AttributionId().ok()?;
            // A friendly display name must never override a different path.
            let matches = if id.is_empty() {
                sidekey(&row.AttributionName().ok()?.to_string_lossy())
            } else {
                sidekey(&id.to_string_lossy())
            };
            if matches {
                total = total.add(row.BytesSent().ok()?, row.BytesReceived().ok()?)?;
            }
        }
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_executable_names() {
        for name in [
            "SideKey.exe",
            r"C:\Tools\SideKey\SIDEKEY.EXE",
            r"\Device\HarddiskVolume3\apps\sidekey.exe",
            "D:/portable/SideKey.exe",
        ] {
            assert!(sidekey(name));
        }
        for name in [
            "",
            "SideKey",
            "OtherSideKey.exe",
            "sidekey.exe.old",
            "SideKey.exe --tray",
            r"C:\SideKey.exe\other.exe",
            "SideKey_agent.exe",
        ] {
            assert!(!sidekey(name));
        }
    }

    #[test]
    fn aggregate_profiles_without_confusing_absence_with_zero() {
        let first = Usage::NoRecord.add(0, 0).unwrap();
        assert_ne!(Usage::NoRecord, first);
        assert_ne!(Usage::Unavailable, first);
        assert_eq!(
            first.add(15, 23).unwrap().add(30, 11),
            Some(Usage::Recorded {
                sent: 45,
                received: 34
            })
        );
        assert_eq!(Usage::Unavailable.add(1, 1), None);
        assert_eq!(first.add(u64::MAX, 2).unwrap().add(1, 0), None);
        assert_eq!(first.add(0, u64::MAX).unwrap().add(0, 1), None);
    }

    #[test]
    fn dates_are_winrt_ticks_over_exactly_thirty_days() {
        let now = UNIX_EPOCH + Duration::from_secs(30 * 86_400 + 1_799);
        let (start, end) = window(now).unwrap();
        assert_eq!(start.UniversalTime, 116_444_736_000_000_000);
        assert_eq!(end.UniversalTime - start.UniversalTime, 25_920_000_000_000);
        assert_eq!(window(UNIX_EPOCH - Duration::from_secs(1)), None);
    }
}
