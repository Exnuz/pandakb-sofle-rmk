# RC9.5 software audit

**Candidate for hardware testing.** Scope covers the nRF52840 LEFT, RIGHT and optional RECEIVER. The base is ce3b157, including local changes since a313349. RP2040 is a separate project.

## Repeat the checks

Run `python tools/verify.py` from the repository root with Python 3.11+, Rust 1.99.1 and Node.js 22+. Use the [build instructions](https://github.com/Exnuz/pandakb-sofle-rmk/tree/ui-rc9.5#build-and-flash) to create the ARM images. Run `python tools/package_release.py` on a clean committed checkout after building. Compare the source digest, role and hashes in the package manifest before flashing.

The local suite passed 34 Python tests, 121 Rust tests, the additional Rust verification executable and 68 Node tests. The Python total includes 11 checks of the separate RP2040 build tools. These counts describe software coverage only. The [OLED preview](https://github.com/Exnuz/pandakb-sofle-rmk/blob/ui-rc9.5/docs/rc95-preview.png) uses host-rendered frames.

## Review and fixes

- Restored the saved wireless slot on startup and checked the distinction between USB configuration and power alone. Added checks for menu confirmation, save state, new Vial commands and retained keycode IDs.
- Enforced the power cap after RGB layer blending. Kept each outgoing palette stable until acknowledgment and gated extended messages on peer capabilities. Test coverage includes missing packets and retries. Sustained radio traffic still needs a device test.
- Separated physical press counts from estimated text input. Checked minute windows, timer wrap, pause and restart, awards and level transitions. Only aggregate progress and preferences are checkpointed.
- Checked flash boundaries against the linker and UF2 builder. Tested journal interruption, page rotation, corruption, sequence wrap and recovery in simulated flash. The last unsaved interval can be lost. See [migration](MIGRATION.md).
- Checked independent paws, modifier poses, accessories, notification expiry, statistics pages and OLED bounds in the host renderer.

## Required on the keyboard

1. Export a Vial layout and color JSON. Keep the previous matching UF2 files. Confirm board and bootloader compatibility.
2. Follow the [English](RC9_5.md) or [Russian](RC9_5_RU.md) guide. Verify both matrices, encoders, mouse, menu, displays and Vial after a cold start.
3. Exercise USB, charging only, Bluetooth and receiver reconnection. While typing on both halves, switch layers and change colors repeatedly. Look for missed releases, stale colors or delayed statistics.
4. Save, restart and verify the layout, overrides, lighting, selected profile and counters. Check battery readings, sleep, wake and real power consumption. Do not clear existing bonds or progress to run routine tests.

No connected keyboard was flashed during software acceptance. Live WebHID, electrical compatibility, battery life, physical display orientation and BLE latency remain unverified.
