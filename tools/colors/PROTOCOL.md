# Color transport

Derived from the QMK keymap HID handler and RMK `panda_colors.rs`.
Reports are 32 bytes, report ID 0, usage page FF60 / usage 61. All color
operations use byte 0 = 02. Vial identification uses FE 00, with an 8-byte UID
in response bytes 4–11. VIA layer count uses 11, count in response byte 1.

| Subcommand | Payload after family/subcommand | Response |
| --- | --- | --- |
| A4 | none | activate colors, echo header |
| A5 | layer, LED offset, count, RGB triples | write primary colors, count 1–9 |
| A6 | none | persist, success header 02 A6, failure starts FF |
| A7 | layer, LED offset, count | read RGB triples starting at byte 5 |
| A8 QMK | layer, LED index, flags | single flag value, echoed |
| A8 RMK | layer, LED offset, count, flags | chunk, one byte per LED |
| A9 | layer, LED offset, count | read flags, max 27, data from byte 5 |
| AA | layer, LED offset, count, RGB triples | write blink colors, max 9 |
| AB | layer, LED offset, count | read blink colors, max 9 |
| AC | none | read-only capabilities, documented below |

Layers 0–7, LEDs 0–71. Flags bits 0/1/2 gate on Num/Caps/Scroll and bit 3
enables blinking. QMK and RMK A8 framing differs, so an explicit profile is
essential. Requests are serialized. Read responses must match subcommand,
layer, offset and count. Timeout invalidates the session. Simultaneous Vial
and editor access is unsupported on the shared interface.

The editor validates the full project before writes and sends changed RGB/blink
blocks of up to 9 LEDs. QMK flag writes are single-LED; RMK flag writes are counted
chunks of up to 27 LEDs. Full Apply reads back the complete live palette and then
activates it. The optional local-development Preview reads back only the blocks
it changed, then always activates, including unchanged previews after an external mode switch. Unchanged fields in that preview remain a cached
baseline, not a new verification of every device entry.

Save is a separate user action. In local RC8.5 it rereads the complete palette
after either Preview or Apply, compares it to the captured project, and sends A6
only on a complete match. Failure invalidates the session without automatically
repairing the palette or retrying flash writes. This is not an atomic transaction
with independent clients: keep Vial closed. A live readback and A6 acknowledgement
do not establish physical flash persistence or second-half delivery.

Transport diagnostics retain counters and at most 64 successful round-trip timing
samples. They do not retain raw reports or typed text. The USB endpoint role and
the color target role are separate: a receiver PID can forward capabilities from
LEFT. Capabilities v1 do not identify the exact installed firmware revision.

AC response bytes 0–11 are `02 AC 50 43 4F 4C 01 platform role 08 48 01`.
Platform 1 is QMK and 2 is RMK. Role 0 means hardware-handed QMK and 1 means
RMK LEFT central, including requests forwarded by RECEIVER. Byte 6 is the
capabilities version. Byte 11 is the color storage/wire schema identifier.
All remaining bytes are zero. Legacy echo responses fail this check.
