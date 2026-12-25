# Licensing request drafts

Historical drafts. The owner selected original replacement artwork, implemented
in RC8.2. The Luna permission draft is retained for reference and is no longer
the selected action. See RC8.2-PROVENANCE.md for the current review.

These are local drafts for the project owner's review. The proposed recipients
have not been contacted by these drafts. No additional permission has been
received. Existing licenses remain in effect.

## Decision required from the project owner

The current working OLED design is the reference. Preserving Luna for a public
linked nRF image requires resolving the applicable permissions. An alternative
is independently authored replacement assets and review of all GPL-marked
application files. Changing the BLE stack is a larger technical project that
would also require renewed radio, transport and recovery acceptance.

The request below asks about rights held by the recipient only. A permission
from one contributor does not cover other contributors' material or Nordic's
binary license. Keep each permission with a link, exact covered files/revisions,
and the applicable conditions before making a release decision.

## Draft for the Luna artwork author

Proposed recipient is HellSingCoder, through a contact route the author offers.
The source repository's visible navigation does not establish an available
issue submission route. Confirm the author's preferred contact before sending.

Suggested subject is Permission inquiry for Luna artwork in PandaKB nRF firmware.

Hello,

We are preparing an open release of PandaKB Sofle keyboard firmware at
https://github.com/Exnuz/pandakb-sofle-rmk.

Its OLED display uses the Luna animation frames attributed to you, originally
found in your Sofle helltm QMK keymap and preserved via PandaKB QMK sources.
The local Rust asset file contains SIT, WALK, RUN, BARK and SNEAK frame arrays.
Your upstream keymap carries Copyright 2021 HellSingCoder and GPL-2.0-or-later.

The nRF52840 version uses RMK and links Nordic's precompiled SoftDevice
Controller/MPSL components. Their separate license includes Nordic-IC use and
binary reverse-engineering restrictions. We are reviewing the compatibility
of distributing the complete linked UF2 and want to preserve your attribution.

For the Luna artwork contributions that you own, would you consider granting
an additional MIT or Apache-2.0 license, or another explicit permission suited
to this distribution? Please identify the exact files or frames covered and
any other contributors whose permission would be needed. We will retain the
original GPL source and all required copyright and attribution notices.

This inquiry concerns your own artwork contributions. We understand that it
cannot grant rights for other authors' layer graphics or Nordic components.

Thank you.

Source reference for the author's current keymap is
https://github.com/HellSingCoder/qmk_firmware/blob/master/keyboards/sofle/keymaps/helltm/keymap.c.
The project's preserved Panda source revision is
887274498cfcbe5d531be4a9f612e5984780e8a2.

## Draft for Nordic support

Proposed destination is Nordic Semiconductor support through Nordic DevZone.
Confirm the appropriate licensing contact before treating a support answer as
permission to change or waive license conditions.
https://devzone.nordicsemi.com/f/nordic-q-a

Suggested subject is License clarification for nRF52840 single-UF2 redistribution.

Hello,

We are preparing PandaKB Sofle nRF52840 keyboard firmware at
https://github.com/Exnuz/pandakb-sofle-rmk.

The application currently declares GPL-2.0-or-later and contains GPL-derived
OLED artwork. RMK retains MIT/Apache-2.0 terms. Cargo.lock pins nrf-sdc 0.4.0,
nrf-mpsl 0.4.0, nrf-sdc-sys 0.3.0 and nrf-mpsl-sys 0.3.0 from crates.io.
The sys crates contain Nordic nrfxlib SoftDevice Controller/MPSL libraries
under third_party/nordic/nrfxlib, linked into an nRF52840 UF2 image.

The bundled Nordic license permits redistribution subject to conditions,
including Nordic-only IC use and a restriction on reverse engineering binary
components. We are assessing those conditions alongside the application's GPL
requirements before publishing the linked UF2.

Could you confirm the applicable license texts and versions for these bundled
libraries, direct us to any existing permission or exception relevant to this
combination, or identify the licensing contact who can address an additional
permission request? If none applies, please identify a supported distribution
approach without assuming that notices alone resolve the compatibility question.

We can supply the Cargo.lock checksums, linked library filenames and hashes,
and the exact bundled license text for review. We are not requesting a change
to third-party authors' licenses.

Thank you.

## Release status by component

| Component | Prepared material | Remaining gate |
| --- | --- | --- |
| RP2040/QMK | Build, complete corresponding source, recovery and local UF2 | Hardware acceptance and final distribution review |
| Independent editor | Original MIT code, separately GPL-attributed board data | Browser acceptance and hardware integration |
| nRF/RMK source | Source, notices, build provenance and recovery guidance | Maintain accurate component attribution |
| nRF linked UF2 | Local candidates with checksums | Resolve combined licensing and complete hardware acceptance |

The GPL application files assets.rs, render.rs and ui.rs, layer graphics BASE,
RAISE, LOWER and ADJUST, and pixel-font provenance must be reviewed together.
One permission for Luna does not establish rights for the whole application.
