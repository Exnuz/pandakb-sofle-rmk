# PandaKB Sofle RMK

See [acknowledgements and source lineage](ACKNOWLEDGEMENTS.md) for upstream
authors, references and component credits.

The [software audit](docs/SOFTWARE_AUDIT_RC8_3.md) records independent findings
against the local RC8.3 candidate and proposed corrections.

UI RC8.3 uses MIT for the original application, with the Nordic components
retaining their separate terms. The complete binary package includes all
license notices. See [license scope](LICENSE-SCOPE.md) and
[reviewed decision](docs/RC8.3-LICENSE-DECISION.md).


UI RC8.2 replaces Luna and the QMK layer artwork with original Panda Face
sprites and geometric tiles. Their source is `firmware/generate_assets.py`,
with MIT terms in licenses/ORIGINAL-ASSETS-MIT.txt.
The [historical RC8.2 analysis](docs/RC8.2-PROVENANCE.md) records the earlier
GPL investigation and the owner-reported shared-power result. RC8.3 resolves
the original application licensing as described above.

UI RC8.1 release preparation adds read-only color capabilities for the independent
PandaKB Colors editor. RP2040/Vial-QMK is a separate package. Existing UI RC8
display behavior and storage build hashes are retained. The candidate requires
hardware acceptance. See [recovery EN](docs/RECOVERY_EN.md) and
[recovery RU](docs/RECOVERY_RU.md).

Experimental RMK firmware for the PandaKB Sofle with nice!nano v2–compatible nRF52840 controllers. The keyboard works over USB, Bluetooth or an optional USB receiver built with a 3rd controller.

## OLED displays

![Left status display, right typing-speed display and the connection menu](docs/panda-face-preview.png)

*Firmware-rendered preview of the left display, right display and connection menu.*

## Features

| Feature | Details |
| --- | --- |
| Hardware | 2 EC11 encoders, 2 SSD1306 displays (128 × 32), 36 RGB LEDs per half |
| Connectivity | BLE between halves, direct USB, 3 Bluetooth host profiles and an optional receiver |
| Vial | 8 layers, encoder mapping, Tap Dance, combos and 8 configurable Key Overrides |
| OLED | Battery status on both halves, layer and modifiers on the left, WPM and a 60 s graph on the right |
| RGB | Per-key and per-layer colors over WebHID, persistent settings, 10 brightness levels and 10 saturation levels for keyboard controls |
| Navigation | NAV on layer 6 and MOUSE on layer 7 |

## Build and flash

Install Rust with the `thumbv7em-none-eabihf` target, a host C compiler, Clang with libclang, `arm-none-eabi-objcopy` and Python 3.11+. RC8 was built with Rust 1.99.1.

```sh
rustup target add thumbv7em-none-eabihf
python tools/build_firmware.py
```

The script requires Rust 1.99.1, checks the application addresses and writes
3 UF2 files, a source-digest manifest and SHA256SUMS to `build/uf2/`.

`--package-only` requires a successful build stamp with matching source,
compiler and ELF hashes. It rejects binaries left over from older sources.
Run `python tools/test_build_provenance.py` to check this safeguard.

| Board | Firmware |
| --- | --- |
| Left half | `PandaKB_Sofle_LEFT_UI_RC8_3.uf2` |
| Right half | `PandaKB_Sofle_RIGHT_UI_RC8_3.uf2` |
| USB receiver | `PandaKB_Sofle_RECEIVER_UI_RC8_3.uf2` |

1. Back up your layout in Vial using **File → Save current layout**.
2. Connect each board individually and double-press Reset to open the `NICENANO` drive.
3. Copy the matching UF2 to the drive and reopen Vial after the keyboard restarts.

From RC7, update LEFT to get Key Overrides. From RC4–RC6, update both halves. From RC3 or earlier, update all 3 boards.

For the independent editor through a receiver, update LEFT and RECEIVER to
RC8.1. Prior RC8 binaries lack the new capabilities response. Binary publication uses the reviewed mixed-license bundle described in
[licensing](docs/LICENSING.md).
The existing release/verification.json describes the older RC8 binaries.
New manifests are generated in build/uf2 and mark hardware acceptance pending.

## Tools and verification

Install `hidapi` with `python -m pip install hidapi` for the USB tools.

- `python tools/NRF-DFU/enter_dfu.py --list` lists boards. Use `--role left`, `--role right` or `--role receiver` to enter the bootloader over USB.
- `python tools/NAV-MOUSE/install_nav_mouse.py` checks the existing keymap before installing the preset. Add `--apply` to write the bindings.
- `cargo run --locked --manifest-path firmware/tests/Cargo.toml` runs the firmware logic tests on the host.

See [RC8 verification](release/verification.json) and [third-party notices](THIRD_PARTY_NOTICES.md).

## Package a GitHub prerelease

After a successful build, run `python tools/package_release.py`. Publish both
ZIP files and SHA256SUMS from build/release. Keep the license/notice files
inside the firmware ZIP. The manifest explicitly records pending hardware
acceptance. Source-only historical tags keep their prior licenses.
