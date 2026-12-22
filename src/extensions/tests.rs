use super::*;
use std::fs;
#[test]
fn every_template_round_trips_and_only_changes_its_draft() {
    for entry in BUILTINS {
        let pack = entry.pack;
        assert_eq!(Pack::decode(&pack.encode().unwrap()).unwrap(), pack);
        let mut cfg = Config {
            start: true,
            notifications: true,
            ..Default::default()
        };
        let i = if pack.app == App::General {
            0
        } else {
            assert!(pack.changes(&cfg, &Target::Existing(0)).is_err());
            cfg.add_app(format!(r"C:\Local\{}", pack.app.exe()))
                .unwrap()
        };
        let untouched = cfg.clone();
        let mut changed = pack.changes(&cfg, &Target::Existing(i)).unwrap();
        assert!(changed.check());
        assert_eq!(Pack::from_profile(&changed.profiles[i]), pack);
        changed.profiles[i].buttons = cfg.profiles[i].buttons;
        assert_eq!(changed, untouched);
        assert_eq!(cfg, untouched);
        for c in pack.mouse.into_iter().flatten() {
            let binding = c.spec().1;
            match c {
                OpenCodex => assert_eq!(binding, Binding::preset(OPEN_CODEX)),
                OpenChatGPT => assert_eq!(binding, Binding::preset(OPEN_CHATGPT)),
                _ => assert!(binding.chord().is_some()),
            }
            assert!(!c.shortcut().is_empty());
        }
    }
}

#[test]
fn launchers_are_fixed_actions_and_each_can_be_excluded() {
    let pack = Pack::decode(br#"{"schema":"sidekey.actions.v1","app":"general","mouse":["open-codex","open-chatgpt",null,null,null]}"#).unwrap();
    assert_eq!(BUILTINS[0].pack, pack);
    let mut cfg = Config::default();
    cfg.profiles[0].buttons = [3, 4, 43, 45, 46].map(Binding::preset);
    for (i, chosen) in [OPEN_CODEX, OPEN_CHATGPT].into_iter().enumerate() {
        let selected = pack.filtered(std::array::from_fn(|n| n == i));
        let changed = selected.changes(&cfg, &Target::Existing(0)).unwrap();
        let mut expected = cfg.clone();
        expected.profiles[0].buttons[i] = Binding::preset(chosen);
        assert_eq!(changed, expected);
        assert_eq!(Pack::from_profile(&changed.profiles[0]), selected);
    }
}

#[test]
fn desktop_templates_use_the_exact_windows_shortcuts_and_never_target_all_apps() {
    let cfg = Config::default();
    let gui = r"C:\Apps\app\ChatGPT.exe";
    let target = App::ChatDesktop
        .destination(&cfg, 0, || Some(gui.into()))
        .unwrap();
    assert_eq!(target, Target::New(gui.into()));
    assert!(App::ChatDesktop.destination(&cfg, 0, || None).is_none());
    let previous = vec![VK_CONTROL, VK_SHIFT, VK_TAB];
    let next = vec![VK_CONTROL, VK_TAB];
    for (i, expected) in [
        [
            vec![VK_MENU, VK_3],
            vec![VK_CONTROL, VK_MENU, VK_S],
            vec![VK_CONTROL, VK_SHIFT, VK_P],
            previous.clone(),
            next.clone(),
        ],
        [
            vec![VK_CONTROL, VK_N],
            vec![VK_CONTROL, VK_F],
            vec![VK_CONTROL, VK_B],
            previous,
            next,
        ],
    ]
    .into_iter()
    .enumerate()
    {
        let pack = BUILTINS[i + 1].pack;
        assert_eq!(pack.app, App::ChatDesktop);
        assert!(pack.changes(&cfg, &Target::Existing(0)).is_err());
        let change = pack.changes(&cfg, &target).unwrap();
        assert_eq!(change.profiles[0], cfg.profiles[0]);
        assert_eq!(
            change.profiles[1].buttons.map(|b| b.chord().unwrap()),
            expected
        );
        assert_eq!(
            pack.app
                .destination(&change, 0, || panic!("unnecessary lookup")),
            Some(Target::Existing(1))
        );
        assert!(!String::from_utf8(pack.encode().unwrap())
            .unwrap()
            .contains(".exe"));
    }
    assert_eq!(SideChat.shortcut(), "Ctrl + Alt + S");
    assert_eq!(SwitchToCodex.shortcut(), "Alt + 3");
    assert_eq!(ShowCommands.shortcut(), "Ctrl + Shift + P");
    assert_eq!(cfg, Config::default());
}

#[test]
fn older_codex_gui_requires_an_exact_package_match_without_cli_fallback() {
    let gui = r"C:\Apps\app\Codex.exe";
    let app = App::ChatDesktop;
    assert!(app.accepts(Some(r"C:\Apps\CHATGPT.EXE")));
    assert!(!app.accepts(Some(gui)));
    assert!(app.accepts_with(Some(gui), || Some(gui.into())));
    assert!(!app.accepts_with(Some(gui), || Some(r"C:\Apps\app\ChatGPT.exe".into())));
    for other in [
        r"C:\bin\codex.exe",
        r"C:\Apps\app\resources\codex.exe",
        r"C:\Apps\my-chatgpt.exe",
        "ChatGPT-helper.exe",
    ] {
        assert!(!app.accepts_with(Some(other), || Some(gui.into())));
        assert!(app
            .destination(&Config::default(), 0, || Some(other.into()))
            .is_none());
    }
}

#[test]
fn strict_format_and_app_scope() {
    for bad in [
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":["switch-to-codex",null,null,null,null]}"#,
        r#"{"schema":"sidekey.actions.v1","app":"chrome","mouse":["new-chat",null,null,null,null]}"#,
        r#"{"schema":"sidekey.actions.v1","app":"chat-desktop","mouse":["open-terminal",null,null,null,null]}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":["open-codex",null,null,null,null],"url":"https://example.invalid"}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":[{"open-chatgpt":"anything"},null,null,null,null]}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":["new-tab",null,null,null,null]}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":["copy",null,null,null,null],"startup":true}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":["copy",null,null,null,null],"text":"private"}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":["copy",null,null,null,null],"path":"example.exe"}"#,
        r#"{"schema":"sidekey.actions.v2","app":"general","mouse":["copy",null,null,null,null]}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","app":"chrome","mouse":["copy",null,null,null,null]}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":["script",null,null,null,null]}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":[null,null,null,null,null]}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":[1,2,3,4,5]}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":["copy"]}"#,
        r#"{"schema":"sidekey.actions.v1","app":"general","mouse":["copy",null,null,null,null,"copy"]}"#,
        "Logitech plug-in",
    ] {
        assert!(Pack::decode(bad.as_bytes()).is_err(), "{bad}")
    }
    assert!(Pack::decode(&vec![0; LIMIT + 1]).is_err());
    assert!(App::Teams.accepts(Some(r"C:\Apps\MS-TEAMS.EXE")));
    assert!(!App::Teams.accepts(Some(r"C:\Apps\not-ms-teams.exe")));
    assert!(!App::Teams.accepts(None));
}
#[test]
fn skipped_inputs_are_never_overwritten() {
    let mut cfg = Config::default();
    cfg.profiles[0].buttons[2] = Binding::preset(43);
    let selected=Pack::decode(br#"{"schema":"sidekey.actions.v1","app":"chrome","mouse":["back","forward","new-tab","prev-tab","next-tab"]}"#).unwrap().filtered([true,false,false,true,false]);
    let next = selected
        .changes(&cfg, &Target::New(r"C:\Apps\chrome.exe".into()))
        .unwrap();
    assert_eq!(next.profiles.len(), 2);
    assert_eq!(next.profiles[0], cfg.profiles[0]);
    assert_eq!(
        next.profiles[1].buttons,
        [
            Binding::preset(3),
            Binding::default(),
            Binding::preset(43),
            Binding::preset(16),
            Binding::default()
        ]
    );
    assert!(selected.changes(&next, &Target::Existing(1)).is_err());
    assert!(selected
        .changes(&cfg, &Target::New(r"C:\Apps\edge.exe".into()))
        .is_err());
    assert!(selected.changes(&cfg, &Target::Existing(70)).is_err());
}
#[test]
fn export_contains_only_identifiers_and_never_replaces_a_file() {
    let profile = Profile {
        exe: Some(r"C:\Sensitive\chrome.exe".into()),
        buttons: [
            Binding::preset(3),
            Binding::preset(4),
            Binding::preset(43),
            Binding {
                action: CUSTOM,
                hotkey: 0x064b,
            },
            Binding::preset(42),
        ],
        ..Default::default()
    };
    let pack = Pack::from_profile(&profile);
    let json = String::from_utf8(pack.encode().unwrap()).unwrap();
    assert_eq!(pack.mouse, [Some(Back), Some(Forward), None, None, None]);
    assert!(!json.contains("Sensitive") && !json.contains(".exe") && !json.contains("hotkey"));
    let dir = std::env::temp_dir().join(format!(
        "SideKey-extensions-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("sample.json");
    files::write(&path, pack).unwrap();
    assert!(files::write(&path, BUILTINS[0].pack).is_err());
    assert_eq!(files::read(&path).unwrap(), pack);
    assert!(files::write(&dir.join("wrong.lplug4"), pack).is_err());
    assert!(files::write(&dir.join("sample.json:stream.json"), pack).is_err());
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap()
}
#[test]
fn output_feedback_is_checked_before_acceptance() {
    let mut cfg = Config::default();
    let i = cfg.add_app(r"C:\Apps\powerpnt.exe".into()).unwrap();
    let pack = BUILTINS
        .iter()
        .find(|e| e.pack.app == App::PowerPoint)
        .unwrap()
        .pack;
    let f5 = crate::keyboard::KEYS
        .iter()
        .position(|k| k.1 == VK_F5)
        .unwrap();
    cfg.keyboard[f5] = Binding::preset(5);
    assert!(cfg.check());
    assert!(pack.changes(&cfg, &Target::Existing(i)).is_err());
}
