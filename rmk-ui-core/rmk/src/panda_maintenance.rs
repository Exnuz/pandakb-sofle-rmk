//! Local USB identity/reset, deliberately distinct from forwarded Vial commands.
pub fn packet(role: u8, req: &[u8; 32], reply: &mut [u8; 32]) -> Option<bool> {
    if req[..6] != [0xfc, b'P', b'N', b'R', b'F', 1] {
        return None;
    }
    *reply = *req;
    reply[7] = role;
    match req[6] {
        0 => {
            version(reply);
            Some(false)
        }
        1 if req[7] == role && req[8..12] == *b"BOOT" => Some(true),
        2 if role == 1 && req[7] == 3 && req[8..12] == *b"INFO" && req[14..18] == *b"PSYS" => {
            crate::panda_system::RECEIVER_VERSION.store(
                u16::from_le_bytes([req[12], req[13]]),
                core::sync::atomic::Ordering::Relaxed,
            );
            version(reply);
            Some(false)
        }
        _ => {
            reply[0] = 255;
            Some(false)
        }
    }
}
fn version(reply: &mut [u8; 32]) {
    reply[12..14].copy_from_slice(&crate::panda_system::VERSION.to_le_bytes());
    reply[14..18].copy_from_slice(b"PSYS");
}
pub fn receiver_announcement() -> [u8; 32] {
    let mut report = [0; 32];
    report[..6].copy_from_slice(&[0xfc, b'P', b'N', b'R', b'F', 1]);
    report[6] = 2;
    report[7] = 3;
    report[8..12].copy_from_slice(b"INFO");
    version(&mut report);
    report
}
/// Internal relay handshake responses never complete a host Vial transaction.
pub fn receiver_announcement_reply(report: &[u8; 32]) -> bool {
    matches!(report[0], 0xfc | 255)
        && report[1..7] == [b'P', b'N', b'R', b'F', 1, 2]
        && report[7] == 1
        && report[8..12] == *b"INFO"
        && report[14..18] == *b"PSYS"
}
