//! Actual no-heap split protocol state, exercised without a radio or clock.
#![allow(dead_code)]
#[path = "../../rmk-ui-core/rmk/src/panda_maintenance.rs"]
mod maintenance;
#[path = "../../rmk-ui-core/rmk/src/panda_record.rs"]
mod panda_record;
#[path = "../../rmk-ui-core/rmk/src/split/panda_sync.rs"]
mod sync;
mod panda_system {
    pub const VERSION: u16 = 0x0808;
    pub static RECEIVER_VERSION: core::sync::atomic::AtomicU16 =
        core::sync::atomic::AtomicU16::new(0);
}

fn palette(value: u8) -> [u8; 108] {
    core::array::from_fn(|i| value.wrapping_add(i as u8))
}
fn parts(tx: &mut sync::PaletteTx, now: u32) -> Vec<(u16, u8, [u8; 27])> {
    (0..4).map(|_| tx.next(now).unwrap()).collect()
}

#[test]
fn out_of_order_commit_is_atomic_and_duplicate_ack_does_not_reapply() {
    let data = palette(7);
    let mut tx = sync::PaletteTx::new();
    tx.update(data);
    let chunks = parts(&mut tx, 0);
    let mut rx = sync::PaletteRx::new();
    for &index in &[2, 0, 3] {
        let (g, p, d) = chunks[index];
        let result = rx.receive(g, p, d);
        assert!(result.apply.is_none() && result.ack.is_none());
    }
    let (g, p, d) = chunks[1];
    let result = rx.receive(g, p, d);
    assert_eq!(result.apply, Some(data));
    assert!(tx.acknowledge(result.ack.unwrap().0, sync::checksum(&data)));
    let (g, p, d) = chunks[0];
    let duplicate = rx.receive(g, p, d);
    assert!(duplicate.apply.is_none());
    assert_eq!(duplicate.ack, result.ack);
    assert!(tx.next(100000).is_none());
}
#[test]
fn lost_part_and_lost_ack_recover_with_bounded_retries() {
    let data = palette(17);
    let mut tx = sync::PaletteTx::new();
    tx.update(data);
    let chunks = parts(&mut tx, 100);
    let mut rx = sync::PaletteRx::new();
    for &index in &[0, 1, 3] {
        let (g, p, d) = chunks[index];
        assert!(rx.receive(g, p, d).apply.is_none());
    }
    assert!(tx.next(399).is_none());
    let retry = parts(&mut tx, 400);
    let mut applies = 0;
    let mut ack = None;
    for (g, p, d) in retry {
        let r = rx.receive(g, p, d);
        applies += usize::from(r.apply.is_some());
        ack = r.ack.or(ack);
    }
    assert_eq!(applies, 1);
    assert!(ack.is_some());
    assert!(tx.next(999).is_none());
    let retry = parts(&mut tx, 1000);
    for (g, p, d) in retry {
        let r = rx.receive(g, p, d);
        assert!(r.apply.is_none());
        if let Some((g, c)) = r.ack {
            assert!(tx.acknowledge(g, c));
        }
    }
    assert!(tx.next(u32::MAX).is_none());
}
#[test]
fn checksum_mismatch_restarts_a_fresh_generation() {
    let data = palette(23);
    let mut tx = sync::PaletteTx::new();
    tx.update(data);
    let chunks = parts(&mut tx, 0);
    let mut rx = sync::PaletteRx::new();
    let mut wrong_ack = None;
    for (g, p, mut d) in chunks {
        if p == 1 {
            d[0] ^= 1;
        }
        wrong_ack = rx.receive(g, p, d).ack.or(wrong_ack);
    }
    let (g, c) = wrong_ack.unwrap();
    assert!(!tx.acknowledge(g, c));
    assert!(!tx.confirmed());
    let chunks = parts(&mut tx, 1);
    assert_ne!(chunks[0].0, g);
    let mut correct = None;
    for (g, p, d) in chunks {
        let r = rx.receive(g, p, d);
        if let Some(palette) = r.apply {
            assert_eq!(palette, data);
        }
        correct = r.ack.or(correct);
    }
    let (g, c) = correct.unwrap();
    assert!(tx.acknowledge(g, c));
    assert!(tx.confirmed());
}
#[test]
fn superseded_generations_and_wrap_are_safe() {
    let mut rx = sync::PaletteRx::new();
    let old = palette(0);
    let new = palette(50);
    rx.receive(65535, 0, old[..27].try_into().unwrap());
    for part in 0..4 {
        let offset = part as usize * 27;
        let r = rx.receive(0, part, new[offset..offset + 27].try_into().unwrap());
        if part < 3 {
            assert!(r.apply.is_none());
        } else {
            assert_eq!(r.apply, Some(new));
        }
        assert!(
            rx.receive(65535, part, old[offset..offset + 27].try_into().unwrap())
                .apply
                .is_none()
        );
    }
    assert!(rx.receive(1, 4, [0; 27]).ack.is_none());
}
#[test]
fn same_palette_is_not_resent_but_new_generation_is() {
    let mut tx = sync::PaletteTx::new();
    let data = palette(1);
    tx.update(data);
    let old = parts(&mut tx, 0);
    assert!(tx.acknowledge(old[0].0, sync::checksum(&data)));
    tx.update(data);
    assert!(tx.next(5000).is_none());
    tx.update(palette(2));
    let first = tx.next(5000).unwrap();
    assert_eq!(first.0, old[0].0.wrapping_add(1));
    assert_eq!(first.1, 0);
    assert!(!tx.acknowledge(old[0].0, sync::checksum(&data)));
    tx.clear();
    assert!(tx.next(10000).is_none());
    tx.update(palette(2));
    assert!(tx.next(10000).is_some());
}
#[test]
fn retry_clock_wrap_does_not_stall_palette() {
    let mut tx = sync::PaletteTx::new();
    tx.update(palette(0));
    parts(&mut tx, u32::MAX - 100);
    assert!(tx.next(198).is_none());
    assert_eq!(tx.next(199).unwrap().1, 0);
}
#[test]
fn only_received_rotary_holds_are_released_once() {
    let mut held = sync::EncoderHolds::new();
    held.update(1, true, true);
    held.update(2, false, true);
    held.update(255, true, true);
    held.update(1, true, false);
    assert_eq!(held.take_release(), Some((255, true)));
    assert_eq!(held.take_release(), Some((2, false)));
    assert_eq!(held.take_release(), None);
    held.update(1, true, true);
    held.update(1, true, true);
    assert_eq!(held.take_release(), Some((1, true)));
    assert_eq!(held.take_release(), None);
}
#[test]
fn delayed_heartbeat_preserves_fresh_local_activity() {
    assert_eq!(sync::merge_activity(1000, 995, 5000, 4500), 995);
    assert_eq!(sync::merge_activity(1000, 500, 5000, 4990), 990);
    assert_eq!(sync::merge_activity(20, u32::MAX - 10, 5000, 4990), 10);
}
#[test]
fn reconnect_backoff_is_bounded_and_sleep_aware() {
    for attempt in 0..=255 {
        let normal = sync::retry_delay_ms(2, false, attempt);
        let eco = sync::retry_delay_ms(1, false, attempt);
        let asleep = sync::retry_delay_ms(0, true, attempt);
        assert!(normal <= eco && eco <= asleep && asleep <= 30000);
    }
    assert_eq!(sync::retry_delay_ms(0, false, 0), 100);
    assert_eq!(sync::retry_delay_ms(1, false, 255), 5000);
}
#[test]
fn version_announcement_is_distinct_from_host_commands() {
    let request = maintenance::receiver_announcement();
    let mut reply = [0; 32];
    assert_eq!(maintenance::packet(1, &request, &mut reply), Some(false));
    assert!(maintenance::receiver_announcement_reply(&reply));
    assert_eq!(
        panda_system::RECEIVER_VERSION.load(core::sync::atomic::Ordering::Relaxed),
        0x0808
    );
    assert_eq!(maintenance::packet(2, &request, &mut reply), Some(false));
    assert_eq!(reply[0], 255);
    assert!(!maintenance::receiver_announcement_reply(&reply));
    assert!(!maintenance::receiver_announcement_reply(&[0; 32]));
}

#[test]
fn moving_palette_waits_for_ack_then_offers_latest_without_starvation() {
    let mut tx = sync::PaletteTx::new();
    tx.offer(palette(1));
    let chunks = parts(&mut tx, 0);
    for n in 2..20 {
        tx.offer(palette(n));
        assert!(!tx.confirmed());
        assert!(tx.matches(&palette(1)));
    }
    assert!(tx.acknowledge(chunks[0].0, sync::checksum(&palette(1))));
    tx.offer(palette(19));
    assert!(tx.matches(&palette(19)));
    assert_eq!(parts(&mut tx, 30)[0].0, chunks[0].0.wrapping_add(1));
}
