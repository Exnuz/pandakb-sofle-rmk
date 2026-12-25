# Keyboard Colors

Version **0.2 local** is a local development candidate, not a hardware-verified
release. Browser interaction and physical keyboard acceptance are still required.

Independently authored WebHID editor for supported keyboard color profiles.
Original frontend and tools are MIT licensed. Board coordinate metadata retains
GPL-2.0-or-later terms separately, with attribution in NOTICE.md. No code, HTML, decompressor or
other assets from kolbenhans/qmk-webgui are included. Firmware retains its own
licenses. The wire specification was read from the firmware implementations.

## Run

Install Python 3.11+ and use desktop Chrome or Edge.

```sh
python serve.py
```

On Windows, `Start-Colors.cmd` uses installed Python. Open the printed localhost
URL in Chrome or Edge. The package uses local files only and works without
internet after installation. Offline projects can be edited and exported
without hardware. WebHID access is granted through the browser chooser.

## Workflow

1. Select the firmware profile. QMK requires COLORS RC1.1 or later on the
   specific Panda Sofle RGB RP2040 board. RMK requires UI RC8.1 or later on
   the documented nRF board. Both must expose color capabilities v1.
2. Keep Vial closed and connect by USB. For RMK use LEFT or RECEIVER.
3. Connect and read checks USB IDs, Vial UID, capabilities v1, 8 layers and every color/flag entry.
4. Export the connection backup. Keep a separate `.vil` backup from Vial.
5. Select LED indices and use **Apply primary**, **Apply blink**, or **Apply
   flags** for the property being edited. The other properties are preserved.
   Single-LED selection loads its exact RGB, blink and flags. Mixed selections
   show mixed fields. Four independent checkboxes support all 16 flag combinations;
   mixed checkbox bits stay unchanged until you choose them. RGB channels keep
   their full 0–255 precision. LED indices include underglow.
6. **Fast preview** writes and reads back changed blocks. **Apply and verify all**
   sends changed blocks and reads all 8 layers. Both activate the live colors.
   **Verify all and save** rereads the complete palette before requesting storage;
   a mismatch stops Save. Edits, Import, Restore, Copy layer or Undo require a new
   successful Preview or Apply for that project revision.
7. Verify persistence after a power cycle. QMK Save cannot guarantee atomic
   storage on both halves. This editor cannot independently inspect remote flash.

Install the prepared firmware containing the read-only AC capabilities response.
Old KEY_COLORS_RC1/UI RC8 binaries lack this response and are rejected before
palette writes. Capabilities identify the wire schema and platform, not the
exact firmware commit. Unsupported responses or timeouts cause disconnection.

Changes in the editor are local until Preview or Apply. The initial backup remains
exportable after a failed operation. Import validates the complete project
before changing it and performs no HID writes. Imports in the old
`webgui-key-colors-v1` format require explicit confirmation of the controller
profile and Panda Sofle RGB 72-LED ordering. Missing blink colors become black
with a warning. See [legacy format and limitations](LEGACY-FORMAT.md).

Every project edit also attempts a versioned local draft save, separately for
QMK and RMK. On page load or profile switch, **Restore local draft** is explicit:
it edits the local project and never connects to or writes a keyboard. Damaged,
foreign-platform and unsupported-version drafts are rejected before replacement.
Blocked/full browser storage leaves the working project intact and reports the
failure; export a file instead. Browser data can be cleared or lost, and changing
the server address/port uses a different storage origin. A local draft is not a
portable backup. Existing or unreadable drafts are never silently overwritten: Restore them first, or explicitly confirm replacement on the first edit. Cancelling preserves the saved draft and pauses autosave for that profile until Restore or reload; current edits remain available for Export. No-op edits leave history and verified Save unchanged.

Switching profiles, replacing an edited project or leaving the page warns about
changes without a confirmed downloaded backup or acknowledged keyboard Save. Cancellation
keeps the project, layer, selection and Undo history. Preview, Apply and local
draft saves do not suppress this warning. Project Export only starts a browser
download; check that the file reached your Downloads folder, then use
**Confirm downloaded backup**. Starting, blocking or cancelling a download alone
does not clear the warning. Edits invalidate the pending confirmation; export the
current project again. An acknowledged keyboard Save
also marks that revision protected, but a power-cycle check is still required.

**Copy layer** replaces the explicitly selected destination layer, preserving all
72 LEDs' RGB, blink and flags. Undo restores the previous destination. This is a
local edit until Preview or Apply.

File import and USB operations are mutually exclusive. During asynchronous
file reading or USB operations, the relevant controls are disabled and reentrant
operations are ignored. Invalid local imports preserve the connection and
the previously verified project. Failed USB Apply invalidates that session
and requires reconnecting and reading the actual keyboard.

The protocol caches an independent snapshot read from the device and sends
only changed 9-LED RGB/blink blocks. nRF flag writes use blocks of up to 27
LEDs, while QMK's existing A8 command writes one flag. A one-primary-block
edit uses 154 requests including full readback and activation. A complete
replacement uses 305 requests on nRF or 857 on QMK. Fast preview of one RGB
block uses 3 requests (write, matching read, activation); an unchanged preview
always uses one activation exchange so WHITE or another externally selected effect returns to Per-key. Save uses 152 reads
followed by A6 only if every field matches. These are protocol-test
counts, not measured hardware latency. Vial must stay closed because the
shared legacy HID interface has no transaction identifiers.

**Operation report** shows local request counters, timing, verification scope,
USB endpoint and color-target roles (a receiver forwards to LEFT), and color
capability version. Capability version does not identify a firmware build.
**Export operation report** downloads this metadata without palette payloads,
key events or serial numbers; it does not mark your project exported. The last
report remains available after disconnect. Timing without samples is shown as
unknown, not zero latency.

The physical keyboard map shows 58 key LEDs and 14 underglow LEDs separately.
Full EN/RU controls and measured latency are still release acceptance items.
Hardware was not accessed during development.

## Проверка и восстановление

Закройте Vial перед подключением редактора. Выберите QMK или RMK и подключите
нужную плату через USB. Экспортируйте резервную копию подключения до Apply.
Import и Restore local draft меняют только локальный проект. Fast preview
проверяет изменённые блоки; Apply проверяет все слои. Save повторно читает все
цвета и флаги перед записью. Локальный черновик не заменяет экспорт файла.
Copy layer копирует все цвета и флаги в явно выбранный слой; доступна Undo.
После ошибки переподключитесь и прочитайте
фактическое состояние. Резервную раскладку `.vil` сохраняйте отдельно в Vial.

## Development

```sh
node --test tests/*.test.mjs
```

Browser controls and real HID still require acceptance on hardware. Tests use the
actual app entry and event handlers with a simulated DOM/browser storage, and the
actual transport/protocol against a simulated device. No connected hardware is
used by these tests.
