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
| Split | BLE RIGHT to LEFT |
| Optional host route | LEFT to BLE RECEIVER, then USB host |
| Battery ADC | VDDH, percentage not calibrated on hardware |

The authoritative complete pins/diode direction/encoder mappings are
`firmware/keyboard.toml`, with RIGHT-specific initialization in firmware sources.
Check those against the actual PCB before installing. Radio, storage and
bootloader assumptions do not establish support for arbitrary controller clones.

TRRS power distribution must be checked electrically, including battery and USB
power interactions. The firmware does not implement a wired split transport.
