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
    assert!(capabilities_reply[14..].iter().all(|v| *v == 0));
    assert!(panda_reply::matches(
        &capabilities_request,
        &capabilities_reply
    ));
    verify_extensions();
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
    assert_eq!(&old[2..4], &panda_system::VERSION.to_le_bytes());
    let mut prefs = [0; 32];
    prefs[..10].copy_from_slice(&[2, 0xaf, 8, 66, 100, 150, 22, 2, 3, 2]);
    for (i, bad) in [(2, 10), (3, 101), (7, 3), (8, 4), (9, 4)] {
        let mut wrong = prefs;
        wrong[i] = bad;
        assert_eq!(exchange(wrong)[0], 255);
        assert_eq!(exchange(status), old);
    }
    assert_eq!(exchange(prefs), prefs);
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
