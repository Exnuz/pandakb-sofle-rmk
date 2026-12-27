//! Runs production morse.rs + held_buffer.rs + Vial conversion.
//! Clock, keymap storage and final action/HID sinks are host adapters; outer keyboard arbitration is not simulated.
#![allow(dead_code, non_snake_case, unexpected_cfgs, unused_variables)]
extern crate self as embassy_time;
macro_rules! debug {
    ($($t:tt)*) => {};
}
macro_rules! info {
    ($($t:tt)*) => {};
}
macro_rules! warn {
    ($($t:tt)*) => {};
}
macro_rules! error {
    ($($t:tt)*) => {};
}
thread_local! {static CLOCK:core::cell::Cell<u64>=const{core::cell::Cell::new(0)};}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Instant(u64);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Duration(u64);
impl Instant {
    pub fn now() -> Self {
        Self(CLOCK.with(|c| c.get()))
    }
    pub fn saturating_duration_since(self, old: Self) -> Duration {
        Duration(self.0.saturating_sub(old.0))
    }
}
impl Duration {
    pub const fn from_millis(ms: u64) -> Self {
        Self(ms)
    }
}
impl core::ops::Add<Duration> for Instant {
    type Output = Self;
    fn add(self, d: Duration) -> Self {
        Self(self.0 + d.0)
    }
}
fn clock(ms: u64) {
    CLOCK.with(|c| c.set(ms));
}
fn run<F: core::future::Future>(f: F) -> F::Output {
    let mut f = core::pin::pin!(f);
    let mut cx = core::task::Context::from_waker(std::task::Waker::noop());
    match f.as_mut().poll(&mut cx) {
        core::task::Poll::Ready(v) => v,
        _ => panic!("unexpected host wait"),
    }
}
pub mod event {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct KeyboardEventPos(pub u8, pub u8);
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct KeyboardEvent {
        pub pos: KeyboardEventPos,
        pub pressed: bool,
    }
    impl KeyboardEvent {
        pub fn key(row: u8, col: u8, pressed: bool) -> Self {
            Self {
                pos: KeyboardEventPos(row, col),
                pressed,
            }
        }
    }
}
use rmk_types::{
    action::{Action, KeyAction, LightAction},
    keycode::{HidKeyCode, KeyCode},
    morse::{Morse, MorseProfile},
};
mod panda_lighting {
    use super::LightAction;
    pub fn to_keycode(_: LightAction) -> Option<u16> {
        None
    }
    pub fn from_keycode(_: u16) -> Option<LightAction> {
        None
    }
}
#[path = "../../rmk-ui-core/rmk/src/host/via/keycode_convert.rs"]
mod convert;
#[path = "../../rmk-ui-core/rmk/src/keyboard/held_buffer.rs"]
pub mod held_buffer;
#[path = "../../rmk-ui-core/rmk/src/keyboard/morse.rs"]
mod production_morse;
pub mod keymap {
    use super::*;
    pub struct KeyMap {
        pub dance: Morse,
        pub neighbour: KeyAction,
    }
    impl KeyMap {
        pub fn get_morse(&self, i: usize) -> Option<Morse> {
            (i == 0).then(|| self.dance.clone())
        }
        pub fn morse_profile(&self, _: u8) -> MorseProfile {
            self.dance.profile
        }
        pub fn morse_default_profile(&self) -> MorseProfile {
            self.dance.profile
        }
        pub fn morse_enable_flow_tap(&self) -> bool {
            false
        }
        pub fn get_action_with_layer_cache(&self, _: event::KeyboardEvent) -> KeyAction {
            self.neighbour
        }
    }
}
pub mod keyboard {
    pub use super::held_buffer;
    use super::*;
    pub struct Keyboard<'a> {
        pub keymap: &'a keymap::KeyMap,
        pub held_buffer: held_buffer::HeldBuffer,
        pub output: Vec<(Action, bool)>,
    }
    impl<'a> Keyboard<'a> {
        pub fn new(keymap: &'a keymap::KeyMap) -> Self {
            Self {
                keymap,
                held_buffer: held_buffer::HeldBuffer::new(),
                output: Vec::new(),
            }
        }
        pub async fn process_key_action_normal(&mut self, a: Action, e: event::KeyboardEvent) {
            self.output.push((a, e.pressed));
        }
        pub async fn process_key_action_tap(&mut self, a: Action, e: event::KeyboardEvent) {
            if e.pressed {
                self.output.push((a, true));
                self.output.push((a, false));
            }
        }
    }
}
fn action(code: u16) -> Action {
    convert::from_via_keycode(code).to_action()
}
fn map(tap: u16, hold: u16) -> keymap::KeyMap {
    let mut profile = MorseProfile::default();
    profile.set_hold_timeout_ms(200);
    profile.set_gap_timeout_ms(200);
    profile.set_quick_tap_timeout_ms(0);
    keymap::KeyMap {
        dance: Morse::new_from_vial(action(tap), action(hold), Action::No, Action::No, profile),
        neighbour: KeyAction::Single(Action::Key(KeyCode::Hid(HidKeyCode::A))),
    }
}
#[test]
fn mute_tap_and_menu_hold_use_real_morse_transitions() {
    let map = map(0x7f, 0x7e10); // HID Mute and Panda Menu USER16
    assert_eq!(action(0x7e10), Action::User(16));
    let mut k = keyboard::Keyboard::new(&map);
    clock(0);
    run(k.process_key_action_morse(
        &KeyAction::Morse(0),
        event::KeyboardEvent::key(0, 0, true),
        Instant::now(),
    ));
    clock(50);
    run(k.process_key_action_morse(
        &KeyAction::Morse(0),
        event::KeyboardEvent::key(0, 0, false),
        Instant::now(),
    ));
    assert_eq!(k.output, vec![(action(0x7f), true), (action(0x7f), false)]);
    assert!(k.held_buffer.is_empty());
    let mut k = keyboard::Keyboard::new(&map);
    clock(1000);
    run(k.process_key_action_morse(
        &KeyAction::Morse(0),
        event::KeyboardEvent::key(0, 0, true),
        Instant::now(),
    ));
    clock(1200);
    let held = k.held_buffer.keys[0];
    run(k.handle_morse_timeout(&held));
    assert_eq!(k.output, vec![(Action::User(16), true)]);
    clock(1300);
    run(k.process_key_action_morse(
        &KeyAction::Morse(0),
        event::KeyboardEvent::key(0, 0, false),
        Instant::now(),
    ));
    assert_eq!(
        k.output,
        vec![(Action::User(16), true), (Action::User(16), false)]
    );
    assert!(k.held_buffer.is_empty());
}
#[test]
fn slash_and_shifted_slash_survive_conversion_and_morse_hold() {
    assert_eq!(
        convert::to_via_keycode(KeyAction::Single(action(0x38))),
        0x38
    );
    assert_eq!(
        convert::to_via_keycode(KeyAction::Single(action(0x0238))),
        0x0238
    );
    let map = map(0x38, 0x0238);
    let mut k = keyboard::Keyboard::new(&map);
    clock(0);
    run(k.process_key_action_morse(
        &KeyAction::Morse(0),
        event::KeyboardEvent::key(0, 0, true),
        Instant::now(),
    ));
    clock(200);
    let held = k.held_buffer.keys[0];
    run(k.handle_morse_timeout(&held));
    clock(201);
    run(k.process_key_action_morse(
        &KeyAction::Morse(0),
        event::KeyboardEvent::key(0, 0, false),
        Instant::now(),
    ));
    assert_eq!(
        k.output,
        vec![(action(0x0238), true), (action(0x0238), false)]
    );
}
#[test]
fn fast_neighbour_buffer_flushes_after_tap_in_original_order() {
    let map = map(0x38, 0x7e10);
    let mut k = keyboard::Keyboard::new(&map);
    clock(0);
    run(k.process_key_action_morse(
        &KeyAction::Morse(0),
        event::KeyboardEvent::key(0, 0, true),
        Instant::now(),
    ));
    // This is the real held buffer consumed by morse.rs; outer arbitration's enqueue decision is outside this adapter.
    let neighbour = event::KeyboardEvent::key(0, 1, true);
    k.held_buffer.push(held_buffer::HeldKey::new(
        neighbour,
        map.neighbour,
        held_buffer::KeyState::WaitingCombo,
        Instant(10),
        Instant(250),
    ));
    clock(40);
    run(k.process_key_action_morse(
        &KeyAction::Morse(0),
        event::KeyboardEvent::key(0, 0, false),
        Instant::now(),
    ));
    assert_eq!(k.output, vec![(action(0x38), true), (action(0x38), false)]);
    // Exercise production flush explicitly; deciding when the outer dispatcher calls it is not covered.
    run(k.fire_held_non_morse_keys());
    assert_eq!(
        k.output,
        vec![
            (action(0x38), true),
            (action(0x38), false),
            (map.neighbour.to_action(), true)
        ]
    );
    assert!(k.held_buffer.is_empty());
}
#[test]
fn exact_hold_boundary_and_release_without_timeout_poll() {
    for (time, code) in [(199, 0x38), (200, 0x7e10), (201, 0x7e10)] {
        let map = map(0x38, 0x7e10);
        let mut k = keyboard::Keyboard::new(&map);
        clock(0);
        run(k.process_key_action_morse(
            &KeyAction::Morse(0),
            event::KeyboardEvent::key(0, 0, true),
            Instant::now(),
        ));
        clock(time);
        run(k.process_key_action_morse(
            &KeyAction::Morse(0),
            event::KeyboardEvent::key(0, 0, false),
            Instant::now(),
        ));
        assert_eq!(k.output, vec![(action(code), true), (action(code), false)]);
    }
}

#[path = "../../rmk-ui-core/rmk/src/keyboard/ownership.rs"]
mod ownership;

#[test]
fn layer_owners_preserve_held_and_latched_layers() {
    let mut l = ownership::Layers::default();
    assert_eq!(l.hold(3, true, false), Some(true));
    assert_eq!(l.hold(3, true, true), None);
    assert_eq!(l.hold(3, false, true), None);
    assert_eq!(l.hold(3, false, true), Some(false));
    assert_eq!(l.hold(3, true, true), None);
    assert_eq!(l.hold(3, false, true), None);
    assert_eq!(l.hold(3, true, true), None);
    assert!(l.toggle_held(3));
    assert_eq!(l.hold(3, false, true), Some(false));
}

#[test]
fn tt_roundtrip_and_hold_and_user34() {
    for code in (0x52c0..=0x52df).chain([0x7e22]) {
        assert_eq!(
            convert::to_via_keycode(convert::from_via_keycode(code)),
            code
        );
    }
    let mut tt = ownership::TapToggle::default();
    for i in 0..5 {
        assert!(!tt.update(2, true, i * 80, 200));
        assert_eq!(tt.update(2, false, i * 80 + 20, 200), i == 4);
    }
    for i in 0..6 {
        assert!(!tt.update(2, true, 500 + i * 300, 200));
        assert!(!tt.update(2, false, 700 + i * 300, 200));
    }
}

#[test]
fn dance_rejects_nested_composites_before_writing() {
    for code in [0x5701, 0x2404, 0x4104, 0x0001] {
        assert!(!convert::dance_action_supported(code));
    }
    for code in [0, 4, 0x7e10, 0x7e22, 0x0238] {
        assert!(convert::dance_action_supported(code));
    }
}

#[test]
fn macro_ownership_separates_a_b_and_ignores_duplicate_ups() {
    let mut slots = ownership::MacroOwners::default();
    let a = slots.update(action(4), true).unwrap();
    let b = slots.update(action(5), true).unwrap();
    assert_ne!(a, b);
    assert_eq!(slots.update(action(4), false), Some(a));
    assert_eq!(slots.update(action(4), false), None);
    assert_eq!(slots.update(action(5), false), Some(b));
}

#[test]
fn recovered_dance_cancels_pending_mute_but_unwinds_a_held_shift() {
    let map = map(0xa8, 0xe1);
    let mut k = keyboard::Keyboard::new(&map);
    let e = event::KeyboardEvent::key(9, 5, true);
    clock(0);
    run(k.process_key_action_morse(&KeyAction::Morse(0), e, Instant::now()));
    assert_eq!(k.held_buffer.cancel_dance(e.pos), None);
    assert!(k.held_buffer.is_empty() && k.output.is_empty());
    run(k.process_key_action_morse(&KeyAction::Morse(0), e, Instant::now()));
    let held = k.held_buffer.keys[0];
    clock(210);
    run(k.handle_morse_timeout(&held));
    assert_eq!(k.held_buffer.cancel_dance(e.pos), Some(action(0xe1)));
    assert_eq!(k.held_buffer.cancel_dance(e.pos), None);
}

#[test]
fn triggering_cd_keeps_unrelated_a() {
    let mut b = held_buffer::HeldBuffer::new();
    for code in [4u8, 6, 7] {
        b.push(held_buffer::HeldKey::new(
            event::KeyboardEvent::key(0, code, true),
            KeyAction::Single(action(code.into())),
            held_buffer::KeyState::WaitingCombo,
            Instant(code.into()),
            Instant(99),
        ));
    }
    b.consume_chord(&[KeyAction::Single(action(6)), KeyAction::Single(action(7))]);
    assert_eq!(b.keys.len(), 1);
    assert_eq!(b.keys[0].action, KeyAction::Single(action(4)));
}

#[test]
fn restored_mute_and_system_are_filtered_but_modifiers_recover() {
    use rmk_types::keycode::HidKeyCode::*;
    for key in [
        AudioMute,
        KbMute,
        SystemSleep,
        SystemPower,
        KbPower,
        MediaPlayPause,
    ] {
        assert!(ownership::suppress_restored_key(key));
    }
    for key in [LShift, RCtrl, A] {
        assert!(!ownership::suppress_restored_key(key));
    }
}

#[test]
fn deadlines_survive_arbitration_reordering() {
    let mut buffer = held_buffer::HeldBuffer::new();
    for at in [120, 30, 70] {
        buffer.push_without_sort(held_buffer::HeldKey::new(
            event::KeyboardEvent::key(2, 0, true),
            KeyAction::Morse(0),
            held_buffer::KeyState::WaitingCombo,
            Instant(0),
            Instant(at),
        ));
    }
    assert_eq!(
        buffer.next_timeout(|_| true).unwrap().timeout_time,
        Instant(30)
    );
}
