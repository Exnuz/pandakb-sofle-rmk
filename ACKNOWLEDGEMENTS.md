# Acknowledgements and source lineage

PandaKB Sofle builds on work by the keyboard and embedded Rust communities.
This document records which work was used, which work served as a reference,
and which components belong to historical versions. It supplements the actual
copyright and license notices rather than replacing them.

Historical tags and the current RC9.5 candidate have different contents. RP2040/QMK, nRF52840/RMK and the independent color
editor are separate packages. Attribution here does not establish hardware
compatibility or permission to relicense another author's contribution.

## Firmware foundations and hardware references

| Project or contributor | Contribution to this project | Source |
| --- | --- | --- |
| HaoboGu and RMK contributors | Vendored Rust keyboard framework, configuration macros and example application scaffolding used by the nRF firmware. The recorded base is `986017d901c7609a9a79167686524f014effa68a`, with project changes maintained locally. | [RMK pinned base](https://github.com/rmk-rs/rmk/tree/986017d901c7609a9a79167686524f014effa68a) |
| Josef Adamcik and Sofle contributors | Sofle keyboard design lineage. The project adapts the PandaKB board profile rather than claiming support for every Sofle revision. | [SofleKeyboard](https://github.com/josefadamcik/SofleKeyboard) |
| PandaKBLab / PandaKB | Original Panda Sofle RP2040 board/keymap sources used by the QMK variant. Recorded reference `887274498cfcbe5d531be4a9f612e5984780e8a2`. | [PandaKB QMK source](https://github.com/PandaKBLab/QMK-firmware-for-keyboards/tree/887274498cfcbe5d531be4a9f612e5984780e8a2/sofle/sofle) |
| PandaKBLab nRF configuration and Penguinchat lineage | Factory Sofle/nice!nano configuration used to check physical pins, OLED/RGB wiring and external-power polarity. The recorded vendor snapshot is `1eb5e357988885dc58f82d2494f7e94bc289d01e`. This is a hardware/configuration reference, not the radio stack used by RMK. | [PandaKB ZMK configuration](https://github.com/PandaKBLab/zmk-for-PandaKB/tree/1eb5e357988885dc58f82d2494f7e94bc289d01e), [Penguinchat configuration project](https://github.com/Penguinchat/zmk-for-PandaKB.com-) |
| ZMK contributors | Reference nice!nano v2 board description and external-power initialization used during the nRF hardware audit. | [nice!nano v2 definition](https://github.com/zmkfirmware/zmk/blob/v0.3/app/boards/arm/nice_nano/nice_nano_v2.dts), [external power driver](https://github.com/zmkfirmware/zmk/blob/v0.3/app/src/ext_power_generic.c) |
| QMK contributors | Firmware foundation of the separate RP2040 package and a source of keyboard configuration concepts and protocol documentation. | [QMK firmware](https://github.com/qmk/qmk_firmware) |
| Vial contributors | Dynamic keyboard configuration protocol, Vial-QMK fork and desktop/web configuration client. The RP2040 colors base is `dd43959ae5c08d8a28d38a1acf7b04e86b14a344`. | [Pinned Vial-QMK](https://github.com/vial-kb/vial-qmk/tree/dd43959ae5c08d8a28d38a1acf7b04e86b14a344), [Vial GUI](https://github.com/vial-kb/vial-gui) |
| Jens Bonk-Wiltfang and Drew Petersen | Retained Panda/Sofle source headers credit Jens for VIA/RGB underglow modifications and Drew for Vial support. These names are preserved without guessing personal GitHub accounts. | [Retained upstream keymap headers](https://github.com/PandaKBLab/QMK-firmware-for-keyboards/tree/887274498cfcbe5d531be4a9f612e5984780e8a2/sofle/sofle) |

## Per-key colors and editor references

| Project or contributor | Contribution to this project | Source |
| --- | --- | --- |
| kolbenhans / qmk-modules | The RP2040 variant integrates the GPL-declared `key_colors` module with local integration changes. Recorded module revision `f105f5017cc54797301be78dfd2431a1675e3137`. The nRF implementation provides a compatible color-packet interface in Rust. Protocol compatibility and reused module code are distinct kinds of contribution. | [Pinned QMK modules](https://github.com/kolbenhans/qmk-modules/tree/f105f5017cc54797301be78dfd2431a1675e3137) |
| kolbenhans / SofleRGB | Reference integration of Vial, per-key colors and the browser editor. Recorded reference revision `8b574288ca32f08aae03cb5dd63c78c03573aebf`. Audio visualizer and layerhook features from that project are not claimed as implemented here. | [Pinned SofleRGB reference](https://github.com/kolbenhans/SofleRGB/tree/8b574288ca32f08aae03cb5dd63c78c03573aebf) |
| kolbenhans / qmk-webgui | Historical editor integration and reference for the color workflow. Redistribution permission for the audited editor revision was not established. The new independent editor does not bundle its HTML or XZ runtime. | [Audited editor revision](https://github.com/kolbenhans/qmk-webgui/tree/2cfa8d899740590f004e6cbb276b7ab51afcd6bc) |
| Panda Sofle firmware metadata | The independent editor's board-map JSON derives from the firmware LED/matrix coordinates and retains separate GPL attribution. Original editor code and board data have separate license notices. | [PandaKB source](https://github.com/PandaKBLab/QMK-firmware-for-keyboards/tree/887274498cfcbe5d531be4a9f612e5984780e8a2/sofle/sofle) |

## Graphics and display work

The RC9.5 companion, clothing, award cards, motion and timeline are original
project pixel drawings and Rust implementations. The keyboard pet interaction
was inspired by [Luna](https://github.com/HellSingCoder/LimeKeyboard#keyboard-pet-luna).
Other design references include [vertical OLED animations](https://github.com/marekpiechut/qmk-animations),
[ZMK display widgets](https://zmk.dev/docs/config/displays) and
[QMK display menu](https://github.com/drashna/qmk_modules/tree/main/display_menu).
These references contributed ideas only. No external sprite sheets or menu
implementations are included in the new renderer.

| Project or contributor | Contribution to this project | Source |
| --- | --- | --- |
| HellSingCoder | Luna keyboard pet used in historical nRF versions and retained RP2040 variants. The nRF RC8.2 and later candidates replaces these frames and the former QMK layer bitmaps with newly generated Panda Face and geometric tiles. Historical credits and license conditions remain applicable to the historical material. | [Luna Sofle keymap](https://github.com/HellSingCoder/qmk_firmware/tree/master/keyboards/sofle/keymaps/helltm) |
| Exnuz project contributions | Project-specific firmware additions, display/menu integration, WPM presentation, build/recovery tools, original Panda Face generator and independent color editor. File-level notices and the provenance review describe the asserted scope. A tool-created file alone is not proof of ownership or permission to relicense third-party material. | [PandaKB Sofle project](https://github.com/Exnuz/pandakb-sofle-rmk) |

## Embedded runtime and radio dependencies

| Project or contributor | Contribution to this project | Source |
| --- | --- | --- |
| Embassy contributors | Async executor, nRF peripheral support, USB and timing infrastructure. | [Embassy](https://github.com/embassy-rs/embassy) |
| Trouble contributors | BLE host stack used by the RMK dependency graph. | [Trouble](https://github.com/embassy-rs/trouble) |
| alexmoon / nrf-sdc contributors | Rust wrappers for SoftDevice Controller and MPSL. Their MIT/Apache terms are separate from the Nordic binary libraries. The recorded wrappers are 0.4.0 and sys crates are 0.3.0. | [nrf-sdc and nrf-mpsl](https://github.com/alexmoon/nrf-sdc) |
| Nordic Semiconductor | SoftDevice Controller/MPSL binaries and associated device support. The exact Nordic terms, IC-use restrictions and notices must accompany the relevant binary distribution. | [Nordic nrfxlib](https://github.com/nrfconnect/sdk-nrfxlib) |
| Arm and CMSIS contributors | Runtime/device support represented in the dependency notices and MPSL attribution. | [CMSIS 5](https://github.com/ARM-software/CMSIS_5) |

The dependency inventory and THIRD-PARTY-LICENSES.zip in a release record
additional packages and notices. This human-readable list highlights major
foundations and direct references. It is not a complete list of every
transitive author, an endorsement by those authors, or a legal clearance report.

Existing QMK/Vial/RMK and dependency license texts, copyright headers and
attribution requirements remain authoritative. See THIRD_PARTY_NOTICES.md,
LICENSE-SCOPE.md and the per-release notice archive for the relevant version.
