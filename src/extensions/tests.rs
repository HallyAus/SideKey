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
            assert!(c.spec().1.chord().is_some());
            assert!(!c.shortcut().is_empty());
        }
    }
}
#[test]
fn strict_format_and_app_scope() {
    for bad in [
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
