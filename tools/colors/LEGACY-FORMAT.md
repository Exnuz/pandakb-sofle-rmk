# Importing historical color exports

The independent converter reads the data format `webgui-key-colors-v1` used by
the previously supplied PandaKB editor archive. It does not contain that editor's
HTML, JavaScript, decompressor or assets. This is a new implementation of data
conversion, licensed under the editor's MIT license.

The file must explicitly declare `ledCount: 72` and `layerCount: 8` and contain:

| Field | Required contents |
| --- | --- |
| `format` | `webgui-key-colors-v1` |
| `colors` | Exactly 8 arrays of 72 `#RRGGBB` strings |
| `lockFlags` | Exactly 8 arrays of 72 integers, each 0–15 |
| `blinkColors` | Optional; if present, exactly 8 arrays of 72 `#RRGGBB` strings |
| `keyboardName` | Optional descriptive label; not an identity check |

An absent `blinkColors` table is converted to black, with an explicit notice.
Malformed or partial data is rejected as a whole. Dimensions and types are not
coerced, entries are not silently truncated, and LED indices are not remapped.

Historical exports do not identify their controller platform or a verified LED
map. Select the destination platform and explicitly confirm that the original
uses the documented Panda Sofle RGB 72-LED ordering. Another keyboard may have
72 LEDs with a different ordering; its name or count cannot establish compatibility.

Conversion/import edits the local project. It does not send HID requests, activate
colors or save flash. Inspect the result, export the modern project as a backup,
then connect/read the matching keyboard and apply it through the normal workflow.
Keep the original file and a separate Vial `.vil` backup.
