//! Actual dynamic HID press-binding state used by Again/Repeat/GraveEscape.
#![allow(dead_code)]
#[path = "../../rmk-ui-core/rmk/src/panda_input.rs"]
mod input;
#[path = "../../rmk-ui-core/rmk/src/panda_wpm.rs"]
mod wpm;
#[test]
fn repeat_release_uses_press_code_after_last_key_changes() {
    let mut keys = input::DynamicKeys::default();
    assert_eq!(keys.resolve(1, true, 4), Some(4));
    assert_eq!(keys.resolve(2, true, 5), Some(5));
    assert_eq!(keys.resolve(1, false, 5), Some(4));
    assert_eq!(keys.resolve(2, false, 6), Some(5));
    assert_eq!(keys.resolve(1, false, 4), None);
}
#[test]
fn grave_escape_modifier_changes_do_not_change_release() {
    let mut keys = input::DynamicKeys::default();
    assert_eq!(keys.resolve(1, true, 41), Some(41));
    assert_eq!(keys.resolve(1, false, 53), Some(41));
    assert_eq!(keys.resolve(1, true, 53), Some(53));
    assert_eq!(keys.resolve(1, false, 41), Some(53));
}
#[test]
fn bounded_bindings_drop_unowned_press_release_safely() {
    let mut keys = input::DynamicKeys::default();
    for id in 0..16 {
        assert_eq!(keys.resolve(id, true, 4), Some(4));
    }
    assert_eq!(keys.resolve(16, true, 5), None);
    assert_eq!(keys.resolve(16, false, 4), None);
    for id in 0..16 {
        assert_eq!(keys.resolve(id, false, 5), Some(4));
    }
}
#[test]
fn text_filter_accepts_shift_but_rejects_effective_shortcuts() {
    assert!(wpm::is_text(4, 2));
    for mask in [1, 4, 8, 16, 128] {
        assert!(!wpm::is_text(4, mask));
    }
    assert!(wpm::is_text(4, 0x41));
}
