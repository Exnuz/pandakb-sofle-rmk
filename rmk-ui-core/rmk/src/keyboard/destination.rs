use super::mouse::MouseState;
use crate::{panda_input::MaskCounter, state::host_input::Physical};
use rmk_types::keycode::HidKeyCode;

/// Drop all previous physical HID levels atomically after macro cleanup.
/// Fencing is position-based so a late up cannot cancel a matching key
/// pressed on the new destination.
pub(super) fn clear_hid(
    physical: &mut Physical,
    mouse: &mut MouseState,
    modifiers: &mut MaskCounter,
    keys: &mut [HidKeyCode; 6],
) {
    physical.switch();
    *mouse = MouseState::new();
    *modifiers = MaskCounter::default();
    keys.fill(HidKeyCode::No);
}
