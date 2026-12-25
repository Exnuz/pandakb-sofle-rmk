# Rebuilding the complete QMK source archive

The source recipe package pins the Vial-QMK commit, patch and overlay, and normally
prepares a dedicated Git checkout with `python build.py`. Its Git checks require
that checkout; an expanded complete source ZIP is not itself a Git repository.

The **complete-qmk-source.zip** contains the captured core, all pinned recursive
submodules, the applied patch, the board/module overlay and the recipe under
`pandakb-source-recipe/`. To compile these expanded sources without fetching Git
repositories, use QMK MSYS or Linux with the documented QMK Python dependencies,
GNU Make and ARM GCC **12.2.0**. From the extracted source root:

```sh
export QMK_HOME="$PWD"
export PANDA_BUILD_ID=0xC02012
make pandakb/sofle:vial_colors SKIP_GIT=yes -j4
```

Python packages and compiler/runtime tools must already be installed for a fully
offline build. The resulting UF2 is shared by the documented LEFT/RIGHT RP2040
profile. The packaged manifest records the exact source-byte and executable-mode
digests; host paths and tool installations can still affect build bytes. This
procedure does not flash a board. See the recipe's recovery and license files.
