//! Preview only. Consume the existing, redacted desktop snapshot and return
//! an edited copy. No database, device, filesystem or registration calls.
use crate::{
    devices::{DeviceInfo, Preferences},
    model::{Binding, Config, ACTIONS, DEFAULTS, DIRECTIONS, GESTURE},
};

// Only labels produced by devices::action. Never execute custom card content
// or interpret an unknown label as a keystroke or a command.
fn preset(name: &str) -> Option<u8> {
    Some(match name {
        "Back" => 3,
        "Forward" => 4,
        "Copy" => 5,
        "Paste" => 6,
        "Cut" => 7,
        "Undo" => 8,
        "Redo" => 9,
        "Screen snip" => 21,
        "Task View" => 23,
        "Show desktop" => 27,
        "Play / pause" => 28,
        "Mute" => 33,
        "Emoji panel" => 41,
        "Dictation" => 52,
        "Toggle microphone" => 53,
        "Calculator" => 54,
        _ => return None,
    })
}

fn lookup<'a>(rows: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let mut matches = rows.iter().filter(|(k, _)| k == name);
    let value = matches.next()?.1.as_str();
    Some(if matches.next().is_some() {
        "Unknown"
    } else {
        value
    })
}

#[derive(Default)]
struct Report {
    added: Vec<String>,
    skipped: Vec<String>,
    kept: Vec<&'static str>,
    defaults: Vec<&'static str>,
    mouse: bool,
    physical: bool,
    gestures: bool,
    mic: bool,
}

#[derive(Clone, Copy)]
enum Target {
    Mouse(usize),
    Thumb,
    Top,
    Key(usize),
}

impl Target {
    fn slot(self, cfg: &mut Config) -> &mut Binding {
        match self {
            Self::Mouse(i) => &mut cfg.profiles[0].buttons[i],
            Self::Thumb => &mut cfg.special.thumb,
            Self::Top => &mut cfg.special.top,
            Self::Key(i) => &mut cfg.special.keys[i],
        }
    }
}

impl Report {
    fn offer(
        &mut self,
        cfg: &mut Config,
        label: &'static str,
        action: &str,
        native: &str,
        target: Target,
    ) {
        if *target.slot(cfg) != Binding::default() {
            self.kept.push(label);
            return;
        }
        if action == native && !native.is_empty() {
            self.defaults.push(label);
            return;
        }
        let id = if matches!(target, Target::Thumb) && action == "Virtual desktops" {
            GESTURE
        } else if let Some(id) = preset(action) {
            id
        } else {
            let reason = match action {
                "Unknown" | "" => "unknown",
                "Lock computer" => "lock unsupported",
                "Custom action" | "Custom gesture" => "custom",
                _ => "unsupported",
            };
            self.skipped.push(format!("{label} ({reason})"));
            return;
        };
        let Some(&(name, ..)) = ACTIONS.get(id as usize) else {
            self.skipped.push(format!("{label} (unavailable)"));
            return;
        };
        *target.slot(cfg) = Binding::preset(id);
        // Includes bare media outputs that could trigger a keyboard shortcut.
        if !cfg.check() {
            *target.slot(cfg) = Binding::default();
            self.skipped.push(format!("{label} (key conflict)"));
            return;
        }
        self.added.push(format!("{label} → {name}"));
        self.mouse |= matches!(target, Target::Mouse(_));
        self.physical |= !matches!(target, Target::Mouse(_));
        self.gestures |= id == GESTURE;
        self.mic |= id == 53;
    }

    fn describe(&self, receiver: bool) -> String {
        let mut lines = Vec::new();
        if self.added.is_empty() {
            lines.push("No new supported Options+ desktop actions to add.".into());
        } else {
            lines.push(format!(
                "Global mappings to add ({})\n{}",
                self.added.len(),
                self.added.join("\n")
            ));
        }
        if !self.kept.is_empty() {
            lines.push(format!(
                "Kept your assignments for {}.",
                self.kept.join(", ")
            ));
        }
        if !self.defaults.is_empty() {
            lines.push(format!(
                "Kept the default behavior for {}.",
                self.defaults.join(", ")
            ));
        }
        if !self.skipped.is_empty() {
            lines.push(format!("Skipped {}.", self.skipped.join(", ")));
        }
        if self.mouse {
            lines.push(
                "These mouse shortcuts affect all mice. Existing app profiles take precedence."
                    .into(),
            );
        }
        if self.physical {
            lines.push("Physical buttons apply across all apps. Quit the Options+ agent and connect via Bolt before saving.".into());
            if !receiver {
                lines.push("The saved snapshot did not detect a Bolt receiver.".into());
            }
        }
        if self.gestures {
            lines.push("SideKey uses its own desktop gestures with Task View on tap. Directions may differ.".into());
        }
        if self.mic {
            lines.push("Win + Alt + K works only in supported calling apps.".into());
        }
        lines.push("Desktop actions only. App profiles, macros and device settings such as DPI, scrolling and lighting stay unchanged.".into());
        lines.join("\n")
    }
}

pub fn draft(
    cfg: &Config,
    info: &DeviceInfo,
    prefs: &Preferences,
) -> Result<(Config, String), String> {
    if !cfg.check() {
        return Err("Correct the existing SideKey assignments before importing.".into());
    }
    let mut out = cfg.clone();
    let mut report = Report::default();
    if info.device_name == "MX Master 3S" {
        for (i, &label) in DEFAULTS[..3].iter().enumerate() {
            report.offer(&mut out, label, &info.mappings[i], label, Target::Mouse(i));
        }
        // The adapter represents one scroll axis, never two independent keys.
        if cfg.profiles[0].buttons[3..].iter().any(|b| b.action != 0) {
            report.kept.push("Thumb wheel");
        } else if info.mappings[3] == DEFAULTS[3] && info.mappings[4] == DEFAULTS[4] {
            report.defaults.push("Thumb wheel");
        } else if info.mappings[3] == DEFAULTS[4] && info.mappings[4] == DEFAULTS[3] {
            report
                .skipped
                .push("Thumb wheel (reversed scrolling)".into());
        } else if info.mappings[3..].iter().any(|s| s != "Unknown")
            || lookup(&prefs.mouse, "Thumb wheel").is_some()
        {
            report
                .skipped
                .push("Thumb wheel (custom or unknown)".into());
        }
        if let Some(top) = lookup(&prefs.mouse, "Top button") {
            report.offer(&mut out, "Top button", top, "Mode shift", Target::Top);
        }
        let saved = lookup(&prefs.mouse, "Thumb button");
        let thumb = if info.gesture == "Unknown" {
            saved.unwrap_or("Unknown")
        } else if saved.is_some_and(|name| name != info.gesture) {
            "Unknown"
        } else {
            info.gesture.as_str()
        };
        // Thumb gestures also use any app-specific overrides. Never activate
        // unrelated customised directions when importing a desktop mapping.
        if thumb == "Virtual desktops"
            && cfg.special.thumb.action == 0
            && (lookup(&prefs.mouse, "Gesture tap").is_some_and(|tap| tap != "Task View")
                || cfg.profiles.iter().any(|p| p.gestures.is_some())
                || cfg
                    .gestures
                    .iter()
                    .zip(DIRECTIONS)
                    .any(|(b, id)| b.action != 0 && b.action != id))
        {
            report
                .skipped
                .push("Thumb button (different tap or gesture set)".into());
        } else if thumb != "Unknown" || saved.is_some() {
            report.offer(&mut out, "Thumb button", thumb, "", Target::Thumb);
        }
    }
    if info.keyboard == "MX Keys S" {
        // These are the device's special-key positions. Never take over
        // F5/F6/F7 in Windows, or touch the global or app keyboard maps.
        for (label, native, index) in [
            ("F5", "", 4),
            ("F6", "", 5),
            ("F7", "", 6),
            ("Calculator key", "Calculator", 13),
            ("Capture key", "", 14),
        ] {
            if let Some(action) = lookup(&prefs.keyboard, label) {
                report.offer(&mut out, label, action, native, Target::Key(index));
            }
        }
        if lookup(&prefs.keyboard, "Lock key").is_some() {
            report.skipped.push("Lock key (unsupported)".into());
        }
    }
    let summary = report.describe(info.receiver_present);
    if report.added.is_empty() {
        Err(summary)
    } else {
        Ok((out, summary))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> DeviceInfo {
        DeviceInfo {
            device_name: "MX Master 3S".into(),
            keyboard: "MX Keys S".into(),
            receiver_present: false,
            mappings: DEFAULTS.map(str::to_owned),
            gesture: "Unknown".into(),
            import_hint: "Review before saving.",
        }
    }

    fn rows(values: &[(&str, &str)]) -> Vec<(String, String)> {
        values.iter().map(|&(k, v)| (k.into(), v.into())).collect()
    }

    #[test]
    fn desktop_import_targets_physical_controls_only_and_is_idempotent() {
        let mut info = snapshot();
        info.gesture = "Virtual desktops".into();
        let prefs = Preferences {
            mouse: rows(&[("Top button", "Mode shift"), ("Gesture tap", "Task View")]),
            keyboard: rows(&[
                ("F5", "Dictation"),
                ("F6", "Emoji panel"),
                ("F7", "Toggle microphone"),
                ("Calculator key", "Calculator"),
                ("Capture key", "Screen snip"),
                ("Lock key", "Lock computer"),
                ("Brightness", "3 of 8"),
            ]),
        };
        let cfg = Config::default();
        let (out, message) = draft(&cfg, &info, &prefs).unwrap();
        let mut expected = cfg.clone();
        expected.special.thumb = Binding::preset(GESTURE);
        for (index, code) in [(4, 52), (5, 41), (6, 53), (14, 21)] {
            expected.special.keys[index] = Binding::preset(code);
            assert!(expected.special.keys[index].chord().is_some());
        }
        assert_eq!(out, expected);
        assert!(
            message.contains("Lock key")
                && message.contains("Bolt")
                && message.contains("Win + Alt + K")
        );
        assert!(draft(&out, &info, &prefs).is_err());
    }

    #[test]
    fn custom_bindings_and_app_profiles_are_preserved() {
        let mut cfg = Config {
            start: true,
            ..Default::default()
        };
        cfg.profiles[0].buttons[0] = Binding::preset(5);
        cfg.profiles[0].buttons[3] = Binding::preset(17);
        cfg.special.keys[4] = Binding::preset(9);
        cfg.special.thumb = Binding::preset(6);
        cfg.add_app(r"C:\Apps\Fixture.exe".into()).unwrap();
        let mut info = snapshot();
        info.mappings[0] = "Cut".into();
        info.mappings[1] = "Undo".into();
        info.gesture = "Task View".into();
        let prefs = Preferences {
            mouse: rows(&[("Top button", "Calculator")]),
            keyboard: rows(&[("F5", "Dictation")]),
        };
        let (out, message) = draft(&cfg, &info, &prefs).unwrap();
        let mut expected = cfg.clone();
        expected.profiles[0].buttons[1] = Binding::preset(8);
        expected.special.top = Binding::preset(54);
        assert_eq!(out, expected);
        assert!(message.contains("Kept your assignments") && message.contains("all mice"));
    }

    #[test]
    fn does_not_replace_shared_gestures_or_guess_a_different_tap() {
        let mut info = snapshot();
        info.gesture = "Virtual desktops".into();
        let mut cfg = Config::default();
        cfg.gestures[2] = Binding::preset(6);
        assert!(draft(&cfg, &info, &Preferences::default()).is_err());
        cfg.gestures = Default::default();
        let app = cfg.add_app(r"C:\Example.exe".into()).unwrap();
        cfg.set_gesture(app, 1, Binding::preset(5));
        assert!(draft(&cfg, &info, &Preferences::default()).is_err());
        let prefs = Preferences {
            mouse: rows(&[("Gesture tap", "Custom action")]),
            ..Default::default()
        };
        assert!(draft(&Config::default(), &info, &prefs).is_err());
    }

    #[test]
    fn unknown_data_and_non_matching_models_do_not_create_assignments() {
        let mut info = snapshot();
        info.mappings[0] = "Private content".into();
        info.mappings.swap(3, 4);
        info.keyboard = "Unknown".into();
        let prefs = Preferences {
            mouse: rows(&[
                ("Pointer speed", "DPI level 2"),
                ("Top button", "Mode shift"),
            ]),
            keyboard: rows(&[("F7", "Copy")]),
        };
        let message = draft(&Config::default(), &info, &prefs).unwrap_err();
        assert!(message.contains("reversed scrolling") && !message.contains("Private content"));
        let mut bad = Config::default();
        bad.profiles.clear();
        assert!(draft(&bad, &info, &prefs).is_err());
    }

    #[test]
    fn media_conflicts_and_ambiguous_sources_are_skipped() {
        let mut cfg = Config::default();
        cfg.keyboard[15] = Binding::preset(14);
        let mut info = snapshot();
        info.mappings[2] = "Mute".into();
        let prefs = Preferences {
            keyboard: rows(&[("F5", "Copy"), ("F5", "Cut")]),
            ..Default::default()
        };
        let message = draft(&cfg, &info, &prefs).unwrap_err();
        assert!(message.contains("key conflict") && message.contains("F5 (unknown)"));
    }
}
