use rmk_types::connection::ConnectionType;

// Keep the last destination through periods where neither transport is
// active. A generation change cancels delayed work even on a reconnect,
// but physical owners only expire on a change of destination.
#[derive(Clone, Copy)]
pub(crate) struct Destination(Option<(ConnectionType, u8)>);
impl Destination {
    pub const fn new() -> Self {
        Self(None)
    }
    pub fn select(&mut self, transport: Option<ConnectionType>, profile: u8) -> bool {
        let Some(kind) = transport else { return false };
        let next = (kind, if kind == ConnectionType::Ble { profile } else { 0 });
        self.0.replace(next).is_some_and(|prev| prev != next)
    }
}

// Matrix positions 0..59, encoder directions 60..63. An old up must
// never decrement a new owner's modifier, button or layer count.
#[derive(Default)]
pub(crate) struct Physical {
    held: u64,
    fenced: u64,
}
impl Physical {
    pub fn switch(&mut self) {
        self.fenced |= core::mem::take(&mut self.held);
    }
    pub fn accept(&mut self, id: u8, down: bool) -> bool {
        let bit = 1u64 << id;
        if self.fenced & bit != 0 {
            if !down {
                self.fenced &= !bit;
            }
            return false;
        }
        let changed = (self.held & bit != 0) != down;
        if changed {
            self.held ^= bit;
        }
        changed
    }
}
