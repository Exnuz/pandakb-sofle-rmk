# Component licensing

Original editor JavaScript, HTML, CSS, tests and Python tools are MIT licensed.
See LICENSE. The independent implementation uses documented firmware packets.
It includes no kolbenhans/qmk-webgui HTML or decompressor.

`web/board-map.json` is derived from the PandaKB Sofle firmware's Vial RGB
metadata. It retains GPL-2.0-or-later terms separately. See LICENSE-BOARD-DATA.
The data records 72 LED positions and their physical matrix association.

Source lineage includes Josef Adamcik's Sofle, PandaKBLab board modifications
and this project's color metadata integration. Original firmware copyright
notices name Josef Adamcik, Jens Bonk-Wiltfang and Drew Petersen. The mapping
was extracted from the prepared Vial-QMK Panda Sofle RGB metadata, with the
same mapping independently compared against the prepared RMK metadata.

Firmware source and its licenses remain in the separate platform packages.

The legacy import module is an independent conversion of the historical
`webgui-key-colors-v1` exported data schema. Only the schema and field semantics
were examined for compatibility. No historical editor implementation or assets
are redistributed by that converter. See LEGACY-FORMAT.md.
