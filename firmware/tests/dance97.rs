//! Runs production morse, chord arbitration, macro cancellation, report queue and Vial conversion.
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
    pub fn elapsed(self) -> Duration {
        Self::now().saturating_duration_since(self)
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
    for _ in 0..8 {
        if let core::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
    panic!("unexpected host wait")
}
#[path = "../../rmk-ui-core/rmk/src/event/local_marker.rs"]
mod local_marker;

pub mod event {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct KeyboardEventPos(pub u8, pub u8);
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct KeyboardEvent {
        pub pos: KeyboardEventPos,
        pub pressed: bool,
        pub local: [u8; 2],
    }
    impl KeyboardEvent {
        pub fn key(row: u8, col: u8, pressed: bool) -> Self {
            Self {
                pos: KeyboardEventPos(row, col),
                pressed,
                local: [0; 2],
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
pub const COMBO_MAX_NUM: usize = 8;
#[path = "../../rmk-ui-core/rmk/src/keyboard_macros.rs"]
mod keyboard_macros;
#[path = "../../rmk-ui-core/rmk/src/keyboard/oneshot.rs"]
mod oneshot;
#[path = "../../rmk-ui-core/rmk/src/keyboard/chords.rs"]
mod production_chords;
#[path = "../../rmk-ui-core/rmk/src/keyboard/macro_route.rs"]
mod production_route;
const MACRO_SPACE_SIZE: usize = 256;
mod hid {
    #[derive(Default, Clone, Copy)]
    pub struct KeyboardReport {
        pub keycodes: [u8; 6],
        pub modifier: u8,
        pub reserved: u8,
    }
    pub enum Report {
        KeyboardReport(KeyboardReport),
    }
}
mod state {
    thread_local! { pub static SWITCHED:core::cell::Cell<bool>=const{core::cell::Cell::new(false)}; }
    pub fn take_switch() -> bool { SWITCHED.replace(false) }
    thread_local! { pub static GENERATION:core::cell::Cell<u32>=const{core::cell::Cell::new(0)}; }
    pub fn route_generation() -> u32 {
        GENERATION.with(|g| g.get())
    }
}
pub mod keymap {
    use super::*;
    pub(crate) fn fill_vec<T: Default + Clone, const N: usize>(vector: &mut heapless::Vec<T, N>) {
        vector.resize(vector.capacity(), T::default()).unwrap();
    }
    pub struct Settings {
        pub activate_on_keypress: bool,
    }
    pub struct KeyMap {
        pub combos: core::cell::RefCell<[Option<combo::Combo>; COMBO_MAX_NUM]>,
        pub dance: Morse,
        pub neighbour: KeyAction,
    }
    impl KeyMap {
        pub fn get_activated_layer(&self) -> u8 {
            0
        }
        pub fn one_shot_modifiers_config(&self) -> Settings {
            Settings {
                activate_on_keypress: true,
            }
        }
        pub fn one_shot_timeout(&self) -> Duration {
            Duration(100)
        }
        pub fn combo_timeout(&self) -> Duration {
            Duration(50)
        }
        pub fn combo_prior_idle_time(&self) -> Option<Duration> {
            None
        }
        pub fn with_combos_mut<R>(&self, f: impl FnOnce(&mut [Option<combo::Combo>]) -> R) -> R {
            f(&mut self.combos.borrow_mut()[..])
        }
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
thread_local! { static FRESH:core::cell::Cell<bool>=const{core::cell::Cell::new(true)}; }
pub mod keyboard {
    pub use super::held_buffer;
    use super::*;
    pub(crate) use super::{combo, ownership};
    pub struct Keyboard<'a> {
        pub keymap: &'a keymap::KeyMap,
        pub held_buffer: held_buffer::HeldBuffer,
        pub output: Vec<(Action, bool)>,
        pub dispatched: Vec<event::KeyboardEvent>,
        pub last_press_time: Instant,
        pub(crate) osm_state: oneshot::OneShotMods,
        pub(crate) osl_state: oneshot::OneShotLayers,
        pub osm_deadline: Option<Instant>,
        pub osl_deadline: Option<Instant>,
        pub layers: u32,
        pub reports: Vec<hid::KeyboardReport>,
        pub base: hid::KeyboardReport,
        pub macro_program: [u8; MACRO_SPACE_SIZE],
        pub macro_wait_until: Option<Instant>,
        pub macro_acquired: u16,
        pub cancelled_chord: heapless::Vec<event::KeyboardEventPos, 64>,
        pub macro_generation: u32,
        pub macro_cursor: Option<(usize, usize, Instant)>,
        pub macro_step: bool,
        pub resync_active: bool,
        pub(crate) macro_owners: ownership::MacroOwners,
        pub(crate) media: ownership::UsageOwners,
        pub(crate) system: ownership::UsageOwners,
    }
    impl<'a> Keyboard<'a> {
        pub fn reset_destination(&mut self) {
            self.base = Default::default();
        }
        pub fn new(keymap: &'a keymap::KeyMap) -> Self {
            Self {
                keymap,
                held_buffer: held_buffer::HeldBuffer::new(),
                output: Vec::new(),
                dispatched: Vec::new(),
                last_press_time: Instant::now(),
                osm_state: Default::default(),
                osl_state: Default::default(),
                osm_deadline: None,
                osl_deadline: None,
                layers: 0,
                reports: Vec::new(),
                base: Default::default(),
                macro_program: [0; MACRO_SPACE_SIZE],
                macro_wait_until: None,
                macro_acquired: 0,
                cancelled_chord: Default::default(),
                macro_generation: state::route_generation(),
                macro_cursor: None,
                macro_step: false,
                resync_active: false,
                macro_owners: ownership::MacroOwners::default(),
                media: Default::default(),
                system: Default::default(),
            }
        }
        pub fn hold_layer(&mut self, l: u8, down: bool) {
            if down {
                self.layers |= 1 << l;
            } else {
                self.layers &= !(1 << l);
            }
        }
        pub async fn send_keyboard_report_with_resolved_modifiers(&mut self, pressed: bool) {
            self.reports.push(hid::KeyboardReport {
                modifier: self.osm_state.bits(pressed && !self.resync_active),
                ..self.base
            });
        }
        pub fn build_keyboard_report(&mut self, _: bool) -> hid::KeyboardReport {
            self.base
        }
        pub async fn send_report(&mut self, hid::Report::KeyboardReport(report): hid::Report) {
            self.reports.push(report);
        }
        pub async fn process_key_action(
            &mut self,
            a: &KeyAction,
            e: event::KeyboardEvent,
            is_combo: bool,
            _: Instant,
        ) {
            assert_eq!(is_combo, e.pos.0 == ownership::COMBO_ROW);
            self.dispatched.push(e);
            self.process_key_action_normal(a.to_action(), e).await;
        }
        pub fn confirmed_since(_: &held_buffer::HeldKey, _: Instant) -> bool {
            FRESH.with(|f| f.get())
        }
        pub fn buffered_action(&self, key: &held_buffer::HeldKey) -> KeyAction {
            self.keymap.get_action_with_layer_cache(key.event)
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
        combos: Default::default(),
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
    for layer in [1, 2] {
        let mut tt = ownership::TapToggle::default();
        let mut levels = ownership::Layers::default();
        let mut active = false;
        let mut edge = |down, at| {
            let e = event::KeyboardEvent::key(if layer == 1 {4} else {9}, 3, down);
            if tt.update(layer, e, at, 1, 250) {
                assert!(levels.toggle_held(layer));
            }
            if let Some(on) = levels.hold(layer, down, active) { active = on; }
            active
        };
        assert!(edge(true, 0));
        assert!(!edge(false, 5000));
        assert!(edge(true, 5050));
        assert!(!edge(false, 5100));
        assert!(edge(true, 5200));
        assert!(edge(false, 5250));
        assert!(edge(true, 6000));
        assert!(edge(false, 8000));
        assert!(edge(true, 9000));
        assert!(edge(false, 9040));
        assert!(edge(true, 9090));
        assert!(!edge(false, 9130));
    }
}

#[test]
fn tt_double_requires_same_owner_session_and_two_short_taps() {
    for dt in [249, 250, 251] {
        for (row, generation) in [(4,1),(3,1),(4,2)] {
            let mut tt = ownership::TapToggle::default();
            let e = |r,d| event::KeyboardEvent::key(r,3,d);
            assert!(!tt.update(1,e(4,true),u64::MAX-49,1,250));
            assert!(!tt.update(1,e(4,false),0,1,250));
            assert!(!tt.update(1,e(row,true),dt,generation,250));
            assert_eq!(tt.update(1,e(row,false),dt+30,generation,250),
                       row==4 && generation==1 && dt<250);
        }
        let mut tt = ownership::TapToggle::default();
        for n in 0..6 {
            let mut down = event::KeyboardEvent::key(9,3,true);
            down.set_duration(51);
            let mut up = event::KeyboardEvent::key(9,3,false);
            up.set_duration(dt as u16 + 1);
            assert!(!tt.update(2,down,n*600,1,250));
            assert_eq!(tt.update(2,up,n*600+1,1,250),dt<250 && n%2==1);
        }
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
    b.consume_chord(&[
        Some(event::KeyboardEventPos(0, 6)),
        Some(event::KeyboardEventPos(0, 7)),
    ]);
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

#[path = "../../rmk-ui-core/rmk/src/keyboard/combo.rs"]
mod combo;
#[path = "../../rmk-ui-core/rmk/src/panda_input.rs"]
mod input;
#[path = "../../rmk-ui-core/rmk/src/panda_override.rs"]
mod overrides;

#[test]
fn chord_has_the_same_owner_in_both_release_orders() {
    let a = KeyAction::Single(action(4));
    let b = KeyAction::Single(action(5));
    let output = KeyAction::Single(action(0x021b)); // Shift + X
    for (first, last) in [(a, b), (b, a)] {
        let mut chord = combo::Combo::new(combo::ComboConfig::new([a, b], output, None));
        let mut weak = input::WeakModifiers::default();
        for (i, key) in [a, b].iter().enumerate() {
            assert!(chord.update(key, event::KeyboardEvent::key(2, i as u8, true), 0));
        }
        assert_eq!(chord.trigger(), output);
        let press = ownership::combo_event(3, true);
        let physical = event::KeyboardEvent::key(3, 2, true);
        assert_ne!(physical.pos, press.pos);
        assert_ne!(ownership::combo_event(2, true).pos, press.pos);
        let owner = |e: event::KeyboardEvent| u32::from(e.pos.0) << 8 | u32::from(e.pos.1);
        assert_eq!(weak.update(owner(press), 2, true), 2);
        assert!(!chord.update_released(event::KeyboardEventPos(2, u8::from(first == b))));
        assert!(chord.update_released(event::KeyboardEventPos(2, u8::from(last == b))));
        let release = ownership::combo_event(3, false);
        assert_eq!(press.pos, release.pos);
        assert_eq!(weak.update(owner(release), 2, false), 0);
    }
}

#[test]
fn unconfirmed_menu_hold_retries_and_can_be_cancelled_without_a_tap() {
    let map = map(0x7f, 0x7e10);
    let e = event::KeyboardEvent::key(9, 5, true);
    for recovered in [false, true] {
        let mut k = keyboard::Keyboard::new(&map);
        clock(0);
        run(k.process_key_action_morse(&KeyAction::Morse(0), e, Instant::now()));
        FRESH.with(|f| f.set(false));
        for at in [200, 240, 280] {
            clock(at);
            let held = k.held_buffer.keys[0];
            run(k.handle_morse_timeout(&held));
            assert_eq!(k.held_buffer.keys[0].timeout_time, Instant(at + 40));
            assert!(k.output.is_empty());
        }
        FRESH.with(|f| f.set(true));
        if recovered {
            clock(320);
            let held = k.held_buffer.keys[0];
            run(k.handle_morse_timeout(&held));
            assert_eq!(k.output, vec![(Action::User(16), true)]);
            assert_eq!(k.held_buffer.cancel_dance(e.pos), Some(Action::User(16)));
        } else {
            assert_eq!(k.held_buffer.cancel_dance(e.pos), None);
            assert!(k.output.is_empty());
        }
    }
}

#[test]
fn to_and_osl_release_do_not_steal_a_held_layer() {
    let mut l = ownership::Layers::default();
    assert_eq!(l.hold(3, true, false), Some(true)); // MO
    assert_eq!(l.hold(3, true, true), None); // OSL
    assert_eq!(l.hold(3, false, true), None); // OSL expires
    l.select_only(3);
    assert_eq!(l.hold(3, false, true), None); // MO up after TO(3)
    assert_eq!(l.hold(3, true, true), None);
    l.select_only(2);
    assert_eq!(l.hold(3, false, false), Some(false));
}

#[test]
fn route_abort_drains_every_macro_owner_exactly_once() {
    let mut owners = ownership::MacroOwners::default();
    for code in 4..20 {
        assert_eq!(owners.update(action(code), true), Some((code - 4) as u8));
    }
    for code in (4..20).rev() {
        assert_eq!(owners.pop(), Some(((code - 4) as u8, action(code))));
        assert_eq!(owners.update(action(code), false), None);
    }
    assert_eq!(owners.pop(), None);
    assert_eq!(owners.update(action(4), true), Some(0));
}

#[test]
fn text_question_mark_does_not_replace_or_deactivate_physical_override() {
    let mut rules = [overrides::Rule::default(); overrides::COUNT];
    rules[0] = overrides::Rule::decode([0x38, 0, 0x31, 0, 1, 0, 2, 0, 2, 0x81]);
    let mut state = overrides::State::default();
    state.press(0, 0x38, 0, 0);
    let raw = [0x38, 0, 0, 0, 0, 0];
    let base = state.report(&rules, raw, 2, 2, 0, 0);
    assert_eq!(base, ([0x31, 0, 0, 0, 0, 0], 0));
    assert_eq!(
        ownership::text_keys(base.0, 0x38, true),
        Some(([0x31, 0x38, 0, 0, 0, 0], 2))
    );
    assert_eq!(state.report(&rules, raw, 2, 2, 0, 1), base);
    assert_eq!(ownership::text_keys([4, 5, 6, 7, 8, 9], 0x38, true), None);
}

#[test]
fn actual_combo_dispatch_preserves_physical_x_and_does_not_repeat() {
    use event::KeyboardEvent;
    let a = KeyAction::Single(action(4));
    let b = KeyAction::Single(action(5));
    let x = KeyAction::Single(action(0x1b));
    for reverse in [false, true] {
        for delayed in [false, true] {
            let map = map(4, 5);
            let mut k = keyboard::Keyboard::new(&map);
            let mut table = map.combos.borrow_mut();
            table[3] = Some(combo::Combo::new(combo::ComboConfig::new([a, b], x, None)));
            if delayed {
                table[6] = Some(combo::Combo::new(combo::ComboConfig::new(
                    [a, b, KeyAction::Single(action(6))],
                    x,
                    None,
                )));
            }
            drop(table);
            let physical = KeyboardEvent::key(3, 2, true);
            let key = |i: u8, d: bool| KeyboardEvent::key(1, i, d);
            for (i, key_action) in [(0, a), (1, b)] {
                assert!(run(k.process_combo(&key_action, key(i, true), Instant::now())).is_none());
            }
            if delayed {
                assert!(k.dispatched.is_empty());
            }
            let order = if reverse {
                [(1, b), (0, a)]
            } else {
                [(0, a), (1, b)]
            };
            for (i, key_action) in [order[0], order[0], order[1]] {
                assert!(run(k.process_combo(&key_action, key(i, false), Instant::now())).is_none());
            }
            assert_eq!(
                k.output,
                vec![(x.to_action(), true), (x.to_action(), false)]
            );
            assert_eq!(k.dispatched.len(), 2);
            let press = k.dispatched[0];
            let release = k.dispatched[1];
            let mut slots = [Some(physical), Some(press), None, None, None, None];
            let mut codes = [HidKeyCode::No; 6];
            codes[0..2].fill(HidKeyCode::X);
            assert_eq!(
                ownership::release_slot(&slots, &codes, release, HidKeyCode::X),
                Some(1)
            );
            slots[1] = None;
            assert_eq!(
                ownership::release_slot(&slots, &codes, release, HidKeyCode::X),
                None
            );
            assert_eq!(
                ownership::release_slot(
                    &slots,
                    &codes,
                    KeyboardEvent::key(3, 2, false),
                    HidKeyCode::X
                ),
                Some(0)
            );
        }
    }
}

#[test]
fn reconnect_to_same_output_cancels_delay_and_releases_only_once() {
    let map = map(4, 5);
    let mut k = keyboard::Keyboard::new(&map);
    k.macro_cursor = Some((0, 5, Instant(2000)));
    k.macro_owners.update(action(0xe1), true);
    run(k.sync_macro_route());
    assert!(k.macro_cursor.is_some() && k.output.is_empty());
    state::GENERATION.with(|g| g.set(g.get() + 2)); // disconnect and return to same host before the next poll
    run(k.sync_macro_route());
    run(k.sync_macro_route());
    assert!(k.macro_cursor.is_none());
    assert_eq!(k.output, vec![(action(0xe1), false)]);
    assert!(!k.resync_active && !k.macro_step);
    assert_eq!(k.macro_generation, state::route_generation());
}

#[path = "../../rmk-ui-core/rmk/src/keyboard/report_queue.rs"]
mod report_queue;

#[test]
fn full_report_queue_never_replays_previous_macro_enter_on_same_transport() {
    use embassy_sync::{blocking_mutex::raw::NoopRawMutex, channel::Channel};
    for changed in [false, true] {
        let q = Channel::<NoopRawMutex, u8, 1>::new();
        q.try_send(0x04).unwrap();
        let mut pending = core::pin::pin!(report_queue::send(&q, 0x28, state::route_generation()));
        let mut cx = core::task::Context::from_waker(std::task::Waker::noop());
        assert!(pending.as_mut().poll(&mut cx).is_pending());
        assert_eq!(q.try_receive().unwrap(), 0x04);
        if changed {
            state::GENERATION.with(|g| g.set(g.get().wrapping_add(2)));
        }
        assert!(pending.as_mut().poll(&mut cx).is_ready());
        assert_eq!(
            q.try_receive().ok(),
            if changed { None } else { Some(0x28) }
        );
    }
}

fn chord_event(k: &mut keyboard::Keyboard<'_>, code: u16, col: u8, down: bool, snapshot: bool) {
    let a = KeyAction::Single(action(code));
    let mut e = event::KeyboardEvent::key(9, col, down);
    e.set_resync(snapshot);
    k.resync_active = snapshot;
    if let Some(to_send) = run(k.process_combo(&a, e, Instant::now())) {
        run(k.process_key_action(&to_send, e, false, Instant::now()));
    }
    k.resync_active = false;
}

fn chord_timeout(k: &mut keyboard::Keyboard<'_>) {
    clock(Instant::now().0 + 51);
    if let Some(w) = k.held_buffer.next_timeout(|h| {
        h.state == held_buffer::KeyState::WaitingCombo && h.timeout_time <= Instant::now()
    }) {
        run(k.dispatch_combos(&w.action, w.event));
    }
}

fn chord_map(delayed: bool, output: Action) -> keymap::KeyMap {
    let m = map(4, 5);
    let [a, b, c] = [4, 5, 6].map(|code| KeyAction::Single(action(code)));
    m.combos.borrow_mut()[0] = Some(combo::Combo::new(combo::ComboConfig::new(
        [a, b],
        KeyAction::Single(output),
        None,
    )));
    if delayed {
        m.combos.borrow_mut()[1] = Some(combo::Combo::new(combo::ComboConfig::new(
            [a, b, c],
            KeyAction::Single(action(8)),
            None,
        )));
    }
    m
}

#[test]
fn duplicate_chord_member_and_repress_keep_distinct_positions() {
    for delayed in [false, true] {
        for first in [0, 1] {
            for expiry in [false, true] {
                let m = chord_map(delayed, action(27));
                let mut k = keyboard::Keyboard::new(&m);
                chord_event(&mut k, 4, 0, true, false);
                if expiry {
                    chord_timeout(&mut k);
                }
                chord_event(&mut k, 4, 1, true, false);
                chord_event(&mut k, 4, 1, true, false);
                chord_event(&mut k, 5, 2, true, false);
                chord_event(&mut k, 4, first, false, false);
                chord_timeout(&mut k);
                if first == 1 {
                    chord_event(&mut k, 4, 1, true, false);
                    chord_event(&mut k, 4, 1, false, false);
                }
                chord_event(&mut k, 5, 2, false, false);
                chord_event(&mut k, 4, 1 - first, false, false);
                let mut active = Vec::new();
                for e in &k.dispatched {
                    if e.pressed {
                        assert!(!active.contains(&e.pos));
                        active.push(e.pos);
                    } else {
                        active.remove(active.iter().position(|p| *p == e.pos).unwrap());
                    }
                }
                assert!(active.is_empty());
                let mut expected = [
                    (action(4), true),
                    (action(27), true),
                    (action(4), false),
                    (action(27), false),
                ];
                if first == 1 {
                    expected.swap(2, 3);
                } else if delayed {
                    expected.swap(1, 2);
                }
                assert_eq!(k.output, expected);
                for (e, (a, _)) in k.dispatched.iter().zip(&k.output) {
                    assert_eq!(
                        e.pos,
                        if *a == action(4) {
                            event::KeyboardEventPos(9, 0)
                        } else {
                            ownership::combo_event(0, true).pos
                        }
                    );
                }
            }
        }
    }
}

#[test]
fn snapshot_cannot_complete_or_replay_a_macro_chord() {
    for delayed in [true, false] {
        for both_restored in [false, true] {
            let m = chord_map(delayed, Action::TriggerMacro(0));
            let mut k = keyboard::Keyboard::new(&m);
            chord_event(&mut k, 4, 0, true, false);
            chord_event(&mut k, 5, 1, true, false);
            chord_timeout(&mut k);
            chord_event(&mut k, 4, 0, false, true);
            chord_event(&mut k, 5, 1, false, true);
            chord_event(&mut k, 4, 0, true, true);
            chord_event(&mut k, 5, 1, true, both_restored);
            chord_timeout(&mut k);
            chord_event(&mut k, 4, 0, false, true);
            chord_event(&mut k, 5, 1, false, both_restored);
            assert_eq!(
                k.output
                    .iter()
                    .filter(|x| **x == (Action::TriggerMacro(0), true))
                    .count(),
                1
            );
            assert!(k.held_buffer.is_empty());
        }
    }
}

#[test]
fn snapshot_partial_recovery_and_delayed_chord_reset() {
    for before_deadline in [false, true] {
        let m = chord_map(true, Action::TriggerMacro(0));
        let mut k = keyboard::Keyboard::new(&m);
        chord_event(&mut k, 4, 0, true, false);
        chord_event(&mut k, 5, 1, true, false);
        if !before_deadline {
            chord_timeout(&mut k);
        }
        chord_event(&mut k, 4, 0, false, true);
        chord_event(&mut k, 4, 0, true, true);
        chord_timeout(&mut k);
        chord_event(&mut k, 4, 0, false, true);
        chord_event(&mut k, 5, 1, false, false);
        assert!(k.held_buffer.is_empty());
        assert_eq!(
            k.output
                .iter()
                .filter(|x| **x == (Action::TriggerMacro(0), true))
                .count(),
            usize::from(!before_deadline)
        );
        assert_eq!(
            k.output.iter().filter(|x| **x == (action(4), true)).count(),
            usize::from(before_deadline)
        );
    }
}

#[test]
fn one_shot_mods_per_source_duplicate_mask_release_order_and_resync() {
    use rmk_types::modifier::ModifierCombination as M;
    let m = map(4, 5);
    for masks in [[1, 2], [1, 1], [3, 2]] {
        for first in [0usize, 1] {
            for recovery in [true, false] {
                let mut k = keyboard::Keyboard::new(&m);
                let key = |i: usize, d| event::KeyboardEvent::key(0, i as u8, d);
                for i in [0, 1, 1] {
                    run(k.process_action_osm(M::from_bits(masks[i]), key(i, true)));
                }
                k.update_osm(key(2, true));
                k.update_osm(key(2, false));
                assert_eq!(k.osm_state.bits(false), masks[0] | masks[1]);
                k.resync_active = recovery;
                for _ in 0..2 {
                    run(k.process_action_osm(M::from_bits(masks[first]), key(first, false)));
                }
                k.resync_active = false;
                assert_eq!(k.reports.last().unwrap().modifier, masks[1 - first]);
                assert_eq!(k.osm_state.bits(true), masks[1 - first]);
                run(k.process_action_osm(M::from_bits(masks[1 - first]), key(1 - first, false)));
                assert_eq!(k.osm_state.bits(true), 0);
            }
        }
    }
}

#[test]
fn one_shot_layer_survives_earlier_release_and_expires_at_deadline() {
    let m = map(4, 5);
    for delta in [99, 100, 101] {
        clock(80000);
        let mut k = keyboard::Keyboard::new(&m);
        let key = |i, d| event::KeyboardEvent::key(0, i, d);
        k.update_osl(key(1, true));
        run(k.process_action_osl(3, key(0, true)));
        run(k.process_action_osl(3, key(0, false)));
        k.update_osl(key(1, false));
        k.resync_active = true;
        k.update_osl(key(2, true));
        k.resync_active = false;
        clock(80000 + delta);
        run(k.fire_oneshot_timeout());
        assert_eq!(k.layers, if delta < 100 { 8 } else { 0 });
        k.update_osl(key(3, true));
        assert_eq!(k.layers, 0);
    }
}

#[test]
fn text_macro_waits_for_a_free_usage_and_slot_without_skipping() {
    for base in [[4, 0, 0, 0, 0, 0], [5, 6, 7, 8, 9, 10]] {
        let m = map(4, 5);
        let mut k = keyboard::Keyboard::new(&m);
        k.base.keycodes = base;
        k.macro_program[..6].copy_from_slice(b"abc\x01\x01\x28");
        for _ in 0..2 {
            k.base.keycodes = base;
            k.reports.clear();
            k.output.clear();
            k.macro_cursor = Some((0, 0, Instant::now()));
            run(k.advance_macro());
            assert_eq!(k.macro_cursor.unwrap().1, 0);
            assert!(k.reports.is_empty());
            k.base.keycodes = [0; 6];
            clock(Instant::now().0 + 999);
            while let Some((_, _, at)) = k.macro_cursor {
                clock(Instant::now().0.max(at.0));
                run(k.advance_macro());
            }
            assert_eq!(
                k.reports.iter().map(|r| r.keycodes[0]).collect::<Vec<_>>(),
                [4, 0, 5, 0, 6, 0]
            );
            assert_eq!(k.output, [(action(40), true), (action(40), false)]);
        }
    }
}

#[test]
fn text_wait_timeout_or_route_switch_aborts_suffix_and_releases_owned_downs() {
    for generations in [0, 1, 2] {
        for ms in [1000, 1001] {
            let m = map(4, 5);
            let mut k = keyboard::Keyboard::new(&m);
            k.macro_owners.update(action(0xe0), true);
            k.macro_program[..8].copy_from_slice(b"\x01\x02\xe1ab\x01\x01\x28");
            k.base.keycodes = [4, 0, 0, 0, 0, 0];
            k.macro_cursor = Some((0, 0, Instant::now()));
            run(k.advance_macro());
            clock(Instant::now().0 + 1);
            run(k.advance_macro());
            assert_eq!(k.macro_cursor.unwrap().1, 3);
            state::GENERATION.with(|g| g.set(g.get() + generations));
            clock(Instant::now().0 + if generations > 0 { 12 } else { ms });
            k.base.keycodes = [0; 6];
            run(k.advance_macro());
            assert!(
                k.macro_cursor.is_none() && k.macro_wait_until.is_none() && k.reports.is_empty()
            );
            assert_eq!(k.output[..2], [(action(0xe1), true), (action(0xe1), false)]);
            assert_eq!(k.output.len(), if generations == 0 { 2 } else { 3 });
            assert_eq!(k.macro_owners.pop().is_some(), generations == 0);
        }
    }
}

#[test]
fn route_change_discards_pending_chord_and_armed_taps() {
    let m = chord_map(true, Action::TriggerMacro(0));
    let mut k = keyboard::Keyboard::new(&m);
    run(k.process_action_osl(3, event::KeyboardEvent::key(1, 2, true)));
    run(k.process_action_osl(3, event::KeyboardEvent::key(1, 2, false)));
    for i in [0, 1] {
        chord_event(&mut k, 4 + i as u16, i, true, false);
    }
    state::GENERATION.with(|g| g.set(g.get() + 2));
    run(k.sync_macro_route());
    chord_timeout(&mut k);
    for i in [0, 1] {
        chord_event(&mut k, 4 + i as u16, i, false, false);
    }
    assert_eq!(k.layers, 0);
    assert!(k.output.is_empty());
    assert!(k.cancelled_chord.is_empty());
}

#[test]
fn interrupted_chord_cannot_run_a_release_command_on_the_last_local_up() {
    for reconnect in [false, true] {
        let m = chord_map(false, Action::LayerToggle(3));
        let mut k = keyboard::Keyboard::new(&m);
        chord_event(&mut k, 4, 0, true, false);
        chord_event(&mut k, 5, 1, true, false);
        if reconnect {
            state::GENERATION.with(|g| g.set(g.get() + 1));
            run(k.sync_macro_route());
        }
        chord_event(&mut k, 4, 0, false, !reconnect);
        chord_event(&mut k, 5, 1, false, false);
        assert_eq!(k.dispatched.len(), 2);
        let up = k.dispatched.last().unwrap();
        assert!(!up.pressed && up.resync());
        assert!(!k.resync_active);
    }
}

#[path = "typing_dance49.rs"]
mod typing_dance49;


#[test]
fn route_change_discards_pending_double_tap_and_unconfirmed_hold() {
    for delta in [1,2] {
        for age in [199,200,201] {
            for release in [false,true] {
                clock(0);
                let mut m = map(4, 0x7e10);
                m.dance = Morse::new_from_vial(action(4), action(0x7e10), action(5), Action::No, m.dance.profile);
                let mut k = keyboard::Keyboard::new(&m);
                let key = KeyAction::Morse(0);
                let event = |d| event::KeyboardEvent::key(9, 2, d);
                run(k.process_key_action_morse(&key,event(true),Instant::now()));
                if release {
                    clock(10);
                    run(k.process_key_action_morse(&key,event(false),Instant::now()));
                }
                assert!(!k.held_buffer.is_empty());
                clock(age + if release {10} else {0});
                state::GENERATION.with(|g| g.set(g.get() + delta));
                run(k.sync_macro_route());
                assert!(k.held_buffer.is_empty());
                if !release {
                    assert!(run(k.process_combo(&key,event(false),Instant::now())).is_none());
                }
                assert!(k.cancelled_chord.is_empty());
                assert!(k.output.is_empty());
            }
        }
    }
}
#[test]
fn missing_right_up_cannot_open_an_unconfirmed_menu() {
    for at in [199,200,201] {
        let m = map(4,0x7e10);
        let mut k=keyboard::Keyboard::new(&m);
        clock(0);
        run(k.process_key_action_morse(&KeyAction::Morse(0),event::KeyboardEvent::key(9,2,true),Instant::now()));
        clock(at);
        FRESH.with(|f| f.set(false));
        run(k.process_key_action_morse(&KeyAction::Morse(0),event::KeyboardEvent::key(9,2,false),Instant::now()));
        FRESH.with(|f| f.set(true));
        assert!(k.held_buffer.is_empty());
        assert_eq!(k.output.len(), if at < 200 {2} else {0});
    }
}
#[test]
fn media_owners_share_levels_and_never_resurrect_actions() {
    for row in [5, 253,254] {
        let a = |down| event::KeyboardEvent::key(1,2,down);
        let b = |down| event::KeyboardEvent::key(row,2,down);
        for order in [false,true] {
            let mut s=ownership::UsageOwners::default();
            assert_eq!(s.update(a(true),0xe9,false),Some(0xe9));
            assert_eq!(s.update(a(true),0xe9,false),None);
            assert_eq!(s.update(b(true),0xe9,true),None);
            assert_eq!(s.update(b(false),0xe9,true),None);
            assert_eq!(s.update(b(true),0xe9,false),None);
            assert_eq!(s.update(if order {a(false)} else {b(false)},0xe9,false),None);
            assert_eq!(s.update(if order {b(false)} else {a(false)},0xe9,false),Some(0));
            assert_eq!(s.update(a(true),0xe9,false),Some(0xe9));
            assert_eq!(s.update(b(true),0xe2,false),Some(0xe2));
            assert_eq!(s.update(a(false),0xe9,false),None);
            assert_eq!(s.update(b(false),0xe2,false),Some(0));
        }
    }
}

#[allow(dead_code)]
#[path = "../../rmk-ui-core/rmk/src/split/hybrid_model.rs"]
mod timed_split;

#[path = "../../rmk-ui-core/rmk/src/host_input.rs"]
mod host_input;

#[test]
fn host_switch_fences_physical_keys_and_left_publication_through_wrap() {
    use rmk_types::connection::ConnectionType::{Ble, Usb};
    for (from, to) in [((Ble,1),(Ble,2)), ((Usb,0),(Ble,1)), ((Ble,1),(Usb,2))] {
        for reverse in [false, true] {
            let mut dest = host_input::Destination::new();
            let mut physical = host_input::Physical::default();
            let mut left = timed_split::LeftQueue::new();
            assert!(!dest.select(Some(from.0), from.1));
            for id in [0, 29, 30, 59, 63] {
                assert!(physical.accept(id, true));
                assert!(!physical.accept(id, true));
            }
            assert!(!dest.select(None, to.1));
            assert!(!dest.select(Some(from.0), from.1));
            assert!(physical.accept(29, false));
            assert!(physical.accept(29, true));
            for _ in 0..4089 { left.publish(); }
            let old = (0..17).map(|_| left.publish()).collect::<Vec<_>>();
            assert!(!dest.select(None, 0));
            assert!(dest.select(Some(to.0), to.1));
            for _ in 0..4096 {
                left.switch();
                physical.switch();
            }
            let new = left.publish();
            for (id, t) in old.into_iter().enumerate() {
                assert!(!left.accept(id as u8, true, t));
                assert!(!left.accept(id as u8, false, 0));
            }
            assert!(left.accept(5, true, new));
            assert!(physical.accept(5, true));
            if reverse { assert!(physical.accept(5, false)); }
            for id in [0, 29, 30, 59, 63] {
                assert!(!physical.accept(id, true));
                assert!(!physical.accept(id, false));
                assert!(physical.accept(id, true));
                assert!(physical.accept(id, false));
            }
            if !reverse { assert!(physical.accept(5, false)); }
        }
    }
}

#[test]
fn repeated_right_taps_use_release_to_press_gap_after_one_loss_and_clock_wrap() {
    use timed_split::{Router, Source, timed_history};
    for wire in [false, true] {
        for lost in [0, 1, 2, 4] {
            for gap in [199, 200, 201] {
                let mut m = map(4, 0x7e10);
                m.dance = Morse::new_from_vial(action(4), action(0x7e10), Action::No, action(5), m.dance.profile);
                let mut k = keyboard::Keyboard::new(&m);
                let mut s = Source::new();
                let mut r = Router::new();
                r.hello(17, s.frame, 0);
                assert!(!r.wire(1, 17, s.frame, s.history));
                assert!(r.wire(2, 17, s.frame, s.history));
                for (i, offset) in [0, 12, 12 + gap, 25 + gap].into_iter().enumerate() {
                    let at = (u64::MAX - 100).wrapping_add(offset);
                    s.update_at(14, i % 2 == 0, at);
                    if i == lost { continue; }
                    let packed = timed_history(s.history, s.timing57(at));
                    if wire {
                        assert!(r.wire57(i as u64 + 3, 17, s.frame, packed).accepted());
                    }
                    r.radio57(i as u64 + 3, s.frame, packed);
                }
                for i in 0..4 {
                    let (edge, marker) = r.publish_next().unwrap();
                    let mut e = event::KeyboardEvent::key(7, 2, edge.down);
                    e.set_hybrid(edge.resync, marker);
                    let ticket = e.take_hybrid().unwrap();
                    if e.pressed {
                        assert!(r.accept_press(edge.id, ticket));
                        e.set_duration(r.press_gap(ticket));
                        if i == 2 { assert_eq!(e.gap(), Some(gap as u16)); }
                    } else {
                        assert_eq!(r.accept_release(edge.id), Some(false));
                        e.allow_gap_repair();
                    }
                    // Opposite classifications if the arrival clock were used.
                    clock(if i < 2 { 10 } else if gap < 200 { 240 } else { 15 });
                    if let Some(key) = k.held_buffer.keys.first().copied()
                        && key.timeout_time <= Instant::now() {
                        run(k.handle_morse_timeout(&key));
                    }
                    run(k.process_key_action_morse(&KeyAction::Morse(0), e, Instant::now()));
                }
                if let Some(key) = k.held_buffer.keys.first().copied() {
                    clock(1000);
                    run(k.handle_morse_timeout(&key));
                }
                if gap < 200 {
                    assert_eq!(k.output, [(action(5), true), (action(5), false)]);
                } else {
                    assert_eq!(k.output, [(action(4), true), (action(4), false)].repeat(2));
                }
            }
        }
    }
}

#[test]
fn missing_gap_preserves_logical_cutoff_and_legacy_deadline() {
    for modern in [false, true] {
        for elapsed in [199, 200, 201, 279] {
            let mut m = map(4, 0x7e10);
            m.dance = Morse::new_from_vial(action(4), action(0x7e10), Action::No, action(5), m.dance.profile);
            let mut k = keyboard::Keyboard::new(&m);
            let action_key = KeyAction::Morse(0);
            let down = event::KeyboardEvent::key(7, 2, true);
            let mut up = event::KeyboardEvent::key(7, 2, false);
            up.set_duration(11);
            if modern { up.allow_gap_repair(); }
            assert_eq!(up.duration(), Some(10));
            clock(0);
            run(k.process_key_action_morse(&action_key, down, Instant::now()));
            clock(10);
            run(k.process_key_action_morse(&action_key, up, Instant::now()));
            assert_eq!(k.held_buffer.keys[0].timeout_time, Instant(if modern {290} else {210}));
            clock(10 + elapsed);
            run(k.process_key_action_morse(&action_key, down, Instant::now()));
            assert_eq!(k.output.len(), if elapsed >= 200 {2} else {0});
        }
    }
}

#[test]
fn timed_right_release_recovers_borderline_dance_even_with_lost_press() {
    use timed_split::{Router, Source, timed_history};
    for cable in [false, true] {
        for (span, expected) in [(199, 0x38), (200, 0x7e10), (201, 0x7e10)] {
            let mut s = Source::new();
            let mut r = Router::new();
            r.watch(true);
            r.hello(17, s.frame, 0);
            assert!(!r.wire(1, 17, s.frame, s.history));
            assert!(r.wire(2, 17, s.frame, s.history));
            let start = u64::MAX - 100;
            s.update_at(14, true, start);
            s.update_at(14, true, start + 1);
            s.update_at(14, false, start.wrapping_add(span));
            let packed = timed_history(s.history, s.spans);
            if cable {
                assert!(r.timed_wire(20, 17, s.frame, packed).accepted());
            }
            r.timed_radio(21, s.frame, packed);
            assert!(r.timed_wire(22, 17, s.frame, packed).accepted());
            let mapping = map(0x38, 0x7e10);
            let mut k = keyboard::Keyboard::new(&mapping);
            FRESH.with(|f| f.set(false));
            for down in [true, false] {
                let (edge, duration) = r.pop_timed().unwrap();
                assert_eq!((edge.id, edge.down, edge.resync), (14, down, false));
                let mut e = event::KeyboardEvent::key(7, 2, down);
                e.set_duration(duration);
                clock(if down || span >= 200 { 0 } else { 350 });
                run(k.process_key_action_morse(&KeyAction::Morse(0), e, Instant::now()));
            }
            FRESH.with(|f| f.set(true));
            assert!(r.pop().is_none());
            assert_eq!(k.output, [(action(expected), true), (action(expected), false)]);
        }
    }
}

#[test]
fn right_edge_timing_cannot_survive_resync_or_a_wake_marker() {
    let mut e = event::KeyboardEvent::key(9, 2, false);
    for span in [0,1,200,4095] {
        e.set_duration(span);
        assert_eq!(e.duration(), span.checked_sub(1));
        assert!(!e.wake_tap() && !e.resync());
        e.set_resync(true);
        assert_eq!(e.duration(), None);
        assert!(e.resync() && !e.wake_tap());
        e.set_wake_tap(true);
        assert_eq!(e.duration(), None);
        assert!(e.wake_tap() && !e.resync());
    }
}

#[test]
fn saturated_right_journal_falls_back_to_confirmed_long_timeout() {
    for timeout in [4093, 4094, 4095, 8191] {
        let mut m = map(4, 0x7e10);
        m.dance.profile.set_hold_timeout_ms(timeout);
        let mut k = keyboard::Keyboard::new(&m);
        clock(0);
        let action_key = KeyAction::Morse(0);
        run(k.process_key_action_morse(&action_key,event::KeyboardEvent::key(9,2,true),Instant::now()));
        clock(u64::from(timeout));
        let mut up = event::KeyboardEvent::key(9,2,false);
        up.set_duration(4095);
        FRESH.with(|f| f.set(false));
        run(k.process_key_action_morse(&action_key, up, Instant::now()));
        FRESH.with(|f| f.set(true));
        assert_eq!(k.output.len(), if timeout <= 4094 { 2 } else { 0 });
    }
}

#[test]
fn right_fifo_host_cutover_before_publish_and_while_blocked() {
    use timed_split::{Router, Source};
    for prior in [0, 1, 2] {
        for switches in [1, 2, 4096] {
            let mut s = Source::new();
            let mut r = Router::new();
            r.hello(42, s.frame, 0);
            let mut events = Vec::new();
            let drain = |r: &mut Router, events: &mut Vec<event::KeyboardEvent>, count| {
                for _ in 0..count {
                    let (edge, marker) = r.publish_next().unwrap();
                    let mut e = event::KeyboardEvent::key(7, 2, edge.down);
                    e.set_hybrid(edge.resync, marker);
                    events.push(e);
                }
            };
            for down in [true, false] {
                s.update_at(14, down, if down { 0 } else { 201 });
                r.timed_radio(220, s.frame, timed_split::timed_history(s.history, s.timing(220)));
            }
            drain(&mut r, &mut events, prior);
            for _ in 0..switches { r.host_changed(); }
            for down in [true, false] {
                s.update_at(14, down, if down { 300 } else { 499 });
                r.timed_radio(500, s.frame, timed_split::timed_history(s.history, s.timing(500)));
            }
            drain(&mut r, &mut events, 4 - prior);
            let m = map(4, 0x7e10);
            let mut k = keyboard::Keyboard::new(&m);
            clock(500);
            for (i, mut e) in events.into_iter().enumerate() {
                let ticket = e.take_hybrid().unwrap();
                assert_eq!(e.take_hybrid(), None);
                let accepted = if e.pressed {
                    r.accept_press(14, ticket)
                } else {
                    r.accept_release(14) == Some(false)
                };
                assert_eq!(accepted, i >= 2);
                if accepted {
                    run(k.process_key_action_morse(&KeyAction::Morse(0), e, Instant::now()));
                }
            }
            assert_eq!(k.output, [(action(4), true), (action(4), false)]);
        }
    }
}
