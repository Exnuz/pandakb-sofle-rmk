# RC8.3 distribution decision

The project owner requested original artwork and completion of the GPL/Nordic
release work. The original Panda application is now offered under MIT for
this release, with upstream copyrights retained. Earlier GPL releases keep
their existing rights and notices.

## Source ownership reviewed

The local public tool-call history records these project creations. These
records concern public code-writing operations, not private reasoning.

| File/group | Recorded creation UTC | Public tool input SHA256 |
| --- | --- | --- |
| render.rs | 2026-10-28 18:23:15 | c93a8613d938baa4ac0551a79407100edaddeff93b7123d729547362016d2dd7 |
| ui.rs | 2026-10-28 18:24:10 | 2279bebd985e95069ddb8ae46f56c0bfad33283624a6790c6b45e26009ac6ae4 |
| Font literal | 2026-10-28 16:56:18 | 35c01106538799573e20bfeadfabc9d663f1584bf974c335e198d7ef789fb025 |
| Font conversion | 2026-10-28 18:22:13 | 1da437b28fe2c3631aa1be1ebb601f88419e81a25324cb895d9c6f9beb67d6e6 |
| panda_lighting.rs | 2026-10-28 19:05:04 | bf300191d0dbcdf0613884cc462de9b32d346bf78db7a9f1c310a13a11ca53da |
| panda_colors.rs | 2026-10-29 15:25:06 | 0975f06f2a8e56b018d3db7008bb59729e2ec95333642eb596792fad470ac6ea |
| display_update.rs | 2026-11-04 00:27:33 | 82c44b38dca57524d7d4fd475a728ccbc5f52b534c551d35d6340e81ee58afe4 |
| panda_override.rs | 2026-11-07 16:19:33 | bab474b3a8b772ee6c4f9a896b8602dfc0f56eaa0eb80600d4b56b6eb47e7c42 |

The earlier GPL headers accompanied the imported artwork in this project.
That artwork has been replaced by the original generate_assets.py output.
The retained RMK example/framework code already has MIT/Apache terms, with
copyright preserved. Hardware pin numbers, matrix positions, USB identities
and protocol constants are configuration/interface data. The separate QMK
implementation and editor's GPL-attributed board data are not linked here.

## Nordic conditions

The exact nrfxlib license permits redistribution subject to its conditions.
Nordic-only IC use, the binary-component restrictions, copyright and attribution
continue to apply. They do not become MIT. The release includes the full text,
MPSL/ARM attribution and the dependency notice archive. This is a combined
MIT/permissive application plus separately licensed Nordic binary distribution.

## Build gate and deliverables

The build rejects GPL source declarations in the application and unapproved
dependency license expressions. The two exact reviewed sys-package versions
have explicit Nordic handling. Notice texts obtained upstream are pinned to
their published crate VCS revisions and hashed. Packages lacking standalone
license files retain their published Cargo/README attribution and recorded
license selection. All selected terms travel with the binary package.

The package command verifies source, firmware, root-license and notice hashes
before creating the release ZIP. Hardware results remain separately marked
as pending, so these images are prerelease candidates for the exact documented
nRF52840 board profile.
