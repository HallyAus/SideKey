use super::*;

#[test]
fn reserved_precision_shortcuts_in_rings_and_shared_routines() {
    let mut cfg = crate::model::Config::default();
    let i = cfg.add_app(r"C:\Examples\Edit.exe".into()).unwrap();
    let p = Binding {
        action: CUSTOM,
        hotkey: 0x0600 | VK_P,
    };
    let original = cfg.actions.ring;
    cfg.actions.ring[0] = p;
    assert_eq!(cfg.precision_source(), None);
    cfg.precision = true;
    assert!(cfg.precision_source().unwrap().contains("Top"));
    cfg.actions.ring = original;
    let mut ring = original;
    ring[2] = p;
    cfg.profiles[i].ring = Some(ring);
    assert!(cfg.precision_source().unwrap().contains("Right"));
    cfg.profiles[i].ring = None;
    cfg.actions.routines[1].steps[3].binding = p;
    assert!(cfg.precision_source().unwrap().contains("Step 4"));
    cfg.actions.routines[1].steps[3].binding.hotkey |= 0x0100;
    assert!(cfg.precision_source().is_none());
}

#[test]
fn regression_ring_is_checked_only_against_the_app_where_it_runs() {
    let mut cfg = crate::model::Config::default();
    let i = cfg.add_app(r"C:\Examples\Edit.exe".into()).unwrap();
    cfg.profiles[i].ring = Some(cfg.actions.ring);
    cfg.actions.ring[0] = Binding::preset(33);
    let mut keys = cfg.keyboard;
    keys[15] = Binding::preset(5);
    cfg.profiles[i].keys = Some(keys);
    assert!(cfg.check());
    cfg.actions.routines[0].steps[0].binding = Binding::preset(33);
    assert!(!cfg.check(), "shared routines still run in this app");
    cfg.actions.routines[0].steps[0] = Step::default();
    cfg.profiles[i].ring = None;
    assert!(!cfg.check());
}

#[test]
fn regression_mouse_labels_are_independent_of_routine_restrictions() {
    let actions = Actions::default();
    for (hotkey, label, allowed) in [
        (VK_F5, "F5", false),
        (0x100 | VK_F2, "Shift+F2", false),
        (0x200 | VK_C, "Ctrl+C", true),
    ] {
        let b = Binding {
            action: CUSTOM,
            hotkey,
        };
        assert_eq!(actions.title(b), label);
        assert_eq!(terminal(b), allowed);
    }
}
#[test]
fn app_rings_override_independently_and_inherit_shared_routines() {
    let mut cfg = crate::model::Config::default();
    let i = cfg.add_app(r"C:\Examples\Design.exe".into()).unwrap();
    let mut next = cfg.actions.scoped(&cfg.profiles[i]);
    let old = cfg.actions.ring;
    next.ring[0] = Binding::preset(33);
    next.routines[0].name = "Design tools".to_string();
    cfg.actions.apply_editor(&mut cfg.profiles[i], next.clone());
    assert!(cfg.check());
    assert_eq!(cfg.actions.ring, old);
    assert_eq!(cfg.actions.scoped(&cfg.profiles[i]), next);
    assert_eq!(cfg.actions.routines[0].name, "Design tools");
    let data = serde_json::to_vec(&cfg.portable()).unwrap();
    let rebuilt: crate::model::Config = serde_json::from_slice(&data).unwrap();
    assert_eq!(rebuilt.profiles[i].ring, Some(next.ring));
    let mut keys = cfg.keyboard;
    keys[15] = Binding::preset(5);
    cfg.profiles[i].keys = Some(keys);
    assert!(!cfg.check());
    cfg.profiles[i].ring = None;
    assert!(cfg.check());
    assert_eq!(cfg.actions.scoped(&cfg.profiles[i]).ring, old);
    cfg.profiles[0].ring = Some(old);
    assert!(!cfg.check());
}

#[test]
fn serialization_labels_and_defaults() {
    let mut cfg = Actions::default();
    assert!(cfg.valid());
    assert_eq!(ACTIONS[RING as usize].3, 0);
    assert!((FIRST..=LAST).all(|id| ACTIONS[id as usize].3 == 0));
    assert!(cfg.plan(Binding::preset(RING)).is_empty());
    assert!(cfg.plan(Binding::preset(FIRST)).is_empty());
    cfg.routines[0].name = "Copy and find".into();
    cfg.ring[5] = Binding::preset(FIRST);
    cfg.routines[0].steps[0] = Step {
        text: None,
        binding: Binding::preset(5),
        wait: 100,
    };
    cfg.routines[0].steps[3] = Step {
        text: None,
        binding: Binding::preset(11),
        wait: 250,
    };
    assert_eq!(cfg.title(cfg.ring[5]), "Copy and find");
    assert_eq!(
        cfg.plan(cfg.ring[5]),
        [
            cfg.routines[0].steps[0].clone(),
            cfg.routines[0].steps[3].clone()
        ]
    );
    assert_eq!(
        cfg.plan(Binding::preset(5)),
        [Step {
            text: None,
            binding: Binding::preset(5),
            wait: 0
        }]
    );
    assert_eq!(
        serde_json::from_slice::<Actions>(&serde_json::to_vec(&cfg).unwrap()).unwrap(),
        cfg
    );
}
#[test]
fn shortcuts_and_cycles() {
    let mut cfg = Actions::default();
    for nested in [
        RING,
        FIRST,
        LAST,
        GESTURE,
        49,
        51,
        crate::model::OPEN_CODEX,
        crate::model::OPEN_CHATGPT,
        u8::MAX,
    ] {
        cfg.routines[0].steps[0].binding = Binding::preset(nested);
        assert!(!cfg.valid());
        assert!(cfg.plan(Binding::preset(FIRST)).is_empty());
    }
    for key in [VK_P, 0x0100 | VK_P, VK_CONTROL, 0x0200 | VK_MENU] {
        cfg.routines[0].steps[0].binding = Binding {
            action: CUSTOM,
            hotkey: key,
        };
        assert!(!cfg.valid());
    }
    let copy = Binding {
        action: CUSTOM,
        hotkey: 0x0200 | VK_C,
    };
    cfg.routines[0].steps[0].binding = copy;
    assert_eq!(cfg.title(copy), "Ctrl+C");
    assert!(cfg.valid());
    cfg.ring[0] = Binding::preset(RING);
    assert!(!cfg.valid());
}
#[test]
fn delay_caps_and_name_limits() {
    let mut cfg = Actions::default();
    cfg.routines[1].steps[0] = Step {
        text: None,
        binding: Binding::preset(5),
        wait: MAX_WAIT + 1,
    };
    assert!(!cfg.valid());
    for step in &mut cfg.routines[1].steps[..3] {
        *step = Step {
            text: None,
            binding: Binding::preset(5),
            wait: MAX_WAIT,
        };
    }
    assert!(cfg.valid());
    cfg.routines[1].steps[3] = Step {
        text: None,
        binding: Binding::preset(6),
        wait: 1,
    };
    assert!(!cfg.valid());
    cfg.routines[1].steps[3] = Step::default();
    cfg.routines[1].name = "x".repeat(MAX_NAME + 1);
    assert!(!cfg.valid());
}
#[test]
fn media_feedback_from_either_surface_is_rejected() {
    let mut cfg = Actions::default();
    let mut keyboard = crate::keyboard::Keyboard::default();
    let key = crate::keyboard::KEYS
        .iter()
        .position(|&(_, k)| k == VK_VOLUME_UP)
        .unwrap();
    let media = Binding::preset(
        ACTIONS
            .iter()
            .position(|&(_, _, _, k)| k == VK_VOLUME_UP)
            .unwrap() as u8,
    );
    keyboard[key] = Binding::preset(FIRST);
    assert!(cfg.compatible(&keyboard));
    cfg.routines[0].steps[0].binding = media;
    assert!(!cfg.compatible(&keyboard));
    cfg.routines[0].steps[0].binding = Binding::default();
    cfg.ring[0] = media;
    assert!(!cfg.compatible(&keyboard));
    keyboard[key] = Binding::default();
    assert!(cfg.compatible(&keyboard));
}
#[test]
fn radial_hit_testing_including_dead_zones() {
    for i in 0..8 {
        let a = i as f64 * std::f64::consts::FRAC_PI_4;
        assert_eq!(paint::sector(a.sin() * 0.75, -a.cos() * 0.75), Some(i));
    }
    for (x, y) in [(0., 0.), (0.2, 0.), (1., 1.), (-1.1, 0.)] {
        assert_eq!(paint::sector(x, y), None)
    }
}
#[test]
fn text_is_exclusive_and_spotlight_is_ring_only() {
    let mut cfg = Actions::default();
    for id in SPOT..=MAGNIFY {
        cfg.ring[0] = Binding::preset(id);
        assert!(cfg.valid());
        assert!(cfg.plan(cfg.ring[0]).is_empty());
    }
    let text = Step {
        text: Some("Example 🖋".into()),
        wait: 50,
        binding: Binding::default(),
    };
    cfg.routines[3].steps[0] = text.clone();
    assert!(cfg.valid());
    assert_eq!(cfg.plan(Binding::preset(FIRST + 3)), [text]);
    cfg.routines[3].steps[0].binding = Binding::preset(5);
    assert!(!cfg.valid());
    cfg.routines[3].steps[0].binding = Binding::default();
    cfg.routines[3].steps[0].text = Some("line\nbreak".into());
    assert!(!cfg.valid());
}
