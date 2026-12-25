use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub const DEFAULTS: [&str; 5] = [
    "Back",
    "Forward",
    "Middle click",
    "Scroll left",
    "Scroll right",
];
pub const CUSTOM: u8 = 1;
pub const GESTURE: u8 = 2;
pub const RING: u8 = 42;
pub const SPOTLIGHT: u8 = 49;
pub const MICROPHONE: u8 = 53;
pub const OPEN_CODEX: u8 = 65;
pub const OPEN_CHATGPT: u8 = 66;
pub const GUIDE: u8 = 67;
pub const TASKVIEW: u8 = 23;
pub const DESKTOP_LEFT: u8 = 24;
pub const DESKTOP_RIGHT: u8 = 25;
pub const START: u8 = 26;
pub const DESKTOP: u8 = 27;
pub const DIRECTIONS: [u8; 5] = [TASKVIEW, DESKTOP_LEFT, DESKTOP_RIGHT, START, DESKTOP];

// Modifier flags follow the standard Windows hotkey control.
const SH: u8 = 1;
const CTRL: u8 = 2;
const ALT: u8 = 4;
const META: u8 = 16;
pub const ACTIONS: &[(&str, &str, u8, u16)] = &[
    ("System default", "", 0, 0),
    ("Custom shortcut", "", 0, 0),
    ("Desktop gestures", "Hold + move", 0, 0),
    ("Back", "Alt + Left", ALT, VK_LEFT),
    ("Forward", "Alt + Right", ALT, VK_RIGHT),
    ("Copy", "Ctrl + C", CTRL, VK_C),
    ("Paste", "Ctrl + V", CTRL, VK_V),
    ("Cut", "Ctrl + X", CTRL, VK_X),
    ("Undo", "Ctrl + Z", CTRL, VK_Z),
    ("Redo", "Ctrl + Y", CTRL, VK_Y),
    ("Select all", "Ctrl + A", CTRL, VK_A),
    ("Find", "Ctrl + F", CTRL, VK_F),
    ("Save", "Ctrl + S", CTRL, VK_S),
    ("New tab", "Ctrl + T", CTRL, VK_T),
    ("Close tab", "Ctrl + W", CTRL, VK_W),
    ("Reopen tab", "Ctrl + Shift + T", CTRL | SH, VK_T),
    ("Previous tab", "Ctrl + Shift + Tab", CTRL | SH, VK_TAB),
    ("Next tab", "Ctrl + Tab", CTRL, VK_TAB),
    ("Zoom in", "Ctrl + Plus", CTRL, VK_OEM_PLUS),
    ("Zoom out", "Ctrl + Minus", CTRL, VK_OEM_MINUS),
    ("Reset zoom", "Ctrl + 0", CTRL, VK_0),
    ("Screen snip", "Win + Shift + S", META | SH, VK_S),
    ("File Explorer", "Win + E", META, VK_E),
    ("Task View", "Win + Tab", META, VK_TAB),
    (
        "Previous desktop",
        "Win + Ctrl + Left",
        META | CTRL,
        VK_LEFT,
    ),
    ("Next desktop", "Win + Ctrl + Right", META | CTRL, VK_RIGHT),
    ("Start menu", "Ctrl + Esc", CTRL, VK_ESCAPE),
    ("Show desktop", "Win + D", META, VK_D),
    ("Play or pause", "Media", 0, VK_MEDIA_PLAY_PAUSE),
    ("Previous track", "Media", 0, VK_MEDIA_PREV_TRACK),
    ("Next track", "Media", 0, VK_MEDIA_NEXT_TRACK),
    ("Volume up", "Audio", 0, VK_VOLUME_UP),
    ("Volume down", "Audio", 0, VK_VOLUME_DOWN),
    ("Mute", "Audio", 0, VK_VOLUME_MUTE),
    ("Page up", "Page Up", 0, VK_PRIOR),
    ("Page down", "Page Down", 0, VK_NEXT),
    ("Go to top", "Ctrl + Home", CTRL, VK_HOME),
    ("Go to bottom", "Ctrl + End", CTRL, VK_END),
    ("Switch window", "Alt + Tab", ALT, VK_TAB),
    ("Paste as text", "Ctrl + Shift + V", CTRL | SH, VK_V),
    ("Search", "Win + S", META, VK_S),
    ("Emoji panel", "Win + .", META, VK_OEM_PERIOD),
    ("Actions Ring", "Radial menu", 0, 0),
    ("Smart Action 1", "Sequence", 0, 0),
    ("Smart Action 2", "Sequence", 0, 0),
    ("Smart Action 3", "Sequence", 0, 0),
    ("Smart Action 4", "Sequence", 0, 0),
    ("Smart Action 5", "Sequence", 0, 0),
    ("Smart Action 6", "Sequence", 0, 0),
    ("Highlight", "Spotlight", 0, 0),
    ("Digital laser", "Spotlight", 0, 0),
    ("Magnify", "Spotlight", 0, 0),
    ("Voice typing", "Win + H", META, VK_H),
    ("Toggle microphone", "Win + Alt + K", META | ALT, VK_K),
    ("Calculator", "Launch app 2", 0, VK_LAUNCH_APP2),
    ("Clipboard history", "Win + V", META, VK_V),
    ("Quick settings", "Win + A", META, VK_A),
    ("Notifications", "Win + N", META, VK_N),
    ("Snap left", "Win + Left", META, VK_LEFT),
    ("Snap right", "Win + Right", META, VK_RIGHT),
    ("Maximise", "Win + Up", META, VK_UP),
    ("Restore window", "Win + Down", META, VK_DOWN),
    ("Task Manager", "Ctrl + Shift + Esc", CTRL | SH, VK_ESCAPE),
    ("Start slideshow", "F5", 0, VK_F5),
    ("End slideshow", "Esc", 0, VK_ESCAPE),
    ("Open Codex", "New chat or web", 0, 0),
    ("Open ChatGPT", "ChatGPT home", 0, 0),
    ("Shortcut guide", "While held", 0, 0),
];
#[derive(Copy, Clone, Default, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Binding {
    pub action: u8,
    pub hotkey: u16,
}
impl Binding {
    pub fn preset(action: u8) -> Self {
        Self { action, hotkey: 0 }
    }
    pub fn valid(self, index: usize) -> bool {
        // The guide needs a physical release, so only a hold can open it.
        if self.action as usize >= ACTIONS.len()
            || self.action == GUIDE
            || (index >= 3 && self.action == GESTURE)
        {
            return false;
        }
        if self.action != CUSTOM {
            return self.hotkey == 0;
        }
        let vk = self.hotkey & 255;
        vk != 0
            && vk < 255
            && !matches!(vk,1..=6|VK_SHIFT|VK_CONTROL|VK_MENU|VK_LWIN|VK_RWIN|0xa0..=0xa5)
            && self.hotkey >> 8 <= 15
    }
    pub fn precision_shortcut(self) -> bool {
        self.action == CUSTOM && self.hotkey & 0x07ff == (0x0600 | VK_P)
    }
    pub fn ui_action(self) -> bool {
        (RING..=SPOTLIGHT + 2).contains(&self.action)
            || matches!(self.action, OPEN_CODEX | OPEN_CHATGPT)
    }
    pub fn chord(self) -> Option<Vec<u16>> {
        if !self.valid(0) || self.action == 0 || self.action == GESTURE || self.ui_action() {
            return None;
        }
        let (_, _, mut mods, mut vk) = ACTIONS[self.action as usize];
        if self.action == CUSTOM {
            mods = (self.hotkey >> 8) as u8;
            vk = self.hotkey & 255
        }
        let mut keys = Vec::with_capacity(5);
        for (flag, k) in [
            (META, VK_LWIN),
            (CTRL, VK_CONTROL),
            (ALT, VK_MENU),
            (SH, VK_SHIFT),
        ] {
            if mods & flag != 0 {
                keys.push(k)
            }
        }
        keys.push(vk);
        Some(keys)
    }
}
pub type Buttons = [Binding; 5];

// Both Windows mouse deltas and Bolt thumb reports use the same ordering
// and threshold. Keep the direction even if two actions are identical.
pub fn gesture_direction(x: i32, y: i32) -> usize {
    let (ax, ay) = (x.unsigned_abs(), y.unsigned_abs());
    if ax.max(ay) < 48 {
        0
    } else if ax > ay {
        if x < 0 {
            1
        } else {
            2
        }
    } else if y < 0 {
        3
    } else {
        4
    }
}

pub fn gesture_action(gestures: &Buttons, direction: usize) -> Binding {
    let binding = gestures[direction];
    if binding.action == 0 {
        Binding::preset(DIRECTIONS[direction])
    } else {
        binding
    }
}

pub const SCROLL_SPEEDS: [u16; 6] = [50, 75, 100, 150, 200, 300];
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Scroll {
    pub speed: u16,
    pub reverse: bool,
}
impl Default for Scroll {
    fn default() -> Self {
        Self {
            speed: 100,
            reverse: false,
        }
    }
}
fn unchanged<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Profile {
    pub exe: Option<String>,
    pub buttons: Buttons,
    #[serde(default, skip_serializing_if = "unchanged")]
    pub double: [Binding; 3],
    #[serde(default, skip_serializing_if = "unchanged")]
    pub hold: [Binding; 3],
    #[serde(default, skip_serializing_if = "unchanged")]
    pub scroll: Scroll,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ring: Option<[Binding; 8]>,
    #[serde(default)]
    pub keys: Option<crate::keyboard::Keyboard>,
    /// Unassigned directions follow All apps, including later edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gestures: Option<Buttons>,
}
impl Profile {
    pub fn press(&self, slot: usize) -> Binding {
        match slot {
            0..=2 => self.buttons[slot],
            3..=5 => self.double[slot - 3],
            6..=8 => self.hold[slot - 6],
            _ => Binding::default(),
        }
    }
    pub fn set_press(&mut self, slot: usize, binding: Binding) -> bool {
        match slot {
            0..=2 if binding.valid(slot) => self.buttons[slot] = binding,
            3..=5 if binding.valid(3) => self.double[slot - 3] = binding,
            6..=8 if binding.valid(3) || binding == Binding::preset(GUIDE) => {
                self.hold[slot - 6] = binding
            }
            _ => return false,
        }
        true
    }
    pub fn effective_gestures(&self, global: &Buttons) -> Buttons {
        let Some(local) = self.gestures else {
            return *global;
        };
        std::array::from_fn(|i| {
            if local[i].action == 0 {
                global[i]
            } else {
                local[i]
            }
        })
    }

    pub fn name(&self) -> String {
        self.exe
            .as_deref()
            .and_then(|s| Path::new(s).file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "All apps".into())
    }
}
// Older profiles used a single opt-in for all four alerts. Preserve it
// and default each individual choice to the previous behaviour.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Alerts {
    pub locks: [bool; 3],
    pub low_battery: bool,
}
impl Default for Alerts {
    fn default() -> Self {
        Self {
            locks: [true; 3],
            low_battery: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Config {
    #[serde(default)]
    pub actions: crate::actions::Actions,
    #[serde(default)]
    pub special: crate::special::Special,
    #[serde(default)]
    pub notifications: bool,
    #[serde(default)]
    pub alerts: Alerts,
    #[serde(default)]
    pub precision: bool,
    #[serde(default)]
    pub indicators: bool,
    #[serde(default)]
    pub appearance: crate::ui::notices::Appearance,
    #[serde(default)]
    pub tray_battery: bool,
    #[serde(default)]
    pub battery_history: bool,
    #[serde(default)]
    pub gestures: Buttons,
    #[serde(default)]
    pub keyboard: crate::keyboard::Keyboard,
    pub profiles: Vec<Profile>,
    pub start: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            profiles: vec![Profile::default()],
            actions: Default::default(),
            special: Default::default(),
            notifications: false,
            alerts: Alerts::default(),
            precision: false,
            indicators: false,
            appearance: Default::default(),
            tray_battery: false,
            battery_history: false,
            gestures: Buttons::default(),
            keyboard: Default::default(),
            start: false,
        }
    }
}
impl Config {
    pub fn lock_alerts(&self) -> bool {
        !self.appearance.presentation && self.notifications && self.alerts.locks.contains(&true)
    }
    pub fn battery_alerts(&self) -> bool {
        !self.appearance.presentation && self.notifications && self.alerts.low_battery
    }
    pub fn same_input_settings(&self, next: &Self) -> bool {
        let mut copy = self.clone();
        copy.start = next.start;
        copy.notifications = next.notifications;
        copy.alerts = next.alerts;
        copy.indicators = next.indicators;
        copy.appearance = next.appearance;
        copy.tray_battery = next.tray_battery;
        copy.battery_history = next.battery_history;
        copy == *next
    }
    /// Portable profiles cannot opt this PC into local features.
    pub fn retain_local(&mut self, local: &Self) {
        self.start = local.start;
        self.precision = local.precision;
        self.indicators = local.indicators;
        self.appearance = local.appearance;
        self.tray_battery = local.tray_battery;
        self.battery_history = local.battery_history;
    }
    pub fn portable(&self) -> Self {
        let mut copy = self.clone();
        copy.retain_local(&Self::default());
        copy
    }
    pub fn active(&self) -> bool {
        self.keyboard.iter().any(|b| b.action != 0)
            || self.mouse_active()
            || self.special.active()
            || self.lock_alerts()
            || self.battery_alerts()
            || self.precision
            || self.appearance.presentation
            || self.tray_battery
            || self.battery_history
            || self
                .profiles
                .iter()
                .filter_map(|p| p.keys)
                .flatten()
                .any(|b| b.action != 0)
    }
    pub fn mouse_active(&self) -> bool {
        self.profiles.iter().any(|p| {
            !unchanged(&p.buttons)
                || !unchanged(&p.double)
                || !unchanged(&p.hold)
                || !unchanged(&p.scroll)
        })
    }
    pub fn output_conflict(&self) -> bool {
        self.profiles.iter().any(|p| {
            let keys = p.keys.as_ref().unwrap_or(&self.keyboard);
            p.buttons
                .into_iter()
                .chain(p.double)
                .chain(p.hold)
                .chain(p.effective_gestures(&self.gestures))
                .chain(self.special.keys)
                .chain([self.special.thumb, self.special.top])
                .filter_map(Binding::chord)
                .any(|chord| {
                    chord.len() == 1
                        && crate::keyboard::KEYS
                            .iter()
                            .zip(keys)
                            .any(|((_, k), map)| *k == chord[0] && map.action != 0)
                })
        })
    }
    pub fn check(&self) -> bool {
        !self.output_conflict()
            && self.actions.valid()
            && self.rings_valid()
            && self.special.valid()
            && self.actions.compatible(&self.keyboard)
            && self.gestures.iter().all(|b| b.valid(3))
            && crate::keyboard::valid(&self.keyboard)
            && (1..=64).contains(&self.profiles.len())
            && self.profiles.iter().enumerate().all(|(i, p)| {
                let path = match &p.exe {
                    None => i == 0,
                    Some(s) => {
                        i > 0
                            && s.len() < 32768
                            && !s.contains('\0')
                            && Path::new(s).is_absolute()
                            && s.to_ascii_lowercase().ends_with(".exe")
                            && !self.profiles[..i].iter().any(|prev| {
                                prev.exe.as_ref().is_some_and(|v| v.eq_ignore_ascii_case(s))
                            })
                    }
                };
                path && p
                    .gestures
                    .as_ref()
                    .is_none_or(|g| i != 0 && g.iter().all(|b| b.valid(3)))
                    && p.keys.as_ref().is_none_or(|k| {
                        i != 0
                            && crate::keyboard::valid(k)
                            && (p.ring.is_some() || self.actions.compatible(k))
                    })
                    && SCROLL_SPEEDS.contains(&p.scroll.speed)
                    && p.double.iter().all(|b| b.valid(3))
                    && p.hold
                        .iter()
                        .all(|b| b.valid(3) || *b == Binding::preset(GUIDE))
                    && p.buttons
                        .iter()
                        .enumerate()
                        .all(|(index, b)| b.valid(index))
            })
    }
    pub fn resolve(&self, path: &str) -> &Profile {
        self.profiles
            .iter()
            .skip(1)
            .find(|p| {
                p.exe
                    .as_deref()
                    .is_some_and(|e| path.eq_ignore_ascii_case(e))
            })
            .unwrap_or(&self.profiles[0])
    }
    pub fn set_gesture(&mut self, profile: usize, direction: usize, binding: Binding) {
        if profile == 0 {
            self.gestures[direction] = binding;
        } else {
            let slot = &mut self.profiles[profile].gestures;
            let mut overrides = slot.unwrap_or_default();
            overrides[direction] = binding;
            *slot = (overrides != Buttons::default()).then_some(overrides);
        }
    }
    pub fn add_app(&mut self, exe: String) -> Option<usize> {
        if let Some(i) = self.profiles.iter().position(|p| {
            p.exe
                .as_deref()
                .is_some_and(|e| exe.eq_ignore_ascii_case(e))
        }) {
            return Some(i);
        }
        if self.profiles.len() >= 64 {
            return None;
        }
        self.profiles.push(Profile {
            exe: Some(exe),
            buttons: self.profiles[0].buttons,
            double: self.profiles[0].double,
            hold: self.profiles[0].hold,
            scroll: self.profiles[0].scroll,
            ring: None,
            keys: None,
            gestures: None,
        });
        Some(self.profiles.len() - 1)
    }
}
pub fn load(path: &Path) -> io::Result<(Config, Option<Vec<u8>>)> {
    if !path.try_exists()? {
        return Ok((Config::default(), None));
    }
    if path.metadata()?.len() > 512 * 1024 || path.is_symlink() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let bytes = fs::read(path)?;
    let cfg: Config = serde_json::from_slice(&bytes)?;
    if !cfg.check() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((cfg, Some(bytes)))
}
pub fn save(path: &Path, old: &Option<Vec<u8>>, cfg: &Config) -> io::Result<Vec<u8>> {
    if !cfg.check() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let data = serde_json::to_vec_pretty(cfg)?;
    if data.len() > 512 * 1024 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    if &load(path)?.1 != old {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let temp = PathBuf::from(path).with_extension(format!("{}.new", std::process::id()));
    let mut out = fs::File::create_new(&temp)?;
    let write = (|| {
        out.write_all(&data)?;
        out.sync_all()?;
        drop(out);
        if let Some(raw) = old {
            fs::write(path.with_extension("bak"), raw)?;
        }
        fs::rename(&temp, path)
    })();
    if write.is_err() {
        let _ = fs::remove_file(&temp);
    }
    write?;
    Ok(data)
}
pub const DOUBLE_MS: u32 = 300;
pub const HOLD_MS: u32 = 500;
const CAPTURE_LIMIT_MS: u32 = 30_000;
pub const ACTION_LIMIT_MS: u32 = 1_000;

pub fn near_click((x, y): (i32, i32), pos: (i32, i32)) -> bool {
    x.abs_diff(pos.0) <= 8 && y.abs_diff(pos.1) <= 8
}
#[derive(Copy, Clone, Debug)]
struct Held {
    single: Binding,
    origin: (i32, i32),
    target: usize,
    start: u32,
    second: Option<Decision>,
    fired: bool,
    observed_down: bool,
}
impl Held {
    fn moved(self, pos: (i32, i32)) -> bool {
        self.single.action == 0
            && (!near_click(self.origin, pos)
                || self.second.is_some_and(|first| !first.valid_at(Some(pos))))
    }
    fn direction(self, pos: (i32, i32)) -> usize {
        if self.single.action == GESTURE {
            gesture_direction(
                pos.0.saturating_sub(self.origin.0),
                pos.1.saturating_sub(self.origin.1),
            )
        } else {
            0
        }
    }
}

#[derive(Copy, Clone, Debug)]
struct Tap {
    action: Decision,
    target: usize,
    release: u32,
}
#[derive(Copy, Clone, Debug, Default)]
pub struct Router {
    pub gestures: Buttons,
    pub double: [Binding; 3],
    pub hold: [Binding; 3],
    pub scroll: Scroll,
    held: [Option<Held>; 3],
    waiting: [Option<Tap>; 3],
    vertical_remainder: i32,
    partial: i32,
    last_tick: u32,
    last_target: usize,
}
pub enum Event {
    Down(usize),
    Up(usize),
    Wheel(i32),
    Vertical(i32),
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Decision {
    Pass,
    Consume,
    Send(Binding, u32),
    Click(usize, (i32, i32)),
    Scroll(i32),
}
impl Decision {
    // A native click is only safe at its original position. A wheel or
    // unrelated button down invalidates it even if the pointer stayed still.
    pub fn valid_at(self, position: Option<(i32, i32)>) -> bool {
        match self {
            Self::Click(_, origin) => position.is_some_and(|p| near_click(origin, p)),
            _ => true,
        }
    }
}
impl Router {
    pub fn tracks_pointer(&self) -> bool {
        (0..3).any(|i| {
            self.held[i].is_some_and(|h| {
                (h.single.action == 0 || self.hold[i].action != 0) && h.target != 0 && !h.fired
            }) || self.waiting[i].is_some()
        })
    }
    pub fn pointer_change(
        &mut self,
        position: Option<(i32, i32)>,
        keep: Option<usize>,
        button_down: bool,
    ) -> bool {
        let mut changed = false;
        for i in 0..3 {
            if keep == Some(i) {
                continue;
            }
            if self.waiting[i].is_some_and(|tap| button_down || !tap.action.valid_at(position)) {
                self.waiting[i] = None;
                changed = true;
            }
            if let Some(h) = self.held[i].as_mut() {
                if !h.fired
                    && h.target != 0
                    && (h.single.action == 0 || (button_down && self.hold[i].action != 0))
                    && position.is_none_or(|p| h.moved(p))
                {
                    h.target = 0;
                    changed = true;
                }
            }
        }
        changed
    }
    pub fn cancel(&mut self) {
        // A consumed button-down must still have its corresponding up consumed.
        for held in self.held.iter_mut().flatten() {
            held.target = 0;
        }
        self.waiting.fill(None);
        self.partial = 0;
        self.vertical_remainder = 0;
    }
    pub fn guide_visible(&self) -> bool {
        (0..3).any(|i| {
            self.hold[i].action == GUIDE && self.held[i].is_some_and(|h| h.fired && h.target != 0)
        })
    }
    pub fn timed(&self) -> bool {
        (0..3).any(|i| {
            self.waiting[i].is_some()
                || self.held[i].is_some_and(|h| {
                    h.target != 0
                        && self.hold[i].action != 0
                        && (!h.fired || self.hold[i].action == GUIDE)
                })
        })
    }
    // Only called while a tap is pending or a physical hold is in progress.
    pub fn tick(
        &mut self,
        i: usize,
        now: u32,
        pos: (i32, i32),
        target: usize,
        down: bool,
    ) -> Decision {
        if let Some(tap) = self.waiting[i] {
            let elapsed = now.wrapping_sub(tap.release);
            if target == 0
                || target != tap.target
                || down
                || elapsed >= ACTION_LIMIT_MS
                || !tap.action.valid_at(Some(pos))
            {
                self.waiting[i] = None;
            } else if elapsed >= DOUBLE_MS {
                self.waiting[i] = None;
                return tap.action;
            }
        }
        if self.hold[i].action == 0 {
            return Decision::Consume;
        }
        if let Some(h) = self.held[i].as_mut() {
            let elapsed = now.wrapping_sub(h.start);
            // A consumed down may not appear in the asynchronous key state.
            // Trust a transition only after seeing down. Otherwise only an
            // actual hook release can dispatch anything beyond a visual guide.
            h.observed_down |= down;
            if target == 0
                || h.target != target
                || (h.observed_down && !down)
                || elapsed >= CAPTURE_LIMIT_MS
                || (!h.fired && h.moved(pos))
            {
                h.target = 0;
            } else if !h.fired
                && elapsed >= HOLD_MS
                && (down || self.hold[i].action == GUIDE)
                && h.direction(pos) == 0
            {
                h.fired = true;
                if self.hold[i].action != GUIDE {
                    return Decision::Send(self.hold[i], 1);
                }
            }
        }
        Decision::Consume
    }
    pub fn event(
        &mut self,
        event: Event,
        buttons: &Buttons,
        position: (i32, i32),
        target: usize,
        time: u32,
    ) -> Decision {
        use Decision::*;
        match event {
            Event::Down(i) => {
                // A fresh physical down supersedes any stale capture.
                self.held[i] = None;
                let waiting = self.waiting[i].take().filter(|tap| {
                    tap.target == target
                        && time.wrapping_sub(tap.release) < ACTION_LIMIT_MS
                        && tap.action.valid_at(Some(position))
                });
                if target == 0
                    || (buttons[i].action == 0
                        && self.double[i].action == 0
                        && self.hold[i].action == 0)
                {
                    return Pass;
                }
                let second = waiting
                    .filter(|tap| time.wrapping_sub(tap.release) < DOUBLE_MS)
                    .map(|tap| tap.action);
                self.held[i] = Some(Held {
                    single: buttons[i],
                    origin: position,
                    target,
                    start: time,
                    second,
                    fired: false,
                    observed_down: false,
                });
                // The timer can run later than a new button message.
                waiting
                    .filter(|_| second.is_none())
                    .map_or(Consume, |tap| tap.action)
            }
            Event::Up(i) => {
                let Some(h) = self.held[i].take() else {
                    return Pass;
                };
                if h.fired
                    || target == 0
                    || h.target != target
                    || h.moved(position)
                    || time.wrapping_sub(h.start) >= CAPTURE_LIMIT_MS
                {
                    return Consume;
                }
                let direction = h.direction(position);
                if direction != 0 {
                    return Send(gesture_action(&self.gestures, direction), 1);
                }
                let hold = self.hold[i];
                if hold.action != 0 && time.wrapping_sub(h.start) >= HOLD_MS {
                    // A late timer must never flash the guide after release.
                    return if hold.action == GUIDE {
                        Consume
                    } else {
                        Send(hold, 1)
                    };
                }
                if h.second.is_some() {
                    return Send(self.double[i], 1);
                }
                let action = match h.single.action {
                    0 => Click(i, h.origin),
                    GESTURE => Send(gesture_action(&self.gestures, 0), 1),
                    _ => Send(h.single, 1),
                };
                if self.double[i].action == 0 {
                    return action;
                }
                self.waiting[i] = Some(Tap {
                    action,
                    target,
                    release: time,
                });
                Consume
            }
            Event::Vertical(delta) => {
                if target == 0 || delta == 0 || unchanged(&self.scroll) {
                    self.vertical_remainder = 0;
                    return Pass;
                }
                // Preserve high resolution packets, including sub-unit fractions.
                // Carry signed fractions across reversals so equal travel cancels.
                let scaled = delta * i32::from(self.scroll.speed) + self.vertical_remainder;
                self.vertical_remainder = scaled % 100;
                let amount = scaled / 100;
                if amount == 0 {
                    Consume
                } else if self.scroll.reverse {
                    Scroll(-amount)
                } else {
                    Scroll(amount)
                }
            }
            Event::Wheel(delta) => {
                let b = buttons[if delta < 0 { 3 } else { 4 }];
                if b.action == 0 || delta == 0 {
                    self.partial = 0;
                    return Pass;
                }
                if target != self.last_target
                    || self.partial.signum() != delta.signum()
                    || time.wrapping_sub(self.last_tick) > 300
                {
                    self.partial = 0
                }
                self.last_target = target;
                self.last_tick = time;
                self.partial += delta;
                if self.partial.unsigned_abs() >= 120 {
                    let count = self.partial.unsigned_abs() / 120;
                    self.partial %= 120;
                    Send(b, count)
                } else {
                    Consume
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_profiles_and_action_indices_are_stable() {
        let old = serde_json::json!({"profiles":[{"exe":null,"buttons":Buttons::default()}],"start":false});
        let cfg: Config = serde_json::from_value(old).unwrap();
        assert_eq!(cfg, Config::default());
        assert_eq!(ACTIONS.len(), 68);
        assert_eq!(ACTIONS[GUIDE as usize].0, "Shortcut guide");
        assert_eq!(ACTIONS[OPEN_CODEX as usize].0, "Open Codex");
        assert_eq!(ACTIONS[OPEN_CHATGPT as usize].0, "Open ChatGPT");
        assert_eq!(Binding::preset(52).chord(), Some(vec![VK_LWIN, VK_H]));
        assert_eq!(
            Binding::preset(53).chord(),
            Some(vec![VK_LWIN, VK_MENU, VK_K])
        );
        assert_eq!(Binding::preset(54).chord(), Some(vec![VK_LAUNCH_APP2]));
    }

    #[test]
    fn press_settings_are_scoped_validated_and_portable() {
        let mut cfg = Config::default();
        assert_eq!(cfg.profiles[0].scroll.speed, 100);
        assert!(!cfg.mouse_active());
        let guide = Binding::preset(GUIDE);
        let p = &mut cfg.profiles[0];
        assert!(!p.set_press(0, guide));
        assert!(!p.set_press(3, guide));
        assert!(!p.set_press(4, Binding::preset(GESTURE)));
        assert!(p.set_press(7, guide));
        assert_eq!(p.press(7), guide);
        assert!(cfg.active() && cfg.check());
        let i = cfg.add_app(r"C:\Apps\Drawing.exe".into()).unwrap();
        assert_eq!(cfg.profiles[i].hold[1], guide);
        cfg.profiles[i].scroll = Scroll {
            speed: 75,
            reverse: true,
        };
        assert_eq!(cfg.profiles[0].scroll, Scroll::default());
        assert_eq!(cfg.portable(), cfg);
        let json = serde_json::to_vec(&cfg).unwrap();
        assert_eq!(serde_json::from_slice::<Config>(&json).unwrap(), cfg);
        cfg.profiles[i].scroll.speed = 0;
        assert!(!cfg.check());
        cfg.profiles[i].scroll.speed = 100;
        cfg.profiles[i].double[2] = guide;
        assert!(!cfg.check());
        cfg.profiles[i].double[2] = Binding::preset(33);
        cfg.keyboard[15] = Binding::preset(14);
        assert!(cfg.output_conflict() && !cfg.check());
        cfg.profiles[i].keys = Some(Default::default());
        assert!(cfg.check());
        cfg.profiles[i].hold[1].hotkey = 1;
        assert!(!cfg.check());
    }

    #[test]
    fn presentation_and_tray_preferences_stay_local() {
        let mut c = Config::default();
        c.appearance.presentation = true;
        assert!(c.active() && !c.portable().active());
        c.notifications = true;
        assert!(!c.lock_alerts() && !c.battery_alerts());
        assert!(c.portable().lock_alerts() && c.portable().battery_alerts());
        let tray = Config {
            tray_battery: true,
            ..Config::default()
        };
        assert!(tray.active() && !tray.portable().active());
        assert!(tray.same_input_settings(&c));
    }

    #[test]
    fn single_double_and_hold_are_mutually_exclusive() {
        let mut router = Router::default();
        let b = [Binding::preset(5); 5];
        let press = |r: &mut Router, event, time| r.event(event, &b, (1, 2), 21, time);
        let tick = |r: &mut Router, time, down| r.tick(0, time, (1, 2), 21, down);
        router.hold[0] = Binding::preset(7);
        press(&mut router, Event::Down(0), 1);
        assert_eq!(press(&mut router, Event::Up(0), 2), Decision::Send(b[0], 1));
        assert!(!router.timed());
        router.double[0] = Binding::preset(6);
        press(&mut router, Event::Down(0), 10);
        assert_eq!(press(&mut router, Event::Up(0), 20), Decision::Consume);
        assert_eq!(tick(&mut router, 319, false), Decision::Consume);
        assert_eq!(tick(&mut router, 320, false), Decision::Send(b[0], 1));
        assert!(!router.timed());
        press(&mut router, Event::Down(0), 500);
        press(&mut router, Event::Up(0), 525);
        press(&mut router, Event::Down(0), 600);
        assert_eq!(
            press(&mut router, Event::Up(0), 640),
            Decision::Send(Binding::preset(6), 1)
        );
        assert!(!router.timed());
        press(&mut router, Event::Down(0), 800);
        assert_eq!(tick(&mut router, 1299, true), Decision::Consume);
        assert_eq!(
            tick(&mut router, 1300, true),
            Decision::Send(Binding::preset(7), 1)
        );
        assert!(!router.timed());
        assert_eq!(press(&mut router, Event::Up(0), 1400), Decision::Consume);
    }

    #[test]
    fn guide_closes_on_release_lost_release_and_focus_changes() {
        let mut r = Router::default();
        r.hold[2] = Binding::preset(GUIDE);
        let middle = |r: &mut Router, event, t| r.event(event, &Buttons::default(), (3, 4), 9, t);
        for t in [0, 1_000, 2_000] {
            middle(&mut r, Event::Down(2), t);
            assert_eq!(r.tick(2, t + 500, (3, 4), 9, true), Decision::Consume);
            assert!(r.guide_visible() && r.timed());
            match t {
                0 => assert_eq!(middle(&mut r, Event::Up(2), t + 600), Decision::Consume),
                1_000 => r.cancel(),
                _ => assert_eq!(r.tick(2, t + 600, (3, 4), 9, false), Decision::Consume),
            }
            assert!(!r.guide_visible() && !r.timed());
        }
        middle(&mut r, Event::Down(2), 3000);
        assert_eq!(
            middle(&mut r, Event::Up(2), 3010),
            Decision::Click(2, (3, 4))
        );
        middle(&mut r, Event::Down(2), 4000);
        r.tick(2, 4500, (3, 4), 9, false);
        assert!(r.guide_visible());
        r.tick(2, 34000, (3, 4), 9, false);
        assert!(!r.guide_visible() && !r.timed());
    }

    #[test]
    fn fired_guide_and_unfinished_gesture_expire_even_if_windows_still_reports_down() {
        for gesture in [false, true] {
            let mut r = Router::default();
            let mut buttons = Buttons::default();
            let pos = if gesture {
                buttons[2] = Binding::preset(GESTURE);
                (80, 0)
            } else {
                (0, 0)
            };
            r.hold[2] = Binding::preset(GUIDE);
            r.event(Event::Down(2), &buttons, (0, 0), 1, 0);
            r.tick(2, 500, pos, 1, true);
            assert_eq!(r.guide_visible(), !gesture);
            assert!(r.timed());
            assert_eq!(r.tick(2, 30_001, pos, 1, true), Decision::Consume);
            assert!(!r.timed() && !r.guide_visible());
            assert_eq!(
                r.event(Event::Up(2), &buttons, pos, 1, 30_002),
                Decision::Consume
            );
        }
    }

    #[test]
    fn expired_releases_and_taps_are_not_delivered_after_sleep() {
        let mut r = Router::default();
        let buttons = [Binding::preset(5); 5];
        r.hold[0] = Binding::preset(6);
        r.double[0] = Binding::preset(7);
        let event = |r: &mut Router, e, t| r.event(e, &buttons, (0, 0), 1, t);
        event(&mut r, Event::Down(0), 0);
        assert_eq!(event(&mut r, Event::Up(0), 31_000), Decision::Consume);
        event(&mut r, Event::Down(0), 40_000);
        event(&mut r, Event::Up(0), 40_010);
        assert_eq!(r.tick(0, 72_000, (0, 0), 1, false), Decision::Consume);
        assert!(!r.timed());
        event(&mut r, Event::Down(0), 80_000);
        event(&mut r, Event::Up(0), 80_010);
        assert_eq!(event(&mut r, Event::Down(0), 120_000), Decision::Consume);
        assert_eq!(r.tick(0, 160_000, (0, 0), 1, true), Decision::Consume);
        assert!(!r.timed());
    }

    #[test]
    fn native_drag_cannot_become_a_hold_or_double_even_in_the_same_window() {
        let mut r = Router::default();
        r.double[2] = Binding::preset(6);
        r.hold[2] = Binding::preset(7);
        let press = |r: &mut Router, e, x, t| r.event(e, &Buttons::default(), (x, 0), 1, t);
        press(&mut r, Event::Down(2), 0, 0);
        press(&mut r, Event::Up(2), 0, 1);
        assert_eq!(press(&mut r, Event::Down(2), 20, 20), Decision::Consume);
        assert_eq!(press(&mut r, Event::Up(2), 20, 21), Decision::Consume);
        assert_eq!(
            r.tick(2, 321, (20, 0), 1, false),
            Decision::Click(2, (20, 0))
        );
        press(&mut r, Event::Down(2), 0, 400);
        assert_eq!(r.tick(2, 900, (9, 0), 1, true), Decision::Consume);
        assert_eq!(press(&mut r, Event::Up(2), 0, 910), Decision::Consume);
        press(&mut r, Event::Down(2), 0, 1000);
        assert_eq!(press(&mut r, Event::Up(2), 9, 1510), Decision::Consume);
        assert!(!r.timed());
        press(&mut r, Event::Down(2), 0, 2000);
        press(&mut r, Event::Up(2), 0, 2010);
        press(&mut r, Event::Down(2), 8, 2050);
        assert_eq!(press(&mut r, Event::Up(2), 12, 2060), Decision::Consume);
        press(&mut r, Event::Down(2), 0, 3000);
        press(&mut r, Event::Up(2), 0, 3010);
        press(&mut r, Event::Down(2), 8, 3050);
        assert_eq!(
            press(&mut r, Event::Up(2), 8, 3060),
            Decision::Send(Binding::preset(6), 1)
        );
    }

    #[test]
    fn stale_or_cancelled_presses_never_trigger_a_shortcut() {
        let mut r = Router::default();
        r.hold[1] = Binding::preset(5);
        r.double[1] = Binding::preset(6);
        let event = |r: &mut Router, e, t| r.event(e, &Buttons::default(), (0, 0), 10, t);
        event(&mut r, Event::Down(1), 0);
        r.tick(1, 100, (0, 0), 10, true);
        assert_eq!(r.tick(1, 501, (0, 0), 10, false), Decision::Consume);
        assert_eq!(event(&mut r, Event::Up(1), 502), Decision::Consume);
        event(&mut r, Event::Down(1), 700);
        event(&mut r, Event::Up(1), 710);
        r.cancel();
        assert_eq!(r.tick(1, 1200, (0, 0), 10, false), Decision::Consume);
        assert!(!r.timed());
        event(&mut r, Event::Down(1), u32::MAX - 20);
        event(&mut r, Event::Up(1), u32::MAX - 10);
        assert_eq!(
            r.tick(1, 300, (0, 0), 10, false),
            Decision::Click(1, (0, 0))
        );
    }

    #[test]
    fn regression_preference_changes_do_not_restart_device_input() {
        let cfg = Config::default();
        let mut next = cfg.clone();
        next.start = !cfg.start;
        assert!(cfg.same_input_settings(&next));
        next.profiles[0].buttons[1] = Binding::preset(5);
        assert!(!cfg.same_input_settings(&next));
    }

    #[test]
    fn regression_balanced_precision_wheel_packets_do_not_drift() {
        for reverse in [false, true] {
            let mut r = Router {
                scroll: Scroll { speed: 50, reverse },
                ..Default::default()
            };
            let mut result = 0;
            for _ in 0..30 {
                for d in [2, -1, 2, -3] {
                    match r.event(Event::Vertical(d), &Buttons::default(), (0, 0), 2, 0) {
                        Decision::Scroll(amount) => result += amount,
                        Decision::Consume => {}
                        decision => panic!("unexpected {decision:?}"),
                    }
                }
            }
            assert_eq!(result, 0);
        }
    }

    #[test]
    fn vertical_scale_preserves_fractional_wheel_units_and_clears_on_focus_change() {
        let mut cfg = Config::default();
        cfg.profiles[0].scroll = Scroll {
            speed: 50,
            reverse: true,
        };
        assert!(cfg.active() && cfg.check());
        let mut r = Router::default();
        let wheel = |r: &mut Router, d, target| {
            r.event(Event::Vertical(d), &Buttons::default(), (0, 0), target, 0)
        };
        assert_eq!(wheel(&mut r, 120, 1), Decision::Pass);
        r.scroll = cfg.profiles[0].scroll;
        assert_eq!(wheel(&mut r, 120, 1), Decision::Scroll(-60));
        assert_eq!(wheel(&mut r, -1, 1), Decision::Consume);
        r.cancel();
        assert_eq!(wheel(&mut r, -1, 1), Decision::Consume);
        assert_eq!(wheel(&mut r, -1, 1), Decision::Scroll(1));
        assert_eq!(wheel(&mut r, -120, 0), Decision::Pass);
        r.scroll = Scroll {
            speed: 300,
            reverse: false,
        };
        assert_eq!(wheel(&mut r, -240, 1), Decision::Scroll(-720));
    }

    #[test]
    fn gesture_overrides_inherit_each_unedited_direction_and_round_trip() {
        let old = serde_json::json!({
            "profiles":[
                {"exe":null,"buttons":Buttons::default()},
                {"exe":r"C:\Apps\Demo.exe","buttons":Buttons::default()}
            ],
            "start":false,
            "gestures":[Binding::preset(5),Binding::preset(6),Binding::default(),Binding::default(),Binding::default()]
        });
        let mut cfg: Config = serde_json::from_value(old).unwrap();
        let initial = cfg.clone();
        assert_eq!(
            cfg.profiles[1].effective_gestures(&cfg.gestures),
            cfg.gestures
        );
        cfg.set_gesture(1, 1, Binding::preset(9));
        cfg.set_gesture(0, 0, Binding::preset(7));
        let local = cfg
            .resolve(r"c:\APPS\demo.EXE")
            .effective_gestures(&cfg.gestures);
        assert_eq!(gesture_action(&local, 0), Binding::preset(7));
        assert_eq!(gesture_action(&local, 1), Binding::preset(9));
        assert_eq!(gesture_action(&local, 2), Binding::preset(DESKTOP_RIGHT));
        assert_eq!(cfg.gestures[1], Binding::preset(6));
        assert!(cfg.check());
        assert_eq!(
            serde_json::from_slice::<Config>(&serde_json::to_vec(&cfg).unwrap()).unwrap(),
            cfg
        );
        cfg.set_gesture(1, 1, Binding::default());
        assert!(cfg.profiles[1].gestures.is_none());
        cfg.set_gesture(0, 0, Binding::preset(5));
        assert_eq!(cfg, initial);
    }

    #[test]
    fn rejects_invalid_and_conflicting_gestures_only_where_they_apply() {
        let mut cfg = Config::default();
        let i = cfg.add_app(r"C:\Apps\Demo.exe".into()).unwrap();
        cfg.profiles[0].gestures = Some(Buttons::default());
        assert!(!cfg.check());
        cfg.profiles[0].gestures = None;
        for bad in [GESTURE, CUSTOM, 255] {
            cfg.set_gesture(i, 1, Binding::preset(bad));
            assert!(!cfg.check());
        }
        let mut keys = crate::keyboard::Keyboard::default();
        keys[15] = Binding::preset(14);
        cfg.profiles[i].keys = Some(keys);
        cfg.set_gesture(i, 1, Binding::preset(33));
        assert!(cfg.output_conflict() && !cfg.check());
        cfg.set_gesture(0, 1, Binding::preset(33));
        cfg.set_gesture(i, 1, Binding::preset(5));
        assert!(cfg.check());
        cfg.set_gesture(i, 1, Binding::default());
        assert!(cfg.output_conflict() && !cfg.check());
    }

    #[test]
    fn opt_in_local_features_keep_the_tray_alive_only_when_needed() {
        for cfg in [
            Config {
                precision: true,
                ..Default::default()
            },
            Config {
                battery_history: true,
                ..Default::default()
            },
        ] {
            assert!(cfg.active());
            assert!(!cfg.portable().active());
        }
        assert!(!Config {
            indicators: true,
            ..Default::default()
        }
        .active());
    }
    #[test]
    fn mouse_or_special_must_not_retrigger_a_keyboard_binding() {
        let mut cfg = Config::default();
        cfg.keyboard[15] = Binding::preset(14);
        cfg.special.thumb = Binding::preset(33);
        assert!(cfg.output_conflict() && !cfg.check());
        cfg.special.thumb = Binding::default();
        let i = cfg.add_app(r"C:\demo.exe".into()).unwrap();
        cfg.profiles[i].buttons[0] = Binding {
            action: CUSTOM,
            hotkey: VK_VOLUME_MUTE,
        };
        assert!(cfg.output_conflict());
        cfg.profiles[i].keys = Some(Default::default());
        assert!(!cfg.output_conflict() && cfg.check());
        cfg.gestures[0] = Binding::preset(33);
        assert!(!cfg.check());
    }
    #[test]
    fn no_actions_by_default() {
        let c = Config::default();
        assert!(!c.active() && c.check());
        let mut r = Router::default();
        for e in [
            Event::Down(0),
            Event::Up(0),
            Event::Down(1),
            Event::Up(1),
            Event::Down(2),
            Event::Up(2),
            Event::Wheel(120),
            Event::Wheel(-120),
        ] {
            assert_eq!(
                r.event(e, &c.profiles[0].buttons, (0, 0), 1, 2),
                Decision::Pass
            );
        }
    }
    #[test]
    fn gestures() {
        let buttons = [Binding::preset(GESTURE); 5];
        for (x, y, action) in [
            (12, 4, TASKVIEW),
            (-60, 2, DESKTOP_LEFT),
            (50, 4, DESKTOP_RIGHT),
            (2, -49, START),
            (-10, 99, DESKTOP),
        ] {
            let mut r = Router::default();
            assert_eq!(
                r.event(Event::Down(0), &buttons, (0, 0), 710, 0),
                Decision::Consume
            );
            assert_eq!(
                r.event(Event::Up(0), &buttons, (x, y), 710, 0),
                Decision::Send(Binding::preset(action), 1)
            );
        }
    }
    #[test]
    fn high_resolution_wheel() {
        let mut r = Router::default();
        let mut b = [Binding::default(); 5];
        b[3] = Binding::preset(5);
        for t in 0..3 {
            assert_eq!(
                r.event(Event::Wheel(-30), &b, (0, 0), 2, t),
                Decision::Consume
            );
        }
        assert_eq!(
            r.event(Event::Wheel(-30), &b, (0, 0), 2, 3),
            Decision::Send(b[3], 1)
        );
        assert_eq!(r.event(Event::Wheel(120), &b, (0, 0), 2, 4), Decision::Pass);
        assert_eq!(
            r.event(Event::Wheel(-50), &b, (0, 0), 2, 5),
            Decision::Consume
        );
        assert_eq!(
            r.event(Event::Wheel(-80), &b, (0, 0), 2, 500),
            Decision::Consume
        );
    }
    #[test]
    fn round_trip_focus_and_multi_detent() {
        let mut r = Router::default();
        let b = [Binding::preset(5); 5];
        assert_eq!(
            r.event(Event::Down(0), &b, (0, 0), 17, 0),
            Decision::Consume
        );
        assert_eq!(
            r.event(Event::Wheel(80), &b, (0, 0), 17, 1),
            Decision::Consume
        );
        r.cancel();
        assert_eq!(r.event(Event::Up(0), &b, (0, 0), 17, 2), Decision::Consume);
        assert_eq!(
            r.event(Event::Wheel(40), &b, (0, 0), 17, 3),
            Decision::Consume
        );
        assert_eq!(
            r.event(Event::Wheel(320), &b, (0, 0), 17, 4),
            Decision::Send(b[4], 3)
        );
        assert_eq!(
            r.event(Event::Wheel(-240), &b, (0, 0), 17, 5),
            Decision::Send(b[3], 2)
        );
    }
    #[test]
    fn alternate_gesture() {
        let mut r = Router::default();
        r.gestures[1] = Binding::preset(5);
        let b = [Binding::preset(GESTURE); 5];
        assert_eq!(
            r.event(Event::Down(0), &b, (20, 0), 1, 0),
            Decision::Consume
        );
        assert_eq!(
            r.event(Event::Up(0), &b, (-100, 0), 1, 5),
            Decision::Send(Binding::preset(5), 1)
        );
    }
    #[test]
    fn focus_change_cancels_action() {
        let mut r = Router::default();
        let b = [Binding::preset(5); 5];
        assert_eq!(
            r.event(Event::Down(1), &b, (0, 0), 17, 0),
            Decision::Consume
        );
        assert_eq!(r.event(Event::Up(1), &b, (0, 0), 18, 1), Decision::Consume);
        assert_eq!(r.event(Event::Up(1), &b, (0, 0), 18, 2), Decision::Pass);
    }
    #[test]
    fn shortcuts() {
        assert_eq!(
            Binding::preset(15).chord().unwrap(),
            [VK_CONTROL, VK_SHIFT, VK_T]
        );
        assert_eq!(
            Binding {
                action: CUSTOM,
                hotkey: 0x064b
            }
            .chord()
            .unwrap(),
            [VK_CONTROL, VK_MENU, VK_K]
        );
        for a in (3..RING).chain(SPOTLIGHT + 3..OPEN_CODEX) {
            assert!(Binding::preset(a).chord().unwrap().len() <= 5)
        }
        for a in (RING..=SPOTLIGHT + 2).chain([OPEN_CODEX, OPEN_CHATGPT]) {
            assert!(Binding::preset(a).chord().is_none())
        }
        assert!(!Binding::preset(GESTURE).valid(3));
        assert!(!Binding::preset(CUSTOM).valid(0));
        assert!(!Binding::preset(255).valid(0));
    }
    #[test]
    fn persistence() {
        let path = std::env::temp_dir().join(format!(
            "sidekey-test-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut c = Config::default();
        let i = c.add_app(r"C:\demo\test.exe".into()).unwrap();
        c.profiles[i].buttons[0] = Binding::preset(6);
        assert!(c.active());
        assert_eq!(c.resolve(r"c:\Demo\Test.EXE").buttons[0].action, 6);
        assert_eq!(c.resolve(r"C:\other\test.exe").buttons[0].action, 0);
        let first = save(&path, &None, &c).unwrap();
        assert_eq!(load(&path).unwrap().0, c);
        assert!(save(&path, &None, &c).is_err());
        c.start = true;
        save(&path, &Some(first.clone()), &c).unwrap();
        assert_eq!(fs::read(path.with_extension("bak")).unwrap(), first);
        fs::remove_file(path.with_extension("bak")).unwrap();
        fs::remove_file(path).unwrap();
    }
}
