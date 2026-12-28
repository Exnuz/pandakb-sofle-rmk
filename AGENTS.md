# Sofle firmware and Colors engineering rules

For all future tasks in this workspace, the lead must include the applicable
regression checks below in every subagent assignment, including reviews and
follow-ups. Ask for the triggering sequence, owner, reset boundary, regression
evidence and remaining hardware gaps. Keep user reports short unless asked.
Scope this checklist to the relevant path. Never claim a hardware result from
a host model, a mocked USB interface or a successful build.

- Identify the owner of every press, queued report, layer, macro, async reply
  and preference. Test duplicate inputs, both release orders and simultaneous
  physical and generated actions. Release only the originating owner's state.
- Give delayed work an explicit session and freshness boundary. Exercise
  reset of only one side, stale ACK, one lost frame, long idle before a hold,
  reconnect to the same host, switch to another host and full queues.
  Verify both recovery and the absence of false releases on valid long holds.
- Separate clock domains, use wrap-safe deltas, test the exact boundary and
  both neighboring values. Include midnight, resync, partial frames, stale
  voltage reports and counter saturation. Check intermediate and final pixels.
- Distinguish received, validated, applied, acknowledged and durable data.
  Compare live versions before writing. Simulate interruption at each commit
  boundary, failed readback, rollback to the last complete record, an old
  record upgrade and RGB-only save. Never retry a write on uncertain success.
- Check browser edits against device state, project, undo history, reconnect,
  a second tab, offline reload and unavailable storage. Never discard changes
  or disconnect on a local validation error. Do not retain typed content.
- Prefer regression tests importing production handlers. Exercise the normal
  entry point and the failure sequence before closing a bug. For release work
  run tools/verify.py, the isolated Chrome check, all three ARM roles and
  tools/regression.py after the last edit. Verify output hashes against the
  current tree. Keep RP2040 separate. Never flash or publish without permission.
- During review classify each issue once by primary cause. Add a missing
  regression check when a new class appears. Report counts and unresolved
  risks concisely. Preserve user changes and existing test coverage.

## Development and releases · 2026-12-28

- For Exnuz original open code use the full MIT license, Copyright (c) 2026 Exnuz. Credit Exnuz and https://github.com/Exnuz in README. Preserve all upstream authors, years, notices and terms including RMK, GPL, Nordic and third-party dependencies. Exclude and report material with unclear rights. Keep commercial/private code private.
- Maintain concise English and Russian READMEs covering purpose, appropriate images, setup, supported environments, reproducible build, downloads, limitations, licensing and author. Keep CHANGELOG.md with Unreleased and meaningful milestones.
- Preserve local user edits and coordinate concurrent work. Use focused commits, feature branches for experiments and regular pushes of reviewed sources. Never rewrite history, force push, change visibility or include secrets, personal data or stray build outputs.
- The owner authorizes routine commits, pushes, tags and releases in this existing repository. Decide readiness based on blockers, major issues, build, compatibility and docs. Keep unfinished work on a branch. Publish meaningful versions with release notes, downloads and SHA256 checksums. No artificial documentation-only releases.
- Run the release checks above once per final tree. Prefer existing CI. Separate host tests from hardware evidence. Use a clearly marked preview until hardware acceptance, including for RC9.5. Keep nRF and RP2040 packages separate. No blind flashing, unsafe physical operations, protection changes, unexpected production changes or payments.
