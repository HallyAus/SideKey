//! Opt-in, Windows-wide shortcuts. Windows reports the selected virtual key,
//! not the keyboard model. No input hook or device configuration is involved.
use crate::model::{Binding, ACTIONS, CUSTOM, GESTURE};
use std::{
    io,
    sync::atomic::{AtomicUsize, Ordering},
};
use windows_sys::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::*};

pub const KEYS: &[(&str, u16)] = &[
    ("F1", VK_F1),
    ("F2", VK_F2),
    ("F3", VK_F3),
    ("F4", VK_F4),
    ("F5", VK_F5),
    ("F6", VK_F6),
    ("F7", VK_F7),
    ("F8", VK_F8),
    ("F9", VK_F9),
    ("F10", VK_F10),
    ("F11", VK_F11),
    ("F12", VK_F12),
    ("Previous track", VK_MEDIA_PREV_TRACK),
    ("Play / pause", VK_MEDIA_PLAY_PAUSE),
    ("Next track", VK_MEDIA_NEXT_TRACK),
    ("Mute", VK_VOLUME_MUTE),
    ("Volume down", VK_VOLUME_DOWN),
    ("Volume up", VK_VOLUME_UP),
];
pub type Keyboard = [Binding; 18];
const _: () = assert!(KEYS.len() == 18);

pub fn check(keys: &Keyboard) -> Result<(), String> {
    for (i, &b) in keys.iter().enumerate() {
        let (name, source) = KEYS[i];
        if b.action == GESTURE || !b.valid(3) {
            return Err(format!("{name} needs a keyboard action or System default."));
        }
        if b.action == 0 {
            continue;
        }
        if source == VK_F12 {
            return Err("Windows reserves F12 for debugging. Leave F12 on System default.".into());
        }
        let (modified, destination) = if b.action == CUSTOM {
            // HOTKEYF_EXT alone describes a key and is not a modifier.
            if b.hotkey & 0x0700 == 0 {
                return Err(format!(
                    "Choose Ctrl, Alt or Shift with the custom shortcut for {name}."
                ));
            }
            (true, b.hotkey & 0xff)
        } else {
            let (_, _, mods, key) = ACTIONS[b.action as usize];
            (mods != 0, key)
        };
        if source == destination {
            return Err(format!(
                "{name} cannot send itself. Choose System default to keep its original action."
            ));
        }
        // Bare media outputs can also trigger WM_HOTKEY. Reject chains as well
        // as cycles. A genuine modified chord does not match a bare hotkey.
        if !modified {
            if let Some(j) = KEYS
                .iter()
                .position(|&(_, key)| key == destination && key != 0)
            {
                if keys[j].action != 0 {
                    return Err(format!("{name} would trigger another assignment. Leave {} on System default or choose another action.",KEYS[j].0));
                }
            }
        }
    }
    Ok(())
}
pub fn valid(keys: &Keyboard) -> bool {
    check(keys).is_ok()
}

// Allocate a fresh contiguous set of application IDs below 0xc000. An old
// WM_HOTKEY queued just before a profile change must not run a new action.
fn next_base() -> usize {
    static GENERATION: AtomicUsize = AtomicUsize::new(0);
    0x1000 + (GENERATION.fetch_add(1, Ordering::Relaxed) % 2048) * KEYS.len()
}
type Entries = Vec<(usize, Binding)>;
fn acquire(
    keys: &Keyboard,
    base: usize,
    mut register: impl FnMut(i32, u16) -> io::Result<()>,
    mut rollback: impl FnMut(i32),
) -> Result<Entries, String> {
    let mut owned = Entries::new();
    for (i, &b) in keys.iter().enumerate().filter(|(_, b)| b.action != 0) {
        let (name, key) = KEYS[i];
        let id = base + i;
        if let Err(error) = register(id as i32, key) {
            for (id, _) in owned.into_iter().rev() {
                rollback(id as i32)
            }
            return Err(format!("Windows could not assign {name}. Another app or Windows may already use it.\n\n{error}"));
        }
        owned.push((id, b));
    }
    Ok(owned)
}
fn lookup(owned: &[(usize, Binding)], id: usize, held: impl FnOnce() -> bool) -> Option<Binding> {
    let (_, b) = owned.iter().find(|(registered, _)| *registered == id)?;
    // The user could have pressed a modifier since Windows queued the event.
    // Never clear or release a user's physically held keys.
    (!held()).then_some(*b)
}

pub struct Shortcuts {
    hwnd: HWND,
    owned: Entries,
}
impl Shortcuts {
    /// Call on the window thread. Drop the returned guard there before window teardown.
    pub fn start(keys: &Keyboard, hwnd: HWND) -> Result<Option<Self>, String> {
        check(keys)?;
        if keys.iter().all(|b| b.action == 0) {
            return Ok(None);
        }
        if hwnd.is_null() {
            return Err("Keyboard assignments need an active SideKey window.".into());
        }
        let owned = acquire(
            keys,
            next_base(),
            |id, key| {
                if unsafe { RegisterHotKey(hwnd, id, MOD_NOREPEAT, key as u32) } == 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            },
            |id| unsafe {
                UnregisterHotKey(hwnd, id);
            },
        )?;
        Ok(Some(Self { hwnd, owned }))
    }
    pub fn event(&self, id: usize) -> Option<Binding> {
        lookup(&self.owned, id, || {
            [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
                .into_iter()
                .any(|key| unsafe { GetAsyncKeyState(key as i32) < 0 })
        })
    }
}
impl Drop for Shortcuts {
    fn drop(&mut self) {
        for &(id, _) in self.owned.iter().rev() {
            unsafe {
                UnregisterHotKey(self.hwnd, id as i32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn media(vk: u16) -> Binding {
        Binding::preset(
            ACTIONS
                .iter()
                .position(|&(_, _, _, key)| key == vk)
                .unwrap() as u8,
        )
    }
    #[test]
    fn rows_defaults_and_invalid_actions() {
        let mut keys = Keyboard::default();
        assert!(valid(&keys));
        assert!(acquire(
            &keys,
            0,
            |_, _| panic!("default registered"),
            |_| panic!("unexpected rollback")
        )
        .unwrap()
        .is_empty());
        for (i, &(_, key)) in KEYS.iter().enumerate() {
            assert!(!KEYS[..i].iter().any(|&(_, k)| key == k));
            if i < 12 {
                assert_eq!(key, VK_F1 + i as u16);
            }
        }
        for b in [
            Binding::preset(GESTURE),
            Binding::preset(u8::MAX),
            Binding {
                action: CUSTOM,
                hotkey: VK_C,
            },
            Binding {
                action: CUSTOM,
                hotkey: 0x0800 | VK_MEDIA_PLAY_PAUSE,
            },
            Binding {
                action: CUSTOM,
                hotkey: 0x0200 | VK_F1,
            },
        ] {
            keys[0] = b;
            assert!(!valid(&keys));
        }
        keys[0] = Binding {
            action: CUSTOM,
            hotkey: 0x0600 | VK_K,
        };
        assert!(valid(&keys));
        keys[11] = Binding::preset(5);
        assert!(!valid(&keys));
    }
    #[test]
    fn media_outputs_never_retrigger_an_assignment() {
        let mut keys = Keyboard::default();
        keys[12] = media(VK_MEDIA_PREV_TRACK);
        assert!(!valid(&keys));
        keys[12] = media(VK_MEDIA_NEXT_TRACK);
        assert!(valid(&keys));
        keys[14] = media(VK_MEDIA_PREV_TRACK);
        assert!(!valid(&keys));
        keys[14] = media(VK_VOLUME_UP);
        assert!(!valid(&keys));
        keys[12] = Binding::default();
        assert!(valid(&keys));
    }
    #[test]
    fn partial_conflict_only_releases_our_successful_registrations() {
        let mut keys = Keyboard::default();
        keys[0] = Binding::preset(5);
        keys[4] = Binding::preset(6);
        keys[16] = Binding::preset(7);
        let mut attempted = vec![];
        let mut undone = vec![];
        let error = acquire(
            &keys,
            101,
            |id, key| {
                attempted.push((id, key));
                if key == VK_VOLUME_DOWN {
                    Err(io::Error::from_raw_os_error(1409))
                } else {
                    Ok(())
                }
            },
            |id| undone.push(id),
        )
        .unwrap_err();
        assert!(error.contains("Volume down"));
        assert_eq!(
            attempted,
            [(101, VK_F1), (105, VK_F5), (117, VK_VOLUME_DOWN)]
        );
        assert_eq!(undone, [105, 101]);
    }
    #[test]
    fn messages_are_scoped_to_live_ids_and_clear_modifiers() {
        let mut keys = Keyboard::default();
        keys[1] = Binding::preset(5);
        let base = next_base();
        let entries = acquire(
            &keys,
            base,
            |_, _| Ok(()),
            |_| panic!("unexpected rollback"),
        )
        .unwrap();
        assert_eq!(lookup(&entries, base + 1, || false), Some(keys[1]));
        assert_eq!(lookup(&entries, base + 1, || true), None);
        for other in [base, next_base() + 1, usize::MAX] {
            assert_eq!(lookup(&entries, other, || panic!("unrelated ID")), None);
        }
    }
}
