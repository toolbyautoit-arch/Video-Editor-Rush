# Caption Gestures and Source Ranges Implementation Plan

> **For agentic workers:** implementation used subagent-driven development and test-driven development in disjoint scopes. No nested delegation, staging, commits, or broad formatting by workers. This checklist is reconciled to the recorded evidence on 2026-12-06; checked implementation/test items do not invent a historical behavioral RED.

**Goal:** Real caption move/trim and canonical source In/Out with exact insertion and a decoded still source monitor.
**Architecture:** Existing canonical `timeline::Project`/Studio, additive serde ranges and a read-only gesture stamp; local caption transactions; isolated bounded source-decoding projection/worker, no alternate editable model.
**Tech stack:** Rust 2024, existing eframe 0.33.3/FFmpeg 9/std/serde; no dependency changes.
**Spec:** [caption/source design](../specs/2026-12-06-caption-source-ranges-design.md).

## Global constraints

- Isolated `D:/Project/rust/Shotcut/.worktrees/rust-mvp`, branch `rewrite/rust-mvp`, base `5430fd445febb4e7c0fc3467a3f7917db20acbd4`. Preserve branch/worktree; no merge, push, publication, or deletion. Workers edit only owned files; parent alone owns any authorized exact-file checkpoint.
- Existing Clip/Asset/Track/Effects interfaces, exact rational sample/effect clocks, path/no-replace/process guards stay unchanged. Schema 2 has an additive default/omit-empty field; exhaustive Project literals are source-breaking, and lossless downgrade is not guaranteed.
- No shell/raw-graph injection, UI filesystem/process I/O, unbounded decoder queue, or thread-per-seek. Source pixels stay separate from project preview/scopes.
- Distinguish compile-only RED/API scaffolding, actual behavioral RED, and first-run GREEN. Preserve failed/intermediate logs truthfully. Independent bounded reviews and parent automated/native evidence are separate gates. Full upstream conversion remains incomplete.

## Review focus

- Coalesced native press/release, narrow/overlapping locked cues and zero-crossing grab offsets: exactly one captured-cue edit, not media/scrub.
- History ABA, identical new documents, source-ID reuse and saving during a gesture/preview: stamp plus full origin rejects stale commits/pixels.
- Invalid/valid fractional In/Out, repeated render/save/rebase: no implicit rounding or existing-clip retime; errors atomic.
- Latest-only worker cancellation/Drop and long/high-resolution assets: 320x180 output, bounded retained slots, no UI I/O or stale project/source pixel mixing. Short fixtures do not establish long/high-resolution stress performance.
- Supported window sizes, focused numeric input and asset drag: reachable Apply/Reset, one undo, disabled where unsafe; ordinary full-range placement preserved. Native scrolling evidence is not OS/DPI minimum-size certification.

## Task 1 — Canonical ranges and unified Studio placement (A)

**Actual files:** `src/timeline/{mod,model,edit,validation,source_range}.rs`; `src/studio/{mod,source_range}.rs`; `tests/source_range{,_document,_studio}_tests.rs`. `src/studio/extras.rs` was an original candidate, but is **untouched**; `gesture_stamp` is implemented in `src/studio/source_range.rs`.
**Consumes:** existing SourceFrame/checked arithmetic, Asset::duration_at, immutable apply, document codec, history and lifetime IDs.
**Frozen API:** `SourceRange { in_frame, out_frame }`; `Project::source_range(&AssetId) -> Result<SourceRange, Error>`; `Project.source_ranges`; `Edit::SetSourceRange { asset_id, range: Option<SourceRange> }`; `Studio::{set_source_range,insert_asset_at,gesture_stamp}`. Append delegates to the shared placement constructor.

- [x] Add domain/Studio tests and observe missing-type/API **compile-only RED** (`logs/backend-01-compile-red.log`); this is scaffold evidence, not behavioral failure.
- [x] After minimal APIs/stubs compile, observe actual behavioral RED: Studio **1 passed / 5 failed**, domain **2 passed / 4 failed** (`backend-02-behavior-red.log`, `backend-03-domain-red.log`).
- [x] Implement canonical exact rational ranges, project-grid default D=300 for 240@24 in 30fps, validation/normalization/reset/no-op/batch rollback, and unchanged existing content; focused domain/Studio GREEN **12/0**.
- [x] Add old schema1/schema2 defaults, exact fractional persistence/rebase and additional placement/boundary coverage. These passed on their **first run** against the shared implementation; no individual historical RED is claimed.
- [x] Implement shared append/insert, neutral ceiling length, lifetime IDs, one-undo/save/lock/compatibility/overlap guards and generation/revision stamp; publish `backend-api.md` and `backend-report.md`. Final focused legacy/new gate **74/0**, including **19 new tests**; additional Studio/legacy checks are recorded in the report.

**Evidence:** `.agentteam/caption-source/backend-report.md` and `review-backend.md`. Independent bounded backend PASS: **79 tests**, including five public-API harness tests and **1,600 rational cases**. The misleadingly named `backend-04-domain-studio-green.log` failed compilation and is **not GREEN**. Historical in-flight compilation/UI-suite failures remain in the report; they are not the current whole-gate result.

## Task 2 — Real caption native gestures (B)

**Actual files:** `src/ui/{timeline,subtitles,geometry,actions,caption_gestures}.rs`, `src/ui/tests/interaction.rs`.
**Consumes:** existing UpdateSubtitle, A's gesture_stamp and insert_asset_at.
**Produces:** caption-owned local ghost, one-undo move/trim, guards and ordered coalesced native events; no alternate editable model.

- [x] Use `.agentteam/parity/next-caption-gesture-design.md` and the binding spec; add actual PointerEditor/RawInput cases before production changes. Compiling behavioral RED was **3 passed / 8 failed** (`caption-red.log`); some guard cases initially passed vacuously and are not individually claimed RED.
- [x] Implement signed geometry/legal bounds, native cue capture/ghost/release commit, narrow/overlap/lock priority and snapping; retain media behavior and correct the mixed subtitle/media test row helper.
- [x] Implement Escape/modal/document intent/saving/focus/pointer loss/stamp ABA guards, release-only/final-release and same-batch handling, captured-ID ownership and inspector help. Release-before-PointerGone regression was **0/1 RED**, then GREEN.
- [x] Delegate only the private UI insertion helper to Studio; rerun UI/media interaction tests and write `caption-report.md`. Independent review's two P2s (same-batch Escape ordering and i64::MAX viewport padding) were reproduced **0/2 RED**, fixed **2/0 GREEN**, and independently closed.

**Evidence:** `caption-report.md`, `review-caption.md` closure appendix. Independent closure: **7/0 private probes**, **38/0 interaction**, **2/0 focused regressions**. The extreme pure-helper coverage passed first run, not a new RED. Tests exercise event ordering; a physical same-batch Escape demonstration was not performed. Successful asynchronous Open ordering and painted-ghost pixel fidelity are not certified by these checks.

## Task 3 — Real source controls and bounded decoded still monitor (C)

**Actual files:** `src/ui/media_bin.rs`, `src/ui/media_bin/source_monitor{.rs,/worker.rs}`, `src/ui/mod.rs`, `src/ui/tests.rs`, `src/ui/tests/source_range.rs`.
**Consumes:** A's canonical ranges/setter/stamp/append, existing Toolchain/CancelToken/PreviewFrame and B's drop delegation.
**Produces:** source cursor, integer In/Out-exclusive controls, Apply/Reset/Set In/Out, exact fractional read-only/explicit replacement, isolated decoded stills; transient UI state only.

- [x] Add actual widget/key tests for controls, one undo, source changes, fractional no-rounding, guards/sizes/focus; actual absent-widget RED **0/1**, then **0/5**. Real bounded-worker replacement/cancellation RED **1 passed / 1 failed**. In-flight compile failures and a stale-layout harness correction are not product behavioral RED.
- [x] Add one SourceMonitorState/init/sync hook after Studio.poll, controlled drafts/full origins and explicit states; keep controls scroll-reachable. Headless supported-size checks and bounded native scrolling at 1000x760 are recorded, not universal minimum-size certification.
- [x] Implement one active + one pending + one completed worker with immutable selected-asset projection, full request/document/base/profile/asset identity, cancellation and nonblocking Drop; compile/decode only on worker, source texture separate. Same-frame stale-paint P2 was **0/2 behavioral RED**, fixed and independently closed; supplemental identity/draft coverage passed first run.
- [x] Register/rerun controls/worker/UI tests and publish source API/report. The real-color test **requires configured FFmpeg/ffprobe**, generates exclusive private finite 60/90-frame fixtures, probes/decodes with finite deadlines and RAII cleanup, and has **no runtime success-SKIP path**. This supersedes the original conditional-tool/parent-fixture wording. Missing tools or failed generation/probe/decode fail the test.

**Evidence:** `source-ui-report.md`, `review-source-ui.md` P2 and reliability closure appendices. Self-contained reliability refactor was **first-run GREEN**, not new behavioral RED: owner **1/0 focused + 74/0 UI**, independent **1/0**. Actual source cursor0 RED / cursor40 BLUE, each 320x180, is separate from independently rendered project GREEN. Independent P2 harness **7/0**. Short synthetic media, injected-pixel identity tests and gated cancellation checks do not establish long/high-resolution stress or actual FFmpeg kill/reap timing.

## Task 4 — Independent review, integration and bounded final evidence (parent)

- [x] Collect prior implementation/review workers, inspect current diffs/APIs, and independently review A/B/C against base5430fd4. All prior **43–51, 54, 55, 58, 59** are collected. Worker55 failed twice and supplies **no verdict**; worker58 supplies **source-only partial visual corroboration**, not caption/action acceptance; worker59 is a **read-only reconciliation audit**.
- [x] Resume original owners for findings with real RED regressions; independently close both caption P2s, the source stale-paint P2 and the later self-contained reliability follow-up. Do not treat initial changes-required paragraphs as still-open findings after explicit closures.
- [x] Record parent's fresh closure automated gate/check/doc, exit0: **ALL_GATES_PASSED; 406 passed / 0 failed / 5 intentional subprocess-helper ignores, 33 targets, zero runtime SKIP lines**. fmt/fmt-check, strict all-target/all-feature Clippy `-D warnings`, build, check-all-targets and doc-tests passed; doc-tests contain **0 tests**, not coverage.
- [x] Record bounded parent current-binary native caption left/body/right/Undo, source seek/Apply/Reset/Undo and unchanged existing clip, scroll reachability, NEW Save/export/Open/re-save, read-only output audit and post-close process/resource observations in `.agentteam/caption-source/final-native-observations.md`. These are bounded observations with explicit attribution, not a pass for every original composite native clause.
- [x] Reconcile this plan and scratch ledgers to the actual compile-only RED / behavioral RED / first-run GREEN and review evidence, preserving prior361/313cf and initial f9 native results as history only.
- [x] Parent collected all current workers (60–63, including the resumed report-only docs handoff), accepted the reconciled docs and independent documentation review, reran the 41-link/whitespace/exact29-path checks and the 110-assertion snapshot checker including **3 + 7 baseline hashes immediately before checkpoint**.
- [x] Parent local **exact-file checkpoint** records these **29 paths = 17 modified + 12 new = 22 Rust + 7 docs** after the fresh gate/reviews. Scratch and target are excluded; no merge/push/publication/worktree deletion. The containing Git commit, rather than a self-referential hash in this file, identifies this checkpoint.
- [x] Parent closeout records the exact resulting commit hash in the scratch recovery ledgers and closes this bounded slice's todos after commit verification. All dispatched children have been collected; this does not close the full conversion objective.

**Unperformed/unclaimed native cases, not fabricated PASSes:** fresh final-binary Add/drop insertion (an already-inserted baseline clip was opened); physical same-batch Escape; minimum OS/DPI certification. Automated placement/RawInput checks cover bounded behavior separately. These omissions do not invalidate the narrower native observations actually recorded. Acoustic output, measured A/V sync/latency, sustained/high-resolution stress, universal fonts, HDR, package/license/platform and complete Shotcut equivalence remain unclaimed.

## Current snapshot and execution boundary

- Final executable `target/debug/shotcut.exe` SHA-256: `af4c8dda192d4c85333362cdc973ed3a87390bc1d974226836c46b8c08656a26`; **107** frozen Rust/Cargo fingerprints unchanged. New source edits invalidate this binary-bound evidence until a fresh gate. Fingerprints exclude docs and are not a cryptographic build/process attestation.
- Fresh parent logs: `.agentteam/caption-source/closure-{gate,check,doc}-20261206.log`; current `.agentteam/final-{tests,clippy,build}.log` belong to that run. Their old versions are retained in `.agentteam/caption-source/pre-closure-gate-20261206/`.
- Native output audit: **147 = 103 existing + 44 additional bounded assertions**, three wrapper subprocess exits0, twenty allowlisted inputs unchanged. Equal historical/final bytes alone do not prove process provenance; parent direct observations are recorded separately.
- Parent collected current workers60–63, including the resumed report-only documentation handoff and independent final docs reviewer. No live children remain; worker55's two historical failures remain failures, not review acceptance.
- Main tracked files remain unchanged; preexisting/unattributed untracked files are left alone. Preserve branch/worktree; base/prior checkpoint is5430fd4 and the containing Git commit identifies this slice's local checkpoint. Full denominator remains **3203 upstream files / 1062 src files / 175 filter records / 418 static non-placeholder action IDs / 18 families**, **174 Open + 1 IN PROGRESS**, overall **Partial / NOT COMPLETE**.
