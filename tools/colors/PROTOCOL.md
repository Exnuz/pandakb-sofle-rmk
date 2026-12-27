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
RMK extensions use bytes 12 through 18 as described below. Unused bytes are zero. Legacy echo responses fail this check.


## Extended nRF interface (marker version 1)

AC bytes 0–11 stay unchanged. Bytes 12=99h, 13=01h advertise this extension;
only the nRF profile enables it. Absence of the marker retains legacy behavior.
All integers below are unsigned little-endian. No automatic HID reconnection,
background writes, effect preview or flash-save retry is performed.

| Request | Successful reply |
| --- | --- |
| `02 AD` | bytes 2–3 LEFT version, 4–5 RIGHT version, 6–7 receiver version (0 unknown); byte 8 RIGHT sync (0 offline, 1 waiting, 2 palette ACK, 3 not applicable); bytes 9–16 active preferences; 17 read-only RGB slot; 18 active layer; 19–22 revision |
| `02 AE layer` | echo bytes 0–2; bytes 3–6 CRC32 IEEE; 7–10 revision |
| `02 AF mode brightness hue saturation speed zone flags timeout` | complete padded request echo; changes RAM only |
| `02 B0 revision[4]` | echo first 6 bytes only after a successful revision-guarded persistent RGB save |

On RC9.38 AC byte 18 reports 17 modes. Zero means legacy support for 10.
Modes 10 through 16 are Gradient, Starlight, Twin Comets, Aurora, Scanner,
Rain and Candle. The same range applies to each of the five slots.

Preferences limits: mode 0–9 (0–16 with the RC9.38 capability), brightness 0–100, hue/saturation/speed 0–255,
zone 0 all / 1 keys / 2 underglow; flags bit 0 Caps and bit 1 low battery;
timeout 0 auto / 1 20 seconds / 2 5 minutes / 3 never. RGB slot is informational;
this interface does not switch slots. Versions are firmware-reported numbers,
not identity proof or hardware-test evidence.

Each AE hash covers exactly 504 bytes for its layer: 216 primary RGB bytes
(LED index order), 216 blink RGB bytes, then 72 flag bytes. CRC32 IEEE uses
reflected polynomial EDB88320h, initial FFFFFFFFh, final XOR FFFFFFFFh.
The default project layer (216 bytes 20h, then 288 zero bytes) hashes B9F17F74h.

The UI passes its expected preferences to Save. It reads AD and compares all
8 preferences, verifies every AE digest against the captured project, requires
the same revision in AD and every AE, then sends B0 with that revision. This
uses 10 exchanges; palette-only API calls without expected preferences use 9.
Any failed AE or B0 aborts without fallback or retry. Only devices without
the extension use 152 full-readback requests then A6. This legacy path lacks
B0 atomicity against independent clients and local menu writes.

Colors takes a same-origin Web Lock for each entire HID operation, shared
between LEFT and RECEIVER. A competing operation fails without queuing.
Before Preview or Apply, extended devices must return eight AE digests
matching the session palette and the same live revision as AD. Legacy
devices must match all affected read blocks before the first write.
An intervening status refresh does not replace the palette snapshot.
Independent clients and other origins can still race unguarded block writes.

Diagnostic exports include reported versions, sync state, roles, active slot,
layer, revision and timing counters. They omit RGB preferences, palette data,
key events, USB serial numbers and raw HID reports.


## RC9.13 device-settings extension

AC byte 14=01h additionally gates the following commands. Older extended
firmware must not be probed for these commands. All writes below are explicit;
B2/B4 are RAM-only. A timeout/rejection invalidates the session without retry.

| Request | Successful reply / payload |
| --- | --- |
| `02 B1` | bytes 2–26: five `[mode,brightness,hue,saturation,speed]` slots; 27 active slot; 28–31 RGB revision |
| `02 B2` | request bytes 2–27 have the B1 slot/active layout; complete padded echo |
| `02 B3` | bytes 2–29 system settings; 30–31 system revision (u16 LE) |
| `02 B4` | request bytes 2–29 system settings; complete padded echo |
| `02 B5 sysRev[2] rgbRev[4]` | echo first 8 bytes only after revision-guarded Save all succeeds |

B3/B4 system bytes are: power, OLED sleep, menu timeout, contrast, display enable,
pet animation, gear, idle gesture rate, debounce, mouse speed, scroll speed,
mouse acceleration, RGB animation, award duration, graph period, autoscale,
record marker, comparison, page auto-return, page mask, then eight page indices.
The client validates each bound, Speed-page mask bit 0 and the full 0–7 page
permutation before a write. `extended.mjs` lists limits and named UI options.
AD adds byte 23 LEFT battery, 24 RIGHT battery (255 unknown), 25 flash fault,
26 reconnect count, 27 retry count. These bytes are interpreted only when the
RC9.13 marker is present.

Save all captures and validates its arguments, rereads B1/B3/AD, requires desired
slots/system/active preferences to match and B1 RGB revision to equal AD, then
checks all 8 AE hashes at that same revision. B5 receives both captured revisions.
This covers changes to non-active RGB slots between B1 and AD as well as palette
or system changes during verification. No unchecked palette is committed.
An ordinary advanced RGB Save can also validate expected slots before B0. It
leaves system preferences outside its durable-data acknowledgement.

## RC9.14 split status

For advanced LEFT version 0x090e or newer, AD byte 28 equal to 1 enables a
read-only extension. Byte 29 bit 0 means BLE is connected between halves,
bit 1 means the TRRS key path is qualified. Bytes 30–31 are a little-endian
wrapping count of RIGHT down edges accepted from TRRS before BLE, since LEFT
boot. These are aggregate events only. Recovery holds are excluded. The counter
does not measure latency or host delivery. Refresh status to sample again.

## RC9.20 link extension

Only advanced RMK with AC byte 15 equal to 1 exposes B6–B9. Start reports with 02 and opcode.
B6 returns bytes 2–12 (mode Auto/BLE only/prefer wire, LEFT panda/overview/diagnostics,
follow LEFT idle flag, RGB L/R 0–100, VDDH L/R correction in mV + 100, USB/battery
inherit/auto/eco/normal, notice off/900/1800/3000 ms, format 1), system revision LE16 at
13, ready at 15. B7 echoes the values and expected revision after volatile update.
Verify with B6 before B5 Save all. Device exports include linkReference when connected.
Import stages a local draft. Imports never switch transport automatically.

B8 and B9 byte 2 is 1. B8 byte 3 bits are LEFT USB, RIGHT USB, fresh RIGHT, RIGHT RGB visible.
Byte 4 is smoothed response quality (255 unknown), 5 last fault. LE16 from 6 are RTT µs,
radio-first count, VDDH L/R mV, valid, errors, invalid, timeout, scan last/max/peer max µs,
stack L/R in 4-byte units. B9 LE16 counters at 3 are OK, absent/timeout, invalid/CRC,
DMA stop, busy, clock, late, UART, degraded. Diagnostic counters can wrap. Neither these
readings nor VBUS establish safe power sharing. Link quality is unrelated to BLE RSSI.

## RC9.26 extension

AC[16] = 1 enables the following only if AC[15] = 1. B6/B7 still carry 11 bytes.
LEFT dashboard 3 selects Panda on VBUS and Overview on battery. Config byte 10
is 1 | (policy << 1) | (transition << 3). Policies 0–2 are balanced, performance,
saver. Transitions 0–5 select 100, 0, 50, 150, 200, 300 ms. B9[21] gives
absent/probe/live/lost/fault/disabled/stopped. A connected receiver appends
stack in units of 4 bytes and firmware version at LE16 offsets 22 and 24.

BA selects a page in byte 2. Page 0 holds eight wire events from byte 3, each
a code and LE16 age in seconds (saturates at 65535). Pages 1–2 hold two
13-byte day records at offset 4 (local days since 1970 LE16, text count LE32,
active seconds LE24, peak WPM LE16, physical presses LE16 saturating at 65535).
Pages 3–12 hold six LE32 physical counters per matrix row from byte 4.
BA[3] on pages 1–12 indicates clock sync. Through RC9.26 reads were live.
In RC9.31 read BA/0 first. It freezes days and counts and returns a nonzero
LE16 generation at offset 27. Pages 1–12 echo it at 30. On mismatch discard
the result and restart at page zero. Never repeat BB as part of this retry.
B9 byte 26 equal to 1 enables BA/254. Seven LE32 values at offset 3 count
physical valid responses, accepted states, duplicates, rejects, fallbacks,
errors and qualification frames. Legacy counters saturate at 65535.
BB sets local days since epoch and seconds since midnight as LE32 at 2 and 6.
This is explicit, never sent during discovery. Sync again after reboot or a time zone change.

## RC9.37 guarded previews and downgrade

AC byte 17 equal to 1 enables the following 32-byte reports on nRF.
Offsets start at zero. Multi-byte integers are little endian. Unused bytes
are zero. Success echoes the request. Rejection changes byte 0 to FF.

* 02 BD stages the 26 B2 payload bytes from offset 2, replacing older staging.
* 02 BE adds the 28 B4 payload bytes from offset 2. Neither report changes RAM preferences.
* 02 BF carries the 8 AF preference bytes at 2, system revision at 10 (u16),
  RGB revision at 12 (u32), CRC32 of BD and BE payloads concatenated at 16
  and a mode at 20. Mode 1 validates both staged sections, active slot and
  revisions before applying them together. Mode 0 updates RGB only.
  BF consumes staging even on failure. Staging expires at 5000 ms from BD
  or a route change. Read B1, B3 and AD again before accepting the preview.
* 02 BC uses the same revision fields as B5. Only request after confirming
  a complete backup and verifying B1/B3/AD/B6 and all 8 AE digests.
  It saves current settings, confirms the legacy journal, then commits
  a PC04 page with plain four-bit flags. Another full save restores CFG1.
  Do not downgrade on failure or timeout. Never retry writes automatically.

These guards do not combine palette chunks into an atomic operation.
Older clients retain B2/B4/AF and their original concurrency limitations.

## RC9.49 display settings and live counters

B6[16] = 49 enables display options at bytes 17-18 (LE16). B7 sends the
same marker and options with the expected system revision at 13-14 and
byte 19 zero. A legacy request with byte 16 zero preserves display options.
Read B6 back before Save all. Reject reserved upper bits and page value 3.

| Bits | Meaning in increasing value order |
|---|---|
| 0-1 | RIGHT page 0 selection, Auto / Live / Speed |
| 2-3 | tap visibility, 80 ms / off / 50 ms / 120 ms |
| 4-5 | Live FPS limit, 30 / 20 / 15 / 10 |
| 6, 7 | hide HELD, hide PEAK |
| 8 | RIGHT feedback via LEFT instead of local |
| 9-10 | WPM window, 2 / 1 / 3 / 5 seconds |
| 11 | count numeric keypad for WPM only with Num Lock |

For a volatile PEAK reset send B7 with current base settings, expected
system revision, marker 49, zero option bytes and byte 19 set to 1.
The ready device echoes success and resets PEAK to current holds without
applying settings or committing flash. Never repeat an uncertain reset.

BA page 253 echoes the page with byte 3 = 49. Byte 4 is maximum queue
depth. LE32 counters at 5 and 9 count repairs and path switches. LE16 at
13, 15, 17 give maximum TRRS RTT in microseconds, maximum BLE RTT and
recent BLE RTT in milliseconds. Offset 19 holds estimated gaps (LE32).

## RC9.53 diagnostics

Only when BA page 253 byte 23 equals 53, byte 24 gives measured RIGHT
OLED FPS (255 unavailable). LE16 at 25 and 27 give sample age and initial
sync latency in milliseconds (65535 unavailable). LE16 at 29 counts
queue overflows. Zero is valid for each field. No typed content is included.

## RC9.57 diagnostics and backup consistency

BA page 253 retains byte 23 = 53. Byte 31 = 57 enables read-only BA
page 252. Its byte 3 is 57. Byte 4 bits 0 and 1 report available BLE and
qualified TRRS paths respectively. Byte 5 reports a recent RIGHT input (key or encoder)
(1 BLE, 2 TRRS, 0 unknown or expired after 2 seconds). The next poll can
show another path. A connected cable alone does not establish a key route.
LE16 at 6 and 8 count LEFT rejected TRRS control mailbox inserts on RX and
TX since boot. Byte 10 = 1 enables the corresponding RIGHT counts at 11
and 13, only while standalone TRRS telemetry is fresh (<4 s). Each counter
saturates at 65535. Page 253 at 29 remains the separate key FIFO count.
Age at 25 now includes elapsed time since LEFT received the sample.

Colors checks all eight layer digests and settings revisions around backup
reads. On conflicting external edits, export local changes before reconnecting
to read a new baseline. A failed validation must never trigger a write.
The last confirmed link settings remain exportable after disconnect.
