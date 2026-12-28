# Sofle RGB В· RMK for nRF52840

[Русский](README.ru.md) · [Download RC9.61 preview](https://github.com/Exnuz/pandakb-sofle-rmk/releases/tag/ui-rc9.61) · [Changelog](CHANGELOG.md) · [Credits](ACKNOWLEDGEMENTS.md)

By [Exnuz](https://github.com/Exnuz). Firmware for a split Sofle RGB with nice!nano v2–compatible nRF52840 controllers. Edit keys in Vial and lighting in Keyboard Colors.

## Quick start

1. Check the [board profile](docs/HARDWARE.md). Back up your Vial layout, Colors project and previous UF2 files. Leave TRRS disconnected for initial setup.
2. Get the **firmware.zip** asset and SHA256SUMS. Check the archive with `Get-FileHash <archive> -Algorithm SHA256` on Windows or `sha256sum <archive>` on Linux. Extract the archive.
3. [Flash each matching role](#build-and-flash) over USB. LEFT and RIGHT are required. RECEIVER is optional. Start with USB to LEFT and BLE between halves. See [recovery](docs/RECOVERY_EN.md) and [TT setup](docs/RC9_58.md).

**Preview.** LEFT and RIGHT reported RC9.61 after USB flashing on one keyboard. The configuration readback matched the backup. Receiver operation, electrical compatibility, extended typing and the complete hardware checklist remain unverified. TRRS data is experimental. Check the board wiring before considering it.

The firmware includes eight statistics pages,
local typing progress, unlockable accessories, reactive lighting and mouse controls.
The existing keyboard layout stays editable in Vial.

The original nRF application uses MIT; Nordic libraries retain separate terms.
RP2040/Vial-QMK remains a [separate GPL package](rp2040/README.md).
The independent [Keyboard Colors editor](tools/colors/README.md) keeps MIT code
and separately attributed GPL board data. Historical releases retain their terms.
See [license scope](LICENSE-SCOPE.md) and [licensing evidence](docs/LICENSING.md).

Experimental RMK firmware for the PandaKB Sofle with nice!nano v2вЂ“compatible nRF52840 controllers. The keyboard works over USB, Bluetooth or an optional USB receiver built with a 3rd controller.

## OLED displays · historical RC9.5 preview

![Left status display, right typing-speed display and the settings menu](docs/rc95-preview.png)

*Firmware-rendered preview of the left display, right display and settings menu.*

## Features

| Feature | Details |
| --- | --- |
| Hardware | 2 EC11 encoders, 2 SSD1306 displays (128 Г— 32), 36 RGB LEDs per half |
| Connectivity | BLE between halves with optional TRRS key transport, direct USB, 3 Bluetooth host profiles and an optional receiver |
| Vial | 8 layers, encoder mapping, Tap Dance, combos and 8 configurable Key Overrides |
| OLED | Battery status on both halves, combined WPM, history and modifiers on LEFT, Live or statistics on RIGHT |
| RGB | Per-key and per-layer colors over WebHID, persistent settings, 10 brightness levels and 10 saturation levels for keyboard controls |
| Navigation | NAV on layer 6 and MOUSE on layer 7 |

## Build and flash

Use the source ZIP or check out tag `ui-rc9.61`. Build on Windows with MinGW or Linux. Run the commands from the repository root.

Install Rust with the `thumbv7em-none-eabihf` target, a host C compiler, Clang with libclang, `arm-none-eabi-objcopy` and Python 3.11+. RC9.61 is built with Rust 1.99.1.

```sh
rustup target add thumbv7em-none-eabihf
python tools/build_firmware.py
python tools/regression.py
```

The script requires Rust 1.99.1, checks the application addresses and writes
3 UF2 files, a source-digest manifest and SHA256SUMS to `build/uf2/`.
It builds from a captured source snapshot with the selected physical compiler.
On Windows, run from a configured QMK MSYS/MinGW environment or add its `bin`
directory to PATH and set `LIBCLANG_PATH` to the directory containing
`libclang.dll`. The host C compiler and its runtime DLLs must also be on PATH.
The Clang library is needed by the Nordic dependency bindings. On Ubuntu install libnewlib-arm-none-eabi and use the target-specific BINDGEN_EXTRA_CLANG_ARGS_thumbv7em_none_eabihf export in [.github/workflows/software-checks.yml](.github/workflows/software-checks.yml) before building.

`--package-only` requires a successful build stamp with matching source,
compiler and ELF hashes. It rejects binaries left over from older sources.
Run `python tools/test_build_provenance.py` to check this safeguard.

| Board | Firmware |
| --- | --- |
| Left half | `PandaKB_Sofle_LEFT_UI_RC9_61.uf2` |
| Right half | `PandaKB_Sofle_RIGHT_UI_RC9_61.uf2` |
| USB receiver | `PandaKB_Sofle_RECEIVER_UI_RC9_61.uf2` |

1. Back up your layout in Vial using **File в†’ Save current layout**.
2. Connect each board individually and double-press Reset to open the `NICENANO` drive.
3. Copy the matching UF2 to the drive and reopen Vial after the keyboard restarts.

For RC9.61, update all roles that you use together. Export your Vial layout and
color JSON before updating. See the [migration table](docs/MIGRATION.md).
RC8.1 is the minimum color-capabilities protocol version, not the current
recommended firmware. Existing RC8 storage identifiers and geometry are retained;
upgrade persistence still requires the hardware checks in the recovery guide.
`release/verification.json` describes historical RC8 tests, not RC9.61 acceptance.

## Tools and verification

Install `hidapi` with `python -m pip install hidapi` for the USB tools.

- `python tools/NRF-DFU/enter_dfu.py --list` lists boards. Use `--role left`, `--role right` or `--role receiver` to enter the bootloader over USB.
- `python tools/NAV-MOUSE/install_nav_mouse.py` checks the existing keymap before installing the preset. Add `--apply` to write the bindings.
- `cargo run --locked --manifest-path firmware/tests/Cargo.toml` runs the firmware logic tests on the host.
- `python tools/verify.py` runs runtime, router, editor and release-tool regressions without accessing devices.

See [RC8 verification](release/verification.json) and [third-party notices](THIRD_PARTY_NOTICES.md).

## Package a GitHub prerelease

After a successful build, run `python tools/package_release.py`. Publish both
ZIP files and SHA256SUMS from build/release. Keep the license/notice files
inside the firmware ZIP. The manifest explicitly records pending hardware
acceptance. Source-only historical tags keep their prior licenses.
Packaging requires a reviewed committed source tree and rejects tracked changes.
Untracked files are excluded. Build and packaging share a lock and use a staged,
recoverable publication transaction; `.publication.json` marks a complete
generation. This is not a guarantee of atomic directory replacement to unrelated
external readers on Windows. Do not remove a lock until its owning process has stopped.

For all platforms and the editor, build the separate RP2040 recipe first, then
run `python tools/package_candidates.py --full-qmk-source --qmk-checkout rp2040/build/qmk`.
This writes separate packages and checksums to `build/candidates/`. Public QMK
binary distribution must include the complete corresponding QMK source archive.
All new firmware packages remain hardware-unverified candidates.
