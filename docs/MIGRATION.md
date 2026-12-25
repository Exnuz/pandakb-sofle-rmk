# RC8.4 migration and compatibility

Back up the full Vial `.vil`, color JSON and known-working UF2 for each role.
Close Vial while using PandaKB Colors. Do not clear storage or bonds routinely.

| Platform/setup | Current candidate | Files to update | Verification |
| --- | --- | --- | --- |
| nRF52840, 2 halves, USB/BLE host | UI RC8.4 | LEFT and RIGHT | Both matrices, encoders, display orientation, layout and colors after restart |
| nRF52840, 2 halves and receiver | UI RC8.4 | LEFT, RIGHT and RECEIVER | Above checks plus receiver typing, color read/write and disconnect/reconnect |
| RP2040/Vial-QMK | Separate `rp2040` package | Only its own RP2040 images | Board revision, wired split, OLED, Vial and color profile; never use nRF images |

RC8.1 added capabilities v1; older nRF RC8 images are rejected by the independent
editor. That protocol minimum does not make an older receiver equivalent to
RC8.4. Update the roles in use together, and retain the same role when restoring.

RC8.4 does not intentionally change storage identifiers, keymap geometry or USB
identity. This source-level preservation is not a completed power-loss or
upgrade test. Historical hardware results in `release/verification.json` do not
certify this candidate. Follow [recovery EN](RECOVERY_EN.md) or
[RU](RECOVERY_RU.md), then complete their acceptance checklist.

BLE remains the split data transport for nRF. TRRS shared power does not establish
TRRS data support. Battery calibration and electrical wiring need hardware checks.
