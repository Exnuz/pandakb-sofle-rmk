# PandaKB Sofle RP2040 / Vial-QMK

COLORS RC1.1 release preparation. This is the wired PandaKB Sofle RGB RP2040
profile with 2 MiB flash, SSD1306 128 × 32, two EC11 encoders and 72 LEDs.
The same UF2 serves both halves, with hardware handedness on GP4.

This package is separate from nRF52840/RMK UI RC8.4. The source overlay keeps
the existing OLED pet, layer/modifier display, right WPM graph, GUIDE, Vial
layout and color storage. RC1.1 adds a read-only color capabilities command.
Existing KEY_COLORS_RC1 storage geometry and BUILD_ID C02012 are preserved.
The candidate retains the pre-existing VIAL_INSECURE setting. Configuration
operations are therefore not protected by a physical Vial unlock sequence.

## Build

Use QMK MSYS or Linux with Vial-QMK build dependencies, Python 3.11+, Git,
GNU Make and ARM GCC 12.2.0. Run in that environment with its compiler on PATH.

```sh
python build.py --checkout /short/path/panda-qmk
```

The command clones pinned Vial-QMK dd43959ae5c08d8a28d38a1acf7b04e86b14a344,
initializes recursive submodules, applies the core build patch and overlays
the board and GPL color module. It refuses to modify an existing checkout.
Use `--prepare-only` to stop before compiling and `--build-only --checkout ...`
to resume that dedicated checkout. This does not flash devices.

Outputs are in `build/uf2/`, with checksums and a build manifest. UF2 family,
block framing and address bounds are validated before packaging. The manifest
records the exact core patch, recursive submodule commits and complete captured
source digest. See [offline rebuild](OFFLINE_BUILD.md) for the complete source ZIP.
The inherited empty `info.json` beside `keyboard.json` causes QMK metadata
warnings; the captured build uses the existing `config.h`/`keyboard.json` values.
They are retained here to preserve the reviewed board configuration.

## Backup, install and recovery

See [English recovery](RECOVERY_EN.md) and [Russian recovery](RECOVERY_RU.md).
Save a full `.vil` from Vial and a separate color project before updating.
KEY_COLORS_RC1.1 targets the existing RC1 storage, but migration from the old
OLED_GUIDE/D5A536 storage requires manually restoring `.vil`.

Only copy the RP2040 image to an RP2040 bootloader volume after confirming the
board. Each half uses the same image. Current acceptance status is
build/host-only until the hardware checklist is run.

## Source and licenses

The overlay derives from PandaKB source 887274498cfcbe5d531be4a9f612e5984780e8a2,
the recorded Vial-QMK revision above and kolbenhans/key_colors module
f105f5017cc54797301be78dfd2431a1675e3137 with local integration patches.
Firmware retains GPL notices, including Luna/HellSingCoder artwork and the
authors named in source files. See LICENSE-QMK. Build helper code is MIT under
LICENSE-TOOLS. No kolbenhans/qmk-webgui files are bundled. The independent
editor is maintained in [tools/colors](../tools/colors/README.md).
See [component credits](CREDITS.md) for upstream authors and source links.

## Сборка

Используйте Python 3.11+, Git и среду QMK с ARM GCC 12.2.0. Команда выше создаёт
отдельную рабочую копию фиксированной версии. Готовые файлы, manifest и суммы
появятся в build/uf2. Прошивка одинаковая для обеих половинок RP2040.
Перед обновлением сохраните полный `.vil` и цвета. Порядок восстановления
описан в RECOVERY_RU.md.
