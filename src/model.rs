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
pub const OPEN_CODEX: u8 = 65;
pub const OPEN_CHATGPT: u8 = 66;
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
    ("Open Codex", "New local chat or web", 0, 0),
    ("Open ChatGPT", "ChatGPT home", 0, 0),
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
        if self.action as usize >= ACTIONS.len() || (index >= 3 && self.action == GESTURE) {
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

#[derive(Default, Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Profile {
    pub exe: Option<String>,
    pub buttons: Buttons,
    #[serde(default)]
    pub keys: Option<crate::keyboard::Keyboard>,
    /// Unassigned directions follow All apps, including later edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gestures: Option<Buttons>,
}
impl Profile {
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
            battery_history: false,
            gestures: Buttons::default(),
            keyboard: Default::default(),
            start: false,
        }
    }
}
impl Config {
    pub fn lock_alerts(&self) -> bool {
        self.notifications && self.alerts.locks.contains(&true)
    }
    pub fn battery_alerts(&self) -> bool {
        self.notifications && self.alerts.low_battery
    }
    pub fn same_input_settings(&self, next: &Self) -> bool {
        let mut copy = self.clone();
        copy.notifications = next.notifications;
        copy.alerts = next.alerts;
        copy.indicators = next.indicators;
        copy.battery_history = next.battery_history;
        copy == *next
    }
    /// Portable profiles cannot opt this PC into local features.
    pub fn retain_local(&mut self, local: &Self) {
        self.start = local.start;
        self.precision = local.precision;
        self.indicators = local.indicators;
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
            || self.battery_history
            || self
                .profiles
                .iter()
                .filter_map(|p| p.keys)
                .flatten()
                .any(|b| b.action != 0)
    }
    pub fn mouse_active(&self) -> bool {
        self.profiles
            .iter()
            .any(|p| p.buttons.iter().any(|a| a.action != 0))
    }
    pub fn output_conflict(&self) -> bool {
        self.profiles.iter().any(|p| {
            let keys = p.keys.as_ref().unwrap_or(&self.keyboard);
            p.buttons
                .into_iter()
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
                        i != 0 && crate::keyboard::valid(k) && self.actions.compatible(k)
                    })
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
#[derive(Copy, Clone, Debug, Default)]
pub struct Router {
    pub gestures: Buttons,
    held: [Option<(Binding, i32, i32, usize)>; 3],
    partial: i32,
    last_tick: u32,
    last_target: usize,
}
pub enum Event {
    Down(usize),
    Up(usize),
    Wheel(i32),
}
#[derive(Debug, PartialEq)]
pub enum Decision {
    Pass,
    Consume,
    Send(Binding, u32),
}
impl Router {
    pub fn cancel(&mut self) {
        // A consumed button-down must still have its corresponding up consumed.
        for (_, _, _, target) in self.held.iter_mut().flatten() {
            *target = 0;
        }
        self.partial = 0;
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
                if self.held[i].is_some() {
                    return Consume;
                }
                let b = buttons[i];
                if b.action == 0 {
                    return Pass;
                }
                self.held[i] = Some((b, position.0, position.1, target));
                Consume
            }
            Event::Up(i) => match self.held[i].take() {
                None => Pass,
                Some((_, _, _, focus)) if target == 0 || target != focus => Consume,
                Some((b, x, y, _)) if b.action == GESTURE => {
                    let (dx, dy) = (position.0.saturating_sub(x), position.1.saturating_sub(y));
                    Send(gesture_action(&self.gestures, gesture_direction(dx, dy)), 1)
                }
                Some((b, _, _, _)) => Send(b, 1),
            },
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
        assert_eq!(ACTIONS.len(), 67);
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
