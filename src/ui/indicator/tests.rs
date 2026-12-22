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
        let first = paint::present(window, 96, work, &Content::Locks(&[(0, true)]));
        let second = paint::present(window, 96, work, &Content::Locks(&[(0, false)]));
        let hidden = IsWindowVisible(window) == 0;
        DestroyWindow(window);
        assert!(first && second && hidden);
        let required = WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW;
        assert_eq!(style & required, required);
    }
}
