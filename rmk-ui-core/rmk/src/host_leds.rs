//! Host OUT reports belong to a live connection, even while unselected.
use rmk_types::{
    ble::BleState,
    connection::{ConnectionStatus, ConnectionType, UsbState},
};
#[derive(Clone, Copy, Default)]
pub struct HostLeds(pub [u8; 2]);
impl HostLeds {
    pub fn update(
        &mut self,
        status: ConnectionStatus,
        kind: ConnectionType,
        bits: u8,
    ) -> Option<u8> {
        self.0[kind as usize] = bits;
        self.transition(status, status);
        (status.decide_active() == Some(kind)).then_some(bits)
    }
    pub fn transition(&mut self, old: ConnectionStatus, new: ConnectionStatus) -> u8 {
        if !matches!(new.usb, UsbState::Configured | UsbState::Suspended) {
            self.0[ConnectionType::Usb as usize] = 0;
        }
        if new.ble.state != BleState::Connected || old.ble.profile != new.ble.profile {
            self.0[ConnectionType::Ble as usize] = 0;
        }
        new.decide_active().map_or(0, |k| self.0[k as usize])
    }
}
