# Software audit of the local RC8.3 candidate

Historical baseline. See the [RC8.4 follow-up](SOFTWARE_AUDIT_RC8_4.md) for
implemented corrections and the current verification limits.

## Scope and evidence

Three independent agents reviewed firmware runtime behavior, the independent
WebGUI, and build/release tooling. The parent review checked source branches,
upstream attribution and the distinction between local and published versions.
Firmware and device settings were not changed. No board was flashed, no HID
connection was opened and no heavy firmware build was run during this audit.

The nRF source snapshot is local commit
`f20d9ee4c9bb92eaf2ba5b727dc9f340d3b68437`. The public main branch still contains
the historical source release. It must not be presented as the audited RC8.3
candidate until the candidate sources and release artifacts are published.

The separately audited files have these SHA256 values.

| File in the workspace | SHA256 |
| --- | --- |
| Publication/pandakb-tools/web/app.mjs | 26c07566447aa7d40fba2a95aaddc702349c127ba8794c37301037f1c39c234d |
| Publication/pandakb-tools/web/protocol.mjs | a3fe155d21ac4bf971d8eebafffa766e955d4d5645b432b4146b621b079acc33 |
| Publication/pandakb-sofle-qmk/build.py | 93043d406fe2654fd8b1a17c85b6a5261f13f2e8c34a62eb1d177f5586f2f1fc |

Paths below are relative to the workspace unless marked as nRF repository
paths. Source analysis confirms missing or conflicting code paths. Mock tests
confirm the specified software scenarios. Neither establishes behavior on a
physical keyboard. Existing passing tests do not cover every finding.

## Highest-priority corrections

| ID | Priority | Finding and trigger | Evidence | Completion criterion |
| --- | --- | --- | --- | --- |
| FW-01 | P1 | Receiver generates an offline Unhandled response, then its own reply filter discards it for protocol version, layer count, matrix and RGB queries. The client waits instead of receiving a prompt refusal. | nRF `rmk-ui-core/rmk/src/dongle/vial_router.rs` lines 87 and 114–115, `panda_reply.rs` lines 4–8. Confirmed conflicting branches. | Every supported offline request receives exactly one correlated failure response, then normal requests recover after reconnection. |
| FW-02 | P1 | BLE loss after a request has been accepted by the forwarding queue leaves the outstanding request without a terminal response. | nRF `dongle/vial_router.rs` lines 60–64 and 105–109. Source-confirmed missing completion path. | Loss before enqueue, after enqueue and before reply completes the request once. A late reply cannot satisfy a later request. |
| GUI-01 | P1 | Asynchronous file import can finish during Apply. The device receives the earlier project, but the imported project replaces the local state and Save becomes enabled for the wrong revision. | `Publication/pandakb-tools/web/app.mjs` lines 66–68 and 88–89. Reproduced through real handlers with deferred mock operations. | Serialize import with Apply, or track project/applied revisions. A delayed import cannot enable Save for an unapplied project. |
| REL-01 | P1 | Source ZIP includes all nonignored untracked files. A local configuration or credential file can be included unintentionally. | nRF `tools/package_release.py` lines 49–55 uses `git ls-files -o`. Known sensitive filenames were absent from the current ZIP, checked by filename only. | Package an approved commit/tree or explicit allowlist. Reject unexpected files before archive creation. |
| REL-02 | P1 | Compiler checking and Cargo compilation can select different rustup toolchains because their working directories differ and firmware selects floating stable. | nRF `tools/build_firmware.py` lines 94 and 121–122, `firmware/rust-toolchain.toml` line 2. | Pin an explicit toolchain and use it for both version check and build. Record the actual compiler's verbose version. |
| REL-03 | P1 | QMK build-only can compile a modified core/submodule while the manifest still identifies the same upstream plus unchanged overlay hash. | `Publication/pandakb-sofle-qmk/build.py` lines 45–52 and 80–87. | Check the exact core patch and submodule state, or record the complete effective source snapshot and diff. |

The router already contains an offline-response test, but the normal host
suite includes the reply matcher without the router. The existing queued-send
disconnect test also differs from FW-02, which concerns an already accepted
request. Run the relevant router tests and add the outstanding-request cases.
The router tests were not run during this audit.

## Performance and editing correctness

| ID | Priority | Finding | Correction and acceptance |
| --- | --- | --- | --- |
| GUI-02 | P1 | Apply makes 857 serialized HID transactions even for one changed LED. Mock counting of real Colors.apply gives 64 primary SET, 64 blink SET, 576 flag SET, 152 GET and one Activate. | Use nRF's existing 27-LED flag chunks, then changed-block updates. Full nRF Apply can drop to 305 requests before differential updates. Add request-budget tests. Actual transport latency needs measurement. |
| GUI-03 | P2 | Selecting a LED does not load its existing properties. Painting a primary color replaces the full LED object using default form fields, resetting blink and lock flags. | Populate properties and mixed-value states, or apply only the changed field. A color-only edit must preserve blink and flags. Reproduced with nonzero existing values. |
| GUI-04 | P2 | Any 32-byte FF response aborts the current HID request before correlation. | Correlate failure replies where the protocol supports it. A foreign FF packet followed by the expected reply must not fail the request. Reproduced with a mock packet. |
| FW-03 | P2 | Menu OFF bypasses LAST_ON. WHITE → menu OFF → RGB Toggle can restore GUIDE. | Share mode transitions between menu, Vial and key commands. Test every effect through all OFF/ON interfaces. Source paths are panda_ui.rs line 55 and panda_lighting.rs lines 8, 32, 37–38. |

All six existing WebGUI tests passed in the independent review. They miss the
import/Apply interleaving and property-preservation scenarios. DOM-stub tests
also do not verify computed browser layout, actual WebHID permissions or
device persistence.

## Additional release-tool defects

| ID | Priority | Finding | Correction and acceptance |
| --- | --- | --- | --- |
| REL-04 | P2 | source_hash excludes files by absolute path components. A checkout below a directory named target hashes an empty source set. | Filter relative paths. Reproduced in a temporary directory, including an unchanged empty hash after editing main.rs. |
| REL-05 | P2 | Every matching release-suffix UF2 is added to the manifest. The packager does not require exactly the three known roles. | Construct an explicit role list and reject missing, duplicate or additional images. |
| REL-06 | P2 | Files are checked before being read again into ZIP. Concurrent modification can produce mixed-state artifacts; ZIP CRC does not verify manifest consistency. | Stage an immutable snapshot, validate staged bytes, and atomically publish the completed bundle. Test concurrent changes. No corruption of the current artifacts was observed. |

## Attribution and licensing evidence

ACKNOWLEDGEMENTS.md separates framework code, hardware lineage, compatible
protocols, historical graphics and binary dependencies, with links and pinned
references where available. It supplements actual notices and is not a license
grant from the credited authors.

The prior statement that licensing was fully resolved was too categorical.
Creation dates and hashes of code-writing operations establish project history,
not rights to every contributing expression. This audit does not establish a
license violation, but the stronger claim of complete rights clearance is not
proved by those records alone.

Before an unqualified public clearance claim, maintain a component ledger with
origin, reused portion, independently written portion, asserted rightsholder,
license, and basis for any license change. Exact upstream notices, Cargo/README
declarations, standard license templates and actual permissions need separate
evidence categories.

The automatic gate also treats any supplemental file in a package directory
as sufficient evidence. For example, the nrf-pac supplement uses a BSD text
from another Nordic tree. This should be tracked as a reviewed assumption
rather than an exact notice copied from that published crate. Merely adding an
ATTRIBUTION.json must not turn an unresolved record into a verified permission.

The inventory currently omits authors/repository fields, so it cannot alone
generate a full human-readable credits file. This is a P1 evidence-tooling
correction. The documentation boundary is a P0 issue for an unqualified legal
clearance statement, separate from software functionality.

## Useful additions

1. Battery idle policy. OLED/RGB tasks run continuously at 50/25 ms with
   external power enabled and no configured sleep manager. Add configurable
   display/RGB blanking first, then split-aware sleep and measured current.
2. Safe local projects. Protect unsaved edits when changing profiles or closing
   the page. Add persistent local/applied/saved revision indicators.
3. Explicit migration from the old webgui-key-colors-v1 export, validated against
   the target platform and LED map before writes.
4. Four independent flag controls for all supported 0–15 combinations, plus
   clearer compatibility/version and connection failure messages.
5. Consistent RGB Next and GUIDE behavior across custom menu and standard Vial
   commands. Currently their effect sequences and restoration behavior differ.
6. A version-to-version migration table and role-specific recovery acceptance.
   Keep the existing warning that factory ZMK restoration is not fully validated.
7. Clean-checkout CI for targeted runtime/protocol/provenance/package tests.
   Cover dirty core/submodules, different cwd/toolchain, parent target path,
   untracked source files, extra UF2s and interrupted/concurrent operations.

## Suggested implementation order

First correct FW-01/FW-02 and GUI-01, which affect completed operations and
visible state. In parallel harden REL-01/REL-02/REL-03 and the evidence ledger.
Next address GUI-02/GUI-03/FW-03 and add the corresponding regressions. Follow
with migration, local-project protection, battery idle behavior and hardware
acceptance. Each correction should be reviewed and verified independently.

This audit makes no firmware changes. Source publication, release artifacts,
browser acceptance and board tests remain separate deliverables.

## Work packages for approval

S means a localized change with a targeted regression. M means coordinated
changes or asynchronous failure cases. L requires a broader implementation
and device measurements. These are relative estimates, not delivery dates.

| Work package | Size | Dependency | Result |
| --- | --- | --- | --- |
| Receiver failures and outstanding requests | M | Router tests integrated into the normal host checks | Correlated completion on offline and disconnect paths |
| GUI project revisions and operation serialization | S–M | Deferred file/HID regression tests | Save refers to the verified applied project |
| Committed source snapshots and exact build provenance | M | Explicit toolchain and QMK submodule policy | Archive content and compiler match the manifest |
| Preserve per-LED properties and batch/diff color updates | M | GUI revision tracking | Color edits preserve other settings and avoid full-table traffic |
| Evidence ledger and version-aware attribution | M | Review of manual license supplements | Exact notices and assumptions are distinguishable |
| Migration and local-project protection | M | Versioned palette validation | Existing palettes and unsaved edits can be recovered |
| Battery idle and split-aware sleep | M–L | Hardware current and reconnect acceptance | Configurable idle behavior with measured savings |

ACKNOWLEDGEMENTS.md was published to the public repository during this audit,
and linked from its README. This publication changes documentation only. The
audited runtime source remains the local RC8.3 snapshot described above.
