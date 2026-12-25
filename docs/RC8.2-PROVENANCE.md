# RC8.2 artwork replacement and source analysis

## Implemented replacement

The owner instructed us to replace Luna. `firmware/generate_assets.py` now
draws an original front-facing Panda Face and three rectangular layer tiles.
It generates all five two-frame animation states and all four layer icons in
assets.rs from geometric primitives. No Luna or QMK layer bitmap is used by
this generator. Both the generator and its output carry MIT attribution.

LEFT and RIGHT identify this build as RC8.2 at startup. The layout, connection
badges, menus, screen orientation, WPM graph and existing storage geometry
remain part of this variant. Compilation and host checks passed for the new
sprites. The preview is produced by the actual firmware framebuffer renderer.
Hardware behavior still requires the separate acceptance procedure.

## Provenance evidence for remaining display files

The project's public tool-call history records creation of render.rs on
2026-10-28 at 18:23:15 UTC and ui.rs at 18:24:10 UTC. They were introduced as
new Rust project files with GPL-2.0-or-later headers and references to the then
preserved QMK artwork. This establishes their recorded creation in this project.
It does not by itself establish the rights to every contributing expression.

The public tool input hashes for those creation operations are respectively
`c93a8613d938baa4ac0551a79407100edaddeff93b7123d729547362016d2dd7`
and `2279bebd985e95069ddb8ae46f56c0bfad33283624a6790c6b45e26009ac6ae4`.
The history evidence is a local audit record, not a public upstream commit.

The font path is also documented in that history. At 18:22:13 UTC the project
copied the font table from its approved sofle-oled-interface.html visualization
into pixel-font.json, then generated pixel_font.rs. The tool input hash is
`1da437b28fe2c3631aa1be1ebb601f88419e81a25324cb895d9c6f9beb67d6e6`.
The earlier visualization creation input, at 16:56:18 UTC the same day,
introduces the font directly as a small literal glyph table. No external font
file is loaded for that table in that input. Its public tool input hash is
`35c01106538799573e20bfeadfabc9d663f1584bf974c335e198d7ef789fb025`.
This gives a recorded project-local creation and conversion chain. It does
not automatically change the existing application's license declaration.

## License conclusion at this stage

The specific imported Luna frames and QMK layer bitmap arrays have been
replaced. The application still declares GPL-2.0-or-later, and render.rs/ui.rs
retain their GPL headers. These were not silently changed to MIT. A blanket
statement that the complete nRF linked image is now cleared would be premature.

RMK's MIT/Apache terms and Nordic's separate binary terms continue to apply.
The next review concerns ownership/licensing of the project-authored adapter,
renderer and font, then the combined linked image. No external permission is
needed to draw the new original panda. Nordic cannot grant rights belonging
to the other contributors, and a Luna permission is no longer the selected
path for the replacement artwork.

## Power report

The owner confirms that the shared power connection works on their nRF setup.
This is recorded as an owner-reported hardware result. The audit has not
independently measured the wiring, power paths or battery charging behavior.

## Краткий анализ

Новая панда и значки слоёв созданы заново, исходный генератор приложен.
Для render.rs и ui.rs найдены записи их создания в этом проекте. Шрифт
происходит из согласованной визуализации. Это уточняет происхождение, но
сохраняющиеся GPL-объявления приложения требуют отдельного решения по правам
на исходный код. Замена графики выполнена, полное лицензионное разрешение
распространения связанного nRF-образа пока не заявляется.
