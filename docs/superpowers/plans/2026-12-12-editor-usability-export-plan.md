# Editor usability and export implementation plan

> Agentic workers: retain the established delegated ownership; verify each assigned deliverable. Checkboxes are evidence gates, not completion claims.

**Goal:** Natural playback follow and explicit profile/quality/CPU-GPU export choices.
**Architecture:** Viewport-only edge paging; typed settings coexist with legacy APIs. Encoders share project composition/profile through cancellable workers.
**Tech stack:** Existing Rust editor/renderer and FFmpeg CPU/hardware encoders.
**Spec:** `docs/superpowers/specs/2026-12-12-editor-usability-export-design.md`
**Requirements:** `.agentteam/editor-upgrade/acceptance.md`; parent's baseline correction supersedes its stale diagnosis.

## Evidence reconciliation — 2026-12-13 +07
Checked items below refer only to bounded implementation/test/review evidence, **not completion of Shotcut or all native scenarios**. See [current Vietnamese evidence index](../../editor-upgrade-verification.md), [owner reports/progress](../../../.agentteam/editor-upgrade/progress.md), [final acceptance audit](../../../.agentteam/editor-upgrade/reviews/final-acceptance-audit.md) and [delivery audit](../../../.agentteam/editor-upgrade/reviews/final-delivery-audit.md).
Parent final04: 5 exit0, 58 targets, 757 pass/0 fail/6 helper ignores/0 runtime SKIP, 0 doc-tests. Release-final01: 23 repeat smoke tests across4 targets (do not add757). Parent reports182 manifest entries unchanged/current0 mismatches. Current final05 hardware evidence comes from an explicitly shared-target compiled public-API harness with matching executed SHA, not GUI release EXE; native PID16852 exact-hash observations are separately indexed. Earlier owner reports/reviews may describe pending parent runs/serial03; the index supplies final05 hardware evidence without rewriting historical records. Final04 compiled the independent manifest default target but ran an older worktree-target harness: do not call it freshly rebuilt/executed. [Explicit compile](../../../.agentteam/editor-upgrade/real-validation/final-shared-target-compile.json) exit0/3.82s and [final05 host](../../../.agentteam/editor-upgrade/real-validation/runs/parent-serial-final05/host.json) share SHA `721a3cf9cb94e00bddb101e0aa6b8971ccf37899178f7bdd5a77bc2add316068`. PowerShell native-stderr NativeCommandError wrapper noise is not compiler failure; product182/0 mismatches and release/native identity remain unchanged. Baseline PID14016 preservation below was an initial constraint, not a claim that it remains running.
## Global constraints and review focus
- Preserve unrelated dirty edits, GUI PID14016, legacy CPU APIs, new-only atomic publication and progress/cancel/child cleanup.
- CPU default, GPU encode-only, no silent fallback; no source-identity or broad quality/performance promises.
- Owners agree new typed settings/probe/plumbing interfaces before consumer wiring; do not overlap file ownership.
- Review manual inspection/capture freeze; rational/mixed-source time guards; unusable GPU/deadlines; existing destinations; BGRA/RGBA and PCM oracle integrity.

## 1. Playback follow — agent14
Files: `ui/timeline.rs`, `ui/geometry.rs`, dedicated tests registered there.
Interface: Follow on/off, viewport-only margin paging, Center/F; seek remains paused.
- [x] Write persistent-context tests: beyond-viewport playback, Follow off, manual override, capture freeze and Center.
- [x] Implement default-on bounded paging; assert unchanged document/history/playhead/vertical scroll.
- [x] Run focused follow plus existing gesture tests; provide counts and reviewable diff.

## 2. Selected-reference profile — agent15
Files: `timeline/mod.rs`, `edit.rs`, `profile_match.rs`, profile tests.
Interface: explicit reference, rational FPS, catalog-only guard and undoable geometry.
- [x] Test rational/mixed references and catalog-only versus clips/captions/markers/transitions/source-ranges.
- [x] Implement guarded FPS matching and undoable geometry without edited-time reinterpretation.
- [x] Run focused profile/undo tests and publish evidence for UI consumers.

## 3. Settings core and rendered master — agent16
Files: `render/timeline/mod.rs`, `export.rs`, `settings.rs`, configured export tests.
Interface: new typed APIs plus unchanged `ExportOptions`/public CPU API; register capability module.
- [x] Test validation/argv for CPU and six H264/HEVC NVENC/QSV/AMF combinations, rejecting unsupported tuples.
- [x] Implement High18/audio320, Standard CPU20/HW23, visually lossless14; selected hardware errors never retry CPU.
- [x] Add Matroska/FFV1/BGRA + PCM f32 shared-graph master; test atomic new-only output, progress/cancel/cleanup.
- [x] Run compatibility/settings tests, real CPU exports and decoded master frame/sample oracle; record actual results.

## 4. Runtime capability probe — agent17
Files: new `render/timeline/capabilities.rs`; registration belongs to agent16.
Interface: asynchronous runtime usability results/reasons, not encoder-name availability alone.
- [x] Test listed-but-unusable hardware, deadlines, cancellation and kill/reap.
- [x] Implement off-UI-thread initialization probes; disable unusable hardware with reason.
- [x] Verify no implicit CPU retries; deliver focused evidence to Studio/UI.

## 5. Studio/UI integration — agents18/19
Files: 18 owns `studio/mod.rs`, `workers.rs`, configured-export tests; 19 owns UI excluding timeline/geometry.
Interface: Studio transports typed settings/probe/progress/cancel; UI owns export draft and seek routing.
- [x] Agent18 tests settings/probe worker plumbing without UI edits.
- [x] Agent19 exposes reference, quality and CPU/GPU controls; High default, unusable GPU disabled with reason.
- [x] Test paused seek, settings propagation, explicit failure display, cancellation and legacy CPU behavior.

## 6. Review gates, real NVENC and docs — parent
- [x] Retain agent13 baseline completion evidence: fixed test-fixture timestamp collision, NOT subtitle-writer defect; `.agentteam/editor-upgrade/baseline-safety/report.md`.
- [x] Run actual RTX2060 SUPER NVENC H264/HEVC plus CPU/master oracle; record commands, codec/resolution/rational FPS/decode integrity and failures.
- [x] Run fmt/check/strict Clippy/all-target tests/doc/release and focused release smoke; record fresh results, not historic685.
- [x] Obtain independent review, fix serious findings, rerun affected checks and document actual limits.
- [x] Explain GPU encoding only, no silent fallback and rendered-master versus source identity; update progress ledger with evidence/gaps.
## 7. Remaining qualification — intentionally open
- [ ] All native interactions/DPI/trackpad, continuous follow smoothness/latency, physical audio and A/V sync.
- [ ] Successful QSV/AMF full hardware exports and all profiles/devices; current initialization failures remain disclosed.
- [ ] Full overwrite, source/HDR/VFR identity, arbitrary process-tree/deadline/filesystem guarantees, `.mlt` and full upstream parity.
- [ ] Legal/license redistribution, supported package/installer/reproducibility and delivery findings outside this scoped docs update.
Native close exit0 retained one immediate FFmpeg child; later observation none is not immediate-cleanup proof. Independent native-output audit is bounded artifact/decode review, not independent GUI replay. Old serial02 quality fields remain invalid for quality interpretation; [quality audit](../../../.agentteam/editor-upgrade/real-validation/quality-audit.md) preserves the timestamp-pairing defect and frame-index correction, without CPU/GPU ranking. Baseline was a fixture collision, not product writer failure; [Studio regression report](../../../.agentteam/editor-upgrade/basic-regression-report.md) preserves original45s timeout RED to1.08s GREEN and parent full-gate follow-up.