# PandaKB Colors

Independently authored WebHID editor for the existing PandaKB color protocol.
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
   Layer selection edits that layer in the project. LED indices include underglow.
6. Apply sends changed blocks, reads back the complete project and activates
   colors. Save requests persistent storage only for the current successfully
   applied project revision. Import, Undo or edits require another Apply.
7. Verify persistence after a power cycle. QMK Save cannot guarantee atomic
   storage on both halves. This editor cannot independently inspect remote flash.

Install the prepared firmware containing the read-only AC capabilities response.
Old KEY_COLORS_RC1/UI RC8 binaries lack this response and are rejected before
palette writes. Capabilities identify the wire schema and platform, not the
exact firmware commit. Unsupported responses or timeouts cause disconnection.

Changes in the editor are local until Apply. The initial backup remains
exportable after a failed operation. Import validates the complete project
before changing it and performs no HID writes. Old qmk-webgui JSON files have
a different schema and need a separate explicit migration tool.

File import and USB operations are mutually exclusive. During asynchronous
file reading or Apply, the relevant controls are disabled and reentrant
operations are ignored. Invalid local imports preserve the connection and
the previously verified project. Failed USB Apply invalidates that session
and requires reconnecting and reading the actual keyboard.

The protocol caches an independent snapshot read from the device and sends
only changed 9-LED RGB/blink blocks. nRF flag writes use blocks of up to 27
LEDs, while QMK's existing A8 command writes one flag. A one-primary-block
edit uses 154 requests including full readback and activation. A complete
replacement uses 305 requests on nRF or 857 on QMK. These are protocol-test
counts, not measured hardware latency. Vial must stay closed because the
shared legacy HID interface has no transaction identifiers.

The physical keyboard map shows 58 key LEDs and 14 underglow LEDs separately.
Full EN/RU controls and measured latency are still release acceptance items.
Hardware was not accessed during development.

## Проверка и восстановление

Закройте Vial перед подключением редактора. Выберите QMK или RMK и подключите
нужную плату через USB. Экспортируйте резервную копию подключения до Apply.
Import меняет только локальный проект. Apply применяет и проверяет цвета,
Save запрашивает запись в память. После ошибки переподключитесь и прочитайте
фактическое состояние. Резервную раскладку `.vil` сохраняйте отдельно в Vial.

## Development

```sh
node --test tests/*.test.mjs
```

Browser controls and real HID still require acceptance on hardware. Unit tests
exercise the actual transport and protocol against a simulated device.
