# RP2040 component credits

This separate GPL firmware retains original file notices. These credits supplement
the corresponding complete source archive and do not replace any license grant.

| Source | Contribution |
| --- | --- |
| [Josef Adamcik / Sofle](https://github.com/josefadamcik/SofleKeyboard) | Keyboard design lineage; source headers also retain Jens Bonk-Wiltfang's VIA/RGB and Drew Petersen's Vial credits |
| [PandaKBLab](https://github.com/PandaKBLab/QMK-firmware-for-keyboards/tree/887274498cfcbe5d531be4a9f612e5984780e8a2/sofle/sofle) | Panda board and keymap sources adapted for this exact RP2040 profile |
| [QMK](https://github.com/qmk/qmk_firmware) and [pinned Vial-QMK](https://github.com/vial-kb/vial-qmk/tree/dd43959ae5c08d8a28d38a1acf7b04e86b14a344) | Firmware core, Vial layout configuration and dependencies with retained individual terms |
| [kolbenhans key_colors](https://github.com/kolbenhans/qmk-modules/tree/f105f5017cc54797301be78dfd2431a1675e3137) | GPL per-key/layer color module, with local integration and capability response |
| [kolbenhans SofleRGB](https://github.com/kolbenhans/SofleRGB/tree/8b574288ca32f08aae03cb5dd63c78c03573aebf) | Reference integration and workflow |
| [HellSingCoder / Luna](https://github.com/HellSingCoder/qmk_firmware/tree/master/keyboards/sofle/keymaps/helltm) | Retained RP2040 OLED pet artwork; separate nRF RC8.2+ uses original Panda Face instead |
| Exnuz project contributions | Board integration, OLED/WPM/lighting additions, independent editor and build/recovery tools; existing upstream rights are preserved |

The historical kolbenhans/qmk-webgui editor is not bundled because redistribution
permission for the audited editor revision was not established. The independent
editor in `tools/colors` has its own MIT code and separate GPL board-data notices.
See the repository's [full acknowledgements](https://github.com/Exnuz/pandakb-sofle-rmk/blob/main/ACKNOWLEDGEMENTS.md)
and the complete source package for transitive dependencies and their notices.
