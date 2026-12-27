// Two bytes at alignment one, like the previous pair of booleans.
// SplitMessage::Key skips both. Never mix a snapshot with a measured up.
impl crate::event::KeyboardEvent {
    pub(crate) fn set_resync(&mut self, value: bool) {
        self.local = if value { [0xff, 0xff] } else { [0; 2] };
    }
    pub(crate) fn resync(&self) -> bool {
        self.local == [0xff, 0xff]
    }
    pub(crate) fn set_wake_tap(&mut self, value: bool) {
        self.local = if value { [0xfe, 0xff] } else { [0; 2] };
    }
    pub(crate) fn wake_tap(&self) -> bool {
        self.local == [0xfe, 0xff]
    }
    // Only a hybrid down reserves a FIFO slot. Ups keep their complete
    // twelve-bit duration and a disjoint recovery flag.
    pub(crate) fn set_hybrid(&mut self, recovery: bool, span: u16) {
        debug_assert!(span <= 4095);
        self.local = (0x4000 | ((recovery as u16) << 12) | span).to_le_bytes();
    }
    pub(crate) fn take_hybrid(&mut self) -> Option<u16> {
        let value = u16::from_le_bytes(self.local);
        if value & 0xe000 != 0x4000 {
            return None;
        }
        if value & 0x1000 != 0 {
            self.set_resync(true);
        } else {
            self.set_duration(if self.pressed { 0 } else { value & 4095 });
        }
        Some(value & 4095)
    }
    pub(crate) fn set_duration(&mut self, span: u16) {
        debug_assert!(span <= 4095);
        self.local = span.to_le_bytes();
    }
    pub(crate) fn duration(&self) -> Option<u16> {
        let span = u16::from_le_bytes(self.local) & !0x1000;
        span.checked_sub(1).filter(|_| span <= 4095 && !self.pressed)
    }
    pub(crate) fn allow_gap_repair(&mut self) {
        if self.duration().is_some() {
            self.local[1] |= 0x10;
        }
    }
    pub(crate) fn gap_repair(&self) -> bool {
        self.duration().is_some() && self.local[1] & 0x10 != 0
    }
    pub(crate) fn gap(&self) -> Option<u16> {
        let value = u16::from_le_bytes(self.local);
        value.checked_sub(1).filter(|_| self.pressed && value <= 4095)
    }
}
