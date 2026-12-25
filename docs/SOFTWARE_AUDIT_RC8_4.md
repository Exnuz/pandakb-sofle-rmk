# RC8.4 corrections and independent follow-up audit

This continues the [RC8.3 audit](SOFTWARE_AUDIT_RC8_3.md). Three agents worked on
receiver/lighting, the independent editor, and release tools. They then reviewed
each other's changes. The integration review checked actual entry points,
license evidence, archive contents and the separation of firmware platforms.
No connected board was flashed, reset or reconfigured during this work.

## Completed corrections

| Area | Result | Evidence |
| --- | --- | --- |
| Receiver offline/drop | Offline refusals reach USB; accepted requests complete on link loss; queues/pending state are cleared, epochs prevent a blocked send replaying after reconnect | Tests include the actual router source and the USB → BLE → USB path |
| Reply correlation | Color read headers are checked; writes require the complete echo, including payload | Stale replies with the same block header and a different payload are rejected in firmware and editor tests |
| Lighting | Menu, custom keys and Vial share transitions; OFF restores the previous effect; GUIDE restores its context across OFF/ON and repeated GUIDE selection; Next cycles 0–8 | Existing runtime verification plus nested transition regressions |
| Editor operations | Import/Apply are serialized; project and applied revisions are tracked; Save requires the current verified revision | Deferred file reads, concurrent actions, disconnect and invalid-import tests |
| Per-LED editing | Primary, blink and flags have separate controls, preserving untouched properties | Actual application handlers exercised by DOM-stub tests |
| Color traffic | Only changed blocks are written; nRF flags use chunks; complete live readback remains required | One changed RGB block: 154 exchanges; unchanged Apply: 153; full changed palette: 305 nRF / 857 QMK |
| Source/compiler provenance | Exact Rust compiler, captured source/config/license snapshot, inherited override checks; QMK checks actual core patch and pinned recursive submodules | Provenance regressions, normal build entry points and recorded manifests |
| Release publication | Committed source allowlists, exactly 3 nRF roles, captured ZIP bytes, final checksum/framing validation, cooperative locks and recoverable staged publication | Extra image, untracked source, changed input, recovery and ZIP regressions |
| License evidence | Authors/repositories and distinct evidence classes; declaration supplements require explicit reviewed hashes; exact nRF52840 SVD notice replaces substitute text | Inventory and independently verified pinned upstream SVD extraction |
| User recovery | Version/role migration table, separate RP2040 package, EN/RU instructions; DFU volume discovery covers Linux/macOS paths | Software mount tests; real platform/device recovery remains pending |

Exchange counts are protocol measurements against a simulated device, not
measured hardware latency. The comparison retains complete readback rather than
trading verification for fewer requests.

## Findings from the follow-up audit

The reviewers found and corrected nested GUIDE/OFF state loss, insufficient
write-echo matching, inherited keyboard-config/compiler overrides, live-source
license inventory races and CRLF-dependent notice hashes. The integration review
also corrected missing RP2040 license/recovery files in binary packaging.
These are regression checks in addition to the original findings, not a claim
that every possible failure has been eliminated.

The normal software entry point is `python tools/verify.py`. It runs runtime,
real-router, editor, QMK provenance and candidate-package tests without HID.
The local server entry point returns the editor and JavaScript with expected
MIME and CSP headers. Native browser automation could read the browser window,
but failed to activate it; visual browser acceptance is therefore unverified.

Build manifests identify the source digest, compiler, artifact hashes and
`hardware_tested: false`. A successful build or mock test does not establish
electrical safety, battery accuracy, actual BLE timing or physical persistence.

## Known limits and next work

- The legacy 32-byte protocol has no transaction ID. An identical delayed reply
  after a new identical request cannot be distinguished from bytes alone.
  Close Vial while using the editor; simultaneous independent writers are not
  supported. A second client could change the palette after Apply and before Save.
- Cooperative locks protect these tools. Unrelated programs do not participate;
  Windows directory publication uses a recovery journal and completion marker.
- Battery sleep/current measurement, unsaved-project guards, legacy editor JSON
  conversion and a fuller flag UI remain future features.
- PCB revision identification, all-role upgrade/rollback, USB/BLE/receiver
  recovery, power-cycle colors/layout, OLED, encoder and battery checks remain
  hardware acceptance items. TRRS data is not implemented for nRF.
- A complete factory ZMK restoration is not validated. Preserve known-working
  role-specific RMK images and backups before updating.

See [component provenance](COMPONENT-PROVENANCE.md),
[upstream credits](../ACKNOWLEDGEMENTS.md), [migration](MIGRATION.md) and
[recovery](RECOVERY_EN.md). Historical license grants remain unchanged.
