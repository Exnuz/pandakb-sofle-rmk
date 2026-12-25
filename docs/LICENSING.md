# Release licensing decisions

RC8.2 update. The user authorized replacing Luna. The current assets.rs
contains newly drawn Panda Face frames and original geometric layer tiles,
generated from the included Python source under MIT. This replaces both Luna
and BASE/RAISE/LOWER/ADJUST QMK artwork in this variant. Earlier descriptions
below are historical review context. render.rs and ui.rs still carry GPL
headers, so application licensing remains under review.

## Existing source

The application currently declares GPL-2.0-or-later. RMK's retained code stays
MIT OR Apache-2.0. QMK-derived Luna/layer graphics are GPL-derived material,
with HellSingCoder attribution in assets.rs. The independent color editor and
new original build helpers are MIT. This is a component distinction, not a
blanket change to existing firmware licensing.

GPL headers also appear in `firmware/src/render.rs` and `firmware/src/ui.rs`.
Their provenance and contribution ownership must be reviewed together with
assets.rs before considering a different application license. Replacing only
the sprite arrays would leave those declarations and their provenance unresolved.

## Linked nRF firmware gate

Nordic's license permits source/binary redistribution subject to its conditions.
It also restricts use to Nordic ICs and prohibits reverse engineering of its
binary components. The GPL application and these terms need compatibility
resolution for the complete linked UF2. Attaching GPL and Nordic texts alone
does not establish that resolution. No final legal determination is claimed.

The wrappers' MIT/Apache licenses are distinct from the Nordic/ARM libraries.
The upstream binding project documents this distinction.
https://github.com/alexmoon/nrf-sdc#license

For a release decision collect the dependency inventory, linked component
provenance and permissions. Possible approaches are explicit rightsholder
permission, a confirmed compatible stack, or original assets with a review of
all remaining GPL-derived implementation. Each requires verification. Keep the
working GPL source variant and visual reference available during that decision.

Track the evidence and decision in issue 1.
https://github.com/Exnuz/pandakb-sofle-rmk/issues/1

## Editor

The previous qmk-webgui revision has no established redistribution license in
the audited tree. Its firmware module declares GPL separately. The independent
editor is authored from the documented firmware packets and bundles no old
HTML or XZ runtime. Its MIT license applies to its original files only.
Its separate board-map JSON retains the firmware data's GPL-2.0-or-later terms,
with notices and the license text included in the editor package.
https://github.com/Exnuz/pandakb-sofle-rmk/issues/2

## Inventory

Run `python tools/license_inventory.py`. It records the resolved target graph,
including build dependencies, with Cargo.lock hash and package declarations.
This detects missing declarations and records versions. It does not replace
review of embedded third-party binaries, license files or actual linked symbols.

## Решение для публикации

Исходные лицензии QMK, Vial, RMK и зависимостей сохраняются. Собственный
редактор и новые оригинальные утилиты имеют MIT. Для связанного nRF UF2 остаётся
вопрос совместимости GPL-материалов и условий Nordic. Требуется документированное
основание распространения полного образа. Замена строки license в Cargo.toml
не решает этот вопрос. Обсуждение и критерии собраны в задачах GitHub выше.
