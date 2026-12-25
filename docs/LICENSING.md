# Licensing evidence and distribution scope

The reviewed nRF application now uses MIT for its original project code. The
owner authorized replacing Luna and resolving licensing for binary releases.
The old GPL declaration was introduced in this project with the imported OLED
artwork. That artwork and QMK layer bitmaps have been replaced by original
assets. Public creation-history evidence for render.rs, ui.rs, the font,
lighting, colors and override modules is recorded with the source audit.

This change applies to the project's original contributions. RMK example and
library copyrights remain preserved. QMK/Vial firmware is a separate platform
and keeps GPL. Historical releases remain available under their original terms.

Nordic's own license explicitly permits redistribution subject to its listed
conditions. It restricts use to Nordic ICs and imposes terms on its binary
components. The MIT application accepts combination with separately licensed
components. The resulting UF2 is therefore distributed with both sets of
terms, with the full Nordic text and ARM/MPSL attribution. It is not labelled
as wholly MIT or wholly open-source.

The Rust wrapper project's explanation confirms the distinction between its
MIT/Apache wrappers and the Nordic/ARM libraries.
https://github.com/alexmoon/nrf-sdc#license

The build checks the resolved target/build dependency graph, rejects GPL
license declarations or unreviewed missing declarations, and bundles the
available crate license files. Missing published standalone files are classified separately: pinned upstream
texts versus published Cargo/README declarations with supplemental standard terms.
The latter are not independent permissions. The latter records preserve package
authorship and the reason a supplement was needed. This is a source and
license-distribution audit, not an independent legal opinion or a radio/hardware
certification.

Each binary bundle must include LICENSE, LICENSE-SCOPE.md, BINARY-LICENSE.txt,
THIRD_PARTY_NOTICES.md, the Nordic/MPSL texts, THIRD-PARTY-LICENSES.zip,
license-inventory.json, firmware manifest and SHA256SUMS. The build binds the
inventory and license-bundle hashes into the manifest.

## Итог

Для нашего оригинального nRF-приложения оформлена MIT. Условия Nordic остаются
отдельными и прилагаются к готовому образу. Вариант предназначен для nRF52840
Nordic. Старые GPL-версии, QMK и данные отдельного редактора сохраняют свои
лицензии. Перед публикацией проверяются состав комплекта и контрольные суммы.
Аппаратная приёмка отдельно обозначается в manifest.

## RC8.4 evidence corrections

The inventory now records package authors/repositories and distinct evidence
classes. An arbitrary file in a supplement directory cannot satisfy the gate.
The nrf-pac notice is extracted from the exact published revision's nRF52840 SVD,
replacing the earlier substitute from a different Nordic tree. Four declaration
supplements remain explicitly identified as standard terms rather than original
upstream license files. See [component provenance](COMPONENT-PROVENANCE.md).

A successful software gate verifies recorded evidence and bytes, not exclusive
ownership or a legal opinion. Historical creation hashes support project history
but do not independently establish a right to relicense every expression.
