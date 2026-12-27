use super::*;
pub fn verify() {
    let mut capabilities_request = [0; 32];
    capabilities_request[..2].copy_from_slice(&[2, 0xac]);
    let mut capabilities_reply = [255; 32];
    assert!(panda_colors::packet(
        &capabilities_request,
        &mut capabilities_reply
    ));
    assert_eq!(
        &capabilities_reply[..12],
        &[2, 0xac, b'P', b'C', b'O', b'L', 1, 2, 1, 8, 72, 1]
    );
    assert_eq!(capabilities_reply[12..14], [0x99, 1]);
    assert_eq!(capabilities_reply[14], 1);
    assert_eq!(capabilities_reply[15], 1);
    assert_eq!(capabilities_reply[16], 1);
    assert_eq!(capabilities_reply[17], 1);
    assert_eq!(capabilities_reply[18], 17);
    assert!(capabilities_reply[19..].iter().all(|v| *v == 0));
    assert!(panda_reply::matches(
        &capabilities_request,
        &capabilities_reply
    ));
    verify_extensions();
    verify_settings();
    let mut unrelated = capabilities_reply;
    unrelated[1] = 0xa7;
    assert!(!panda_reply::matches(&capabilities_request, &unrelated));
    for role in 1..=3 {
        let mut req = [0; 32];
        req[..6].copy_from_slice(&[0xfc, b'P', b'N', b'R', b'F', 1]);
        let mut reply = [0; 32];
        assert_eq!(
            panda_maintenance::packet(role, &req, &mut reply),
            Some(false)
        );
        assert_eq!(reply[7], role);
        req[6] = 1;
        req[7] = role;
        req[8..12].copy_from_slice(b"BOOT");
        assert_eq!(
            panda_maintenance::packet(role, &req, &mut reply),
            Some(true)
        );
        req[7] = 0;
        assert_eq!(
            panda_maintenance::packet(role, &req, &mut reply),
            Some(false)
        );
    }
    let mut unlock = [255; 32];
    unlock[..6].copy_from_slice(&[0, 0, 0, 0, 4, 4]);
    let mut matrix_req = [0; 32];
    matrix_req[..2].copy_from_slice(&[2, 3]);
    let mut status_req = [0; 32];
    status_req[..2].copy_from_slice(&[0xfe, 5]);
    assert!(
        !panda_reply::matches(&matrix_req, &unlock),
        "Screenshot's phantom pattern is an unlock reply, never a matrix"
    );
    assert!(panda_reply::matches(&status_req, &unlock));
    let mut matrix = [0; 32];
    matrix[..2].copy_from_slice(&[2, 3]);
    assert!(panda_reply::matches(&matrix_req, &matrix));
    assert!(!panda_reply::matches(&status_req, &matrix));
    for layer in 0..8 {
        for offset in [0u8, 9, 18, 27, 36, 45, 54, 63] {
            let mut req = [0; 32];
            req[..5].copy_from_slice(&[2, 0xa5, layer, offset, 9]);
            for i in 0..27 {
                req[5 + i] = (i + offset as usize) as u8;
            }
            let mut reply = [0; 32];
            assert!(panda_colors::packet(&req, &mut reply));
            req[1] = 0xa7;
            assert!(panda_colors::packet(&req, &mut reply));
            assert_eq!(&req[5..], &reply[5..]);
        }
    }
    let mut req = [0; 32];
    req[..5].copy_from_slice(&[2, 0xa5, 8, 0, 1]);
    let mut reply = [0; 32];
    assert!(panda_colors::packet(&req, &mut reply));
    assert_eq!(reply[0], 255);
    req[..5].copy_from_slice(&[2, 0xa8, 0, 36, 1]);
    req[5] = 2;
    panda_colors::packet(&req, &mut reply);
    menu::LEDS.store(0, Relaxed);
    assert_eq!(panda_colors::color(0, 36, 0), [0; 3]);
    menu::LEDS.store(2, Relaxed);
    assert_ne!(panda_colors::color(0, 36, 0), [0; 3]);
    req[..2].copy_from_slice(&[2, 0xa4]);
    panda_colors::packet(&req, &mut reply);
    assert_eq!(menu::RGB.load(Relaxed), 8);
    println!(
        "PASS RC4: three local USB DFU roles and wrong-target rejection; unlock/matrix response correlation reproduces screenshot; all 8 x 72 per-key colors; boundaries and Caps gate"
    );
}

fn verify_extensions() {
    use core::sync::atomic::Ordering::Relaxed;
    let exchange = |req: [u8; 32]| {
        let mut reply = [0; 32];
        assert!(panda_colors::packet(&req, &mut reply));
        assert!(panda_reply::matches(&req, &reply));
        reply
    };
    let mut status = [0; 32];
    status[..2].copy_from_slice(&[2, 0xad]);
    let old = exchange(status);
    assert_eq!(&old[28..], &[1, 1, 0x34, 0x12]);
    crate::split::hybrid::ACTIVE.store(true, Relaxed);
    assert_eq!(&exchange(status)[28..], &[1, 3, 0x34, 0x12]);
    crate::split::hybrid::ACTIVE.store(false, Relaxed);
    assert_eq!(&old[2..4], &panda_system::VERSION.to_le_bytes());
    let mut prefs = [0; 32];
    prefs[..10].copy_from_slice(&[2, 0xaf, 8, 66, 100, 150, 22, 2, 3, 2]);
    for (i, bad) in [(2, 17), (3, 101), (7, 3), (8, 4), (9, 4)] {
        let mut wrong = prefs;
        wrong[i] = bad;
        assert_eq!(exchange(wrong)[0], 255);
        assert_eq!(exchange(status), old);
    }
    assert_eq!(exchange(prefs), prefs);
    // Production BD/BE/BF. A physical control between packets, an
    // invalid system byte or another writer must leave both sections intact.
    let mut slots = [0; 32];
    slots[..2].copy_from_slice(&[2, 0xbd]);
    slots[2..28].copy_from_slice(&panda_lighting::export_slots());
    let index = (slots[27] as usize + 1) % 5;
    slots[3 + index * 5] = (slots[3 + index * 5] + 1) % 101;
    let mut settings = [0; 32];
    settings[..2].copy_from_slice(&[2, 0xbe]);
    settings[2..30].copy_from_slice(&panda_prefs::export());
    let original = panda_lighting::export_slots();
    let mut commit = prefs;
    commit[1] = 0xbf;
    commit[20] = 1;
    commit[10..12].copy_from_slice(&system::SYS_REV.load(Relaxed).to_le_bytes());
    commit[12..16].copy_from_slice(&panda_colors::REVISION.load(Relaxed).to_le_bytes());
    let checksum =
        |sys: &[u8; 32]| panda_record::crc(&[&slots[2..28], &sys[2..30]].concat()).to_le_bytes();
    commit[16..20].copy_from_slice(&checksum(&settings));
    assert_eq!(exchange(commit)[0], 255);
    assert_eq!(exchange(slots), slots);
    assert_eq!(exchange(settings), settings);
    panda_colors::invalidate();
    assert_eq!(exchange(commit)[0], 255);
    assert_eq!(panda_lighting::export_slots(), original);
    commit[12..16].copy_from_slice(&panda_colors::REVISION.load(Relaxed).to_le_bytes());
    let mut bad = settings;
    bad[5] = 0;
    for corrupt in [false, true] {
        assert_eq!(exchange(slots), slots);
        assert_eq!(exchange(bad), bad);
        if corrupt {
            commit[16..20].copy_from_slice(&checksum(&bad));
        }
        assert_eq!(exchange(commit)[0], 255);
        assert_eq!(panda_lighting::export_slots(), original);
    }
    commit[16..20].copy_from_slice(&checksum(&settings));
    exchange(slots);
    exchange(settings);
    // An unreadable legacy options journal blocks both full BF and B4
    // before any RGB profile or live field changes.
    panda_stats::READY.store(false, Relaxed);
    assert_eq!(exchange(commit)[0], 255);
    assert_eq!(panda_lighting::export_slots(), original);
    let mut b4 = settings;
    b4[1] = 0xb4;
    b4[9] = (b4[9] + 1) % 4;
    assert_eq!(exchange(b4)[0], 255);
    assert_eq!(panda_prefs::export(), settings[2..30]);
    panda_stats::READY.store(true, Relaxed);
    let start = CLOCK.swap(u32::MAX - 1000, Relaxed);
    for delay in [5000, 5001, 0, 4999] {
        exchange(slots);
        exchange(settings);
        if delay == 0 {
            state::ROUTE.fetch_add(1, Relaxed);
        }
        CLOCK.fetch_add(delay, Relaxed);
        if delay != 4999 {
            assert_eq!(exchange(commit)[0], 255);
        }
    }
    assert_eq!(exchange(commit), commit);
    CLOCK.store(start, Relaxed);
    assert_eq!(exchange(commit)[0], 255);
    assert_eq!(panda_lighting::export_slots(), slots[2..28]);
    assert!(panda_lighting::import_slots(&original));
    let now = exchange(status);
    assert_eq!(now[9..17], prefs[2..10]);
    let rev = u32::from_le_bytes(now[19..23].try_into().unwrap());
    let right = panda_system::RIGHT_VERSION.swap(0x909, Relaxed);
    panda_colors::set_sync(true, Some((rev, now[18], 8)));
    assert_eq!(exchange(status)[8], 2);
    panda_colors::invalidate();
    assert_eq!(exchange(status)[8], 1);
    panda_system::RIGHT_VERSION.store(right, Relaxed);
    let mut get = [0; 32];
    get[..3].copy_from_slice(&[2, 0xae, 3]);
    let digest = exchange(get);
    let mut bytes = Vec::new();
    for (cmd, chunk, width) in [(0xa7, 9, 3), (0xab, 9, 3), (0xa9, 27, 1)] {
        for start in (0..72).step_by(chunk) {
            let mut req = [0; 32];
            let n = chunk.min(72 - start);
            req[..5].copy_from_slice(&[2, cmd, 3, start as u8, n as u8]);
            bytes.extend_from_slice(&exchange(req)[5..5 + n * width]);
        }
    }
    assert_eq!(digest[3..7], panda_record::crc(&bytes).to_le_bytes());
    assert_eq!(digest[7..11], exchange(status)[19..23]);
    get[2] = 8;
    assert_eq!(exchange(get)[0], 255);
    prefs[2..10].copy_from_slice(&old[9..17]);
    assert_eq!(exchange(prefs), prefs);
}

/// Actual firmware packets consumed by the JavaScript editor in verify.py.
pub fn vectors() {
    let mut reply = [0; 32];
    for layer in 0..8u8 {
        for offset in 0..72u8 {
            for command in [0xa5, 0xaa, 0xa8] {
                let mut req = [0; 32];
                req[..8].copy_from_slice(&[
                    2,
                    command,
                    layer,
                    offset,
                    1,
                    (offset + layer) % 16,
                    command,
                    offset,
                ]);
                assert!(panda_colors::packet(&req, &mut reply));
                assert_eq!(reply, req);
            }
        }
        let mut req = [0; 32];
        req[..3].copy_from_slice(&[2, 0xae, layer]);
        assert!(panda_colors::packet(&req, &mut reply));
        println!("{:?}", reply);
    }
}

fn verify_settings() {
    use core::sync::atomic::Ordering::Relaxed;
    let send = |req: [u8; 32]| {
        let mut reply = [0; 32];
        assert!(panda_colors::packet(&req, &mut reply));
        assert!(panda_reply::matches(&req, &reply));
        reply
    };
    let read = |cmd| {
        let mut req = [0; 32];
        req[..2].copy_from_slice(&[2, cmd]);
        send(req)
    };
    let slots = read(0xb1);
    let config = read(0xb3);
    let mut set = config;
    set[1] = 0xb4;
    for (i, bad) in [(2, 3), (5, 0), (8, 7), (14, 3), (21, 0), (22, 7)] {
        let mut req = set;
        req[i] = bad;
        assert_eq!(send(req)[0], 255);
        assert_eq!(read(0xb3), config);
    }
    let mut change = set;
    change[5] = 77;
    change[15] = 2;
    change[21] = 129;
    change.swap(23, 29);
    assert_eq!(send(change), change);
    assert_eq!(read(0xb3)[2..30], change[2..30]);
    assert_eq!(read(0xb1), slots);
    assert_eq!(panda_prefs::next_page(0, true), 7);
    assert_eq!(panda_prefs::next_page(7, false), 0);
    let mut restore = slots;
    restore[1] = 0xb2;
    let mut wrong = restore;
    wrong[23] = 101;
    assert_eq!(send(wrong)[0], 255);
    assert_eq!(read(0xb1), slots);
    let mut new = restore;
    new[27] = 4;
    new[23] = 76;
    new[22] = 5;
    assert_eq!(send(new), new);
    assert_eq!(read(0xad)[10], 76);
    assert_eq!(read(0xb1)[2..28], new[2..28]);
    assert_eq!(send(restore), restore);
    assert_eq!(send(set), set);
    panda_system::rgb_saved(panda_colors::REVISION.load(Relaxed));
    assert!(panda_system::DIRTY.load(Relaxed));
    panda_system::mark_saved();
    panda_system::mark_rgb_dirty();
    let rev = panda_colors::REVISION.load(Relaxed);
    panda_system::rgb_saved(rev.wrapping_sub(1));
    assert!(panda_system::DIRTY.load(Relaxed));
    panda_system::rgb_saved(rev);
    assert!(!panda_system::DIRTY.load(Relaxed));
}

#[test]
fn link_policy_and_telemetry() {
    let _fixture = crate::UI_FIXTURE.lock().unwrap();
    use crate::panda_link as link;
    use core::sync::atomic::Ordering::Relaxed;
    link::restore([0; 11]);
    assert_eq!(link::mode(), 0);
    let mut q = [0u8; 32];
    q[..2].copy_from_slice(&[2, 0xb6]);
    let mut r = [0; 32];
    assert!(link::packet(&q, &mut r));
    assert_eq!(r[15], 1);
    r[1] = 0xb7;
    r[2] = 2;
    r[3] = 2;
    r[5] = 77;
    let mut invalid = r;
    invalid[5] = 101;
    link::packet(&invalid, &mut q);
    assert_eq!(q[0], 255);
    link::packet(&r, &mut q);
    assert_eq!(q, r);
    assert_eq!(link::brightness(true, 100), 77);
    assert_eq!(link::dashboard(), 2);
    link::packet(&r, &mut q);
    assert_eq!(q[0], 255);
    link::sample(false, 0, 2);
    link::sample(true, 16333, 0);
    link::radio_press();
    r[1] = 0xb8;
    link::packet(&r, &mut q);
    assert_eq!(&q[6..10], &[205, 63, 1, 0]);
    assert_eq!(q[18], 1);
    let a = link::battery_adc(888);
    let b = link::battery_adc(898);
    assert!(a > 45 && b >= a && b - a < 5);
    assert_eq!(link::mv(true), 3913);
    link::receive_report([1, 0, 0x04, 0x10, 0, 0, 0, 0]);
    assert_eq!(link::mv(false), 4100);
    assert!(!link::right_visible());
    assert!(crate::panda_system::RIGHT_BATTERY.load(Relaxed) > 80);
    assert_eq!(link::right_rgb(), None);
    let old_version = panda_system::RIGHT_VERSION.swap(panda_system::VERSION, Relaxed);
    let since = CLOCK.load(Relaxed);
    let mut ad = [0; 32];
    ad[..2].copy_from_slice(&[2, 0xad]);
    let right_level = || {
        let mut reply = [0; 32];
        assert!(panda_colors::packet(&ad, &mut reply));
        reply[24]
    };
    assert_eq!(right_level(), 89);
    link::receive_report([1, 1, 0x04, 0x10, 0, 0, 0, 0]);
    assert_eq!(right_level(), 255);
    link::receive_report([1, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(right_level(), 255);
    link::receive_report([1, 0, 0x04, 0x10, 0, 0, 0, 0]);
    assert_eq!(right_level(), 89);
    for level in [0, 1, 99, 100] {
        link::receive_report([128 + level, 0, 0x04, 0x10, 0, 0, 0, 0]);
        assert_eq!(link::right_rgb(), Some(level));
    }
    CLOCK.store(since.wrapping_add(3999), Relaxed);
    link::receive_report([229, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(link::right_rgb(), Some(100));
    CLOCK.store(since.wrapping_add(4000), Relaxed);
    assert_eq!(link::right_rgb(), None);
    assert_eq!(right_level(), 255);
    CLOCK.store(since, Relaxed);
    link::receive_config(link::config_frame());
    link::APPLIED_RGB.store(78, Relaxed);
    assert_eq!(link::report_frame()[0], 128 + 78);
    link::forget_peer();
    assert_eq!(link::report_frame()[0], 1);
    assert_eq!(link::right_rgb(), None);
    assert!(!link::peer_fresh());
    assert_eq!(right_level(), 255);
    panda_system::RIGHT_VERSION.store(old_version, Relaxed);
    let mut cfg = link::settings();
    cfg[10] = 45;
    cfg[5] = 130;
    assert!(link::apply(cfg, crate::panda_system::SYS_REV.load(Relaxed)));
    assert_eq!(link::mv(true), 3943);
    for left in [true, false] {
        link::set_role(left);
        crate::pac::VBUS.store(true, Relaxed);
        link::battery_adc(940);
        assert!(link::local_percent().is_none());
        assert_eq!(link::battery_level(left), 255);
        link::ADC_WAKE.reset();
        crate::pac::VBUS.store(false, Relaxed);
        for _ in 0..5 {
            assert_eq!(link::battery_level(left), 255);
            if !left {
                assert_eq!(&link::report_frame()[2..4], &[0, 0]);
            }
        }
        assert!(link::ADC_WAKE.signaled());
        link::sample_vddh(940, true);
        assert!(link::local_percent().is_none());
        CLOCK.store(u32::MAX - 1000, Relaxed);
        link::battery_adc(888);
        assert_eq!(link::mv(left), 3902 + if left { 30 } else { 0 });
        for age in [34999u32, 35000, 35001] {
            CLOCK.store((u32::MAX - 1000).wrapping_add(age), Relaxed);
            assert_eq!(link::local_percent().is_some(), age < 35000);
            if !left {
                assert_eq!(&link::report_frame()[2..4] == &[0, 0], age >= 35000);
            }
        }
    }
    link::set_role(true);
    CLOCK.store(since, Relaxed);
    assert_eq!(
        (link::policy(), link::transition_ms(), link::power(true, 2)),
        (2, 300, 1)
    );
    link::cycle_dashboard();
    assert_eq!(link::settings()[1], 3, "Auto must be selectable from Vial");
    link::cycle_dashboard();
    assert_eq!(link::dashboard(), 0);
    link::wire_event(3);
    link::sample(false, 0, 1);
    assert_eq!((link::quality(), link::rtt_us()), (255, 0));
    let mut req = [0; 32];
    req[..2].copy_from_slice(&[2, 0xba]);
    link::packet(&req, &mut q);
    assert_eq!(q[3], 19);
    link::wire_reply(false, false, true);
    link::wire_reply(false, false, false);
    link::sample(false, 0, 2);
    link::wire_reply(true, true, false);
    link::sample(true, 16, 0);
    for _ in 0..65_536 {
        link::sample(true, 16, 0);
    }
    req[2] = 254;
    link::packet(&req, &mut q);
    let count = |i: usize| u32::from_le_bytes(q[3 + i * 4..7 + i * 4].try_into().unwrap());
    assert_eq!(
        (count(0), count(1), count(2), count(3), count(5), count(6)),
        (65540, 65538, 1, 1, 2, 1)
    );
    req[1] = 0xb8;
    link::packet(&req, &mut q);
    assert_eq!(&q[14..16], &[255, 255]);
    for v in [0, 7, 47, 49, 255] {
        cfg[10] = v;
        assert!(!link::apply(
            cfg,
            crate::panda_system::SYS_REV.load(Relaxed)
        ));
    }
    link::restore([0; 11]);
}
