# Keyboard Colors

Version **0.11 local** works with RC9.38. Use the top tabs to edit LEDs, preview effects, inspect split links or manage settings and projects. The connection tab displays the last device reading separately from uncommitted changes. A missing TRRS reply cannot establish whether a plug is inserted. Offline editing was smoke-tested in
Chrome. Physical keyboard and WebHID acceptance are still required.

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

Colors uses a Web Lock for USB operations across tabs of this origin. If another tab changed the palette, export your edits, reconnect and review before reapplying. Keep Vial and other Colors origins closed. Extended nRF Preview and Apply compare all eight layer digests at a single live RGB revision before any block write.

The protocol caches an independent snapshot read from the device and sends
only changed 9-LED RGB/blink blocks. nRF flag writes use blocks of up to 27
LEDs, while QMK's existing A8 command writes one flag. Legacy Preview and Apply first read each affected block, including neighbouring LEDs. An edit to one RGB block on legacy firmware uses 155 requests for Apply including full readback and activation. A complete
replacement uses 457 requests on legacy nRF or 1009 on QMK. Fast preview of one RGB
block uses 4 requests (baseline read, write, matching read, activation); an unchanged preview
always uses one activation exchange so WHITE or another externally selected effect returns to Per-key. On legacy firmware Save uses 152 reads
followed by A6 only if every field matches. Extended nRF firmware uses one
status read, 8 layer CRC32 checks and a revision-guarded commit (10 requests
from the UI). An advertised digest read failure cancels Save. A
digest, preference or revision mismatch aborts without a flash-write request. These are protocol-test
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


## Local editor 0.3 / RC9.8–9.9

These additions are tested in the offline editor and protocol mocks; physical
USB/RIGHT delivery and flash persistence still require hardware checks.

- Save up to 8 named projects per firmware profile in this browser. Named saves
  include the palette and local active RGB preferences. Local drafts continue
  to recover **palette only**; export a complete RGB profile to retain preferences.
  A corrupt library is preserved, and quota failures keep existing projects.
- Undo/Redo retains up to 30 changes in the current editor session, including
  imported RGB preferences. Ctrl/Cmd+Z and Ctrl/Cmd+Y or Shift+Z work outside
  input fields. A new edit clears Redo. Session history is not persisted.
- Select keys, underglow, left or right half. Copy includes RGB, blink and flags;
  one copied LED can fill any selection, otherwise selection sizes must match.
  Paste pairs LEDs by ascending firmware index. Mirror copies to the opposite
  half in the Panda72 map; selecting both halves swaps the selected counterparts.
- Gradients use physical X/Y coordinates and affect primary color only. Blink
  and flags remain unchanged. The last 10 primary/gradient colors are available
  for this session; every RGB channel retains all 256 values.
- Extended nRF firmware advertises status/preferences/digest support. Refresh
  status shows reported LEFT/RIGHT/receiver versions and RIGHT palette ACK state;
  it does not claim that pixels were physically illuminated. RGB preferences can
  be previewed in RAM without flash writes. Palette Preview activates Per-key;
  preview preferences afterwards when importing another intended effect.
- **Complete RGB profile** JSON contains 8 palette layers and the active RGB
  preferences (mode, brightness, hue, saturation, speed, zone, indicators, timeout).
  It excludes Vial `.vil`, other RGB slots, keyboard settings, typing statistics
  and wireless bonds. Import is local and undoable. Apply colors, then preview
  preferences explicitly. QMK/older nRF only apply palettes; imported preferences
  remain local metadata, their controls are read-only while unsupported, and
  they never block palette Save or count as saved by that operation.
- Fast Save verifies every layer digest against the captured palette and checks
  expected active preferences. A single revision must hold from status through
  all layer checks and the B0 commit. A rejected commit is never retried. Older
  firmware retains the full-readback A6 path, with its documented non-atomic
  behavior under independent writers. Keep Vial closed during USB operations.

Проекты: до 8 на каждый тип прошивки, история Undo/Redo: до 30 изменений за
сеанс. Копирование включает RGB, мигание и флаги; градиент меняет только основной
цвет. Полный RGB-профиль не содержит раскладку Vial и остальные слоты RGB.
Импорт ничего не записывает в клавиатуру. Новые настройки режима доступны только
при явно объявленной поддержке nRF; старые прошивки продолжают работать через
полную проверку палитры. После сохранения проверьте результат выключением питания.


## Local editor 0.5 / RC9.10–RC9.13

Local code and mock tests cover these features; no new hardware compatibility
or measured flash/RIGHT-delivery guarantee is implied.

The editor stays inert until its board map and handlers are initialized. An
explicit import/open/restore establishes palette intent even if its colors equal
the initial defaults. Editing brightness before Connect preserves the brightness
while reading the actual keyboard colors; Undo rebases those preference-only
history entries onto the read palette. Preferences-only Preview and Save use that
verified palette without A4, so selecting White does not silently select Per-key.
Undo recalculates pending preferences against the live session. Invalid local
RGB fields do not close a healthy USB session. Version 090Bh displays **9.11**.

Connection backup now includes active RGB preferences when advertised, and all
5 RGB slots plus supported system settings with the RC9.13 interface. **Detect
USB platform** uses the supported VID/PID chooser and then verifies Vial UID,
map and capabilities; it does not guess compatibility from a product name.
Manual nRF connection can restrict the chooser to LEFT or RECEIVER. RIGHT is
not a USB color editor endpoint. Changing detected platforms prompts before
replacing local edits.

With the separate RC9.13 capability marker, the device-settings panel provides:

- Five independent RGB parameter slots and an explicit active slot. The eight
  per-key color layers remain shared by those slots.
- Named choices for power, OLED/menu sleep, animations, pet gear/gestures,
  debounce, mouse/scroll behavior, awards and graph settings. Contrast and the
  page bitmask remain numeric; the eight page-order selectors must form a full
  permutation, and the Speed page must remain enabled.
- Explicit **Preview device settings** writes RAM only and reads back slots and
  system settings. Nothing is written by import, local editing or virtual previews.
- **Save all settings + statistics** asks for confirmation, compares slots,
  system preferences and active RGB preferences, checks every palette layer,
  and uses a combined RGB/system revision guard. B5 failure is never retried.
- **Export all supported settings** produces `pandakb-device-profile` v1 JSON:
  eight palette layers, active RGB preferences, five slots and 28 system bytes.
  Import validates the whole file before replacing local state. Vial layouts,
  wireless bonds and typing statistics are excluded from this portable file.

An ordinary RGB Save protects only verified RGB data and RGB slots; unsaved
system preferences continue to trigger the leaving-page warning. Save all or
an explicitly confirmed complete settings backup protects the corresponding
system data too. The RAM diff is against the last cached read/verified snapshot,
not a continuous hardware query. Updates affecting more than 144 of 576 layer/LED
entries require confirmation before a RAM write.

Reported diagnostics include LEFT/RIGHT/receiver versions, available battery
percentages, flash-fault/reconnect/retry counters and RIGHT palette ACK state.
Missing data is shown as unknown. These are firmware reports, not a physical
LED/display test. RU/EN selection, virtual RGB/OLED previews and offline PWA
support are separate presentation features; WebHID still requires a supported
desktop browser and a real supported USB endpoint.

RC9.13 RGB Save from this UI uses 12 exchanges when checking five RGB slots:
AD, B1, B3, 8 × AE, B0. Save all uses B1, B3, AD, 8 × AE, B5 (also 12).
These are protocol budgets, not measured response times.

В редакторе 0.5 появились автоопределение USB-платформы, выбор LEFT/RECEIVER,
резервная копия всех 5 RGB-слотов и поддерживаемых системных настроек. Сначала
проверьте изменения через Preview; сохранение во flash всегда отдельное.
Обычное RGB-сохранение не считает настройки питания/OLED сохранёнными.
Полный JSON-профиль не содержит раскладку Vial, Bluetooth-привязки и статистику.

## Checking the optional RC9.20 split link

Read LEFT or RECEIVER, then open Operation report. Use Refresh status in the
RGB preferences section after typing on RIGHT. TRRS ON means recent valid
wire exchanges. An increase in TRRS first (RIGHT) confirms that the wire
delivered new key presses before their BLE copies. The count resets on LEFT
restart and wraps at 65536. Open Connection, screens & power to select Auto, BLE only or Prefer wire, then
Preview settings and Save all. VDDH is a rail estimate. Settings never isolate power.
RC9.26 adds Auto OLED, performance presets and layer transition speed. Importing
linkReference stages an editable draft. When offline, restore it manually after connecting.
Preview before saving. Activity & errors reads aggregate counters with no text history.
Sync local date explicitly after LEFT restarts. Four dated records are retained.
The heat map and wire log cover the current session.

Откройте «Связь, экраны и питание», выберите экран и режим связи.
Нажмите «Применить в ОЗУ», затем «Сохранить всё». Настройки linkReference
из JSON загружаются в черновик. После офлайн-импорта нажмите «Из черновика». Прошивка не коммутирует питание.

### RC9.31 browser checks

With Node, Playwright and Chrome installed, run `node tools/colors/tests/browser.cjs`
from the repository root or set `COLORS_BROWSER_TEST=1` for `tools/verify.py`.
This starts the normal loopback server and an isolated browser. WebHID is
replaced before the editor loads. No physical device is opened.
Read status before resolving conflicting settings. Each named project has a
separate connection draft. Restore it explicitly and preview before Save all.
The activity panel shows encoder presses, not turns. Hover for the percentage.
