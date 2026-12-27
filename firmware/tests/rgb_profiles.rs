//! Regression coverage for shared palette profiles and PC04-compatible settings.
use super::*;

fn vial_brightness(value: u8) {
    let mut request = [0; 32];
    request[..2].copy_from_slice(&[8, 0x41]);
    let mut reply = request;
    panda_lighting::packet(&request, &mut reply);
    reply[0] = 7;
    reply[7] = value;
    request = reply;
    panda_lighting::packet(&request, &mut reply);
    assert_eq!(reply[0], 7);
}
pub fn verify() {
    use panda_lighting as light;
    light::OLED_WAKE.reset();
    menu::touch();
    assert!(light::OLED_WAKE.signaled());
    light::OLED_WAKE.reset();
    assert!(light::RGB_WAKE.signaled() && light::SPLIT_WAKE.signaled());
    let saved = light::ZONE.load(Relaxed);
    for zone in 0..=2 {
        light::ZONE.store(zone, Relaxed);
        let mut frame = [[7; 3]; 36];
        light::mask_zone(&mut frame);
        for (i, pixel) in frame.into_iter().enumerate() {
            let off = (zone == 1 && i < 7) || (zone == 2 && i >= 7);
            assert_eq!(pixel, if off { [0; 3] } else { [7; 3] });
        }
    }
    light::ZONE.store(saved, Relaxed);
    // Runtime setters wake both RGB and split senders rather than waiting on
    // their idle fallback timers. Repeated same-mode activation still wakes.
    for _ in 0..2 {
        light::RGB_WAKE.reset();
        light::SPLIT_WAKE.reset();
        light::set_mode(8);
        assert!(light::RGB_WAKE.signaled());
        assert!(light::SPLIT_WAKE.signaled());
    }
    light::RGB_WAKE.reset();
    light::SPLIT_WAKE.reset();
    light::adjust_brightness(true);
    assert!(light::RGB_WAKE.signaled());
    assert!(light::SPLIT_WAKE.signaled());
    // A Vial slider round-trip must preserve opaque local modes and hidden HSV.
    for mode in [1, 3, 8, 9, 10, 11, 12, 13, 14, 15, 16] {
        light::restore_legacy(mode, 20, 91, 177, 142);
        for byte in [0, 1, 63, 128, 204, 255] {
            vial_brightness(byte);
            assert_eq!(menu::RGB.load(Relaxed), mode);
            assert_eq!(
                (
                    light::HUE.load(Relaxed),
                    light::SAT.load(Relaxed),
                    light::SPEED.load(Relaxed)
                ),
                (91, 177, 142)
            );
            assert_eq!(
                menu::BRIGHT.load(Relaxed),
                ((byte as u16 * 100 + 127) / 255) as u8
            );
        }
    }
    // HSV edits are still explicit Vial mode changes, not mistaken for brightness.
    light::restore_legacy(8, 20, 0, 255, 128);
    let mut request = [0; 32];
    request[..8].copy_from_slice(&[7, 0x41, 2, 0, 128, 1, 255, 128]);
    let mut reply = request;
    light::packet(&request, &mut reply);
    assert_eq!(menu::RGB.load(Relaxed), 5);

    let palette = panda_colors::BASE[0].load(Relaxed);
    light::restore_legacy(3, 20, 0, 255, 128);
    for index in 0..5 {
        assert!(light::profile(index));
        light::set_mode(if index == 4 { 8 } else { index + 1 });
        menu::BRIGHT.store(17 + index, Relaxed);
        light::HUE.store(30 + index, Relaxed);
        light::SAT.store(210 - index, Relaxed);
        light::SPEED.store(70 + index, Relaxed);
    }
    for index in 0..5 {
        assert!(light::profile(index));
        assert_eq!(light::PROFILE.load(Relaxed), index);
        assert_eq!(
            menu::RGB.load(Relaxed),
            if index == 4 { 8 } else { index + 1 }
        );
        assert_eq!(
            (
                menu::BRIGHT.load(Relaxed),
                light::HUE.load(Relaxed),
                light::SAT.load(Relaxed),
                light::SPEED.load(Relaxed)
            ),
            (17 + index, 30 + index, 210 - index, 70 + index)
        );
        assert_eq!(
            panda_colors::BASE[0].load(Relaxed),
            palette,
            "Profiles share one palette"
        );
    }
    assert!(!light::profile(5));
    assert_eq!(light::PROFILE.load(Relaxed), 4);

    // GUIDE over OFF retains the previous non-OFF effect across profile changes
    // and across encode/restore. Every supported effect is tested.
    for mode in [1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16] {
        light::restore_legacy(mode, 31, 45, 190, 88);
        light::toggle();
        light::guide_toggle();
        assert_eq!(menu::RGB.load(Relaxed), 0);
        light::profile(1);
        light::profile(0);
        let mut bytes = [0; light::PROFILE_STATE_BYTES];
        light::snapshot_profiles(&mut bytes);
        light::restore_legacy(3, 20, 0, 255, 128);
        assert!(light::restore_profiles(&bytes));
        assert_eq!(menu::RGB.load(Relaxed), 0);
        light::guide_toggle();
        assert_eq!(menu::RGB.load(Relaxed), 4);
        light::toggle();
        assert_eq!(menu::RGB.load(Relaxed), mode);
    }
    for mode in 10..=16 {
        light::restore_legacy(mode, 50, 24, 255, 170);
        let mut data = [0; 34];
        light::snapshot_profiles(&mut data);
        light::set_mode(3);
        assert!(light::restore_profiles(&data));
        assert_eq!(light::export_slots()[0], mode);
        let frame = |tick| core::array::from_fn::<_, 72, _>(|i| light::raw_color(mode, 0, tick, i));
        let base = frame(0);
        assert_eq!(base, frame(0));
        assert_eq!((1..=90).any(|t| frame(t * 33) != base), mode != 10);
        assert!(
            frame(u32::MAX as u64)
                .iter()
                .chain(base.iter())
                .any(|p| *p != [0; 3])
        );
        light::legacy_profiles(&mut data);
        assert!(light::restore_profiles(&data));
        assert_eq!(light::export_slots()[0], 8);
    }
    // Normal GUIDE -> OFF -> ON also preserves its replaced effect after restart.
    light::restore_legacy(8, 42, 12, 199, 66);
    light::guide_toggle();
    light::toggle();
    let mut bytes = [0; light::PROFILE_STATE_BYTES];
    light::snapshot_profiles(&mut bytes);
    light::restore_legacy(3, 20, 0, 255, 128);
    assert!(light::restore_profiles(&bytes));
    light::toggle();
    assert_eq!(menu::RGB.load(Relaxed), 0);
    light::guide_toggle();
    assert_eq!(menu::RGB.load(Relaxed), 8);

    light::profile(4);
    menu::BRIGHT.store(61, Relaxed);
    light::set_mode(8);
    panda_system::POWER.store(2, Relaxed);
    panda_system::TIMEOUT.store(3, Relaxed);
    panda_system::DISPLAY.store(false, Relaxed);
    panda_system::CONTRAST.store(201, Relaxed);
    panda_system::ANIMATION.store(2, Relaxed);
    panda_system::MENU_TIMEOUT.store(3, Relaxed);
    light::snapshot_profiles(&mut bytes);
    light::restore_legacy(2, 11, 33, 66, 99);
    assert!(light::restore_profiles(&bytes));
    assert_eq!(
        (
            light::PROFILE.load(Relaxed),
            menu::RGB.load(Relaxed),
            menu::BRIGHT.load(Relaxed)
        ),
        (4, 8, 61)
    );
    assert_eq!(
        (
            panda_system::POWER.load(Relaxed),
            panda_system::TIMEOUT.load(Relaxed),
            panda_system::CONTRAST.load(Relaxed),
            panda_system::ANIMATION.load(Relaxed),
            panda_system::MENU_TIMEOUT.load(Relaxed)
        ),
        (2, 3, 201, 2, 3)
    );
    assert!(!panda_system::DISPLAY.load(Relaxed));
    for index in [0, 1, 2, 6, 30, 31, 33] {
        let mut bad = bytes;
        bad[index] = 255;
        assert!(!light::restore_profiles(&bad));
        assert_eq!(
            light::PROFILE.load(Relaxed),
            4,
            "Rejected metadata must not partially restore"
        );
    }
    light::restore_legacy(7, 57, 90, 111, 200);
    assert_eq!(
        (
            light::PROFILE.load(Relaxed),
            menu::RGB.load(Relaxed),
            menu::BRIGHT.load(Relaxed)
        ),
        (0, 7, 57)
    );
    assert_eq!(
        (
            light::HUE.load(Relaxed),
            light::SAT.load(Relaxed),
            light::SPEED.load(Relaxed)
        ),
        (90, 111, 200)
    );
    assert!(panda_system::DISPLAY.load(Relaxed));
    assert_eq!(panda_system::CONTRAST.load(Relaxed), 95);

    // v2 fits the same PC04 tail; each preference survives every mouse/zone combination.
    for zone in 0..3 {
        for gear in 0..3 {
            for scroll in 0..3 {
                light::ZONE.store(zone, Relaxed);
                light::CAPS_INDICATOR.store(true, Relaxed);
                light::LOW_BATTERY.store(true, Relaxed);
                panda_input::GEAR.store(gear, Relaxed);
                panda_input::SCROLL.store(scroll, Relaxed);
                panda_input::ACCEL.store(false, Relaxed);
                panda_system::GEAR.store(4, Relaxed);
                light::set_mode(9);
                light::snapshot_profiles(&mut bytes);
                light::restore_legacy(3, 20, 0, 255, 128);
                assert!(light::restore_profiles(&bytes));
                assert_eq!(
                    (
                        light::ZONE.load(Relaxed),
                        panda_input::GEAR.load(Relaxed),
                        panda_input::SCROLL.load(Relaxed),
                        panda_system::GEAR.load(Relaxed)
                    ),
                    (zone, gear, scroll, 4)
                );
                assert!(light::CAPS_INDICATOR.load(Relaxed) && light::LOW_BATTERY.load(Relaxed));
                assert!(!panda_input::ACCEL.load(Relaxed));
                assert_eq!(menu::RGB.load(Relaxed), 9);
            }
        }
    }
    for timeout in 0..4 {
        panda_system::RGB_TIMEOUT.store(timeout, Relaxed);
        light::snapshot_profiles(&mut bytes);
        light::restore_legacy(3, 20, 0, 255, 128);
        assert!(light::restore_profiles(&bytes));
        assert_eq!(panda_system::RGB_TIMEOUT.load(Relaxed), timeout);
    }
    for selected in 0..5 {
        for timeout in 0..4 {
            for debounce in 0..4 {
                light::profile(selected);
                panda_system::RGB_TIMEOUT.store(timeout, Relaxed);
                panda_system::DEBOUNCE.store(debounce, Relaxed);
                light::snapshot_profiles(&mut bytes);
                light::restore_legacy(3, 20, 0, 255, 128);
                assert!(light::restore_profiles(&bytes));
                assert_eq!(light::PROFILE.load(Relaxed), selected);
                assert_eq!(panda_system::RGB_TIMEOUT.load(Relaxed), timeout);
                assert_eq!(panda_system::DEBOUNCE.load(Relaxed), debounce);
            }
        }
    }
    let mut invalid = bytes;
    invalid[2] |= 128;
    invalid[8] |= 128;
    assert!(!light::restore_profiles(&invalid));
    let mut invalid = bytes;
    invalid[33] = (invalid[33] & !28) | 28;
    assert!(!light::restore_profiles(&invalid));
    light::restore_legacy(3, 20, 0, 255, 128);
    light::snapshot_profiles(&mut bytes);
    // Old A8 profile records restore defaults for new settings.
    bytes[30] = 0xa8;
    bytes[33] &= 3;
    bytes[31] &= 127;
    for i in 0..5 {
        bytes[i * 6 + 2] &= 127;
    }
    assert!(light::restore_profiles(&bytes));
    assert_eq!(panda_input::GEAR.load(Relaxed), 1);
    assert!(panda_input::ACCEL.load(Relaxed));
    menu::LEDS.store(2, Relaxed);
    light::CAPS_INDICATOR.store(true, Relaxed);
    assert_eq!(light::overlays([1, 2, 3], 0, 0), [255; 3]);
    light::ZONE.store(1, Relaxed);
    assert_eq!(light::overlays([1, 2, 3], 0, 0), [0; 3]);
    light::ZONE.store(2, Relaxed);
    assert_eq!(light::overlays([1, 2, 3], 8, 0), [0; 3]);
    light::ZONE.store(0, Relaxed);
    light::CAPS_INDICATOR.store(false, Relaxed);
    light::LOW_BATTERY.store(true, Relaxed);
    light::set_battery(None);
    assert_eq!(light::overlays([1, 2, 3], 0, 0), [1, 2, 3]);
    light::set_battery(Some(10));
    assert_eq!(light::overlays([1, 2, 3], 0, 0), [255, 0, 0]);
    assert_eq!(light::overlays([1, 2, 3], 0, 500), [1, 2, 3]);
    CLOCK.store(100, Relaxed);
    light::key_pressed(0, 0);
    assert!(light::reactive_active(100));
    assert!(light::raw_color(9, 0, 100, 11).iter().any(|v| *v > 0));
    assert_eq!(light::raw_color(9, 0, 1000, 11), [0; 3]);
    assert!(!light::reactive_active(1000));
    menu::LEDS.store(0, Relaxed);
    light::set_battery(None);
    light::restore_legacy(3, 20, 0, 255, 128);
    // Palette generations change once per successful changed packet/frame only.
    let mut req = [0; 32];
    req[..5].copy_from_slice(&[2, 0xa5, 0, 0, 1]);
    req[5..8].copy_from_slice(&[10, 20, 30]);
    let mut reply = req;
    let before = panda_colors::REVISION.load(Relaxed);
    panda_colors::packet(&req, &mut reply);
    assert_eq!(panda_colors::REVISION.load(Relaxed), before.wrapping_add(1));
    panda_colors::packet(&req, &mut reply);
    assert_eq!(panda_colors::REVISION.load(Relaxed), before.wrapping_add(1));
    req[1] = 0xa7;
    panda_colors::packet(&req, &mut reply);
    assert_eq!(panda_colors::REVISION.load(Relaxed), before.wrapping_add(1));
    req[1] = 0xa5;
    req[2] = 8;
    panda_colors::packet(&req, &mut reply);
    assert_eq!(panda_colors::REVISION.load(Relaxed), before.wrapping_add(1));
    let mut remote = panda_colors::RemotePalette::default();
    let before = panda_colors::REVISION.load(Relaxed);
    for offset in [0, 9, 18] {
        remote.receive(offset, [37; 27]);
        assert_eq!(panda_colors::REVISION.load(Relaxed), before);
    }
    remote.receive(27, [37; 27]);
    assert_eq!(panda_colors::REVISION.load(Relaxed), before.wrapping_add(1));
    for offset in [0, 9, 18, 27] {
        remote.receive(offset, [37; 27]);
    }
    assert_eq!(panda_colors::REVISION.load(Relaxed), before.wrapping_add(1));
    remote.receive(0, [44; 27]);
    remote.receive(18, [44; 27]);
    remote.receive(27, [44; 27]);
    assert_eq!(panda_colors::REVISION.load(Relaxed), before.wrapping_add(1));
    light::restore_legacy(3, 20, 0, 255, 128);
    println!(
        "PASS RGB profiles: Vial brightness aliases, 5 independent parameter slots/shared palette, OFF/GUIDE reboot context, packed system settings, legacy active-mode migration, palette/REMOTE revisions"
    );
}
#[test]
fn rgb_profiles_regression() {
    let _fixture = crate::UI_FIXTURE.lock().unwrap();
    verify();
}
