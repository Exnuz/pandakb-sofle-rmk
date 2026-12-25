# Component provenance and license evidence

This ledger separates project assertions from upstream license evidence. It
does not convert a tool-generated timestamp, a protocol constant, or a filename
into permission to relicense another person's code. File-level notices prevail.

| Component | Origin and reuse | Terms and basis | Limitations |
| --- | --- | --- | --- |
| RMK core and application scaffolding | HaoboGu/RMK, base `986017d901c7609a9a79167686524f014effa68a`; retained framework and examples with project modifications | MIT OR Apache-2.0; upstream texts and copyrights retained in `rmk-ui-core` | Changes must remain attributable; no claim to own upstream work |
| nRF display/menu, colors, lighting and override additions | Project-specific Rust additions; creation records in the RC8.3 decision | MIT asserted by Exnuz and contributors for their original contributions | Creation records alone do not prove exclusive ownership; historical GPL terms remain granted |
| Panda Face and geometric tiles | Original primitive-based generator `firmware/generate_assets.py`; replaces historical imported frames | MIT, `licenses/ORIGINAL-ASSETS-MIT.txt` | Historical Luna and QMK tile artwork keep their terms |
| Project font | Project literal and conversion recorded in RC8.3 decision | Project MIT assertion | No independent copyright clearance is implied by recorded generation |
| nRF color protocol | Rust interface compatible with color packets; separate from QMK module | Project modifications within retained RMK terms | Protocol compatibility is not evidence that GPL implementation code was reused or relicensed |
| Nordic controller/MPSL | Exact sys crates 0.3.0 and their bundled libraries | Nordic 5-clause and bundled Arm/MPSL notices | Nordic IC restriction and all binary conditions remain applicable; complete UF2 is not wholly MIT |
| nrf-pac 0.4.0, nRF52840 | Generated crate; README delegates license to SVD | BSD-3-Clause from `nrf52840.svd` at published crate revision `3cf1e6ffa16d4f1950217c32f1dad30cc8c3e3bb`, copyright 2010–2024 Nordic | Exact embedded license text is extracted, URL/source hash and extraction are recorded in `licenses/upstream-sources.json` |
| Four crates without standalone texts | btuuid, const-gen-derive, p256-cortex-m4 wrapper, void | Published Cargo/README declarations plus standard terms; per-package `ATTRIBUTION.json` | Standard templates are supplemental terms, not original notices or permission letters; full package authors/repositories remain in inventory |
| RP2040 firmware | Vial-QMK, Panda/Sofle board sources, kolbenhans key_colors and retained Luna | Separate GPL package under `rp2040`; existing copyright/terms preserved | Not linked into nRF; support does not extend to every Sofle/controller revision |
| Independent color editor | New editor implementation | MIT code; separate GPL board-map JSON and notice | Historical unlicensed qmk-webgui HTML/XZ is not redistributed |

The build inventory records published-package texts, pinned upstream texts,
published declarations with standard terms, retained local upstream texts and
project assertions as different evidence classes. Arbitrary supplemental files
cannot satisfy the missing-license check. Authors and repositories come from
Cargo metadata, without fabricated identity or independent permission claims.

RC8.3 documents describe the previous distribution decision. RC8.4 strengthens
the evidence and corrects the former nrf-pac substitute notice using the actual
SVD. It does not erase historical terms or claim a legal opinion.

See [credits and upstream links](../ACKNOWLEDGEMENTS.md),
[license scope](../LICENSE-SCOPE.md), and the per-release notice archive.
