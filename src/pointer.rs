//! Current Windows user settings, shared by pointing devices. This module
//! does not configure sensor DPI, device firmware or a Logitech profile.
//! Windows parameter reference:
//! https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-systemparametersinfow
use std::{ffi::c_void, io, ptr::null_mut};
use windows_sys::Win32::{Foundation::SetLastError, UI::WindowsAndMessaging::*};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pointer {
    pub speed: u32,
    /// Zero disables line scrolling. u32::MAX requests an entire page.
    pub lines: u32,
    pub chars: u32,
    pub enhanced: bool,
}

// Keep the exact acceleration mode and both thresholds, including while
// rolling back. The public toggle alone cannot represent a legacy mode of 2.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Snapshot {
    speed: u32,
    lines: u32,
    chars: u32,
    mouse: [i32; 3],
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Setting {
    Speed(u32),
    Lines(u32),
    Chars(u32),
    Mouse([i32; 3]),
}
impl Setting {
    fn label(self) -> &'static str {
        match self {
            Self::Speed(_) => "pointer speed",
            Self::Lines(_) => "vertical scrolling",
            Self::Chars(_) => "horizontal scrolling",
            Self::Mouse(_) => "pointer precision",
        }
    }
}
impl Snapshot {
    fn view(self) -> Pointer {
        Pointer {
            speed: self.speed,
            lines: self.lines,
            chars: self.chars,
            enhanced: self.mouse[2] != 0,
        }
    }
    fn fields(self) -> [Setting; 4] {
        [
            Setting::Speed(self.speed),
            Setting::Lines(self.lines),
            Setting::Chars(self.chars),
            Setting::Mouse(self.mouse),
        ]
    }
    fn with(self, requested: Pointer) -> Result<Self, String> {
        if requested.speed != self.speed && !(1..=20).contains(&requested.speed) {
            return Err("Choose a pointer speed from 1 to 20.".into());
        }
        // Only constrain newly selected wheel values. Leave an existing
        // custom setting untouched when editing a different field.
        if requested.lines != self.lines && requested.lines > 100 && requested.lines != u32::MAX {
            return Err("Choose 0 to 100 vertical lines or one page.".into());
        }
        if requested.chars != self.chars && requested.chars > 100 {
            return Err("Choose 0 to 100 horizontal characters.".into());
        }
        let mut mouse = self.mouse;
        if requested.enhanced != self.view().enhanced {
            mouse[2] = i32::from(requested.enhanced);
        }
        Ok(Self {
            speed: requested.speed,
            lines: requested.lines,
            chars: requested.chars,
            mouse,
        })
    }
}

trait Settings {
    fn snapshot(&mut self) -> Result<Snapshot, String>;
    fn write(&mut self, setting: Setting) -> Result<(), String>;
}
struct Windows;

unsafe fn parameter(
    action: u32,
    number: u32,
    ptr: *mut c_void,
    flags: u32,
    label: &str,
) -> Result<(), String> {
    SetLastError(0);
    if SystemParametersInfoW(action, number, ptr, flags) != 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    let verb = if flags == 0 { "read" } else { "change" };
    if e.raw_os_error() == Some(0) {
        Err(format!("Windows could not {verb} {label}."))
    } else {
        Err(format!("Windows could not {verb} {label}. {e}"))
    }
}

impl Settings for Windows {
    fn snapshot(&mut self) -> Result<Snapshot, String> {
        fn number(action: u32, label: &str) -> Result<u32, String> {
            let mut value = 0u32;
            unsafe {
                parameter(action, 0, (&mut value as *mut u32).cast(), 0, label)?;
            }
            Ok(value)
        }
        let mut mouse = [0i32; 3];
        unsafe {
            parameter(
                SPI_GETMOUSE,
                0,
                mouse.as_mut_ptr().cast(),
                0,
                "pointer precision",
            )?;
        }
        Ok(Snapshot {
            speed: number(SPI_GETMOUSESPEED, "pointer speed")?,
            lines: number(SPI_GETWHEELSCROLLLINES, "vertical scrolling")?,
            chars: number(SPI_GETWHEELSCROLLCHARS, "horizontal scrolling")?,
            mouse,
        })
    }
    fn write(&mut self, setting: Setting) -> Result<(), String> {
        let flags = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
        let label = setting.label();
        unsafe {
            match setting {
                // SPI_SETMOUSESPEED specifies the integer itself in pvParam.
                Setting::Speed(value) => parameter(
                    SPI_SETMOUSESPEED,
                    0,
                    value as usize as *mut c_void,
                    flags,
                    label,
                ),
                Setting::Lines(value) => {
                    parameter(SPI_SETWHEELSCROLLLINES, value, null_mut(), flags, label)
                }
                Setting::Chars(value) => {
                    parameter(SPI_SETWHEELSCROLLCHARS, value, null_mut(), flags, label)
                }
                Setting::Mouse(mut data) => {
                    parameter(SPI_SETMOUSE, 0, data.as_mut_ptr().cast(), flags, label)
                }
            }
        }
    }
}

const CHANGED: &str =
    "Windows pointer settings changed. Refresh and review them before applying again.";
fn apply(settings: &mut impl Settings, original: Pointer, updated: Pointer) -> Result<(), String> {
    let snapshot = settings.snapshot()?;
    if snapshot.view() != original {
        return Err(CHANGED.into());
    }
    let initial = snapshot.fields();
    let target = snapshot.with(updated)?.fields();
    let mut expected = initial;
    let mut attempted = [false; 4];
    let result = (|| -> Result<(), String> {
        for i in 0..target.len() {
            if initial[i] == target[i] {
                continue;
            }
            // Windows offers no multi-setting transaction. Recheck both
            // thresholds and all visible fields on each side of every write.
            if settings.snapshot()?.fields() != expected {
                return Err(CHANGED.into());
            }
            attempted[i] = true;
            settings.write(target[i])?;
            expected[i] = target[i];
            if settings.snapshot()?.fields() != expected {
                return Err(format!(
                    "Windows could not confirm {}. Refresh the settings.",
                    target[i].label()
                ));
            }
        }
        Ok(())
    })();
    let Err(error) = result else { return Ok(()) };
    let mut unresolved = Vec::new();
    for i in (0..initial.len()).rev() {
        if !attempted[i] {
            continue;
        }
        // A failed setter may still have applied the value. Only undo our
        // exact attempted value, never an intervening change from elsewhere.
        let restored = (|| -> Result<bool, String> {
            let current = settings.snapshot()?.fields()[i];
            if current == initial[i] {
                return Ok(true);
            }
            if current != target[i] {
                return Ok(false);
            }
            settings.write(initial[i])?;
            Ok(settings.snapshot()?.fields()[i] == initial[i])
        })();
        if !matches!(restored, Ok(true)) {
            unresolved.push(initial[i].label())
        }
    }
    if unresolved.is_empty() {
        Err(error)
    } else {
        Err(format!(
            "{error}\n\nCheck {} in Windows Settings. The previous values could not be confirmed.",
            unresolved.join(", ")
        ))
    }
}

pub fn read() -> Result<Pointer, String> {
    Windows.snapshot().map(Snapshot::view)
}

/// Call only for an explicit Apply operation with the previously read snapshot.
/// On any error reload the live values before displaying the next edit.
pub fn set_if_unchanged(original: Pointer, updated: Pointer) -> Result<(), String> {
    apply(&mut Windows, original, updated)
}

#[cfg(test)]
mod tests {
    use super::*;
    const OLD: Snapshot = Snapshot {
        speed: 10,
        lines: 3,
        chars: 3,
        mouse: [7, 13, 2],
    };
    struct Fake {
        state: Snapshot,
        writes: Vec<Setting>,
        after: fn(&mut Snapshot, usize) -> Result<(), String>,
    }
    impl Default for Fake {
        fn default() -> Self {
            Self {
                state: OLD,
                writes: vec![],
                after: |_, _| Ok(()),
            }
        }
    }
    impl Settings for Fake {
        fn snapshot(&mut self) -> Result<Snapshot, String> {
            Ok(self.state)
        }
        fn write(&mut self, setting: Setting) -> Result<(), String> {
            self.writes.push(setting);
            match setting {
                Setting::Speed(v) => self.state.speed = v,
                Setting::Lines(v) => self.state.lines = v,
                Setting::Chars(v) => self.state.chars = v,
                Setting::Mouse(v) => self.state.mouse = v,
            }
            (self.after)(&mut self.state, self.writes.len())
        }
    }
    #[test]
    fn stale_invalid_and_noop_make_no_writes() {
        let mut f = Fake::default();
        let old = OLD.view();
        apply(&mut f, old, old).unwrap();
        for invalid in [
            Pointer { speed: 0, ..old },
            Pointer { speed: 21, ..old },
            Pointer { lines: 101, ..old },
            Pointer {
                chars: u32::MAX,
                ..old
            },
        ] {
            assert!(apply(&mut f, old, invalid).is_err());
        }
        f.state.lines = 4;
        assert!(apply(&mut f, old, Pointer { speed: 12, ..old }).is_err());
        assert!(f.writes.is_empty());
    }
    #[test]
    fn changed_fields_only_and_exact_thresholds() {
        let mut f = Fake::default();
        f.state.chars = 250;
        let old = f.state.view();
        let new = Pointer {
            speed: 20,
            lines: u32::MAX,
            ..old
        };
        apply(&mut f, old, new).unwrap();
        assert_eq!(f.writes, [Setting::Speed(20), Setting::Lines(u32::MAX)]);
        assert_eq!(f.state.mouse, [7, 13, 2]);
        let off = Pointer {
            enhanced: false,
            lines: 0,
            chars: 0,
            ..new
        };
        apply(&mut f, new, off).unwrap();
        assert_eq!(f.state.mouse, [7, 13, 0]);
        apply(
            &mut f,
            off,
            Pointer {
                enhanced: true,
                ..off
            },
        )
        .unwrap();
        assert_eq!(f.state.mouse, [7, 13, 1]);
    }
    #[test]
    fn partial_failure_reverses_only_attempted_fields() {
        let mut f = Fake {
            after: |_, n| {
                if n == 3 {
                    Err("precision failed".into())
                } else {
                    Ok(())
                }
            },
            ..Default::default()
        };
        let old = OLD.view();
        let new = Pointer {
            speed: 11,
            chars: 6,
            enhanced: false,
            ..old
        };
        assert_eq!(apply(&mut f, old, new).unwrap_err(), "precision failed");
        assert_eq!(f.state, OLD);
        assert_eq!(
            f.writes,
            [
                Setting::Speed(11),
                Setting::Chars(6),
                Setting::Mouse([7, 13, 0]),
                Setting::Mouse([7, 13, 2]),
                Setting::Chars(3),
                Setting::Speed(10)
            ]
        );
    }
    #[test]
    fn concurrent_edits_are_never_undone() {
        let mut f = Fake {
            after: |s, n| {
                if n == 2 {
                    s.speed = 15;
                    s.mouse[0] = 12
                }
                Ok(())
            },
            ..Default::default()
        };
        let old = OLD.view();
        let new = Pointer {
            speed: 11,
            lines: 5,
            enhanced: false,
            ..old
        };
        let err = apply(&mut f, old, new).unwrap_err();
        assert!(err.contains("pointer speed"));
        assert_eq!(
            f.writes,
            [Setting::Speed(11), Setting::Lines(5), Setting::Lines(3)]
        );
        assert_eq!(
            f.state,
            Snapshot {
                speed: 15,
                mouse: [12, 13, 2],
                ..OLD
            }
        );
    }
}
