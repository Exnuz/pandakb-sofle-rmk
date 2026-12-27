//! Host adapter running the production mouse state machine and upstream regressions.
extern crate self as embassy_time;
extern crate self as usbd_hid;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Instant(u64);
impl Instant {
    pub const MIN: Self = Self(0);
    pub fn now() -> Self {
        Self(100)
    }
}
#[derive(Clone, Copy)]
pub struct Duration(u64);
impl Duration {
    pub fn from_millis(v: u64) -> Self {
        Self(v)
    }
    pub fn from_secs(v: u64) -> Self {
        Self(v * 1000)
    }
}
impl core::ops::Add<Duration> for Instant {
    type Output = Self;
    fn add(self, v: Duration) -> Self {
        Self(self.0 + v.0)
    }
}
pub mod descriptor {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct MouseReport {
        pub buttons: u8,
        pub x: i8,
        pub y: i8,
        pub wheel: i8,
        pub pan: i8,
    }
}
pub mod config {
    const MOUSE_KEY_INTERVAL: u16 = 20;
    const MOUSE_WHEEL_INTERVAL: u16 = 80;
    /// Config for mouse key behavior
    #[derive(Clone, Copy, Debug)]
    pub struct MouseKeyConfig {
        // Accelerated mode parameters
        /// Initial delay between pressing a movement key and first cursor movement (in milliseconds)
        pub initial_delay_ms: u16,
        /// Time between subsequent cursor movements in milliseconds
        pub repeat_interval_ms: u16,
        /// Step size for each movement
        pub move_delta: u8,
        /// Maximum cursor speed at which acceleration stops
        pub max_speed: u8,
        /// Number of repeat ticks until maximum cursor speed is reached
        pub ticks_to_max: u8,
        /// Initial delay between pressing a wheel key and first wheel movement (in milliseconds)
        pub wheel_initial_delay_ms: u16,
        /// Time between subsequent wheel movements in milliseconds
        pub wheel_repeat_interval_ms: u16,
        /// Wheel movement step size
        pub wheel_delta: u8,
        /// Maximum wheel speed
        pub wheel_max_speed: u8,
        /// Number of repeat ticks until maximum wheel speed is reached
        pub wheel_ticks_to_max: u8,
        /// Maximum movement distance per report
        pub move_max: u8,
        /// Maximum wheel distance per report
        pub wheel_max: u8,
    }

    impl Default for MouseKeyConfig {
        fn default() -> Self {
            Self {
                // Optimized values for comfortable and responsive mouse movement
                initial_delay_ms: 100,                  // 100ms initial delay
                repeat_interval_ms: MOUSE_KEY_INTERVAL, // 20ms between movements
                move_delta: 5,                          // 5 pixels per movement (~250 px/sec)
                max_speed: 3,                           // Max speed multiplier (250 -> 750 px/sec)
                ticks_to_max: 50,                       // 50 ticks to max speed (~1s)
                wheel_initial_delay_ms: 100,            // 100ms initial wheel delay
                wheel_repeat_interval_ms: MOUSE_WHEEL_INTERVAL, // 80ms between wheel movements
                wheel_delta: 1,                         // 1 wheel unit per movement
                wheel_max_speed: 2,                     // Wheel max speed multiplier
                wheel_ticks_to_max: 40,                 // 40 ticks to max wheel speed (~3.2s)
                move_max: 25,                           // Maximum movement per report
                wheel_max: 4,                           // Maximum wheel movement per report
            }
        }
    }

    impl MouseKeyConfig {
        /// Get the appropriate delay for cursor movement based on repeat count
        pub fn get_movement_delay(&self, repeat_count: u8) -> u16 {
            if repeat_count == 0 {
                self.initial_delay_ms
            } else {
                self.repeat_interval_ms
            }
        }

        /// Get the appropriate delay for wheel movement based on repeat count
        pub fn get_wheel_delay(&self, repeat_count: u8) -> u16 {
            if repeat_count == 0 {
                self.wheel_initial_delay_ms
            } else {
                self.wheel_repeat_interval_ms
            }
        }
    }
}
#[path = "../../rmk-ui-core/rmk/src/keyboard/mouse.rs"]
mod mouse;
#[path = "../../rmk-ui-core/rmk/src/panda_input.rs"]
mod panda_input;

#[test]
fn duplicate_mouse_buttons_keep_drag_until_last_release() {
    use rmk_types::keycode::HidKeyCode::*;
    let mut state = mouse::MouseState::new();
    let config = config::MouseKeyConfig::default();
    for key in [
        MouseBtn1, MouseBtn2, MouseBtn3, MouseBtn4, MouseBtn5, MouseBtn6, MouseBtn7, MouseBtn8,
    ] {
        state.process(key, true, &config);
        let bit = state.report.buttons;
        state.process(key, true, &config);
        state.process(key, false, &config);
        assert_eq!(state.report.buttons, bit);
        state.process(key, false, &config);
        assert_eq!(state.report.buttons, 0);
        state.process(key, false, &config);
        assert_eq!(state.report.buttons, 0);
    }
}

#[test]
fn relative_mouse_axes_are_not_repeated_by_clicks_or_other_category() {
    use rmk_types::keycode::HidKeyCode::*;
    let mut m = mouse::MouseState::new();
    let config = config::MouseKeyConfig::default();
    m.process(MouseWheelUp, true, &config);
    m.process(MouseLeft, true, &config);
    assert_ne!(m.event_report(MouseLeft).x, 0);
    assert_eq!(m.event_report(MouseLeft).wheel, 0);
    assert_eq!(m.event_report(MouseWheelUp).x, 0);
    assert_ne!(m.event_report(MouseWheelUp).wheel, 0);
    for pressed in [true, false] {
        m.process(MouseBtn1, pressed, &config);
        let r = m.event_report(MouseBtn1);
        assert_eq!((r.x, r.y, r.wheel, r.pan), (0, 0, 0, 0));
        assert_eq!(r.buttons, u8::from(pressed));
    }
}
