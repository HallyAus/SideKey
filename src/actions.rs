//! Actions Ring and Smart Actions. The model stores data, never executable
//! commands. Only terminal bindings are handed to the existing input engine.
use crate::model::{Binding, ACTIONS, CUSTOM, GESTURE, RING, SPOTLIGHT as SPOT};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
mod edit;
mod live;
mod paint;

pub use edit::configure;
pub use live::{cancel, trigger};

const FIRST: u8 = RING + 1;
const LAST: u8 = FIRST + 5;
const MAGNIFY: u8 = SPOT + 2;
const TEXT: u8 = 254; // UI-only selector. Serialized text steps have no command binding.
const MAX_TEXT: usize = 256;
const COUNT: usize = 8;
const MAX_WAIT: u16 = 5000;
const MAX_TOTAL: u32 = 15000;
const MAX_NAME: usize = 24;
const CAPTIONS: [&str; COUNT] = [
    "Top",
    "Top right",
    "Right",
    "Bottom right",
    "Bottom",
    "Bottom left",
    "Left",
    "Top left",
];

#[derive(Serialize, Deserialize, Clone, Debug, Default, Eq, PartialEq)]
struct Step {
    binding: Binding,
    wait: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}
fn printable(text: &str) -> bool {
    !text.is_empty()
        && text.encode_utf16().count() <= MAX_TEXT
        && !text
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}
impl Step {
    fn action(&self) -> u8 {
        if self.text.is_some() {
            TEXT
        } else {
            self.binding.action
        }
    }
    fn runnable(&self) -> bool {
        match &self.text {
            Some(text) => self.binding == Binding::default() && printable(text),
            None => terminal(self.binding),
        }
    }
    fn title(&self, actions: &Actions) -> String {
        if self.text.is_some() {
            "Insert text".into()
        } else {
            actions.title(self.binding)
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, Eq, PartialEq)]
struct Routine {
    name: String,
    steps: [Step; COUNT],
}

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq)]
pub struct Actions {
    ring: [Binding; COUNT],
    routines: [Routine; 6],
}

impl Default for Actions {
    fn default() -> Self {
        Self {
            // No shortcut activates the ring until assigned by the user.
            ring: [5, 6, 8, 9, 21, 11, 12, 10].map(Binding::preset),
            routines: Default::default(),
        }
    }
}

impl crate::model::Config {
    // Precision hold is a local preference. Report a conflict in Studio
    // before saving without making an existing profile unreadable.
    pub fn precision_source(&self) -> Option<String> {
        if !self.precision {
            return None;
        }
        for p in &self.profiles {
            if p.exe.is_some() && p.ring.is_none() {
                continue;
            }
            let ring = p.ring.as_ref().unwrap_or(&self.actions.ring);
            if let Some(i) = ring.iter().position(|b| b.precision_shortcut()) {
                return Some(format!("{} • Actions Ring • {}", p.name(), CAPTIONS[i]));
            }
        }
        for (i, r) in self.actions.routines.iter().enumerate() {
            if let Some(n) = r.steps.iter().position(|s| s.binding.precision_shortcut()) {
                return Some(format!("{} • Step {}", self.actions.name(i), n + 1));
            }
        }
        None
    }
    pub fn rings_valid(&self) -> bool {
        self.profiles.iter().enumerate().all(|(i, profile)| {
            profile.ring.is_none_or(|buttons| {
                if i == 0 {
                    return false;
                }
                let mut actions = self.actions.clone();
                actions.ring = buttons;
                actions.compatible(profile.keys.as_ref().unwrap_or(&self.keyboard))
            })
        })
    }
}
impl Actions {
    pub fn scoped(&self, p: &crate::model::Profile) -> Self {
        let mut cfg = self.clone();
        cfg.ring = p.ring.unwrap_or(self.ring);
        cfg
    }
    pub fn apply_editor(&mut self, p: &mut crate::model::Profile, mut next: Self) {
        if p.exe.is_some() {
            if next.ring != p.ring.unwrap_or(self.ring) {
                p.ring = Some(next.ring);
            }
            next.ring = self.ring;
        }
        *self = next;
    }
}

fn terminal(b: Binding) -> bool {
    match b.action {
        0 | GESTURE | RING..=MAGNIFY => false,
        // Only command chords. A naked letter or Shift+letter can type text.
        CUSTOM => b.valid(3) && b.hotkey & 0x0600 != 0,
        _ => b.valid(3) && ACTIONS.get(b.action as usize).is_some_and(|a| a.3 != 0),
    }
}
fn routine_index(id: u8) -> Option<usize> {
    (FIRST..=LAST)
        .contains(&id)
        .then(|| usize::from(id - FIRST))
}
impl Actions {
    fn issue(&self) -> Option<String> {
        for (slot, b) in self.ring.iter().copied().enumerate() {
            if b == Binding::default()
                || terminal(b)
                || matches!(b.action, FIRST..=MAGNIFY) && b.hotkey == 0
            {
                continue;
            }
            return Some(format!(
                "Ring • {} needs an action or a Ctrl or Alt shortcut.",
                CAPTIONS[slot]
            ));
        }
        for (i, r) in self.routines.iter().enumerate() {
            if r.name.encode_utf16().count() > MAX_NAME || r.name.chars().any(char::is_control) {
                return Some(format!("Shorten the name of Smart Action {}.", i + 1));
            }
            let mut delay = 0u32;
            for (n, s) in r.steps.iter().enumerate() {
                if *s == Step::default() {
                    continue;
                }
                if s.text.is_some() && !s.runnable() {
                    return Some(format!(
                        "Smart Action {} • Step {} needs 1 to 256 characters on one line.",
                        i + 1,
                        n + 1
                    ));
                }
                if !s.runnable() {
                    return Some(format!(
                        "Smart Action {} • Step {} needs an action or a Ctrl or Alt shortcut.",
                        i + 1,
                        n + 1
                    ));
                }
                if s.wait > MAX_WAIT {
                    return Some(format!(
                        "Smart Action {} • Step {} needs a delay of 0 to 5,000 ms.",
                        i + 1,
                        n + 1
                    ));
                }
                delay += s.wait as u32;
            }
            if delay > MAX_TOTAL {
                return Some(format!(
                    "Limit the total wait in Smart Action {} to 15 seconds.",
                    i + 1
                ));
            }
        }
        None
    }
    pub fn valid(&self) -> bool {
        self.issue().is_none()
    }
    // Media outputs have no modifiers and may match bare global registrations.
    // Reject even indirect chains via a routine assigned to a keyboard key.
    pub fn compatible(&self, keyboard: &crate::keyboard::Keyboard) -> bool {
        self.valid()
            && self
                .ring
                .iter()
                .copied()
                .chain(
                    self.routines
                        .iter()
                        .flat_map(|r| r.steps.iter().map(|s| s.binding)),
                )
                .filter(|b| terminal(*b) && b.action != CUSTOM)
                .all(|b| {
                    let (_, _, mods, vk) = ACTIONS[b.action as usize];
                    mods != 0
                        || !crate::keyboard::KEYS
                            .iter()
                            .zip(keyboard)
                            .any(|((_, key), mapped)| *key == vk && mapped.action != 0)
                })
    }
    fn name(&self, i: usize) -> String {
        let name = self.routines[i].name.trim();
        if name.is_empty() {
            format!("Smart Action {}", i + 1)
        } else {
            name.into()
        }
    }
    pub fn title(&self, b: Binding) -> String {
        if let Some(i) = routine_index(b.action) {
            return self.name(i);
        }
        if b.action == 0 {
            return "Unassigned".into();
        }
        if b.action == CUSTOM && b.valid(3) {
            return chord_label(b);
        }
        ACTIONS
            .get(b.action as usize)
            .map(|a| a.0)
            .unwrap_or("Unknown")
            .into()
    }
    fn plan(&self, b: Binding) -> Vec<Step> {
        if let Some(i) = routine_index(b.action) {
            self.routines[i]
                .steps
                .iter()
                .filter(|s| s.runnable())
                .cloned()
                .collect()
        } else if terminal(b) {
            vec![Step {
                binding: b,
                wait: 0,
                text: None,
            }]
        } else {
            vec![]
        }
    }
}
fn chord_label(b: Binding) -> String {
    let mut parts = Vec::new();
    for (flag, word) in [(0x0200, "Ctrl"), (0x0400, "Alt"), (0x0100, "Shift")] {
        if b.hotkey & flag != 0 {
            parts.push(word.to_string())
        }
    }
    let vk = b.hotkey & 255;
    let name = match vk {
        VK_A..=VK_Z | VK_0..=VK_9 => (vk as u8 as char).to_string(),
        VK_F1..=VK_F24 => format!("F{}", vk - VK_F1 + 1),
        VK_RETURN => "Enter".into(),
        VK_SPACE => "Space".into(),
        VK_TAB => "Tab".into(),
        VK_LEFT => "Left".into(),
        VK_RIGHT => "Right".into(),
        VK_UP => "Up".into(),
        VK_DOWN => "Down".into(),
        VK_ESCAPE => "Esc".into(),
        VK_BACK => "Backspace".into(),
        VK_DELETE => "Delete".into(),
        VK_HOME => "Home".into(),
        VK_END => "End".into(),
        _ => {
            let mut name = [0u16; 64];
            let scan = unsafe { MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC) };
            let extended = (b.hotkey as i32 & 0x0800) << 13;
            let count = unsafe {
                GetKeyNameTextW(
                    ((scan as i32) << 16) | extended,
                    name.as_mut_ptr(),
                    name.len() as i32,
                )
            };
            if count > 0 {
                String::from_utf16_lossy(&name[..count as usize])
            } else {
                format!("Key {vk:02X}")
            }
        }
    };
    parts.push(name);
    parts.join("+")
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

unsafe fn register(class: *const u16, proc: WNDPROC) -> bool {
    let wc = WNDCLASSW {
        hInstance: GetModuleHandleW(null()),
        lpfnWndProc: proc,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: class,
        ..Default::default()
    };
    RegisterClassW(&wc) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS
}

unsafe fn work_area(point: POINT) -> (RECT, u32) {
    let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        info.rcWork = RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN),
            bottom: GetSystemMetrics(SM_CYSCREEN),
        };
    }
    let mut dpi = GetDpiForSystem();
    let mut y = dpi;
    if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y) < 0 {
        dpi = GetDpiForSystem()
    }
    (info.rcWork, dpi.max(72))
}

#[cfg(test)]
mod tests;
