# RC9.61 migration and compatibility

Back up the full Vial `.vil`, color JSON and known-working UF2 for each role.
Close Vial while using Keyboard Colors. Do not clear storage or bonds routinely.

| Platform/setup | Current candidate | Files to update | Verification |
| --- | --- | --- | --- |
| nRF52840, 2 halves, USB/BLE host | UI RC9.61 | LEFT and RIGHT | Both matrices, encoders, display orientation, layout and colors after restart |
| nRF52840, 2 halves and receiver | UI RC9.61 | LEFT, RIGHT and RECEIVER | Above checks plus receiver typing, color read/write and disconnect/reconnect |
| RP2040/Vial-QMK | Separate `rp2040` package | Only its own RP2040 images | Board revision, wired split, OLED, Vial and color profile; never use nRF images |

RC8.1 added capabilities v1; older nRF RC8 images are rejected by the independent
editor. That protocol minimum does not make an older receiver equivalent to
RC9.26. Update the roles in use together, and retain the same role when restoring.

RC9.26 does not intentionally change storage identifiers, keymap geometry or USB
identity. This source-level preservation is not a completed power-loss or
upgrade test. Historical hardware results in `release/verification.json` do not
certify this candidate. Follow [recovery EN](RECOVERY_EN.md) or
[RU](RECOVERY_RU.md), then complete their acceptance checklist.

Matching halves can establish experimental split control without BLE. RC9.26 adds an experimental parallel key link on P0.08. Read [hardware limits](HARDWARE.md) before connecting any cable.

## RC9.5 through RC9.26 storage and rollback

RC9.26 reads PKS1 v1РІР‚вЂњv4 and writes v5. Earlier builds may ignore v5 and load stale settings or progress. A rollback can lose progress.

LEFT reserves four pages at 0xDC000РІР‚вЂњ0xDFFFF for typing progress.
The link and UF2 boundaries end at 0xDC000 (exclusive). The RMK store still
starts at 0xE0000. Lighting and overrides still start at 0xE8000 and 0xEA000.
Keep all three images from your previous release. Rolling back may overwrite
progress and older firmware may ignore the new settings extension. Remove
STAT NEXT and STAT PREV assignments before loading an older keymap reader.
A saved .vil and color export do not include XP. Check the LINK selection after
upgrading because RC9.26 resumes the stored wireless slot on startup.

RC9.26 requires matched wire framing on both halves. Remove OLED Next and TT assignments before downgrade. Export the Vial layout separately from the Colors device profile.
