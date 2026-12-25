# Supported RP2040 profile

Specific Panda Sofle RGB mapping, flash size 2 MiB. A verified PCB revision label
still needs to be recorded. Sources define 60 matrix positions, including encoder
push buttons, 58 key LEDs and 14 other LEDs. SSD1306 OLED is 128 × 32.

| Function | GPIO |
| --- | --- |
| Rows | GP5, GP6, GP7, GP8, GP9 |
| Columns | GP27, GP26, GP22, GP20, GP23, GP21 |
| Handedness | GP4, low for LEFT |
| Split serial | GP1 |
| OLED | GP2 / GP3 |
| RGB data | GP0 |
| EC11 | GP28 / GP29, reversed ordering on RIGHT |

Confirm controller marking, flash size and actual PCB wiring. The authoritative
board files are in keyboards/pandakb/sofle. Upstream generic Sofle readmes in
that directory describe other historical hardware too. This profile does not
establish compatibility with every Sofle or RP2040 replacement controller.
