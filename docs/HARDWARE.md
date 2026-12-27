# Supported nRF profile

This is the Panda Sofle RGB nice!nano-v2-derived mapping checked against vendor
sources, not a generic nRF52840 pin profile. A PCB revision marking has not yet
been recorded for the tested owner hardware.

| Function | Configuration |
| --- | --- |
| MCU | nRF52840 |
| Matrix | 5 × 6 per half, 60 switch positions total |
| OLED | SSD1306 128 × 32, SDA P0.17, SCL P0.20 |
| RGB | 36 LEDs per half, data P0.06 |
| External power | P0.13 HIGH, 50 ms startup delay |
| Split | BLE RIGHT to LEFT, experimental half-duplex P0.08 (Pro Micro RX / D0) for RIGHT matrix, encoder and standalone control |
| Optional host route | LEFT to BLE RECEIVER, then USB host |
| Battery ADC | VDDH, percentage not calibrated on hardware |

The authoritative complete pins/diode direction/encoder mappings are
`firmware/keyboard.toml`, with RIGHT-specific initialization in firmware sources.
Check those against the actual PCB before installing. Radio, storage and
bootloader assumptions do not establish support for arbitrary controller clones.

## RC9.20 electrical limits

This profile reserves UARTE1 and P0.08 on both halves. Check this contact before using the build.
RP2040 RC8 uses GP1 at the corresponding footprint position. See the [nice!nano mapping](https://github.com/zmkfirmware/zmk/blob/main/app/module/boards/nicekeyboards/nice_nano/arduino_pro_micro_pins.dtsi).
Pin position alone does not establish continuity or protection on a particular PCB.

The [vendor guide](https://pandakb.com/guides/sofle-rgb-mx-build-guide/) lists an optional
USBLC6-2SC6 for wired builds. The [kit description](https://pandakb.com/shop/pcb-kit/sofle-rgb-mx-pcb-kit/)
mentions TRRS insertion protection. The [part specification](https://www.st.com/content/st_com/en/technical-documents/DS4260.html)
covers ESD. It does not establish reverse-current protection, battery isolation or regulator sharing.
See also the [controller manufacturer's warning](https://nicekeyboards.com/docs/nice-nano/faq/).

Keep TRRS unplugged for normal battery use. For bench tests use a verified data + common ground
link with supply conductors isolated and compatible I/O levels on independently powered halves.
Disconnect both USB and battery sources before changing wiring. Verify continuity and absence of shorts
with all power disconnected. Do not rely on the firmware for electrical protection.
The optional receiver does not drive the split wire.
