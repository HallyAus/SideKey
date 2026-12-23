use super::*;

#[test]
fn current_lock_wins_until_expiry_and_a_second_tap_always_updates() {
    let now = Instant::now();
    let overlay = Overlay::default();
    let until = now + Duration::from_millis(1400);
    overlay.active.set(Some((until, Priority::Lock)));
    assert!(!overlay.accepts(Priority::Profile, now));
    assert!(!overlay.accepts(Priority::Status, now));
    assert!(!overlay.accepts(Priority::Precision, now));
    assert!(overlay.accepts(Priority::Lock, now));
    assert!(overlay.accepts(Priority::Profile, until));
    overlay.active.set(Some((until, Priority::Status)));
    assert!(!overlay.accepts(Priority::Profile, now));
    assert!(overlay.accepts(Priority::Lock, now));
}

#[test]
fn titles_name_each_key_and_state_without_relying_on_colour() {
    assert_eq!(
        Content::Locks(&[(0, true), (1, false), (2, true)]).title(),
        "Caps Lock on, Num Lock off, Scroll Lock on"
    );
    assert_eq!(Content::Locks(&[(0, false)]).title(), "Caps Lock off");
}

#[test]
fn hidden_click_through_window_accepts_successive_layered_updates() {
    unsafe {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1024,
            bottom: 720,
        };
        let window = popup(work, &wide("SideKey test"));
        assert!(!window.is_null());
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        let first = paint::Surface::new(
            96,
            work,
            &Content::Locks(&[(0, true)]),
            Appearance::default(),
        )
        .unwrap();
        let second = paint::Surface::new(
            96,
            work,
            &Content::Locks(&[(0, false)]),
            Appearance::default(),
        )
        .unwrap();
        let updated = first.display(window, 0.1)
            && first.display(window, 1.)
            && second.display(window, 1.)
            && second.display(window, 0.5);
        let hidden = IsWindowVisible(window) == 0;
        DestroyWindow(window);
        assert!(updated && hidden);
        let required = WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW;
        assert_eq!(style & required, required);
    }
}

#[test]
fn motion_sleeps_through_hold_and_replacements_show_immediately() {
    let ms = Duration::from_millis;
    let initial = frame(ms(0), ms(1400), true);
    assert!(initial.0 > 0. && initial.0 < frame(ms(80), ms(1320), true).0);
    assert_eq!(initial.1, 16);
    assert_eq!(frame(ms(0), ms(1400), false), (1., 1225));
    assert_eq!(frame(ms(200), ms(1200), true), (1., 1025));
    assert_eq!(frame(ms(1225), ms(175), true), (1., 16));
    let half = frame(ms(1312), ms(88), true).0;
    assert!((0.49..0.51).contains(&half));
    assert_eq!(frame(ms(1400), ms(0), true).0, 0.);
}
