# nRF52840 backup, update and recovery

## Hardware and roles

This package targets the documented Panda Sofle nice!nano-v2-derived nRF52840
pin profile, SSD1306 and 36 LEDs per half. Confirm the actual PCB and controller.
LEFT is the central, RIGHT is its BLE peripheral, RECEIVER is an optional USB
dongle. The route is RIGHT → LEFT → RECEIVER. RC9.26 adds a parallel key path over TRRS. For recovery use BLE with TRRS disconnected. Check [electrical limits](HARDWARE.md) before connecting a cable.
Battery percentage calibration and shared-power wiring need hardware validation.

## Preserve settings

Export the full `.vil` in Vial, then close Vial before opening the color editor.
Export colors independently. Keep the known-working UF2 for each role and its
SHA256. Neither backup contains a proven portable copy of all BLE bonds.
Do not clear bonds or reset storage as part of a routine firmware update.

Use matching RC9.26 images for the roles in your setup. RC8.1 introduced color
capabilities and is only the minimum editor protocol version. RC9.26 changes
receiver routing and lighting behavior. Storage identifiers and layout geometry
are preserved in source; migration hardware tests remain pending.
See [migration](MIGRATION.md) for role selection and checkpoints.

## Update

Connect one board directly by USB. Double Reset opens the UF2 loader, normally
NICENANO. Confirm INFO_UF2.TXT identifies nRF52840/nice!nano. Copy the matching
LEFT, RIGHT or RECEIVER image. Repeat only for roles being updated. A USB role
maintenance command is an alternative only on previously supported firmware.

After boot, verify the expected role, BLE halves, USB typing, receiver path,
OLED, Vial layout and colors. Export backups again after a confirmed migration.
The independent editor rejects legacy firmware without capabilities v1.

## Recover to previous RMK

Use double Reset and the saved image for the same role. Restore a compatible
`.vil` if needed. Avoid full erase, settings reset and bootloader replacement
unless following a separate verified repair procedure. A wrong-role application
can normally be replaced through the loader, but board-specific recovery still
needs hardware acceptance.

## Factory ZMK restoration remains unverified

Vendor ZMK application images begin at 0x26000 and depend on the former Nordic
MBR/SoftDevice layout. RMK starts at 0x1000 and can replace that area. Copying a
vendor application UF2 alone is therefore not a documented complete factory
restore. Existing ROLLBACK files restore older RMK applications. A complete,
board-specific vendor stack restoration procedure must be validated separately.

## Hardware acceptance, pending

Record board revision and all three hashes. Verify matrix press/release, held
key disconnect/reconnect, encoders, menu, OLED orientation/WPM, direct USB,
direct BLE, receiver, all profile switches, Vial layout persistence, palettes
after power loss and bootloader recovery. Battery accuracy requires measurements.
