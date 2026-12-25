# Local RC8.5 work

This branch is local development after the published RC8.4 baseline. Publication
to GitHub requires the owner's next instruction. No connected keyboard is flashed,
reset or reconfigured by software acceptance checks.

Implemented local work:

1. Per-platform recoverable editor drafts, explicit restore and unsaved-change guards.
2. All 16 flag combinations, selection property/mixed states, layer copying with Undo.
3. Optional fast preview with changed-block readback; full live verification before Save.
4. Bounded transport timing/error diagnostics, without recording typed text or raw payloads.
5. Strict offline import of historical color exports, with explicit LED-map confirmation.
6. OLED dirty-run planning that only replaces the former span when its estimated bus cost is lower.

The existing full Apply remains available. Flash Save is always a separate user
action. Static RGB already suppresses identical SPI frames; its 25 ms polling
cadence is retained until an event-driven design can preserve responsiveness.
BLE sleep, power-rail changes, debounce and matrix timings are outside this batch.

Local firmware names use `UI_RC8_5_LOCAL`, with boot text `RC8.5L`, so they are
distinct from the published baseline. Layout identifiers, storage geometry and
the separate RP2040 firmware remain unchanged by the planned firmware work.

## Measured software results

| Check | Result |
| --- | --- |
| One changed RGB block, Fast preview | 3 exchanges: SET, matching GET, Activate |
| Full Apply for the same edit | 154 exchanges, retaining full live readback |
| Save after Preview or Apply | 152 reads and comparison, then A6 only on a complete match |
| OLED WPM trace | Estimated bus bytes 3010 → 2457, 18.37% lower |
| OLED menu trace | Estimated bus bytes 4291 → 3469, 19.15% lower |
| Static display and link blink traces | No additional bus traffic |
| OLED planner bound | At most 16 groups / 136 candidate partitions per 128-column page; no heap allocation |

These are deterministic renderer/protocol tests. They do not measure physical BLE
latency, nRF execution time or battery consumption. The OLED cost includes command,
control and address bytes with the same 16-byte chunks as the actual adapter.
The host report is generated with `PANDA_OLED_TRACE_REPORT` and is labelled accordingly.

`python tools/verify.py` passes runtime/storage/lighting, actual-router, WebGUI,
source-provenance, package and local HTTP entry-point checks. The HTTP check starts
the actual `serve.py` command on loopback and verifies the complete module graph,
UTF-8, MIME and CSP headers without opening a HID device. Visual browser layout and
hardware acceptance remain separate.

Independent follow-up reviews covered palette revision/operation guards, drafts,
legacy conversion, OLED cost/bounds and display recovery. They found and corrected
a disconnect race during identification, premature backup confirmation, and stale
diagnostic status after a disconnected operation finished.

Project Export starts a download. **Confirm downloaded backup** protects that
specific current project only after the user checks the file; a browser download
request alone does not establish that the file reached storage. Keyboard Save
acknowledgement also protects that revision, with physical persistence still pending.

Licensing conditions from RC8.4 remain applicable. The new original code is MIT;
existing RMK, Nordic and separate GPL component notices remain intact.

Hardware acceptance still covers both matrices, encoders, display orientation,
USB/BLE/receiver behavior, real transfer latency, power-cycle persistence and
recovery. Battery/current savings require measurements on the physical boards.
