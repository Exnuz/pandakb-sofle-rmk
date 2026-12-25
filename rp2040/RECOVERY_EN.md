# RP2040 backup and recovery

## Identify and back up

This procedure applies only to the documented PandaKB Sofle RGB RP2040 2 MiB
profile. Confirm the MCU and PCB wiring before choosing the image. Keep the
known-working UF2 separately, with its checksum. Export the complete Vial `.vil`,
including layers, encoders, Tap Dance, macros, combos and overrides. Export
colors separately. The independent editor format differs from the old GUI.

## Upgrade

Disconnect power before changing the split cable. Enter the RP2040 BOOTSEL
loader on each half using the board's documented button/pads. Confirm the
RP2040 boot volume, commonly RPI-RP2, and its INFO_UF2.TXT. Copy the same
RP2040 COLORS_RC1_1 UF2 to each half, then reconnect USB on the left.

Old OLED_GUIDE uses BUILD_ID D5A536 and different EEPROM layout. Upgrading to
colors requires restoring `.vil` manually. RC1 to RC1.1 preserves C02012 and
the existing storage geometry by design, but still requires backups and
later hardware validation. Firmware copying does not migrate color JSON.

## Recovery

If the application is unusable, BOOTSEL is the recovery entry point. Copy the
known-working RP2040 UF2, then restore its compatible `.vil`. Avoid flash erase
utilities as a routine recovery step because they remove stored settings.
An old application may initialize its own storage after rollback. Preserving
the old flash region is not a guarantee of configuration restoration.

## Acceptance, pending hardware

Record firmware SHA256 and board revision. Test both halves, both encoder
directions and pushes, OLED orientation, WPM, lighting, all Vial features,
Save, full power cycle and layout restoration. For colors test loss of the
second half during Save and retry. Record which half actually retained the
table. No claim of atomic two-controller persistence is made.
