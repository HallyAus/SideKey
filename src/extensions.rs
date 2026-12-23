//! Offline SideKey action packs. The wire format contains only closed enums
//! and five optional mouse commands. No executable path, user-supplied label,
//! shortcut text, keycode, Smart Action, script or binary is accepted.
use crate::model::{Binding, Config, Profile, CUSTOM, OPEN_CHATGPT, OPEN_CODEX};
use serde::{Deserialize, Serialize};
use std::path::Path;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

mod files;
mod library;
pub use library::configure;
#[cfg(test)]
mod tests;

const LIMIT: usize = 8192;
const INPUTS: [&str; 5] = [
    "Back button",
    "Forward button",
    "Middle click",
    "Wheel left",
    "Wheel right",
];
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
enum Version {
    #[serde(rename = "sidekey.actions.v1")]
    One,
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum App {
    General,
    ChatDesktop,
    BambuStudio,
    Fusion,
    Photoshop,
    Chrome,
    Edge,
    Teams,
    Word,
    Excel,
    PowerPoint,
    VsCode,
}

fn detected_chat() -> Option<String> {
    if cfg!(test) {
        None
    } else {
        crate::assistants::desktop_exe()
    }
}

fn legacy_gui(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("Codex.exe"))
        && path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|folder| folder.eq_ignore_ascii_case("app"))
}

impl App {
    fn label(self) -> &'static str {
        match self {
            Self::General => "Any profile",
            Self::ChatDesktop => "ChatGPT desktop",
            Self::BambuStudio => "Bambu Studio",
            Self::Fusion => "Autodesk Fusion",
            Self::Photoshop => "Adobe Photoshop",
            Self::Chrome => "Google Chrome",
            Self::Edge => "Microsoft Edge",
            Self::Teams => "Microsoft Teams",
            Self::Word => "Microsoft Word",
            Self::Excel => "Microsoft Excel",
            Self::PowerPoint => "PowerPoint",
            Self::VsCode => "Visual Studio Code",
        }
    }
    fn exe(self) -> &'static str {
        match self {
            Self::General => "",
            Self::ChatDesktop => "ChatGPT.exe",
            Self::BambuStudio => "bambu-studio.exe",
            Self::Fusion => "Fusion360.exe",
            Self::Photoshop => "Photoshop.exe",
            Self::Chrome => "chrome.exe",
            Self::Edge => "msedge.exe",
            Self::Teams => "ms-teams.exe",
            Self::Word => "winword.exe",
            Self::Excel => "excel.exe",
            Self::PowerPoint => "powerpnt.exe",
            Self::VsCode => "code.exe",
        }
    }
    fn accepts(self, exe: Option<&str>) -> bool {
        self.accepts_with(exe, detected_chat)
    }
    fn accepts_with(self, exe: Option<&str>, detect: impl FnOnce() -> Option<String>) -> bool {
        if self == Self::General {
            return true;
        }
        let Some(exe) = exe else { return false };
        let path = Path::new(exe);
        if path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(self.exe()))
        {
            return true;
        }
        // Never select a CLI or a compatibility shim by name alone. The
        // installed package must identify this exact older desktop GUI.
        self == Self::ChatDesktop
            && legacy_gui(path)
            && detect().is_some_and(|gui| gui.eq_ignore_ascii_case(exe))
    }
    fn profile(self, cfg: &Config, preferred: usize) -> Option<usize> {
        let matches = |p: &Profile| self.accepts(p.exe.as_deref());
        if cfg.profiles.get(preferred).is_some_and(matches) {
            Some(preferred)
        } else {
            cfg.profiles.iter().position(matches)
        }
    }
    // Detection suggests a new local profile. No executable paths are
    // accepted from a pack, and nothing is written until an explicit save.
    fn destination(
        self,
        cfg: &Config,
        preferred: usize,
        detect_chat: impl FnOnce() -> Option<String>,
    ) -> Option<Target> {
        if let Some(index) = self.profile(cfg, preferred) {
            return Some(Target::Existing(index));
        }
        if self != Self::ChatDesktop {
            return None;
        }
        detect_chat()
            .filter(|path| {
                let path = Path::new(path);
                path.is_absolute()
                    && (legacy_gui(path)
                        || path
                            .file_name()
                            .is_some_and(|name| name.eq_ignore_ascii_case(self.exe())))
            })
            .map(Target::New)
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Command {
    OpenCodex,
    #[serde(rename = "open-chatgpt")]
    OpenChatGPT,
    SwitchToCodex,
    SideChat,
    #[serde(rename = "command-menu")]
    ShowCommands,
    NewChat,
    FindInChat,
    ToggleSidebar,
    PrevChat,
    NextChat,
    Review,
    Panel,
    WorkingDirectory,
    Shortcuts,
    TemporaryChat,
    ChatSettings,
    Larger,
    Smaller,
    Front,
    Rear,
    Iso,
    LeftView,
    RightView,
    Browser,
    ViewCube,
    Navigation,
    CycleDesign,
    EditUndo,
    EditRedo,
    Fit,
    ZoomIn,
    ZoomOut,
    Back,
    Forward,
    Copy,
    SelectAll,
    Find,
    PrevWord,
    NextWord,
    PrevTab,
    NextTab,
    NewTab,
    ReopenTab,
    Address,
    PrevSection,
    NextSection,
    History,
    Bold,
    Italic,
    Underline,
    FirstCell,
    LastCell,
    FormatCell,
    PrevSheet,
    NextSheet,
    PrevSlide,
    NextSlide,
    StartSlides,
    QuickOpen,
    ScrollUp,
    ScrollDown,
    SnapLeft,
    SnapRight,
    TaskView,
    PrevDesktop,
    NextDesktop,
}
const CTRL: u16 = 0x0200;
const CTRL_SHIFT: u16 = 0x0300;
const ALT: u16 = 0x0400;
const CTRL_ALT: u16 = CTRL | ALT;
const EXT: u16 = 0x0800;
impl Command {
    fn spec(self) -> (&'static str, Binding) {
        let preset = Binding::preset;
        let custom = |flags: u16, vk: u16| Binding {
            action: CUSTOM,
            hotkey: flags | vk,
        };
        use Command::*;
        match self {
            Review => ("Review changes", custom(CTRL_SHIFT, VK_G)),
            Panel => ("Toggle bottom panel", custom(CTRL, VK_J)),
            WorkingDirectory => ("Copy working folder path", custom(CTRL_SHIFT, VK_C)),
            Shortcuts => ("Keyboard shortcuts", custom(CTRL, VK_OEM_2)),
            TemporaryChat => ("New temporary chat", custom(CTRL_SHIFT, VK_N)),
            ChatSettings => ("ChatGPT settings", custom(CTRL, VK_OEM_COMMA)),
            Larger => ("Larger text", preset(18)),
            Smaller => ("Smaller text", preset(19)),
            Front => ("Front view", custom(CTRL, VK_3)),
            Rear => ("Rear view", custom(CTRL, VK_4)),
            LeftView => ("Left view", custom(CTRL, VK_5)),
            RightView => ("Right view", custom(CTRL, VK_6)),
            Iso => ("Isometric view", custom(CTRL, VK_7)),
            Browser => ("Toggle model browser", custom(CTRL_ALT, VK_B)),
            ViewCube => ("Toggle ViewCube", custom(CTRL_ALT, VK_V)),

            Navigation => ("Toggle navigation bar", custom(CTRL_ALT, VK_N)),
            CycleDesign => ("Next document", preset(17)),
            EditUndo => ("Undo", preset(8)),
            EditRedo => ("Redo", custom(CTRL_SHIFT, VK_Z)),
            Fit => ("Fit to screen", preset(20)),
            ZoomIn => ("Zoom in", preset(18)),
            ZoomOut => ("Zoom out", preset(19)),
            OpenCodex => ("Open Codex", preset(OPEN_CODEX)),
            OpenChatGPT => ("Open ChatGPT", preset(OPEN_CHATGPT)),
            SwitchToCodex => ("Switch to Codex", custom(ALT, VK_3)),
            SideChat => ("Open side chat", custom(CTRL_ALT, VK_S)),
            ShowCommands => ("Command menu", custom(CTRL_SHIFT, VK_P)),
            NewChat => ("New chat", custom(CTRL, VK_N)),
            FindInChat => ("Find in chat", custom(CTRL, VK_F)),
            ToggleSidebar => ("Toggle sidebar", custom(CTRL, VK_B)),
            PrevChat => ("Previous chat", preset(16)),
            NextChat => ("Next chat", preset(17)),
            Back => ("History back", preset(3)),
            Forward => ("History forward", preset(4)),
            Copy => ("Copy", preset(5)),
            SelectAll => ("Select all", preset(10)),
            Find => ("Find", preset(11)),
            PrevWord => ("Previous word", custom(CTRL | EXT, VK_LEFT)),
            NextWord => ("Next word", custom(CTRL | EXT, VK_RIGHT)),
            PrevTab => ("Previous tab", preset(16)),
            NextTab => ("Next tab", preset(17)),
            NewTab => ("New tab", preset(13)),
            ReopenTab => ("Restore closed tab", preset(15)),
            Address => ("Address bar", custom(CTRL, VK_L)),
            PrevSection => ("Previous section", custom(CTRL_SHIFT, VK_F6)),
            NextSection => ("Next section", custom(CTRL, VK_F6)),
            History => ("Show history", custom(CTRL, VK_H)),
            Bold => ("Bold", custom(CTRL, VK_B)),
            Italic => ("Italic", custom(CTRL, VK_I)),
            Underline => ("Underline", custom(CTRL, VK_U)),
            FirstCell => ("First cell", preset(36)),
            LastCell => ("Last used cell", preset(37)),
            FormatCell => ("Format cells", custom(CTRL, VK_1)),
            PrevSheet => ("Previous sheet", custom(CTRL | EXT, VK_PRIOR)),
            NextSheet => ("Next sheet", custom(CTRL | EXT, VK_NEXT)),
            PrevSlide => ("Previous slide / step", preset(34)),
            NextSlide => ("Next slide / step", preset(35)),
            StartSlides => ("Start slideshow", preset(63)),
            QuickOpen => ("Quick open", custom(CTRL, VK_P)),
            ScrollUp => ("Scroll one page up", custom(ALT | EXT, VK_PRIOR)),
            ScrollDown => ("Scroll one page down", custom(ALT | EXT, VK_NEXT)),
            SnapLeft => ("Snap window left", preset(58)),
            SnapRight => ("Snap window right", preset(59)),
            TaskView => ("Task View", preset(23)),
            PrevDesktop => ("Previous desktop", preset(24)),
            NextDesktop => ("Next desktop", preset(25)),
        }
    }
    fn shortcut(self) -> String {
        use crate::model::ACTIONS;
        let b = self.spec().1;
        if b.action != CUSTOM {
            return ACTIONS[b.action as usize].1.into();
        }
        let prefix = match b.hotkey & 0x0700 {
            CTRL_SHIFT => "Ctrl + Shift",
            CTRL_ALT => "Ctrl + Alt",
            ALT => "Alt",
            _ => "Ctrl",
        };
        let key = match b.hotkey & 255 {
            VK_PRIOR => "PgUp".into(),
            VK_NEXT => "PgDn".into(),
            VK_LEFT => "Left".into(),
            VK_RIGHT => "Right".into(),
            VK_F6 => "F6".into(),
            VK_OEM_COMMA => ",".into(),
            VK_OEM_2 => "/".into(),
            vk => (vk as u8 as char).to_string(),
        };
        format!("{prefix} + {key}")
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Pack {
    schema: Version,
    app: App,
    mouse: [Option<Command>; 5],
}
#[derive(Clone, Copy)]
struct Entry {
    title: &'static str,
    summary: &'static str,
    pack: Pack,
}
const fn entry(title: &'static str, summary: &'static str, app: App, m: [Command; 5]) -> Entry {
    let [a, b, c, d, e] = m;
    Entry {
        title,
        summary,
        pack: Pack {
            schema: Version::One,
            app,
            mouse: [Some(a), Some(b), Some(c), Some(d), Some(e)],
        },
    }
}
use Command::*;
const BUILTINS: &[Entry] = &[
    Entry {
        title: "Codex + ChatGPT",
        summary:
            "Open either assistant with a side button. Keep the wheel and middle click as they are.",
        pack: Pack {
            schema: Version::One,
            app: App::General,
            mouse: [Some(OpenCodex), Some(OpenChatGPT), None, None, None],
        },
    },
    entry(
        "Codex controls",
        "Switch to Codex, start a side chat and open the command menu in ChatGPT desktop.",
        App::ChatDesktop,
        [SwitchToCodex, SideChat, ShowCommands, PrevChat, NextChat],
    ),
    entry(
        "ChatGPT controls",
        "Start a chat, find text and toggle the sidebar. Tilt the wheel to switch chats.",
        App::ChatDesktop,
        [NewChat, FindInChat, ToggleSidebar, PrevChat, NextChat],
    ),
    entry(
        "Codex workspace",
        "Review changes, toggle the bottom panel, copy the folder path and switch chats.",
        App::ChatDesktop,
        [Review, Panel, WorkingDirectory, PrevChat, NextChat],
    ),
    entry(
        "ChatGPT workspace",
        "Start a temporary chat, open shortcuts or settings, and adjust text size.",
        App::ChatDesktop,
        [TemporaryChat, Shortcuts, ChatSettings, Smaller, Larger],
    ),
    entry(
        "Bambu Studio views",
        "Use the side buttons for front and rear, middle for isometric, and tilt for side views.",
        App::BambuStudio,
        [Front, Rear, Iso, LeftView, RightView],
    ),
    Entry {
        title: "Fusion 360 workspace",
        summary: "Switch documents and panels. Keep middle click available for orbit and pan.",
        pack: Pack {
            schema: Version::One,
            app: App::Fusion,
            mouse: [
                Some(Browser),
                Some(CycleDesign),
                None,
                Some(ViewCube),
                Some(Navigation),
            ],
        },
    },
    entry(
        "Photoshop canvas",
        "Undo, redo or fit the image to screen. Tilt to adjust the zoom level.",
        App::Photoshop,
        [EditUndo, EditRedo, Fit, ZoomOut, ZoomIn],
    ),
    entry(
        "Text editing",
        "Select, copy and search. Tilt the wheel to move one word at a time.",
        App::General,
        [SelectAll, Copy, Find, PrevWord, NextWord],
    ),
    entry(
        "Window layout",
        "Snap windows and move between Windows desktops.",
        App::General,
        [SnapLeft, SnapRight, TaskView, PrevDesktop, NextDesktop],
    ),
    entry(
        "Chrome tabs",
        "Navigate your history and switch tabs with the tilt wheel.",
        App::Chrome,
        [Back, Forward, NewTab, PrevTab, NextTab],
    ),
    entry(
        "Chrome research",
        "Recover a closed tab, jump to the address bar and find text.",
        App::Chrome,
        [ReopenTab, Address, Find, PrevTab, NextTab],
    ),
    entry(
        "Edge tabs",
        "Move through history and switch between open tabs.",
        App::Edge,
        [Back, Forward, NewTab, PrevTab, NextTab],
    ),
    entry(
        "Teams navigation",
        "Browse Teams history and move between sections in the desktop app.",
        App::Teams,
        [Back, Forward, History, PrevSection, NextSection],
    ),
    entry(
        "Word formatting",
        "Format selected text and move between words.",
        App::Word,
        [Bold, Italic, Underline, PrevWord, NextWord],
    ),
    entry(
        "Excel worksheets",
        "Reach the first or last cell, format cells and switch worksheets.",
        App::Excel,
        [FirstCell, LastCell, FormatCell, PrevSheet, NextSheet],
    ),
    Entry {
        title: "PowerPoint slides",
        summary: "Start a slideshow and step through slides or animations.",
        pack: Pack {
            schema: Version::One,
            app: App::PowerPoint,
            mouse: [
                Some(PrevSlide),
                Some(NextSlide),
                Some(StartSlides),
                None,
                None,
            ],
        },
    },
    entry(
        "VS Code navigation",
        "Go back and forward, open a file by name and scroll by page.",
        App::VsCode,
        [Back, Forward, QuickOpen, ScrollUp, ScrollDown],
    ),
];
impl Pack {
    fn allowed(app: App) -> impl Iterator<Item = Command> {
        BUILTINS
            .iter()
            .filter(move |e| e.pack.app == app || e.pack.app == App::General)
            .flat_map(|e| e.pack.mouse)
            .flatten()
    }
    fn validate(&self) -> Result<()> {
        if !self.mouse.iter().any(Option::is_some) {
            return Err("Select at least one mouse assignment.".into());
        }
        for c in self.mouse.iter().flatten() {
            let binding = c.spec().1;
            // Only these two fixed launch actions may omit a keyboard chord.
            let launcher = matches!(c, OpenCodex | OpenChatGPT)
                && matches!(binding.action, OPEN_CODEX | OPEN_CHATGPT)
                && binding.hotkey == 0;
            if !Self::allowed(self.app).any(|a| a == *c) || (!launcher && binding.chord().is_none())
            {
                return Err(
                    "This pack contains a shortcut outside the supported set for this app.".into(),
                );
            }
        }
        Ok(())
    }
    fn decode(data: &[u8]) -> Result<Self> {
        if data.len() > LIMIT {
            return Err("The action pack exceeds 8 KiB.".into());
        }
        let pack:Self=serde_json::from_slice(data).map_err(|_|"Choose a SideKey action pack in JSON format. Logitech plug-ins and profile backups require their own host.".to_string())?;
        pack.validate()?;
        Ok(pack)
    }
    fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        serde_json::to_vec_pretty(self).map_err(|e| e.to_string())
    }
    fn from_profile(profile: &Profile) -> Self {
        let app = BUILTINS
            .iter()
            .map(|e| e.pack.app)
            .find(|app| *app != App::General && app.accepts(profile.exe.as_deref()))
            .unwrap_or(App::General);
        let mouse = profile
            .buttons
            .map(|b| Self::allowed(app).find(|c| c.spec().1 == b));
        Self {
            schema: Version::One,
            app,
            mouse,
        }
    }
    fn filtered(mut self, keep: [bool; 5]) -> Self {
        for (value, retained) in self.mouse.iter_mut().zip(keep) {
            if !retained {
                *value = None;
            }
        }
        self
    }
    fn changes(&self, cfg: &Config, target: &Target) -> Result<Config> {
        self.validate()?;
        let mut draft = cfg.clone();
        let index = match target {
            Target::Existing(n) => *n,
            Target::New(path) => draft
                .add_app(path.clone())
                .ok_or("The profile list is full.")?,
        };
        let profile = draft
            .profiles
            .get_mut(index)
            .ok_or("Choose the destination profile.")?;
        if !self.app.accepts(profile.exe.as_deref()) {
            return Err(format!("Choose a profile for {}.", self.app.label()));
        }
        for (slot, command) in profile.buttons.iter_mut().zip(self.mouse) {
            if let Some(c) = command {
                *slot = c.spec().1;
            }
        }
        if !draft.check() {
            return Err("This conflicts with an existing assignment or invalid shortcut. Check the profile and try again.".into());
        }
        if *cfg == draft {
            return Err("The selected assignments already match this profile.".into());
        }
        Ok(draft)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Existing(usize),
    New(String),
}
