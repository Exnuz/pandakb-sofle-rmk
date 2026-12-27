//! Bound the negotiated HID receiver lease without synthesizing input.
//! BLE supervision uses empty link-layer packets during quiet long holds.
pub const SUPERVISION_MS: u64 = 800;
pub fn bounded_latency(interval_us: u64, requested: u16) -> u16 {
    // Keep at most 300 ms between mandatory connection events. The BLE
    // supervision timeout must exceed twice this interval including latency.
    let max = (300_000 / interval_us.max(1)).saturating_sub(1);
    max.min(u64::from(requested)) as u16
}
