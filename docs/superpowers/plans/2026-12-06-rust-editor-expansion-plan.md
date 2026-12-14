# Rust Editor Expansion Implementation Plan

> **For agentic workers:** Use the relevant TDD/execution workflow task-by-task. Checkboxes below are planned work, not completion evidence. Follow the controller's exclusive ownership; workers do not delegate, commit, stage files or edit root glue.

**Goal:** Deliver a usable native Rust multitrack editor expansion while preserving the verified legacy MVP and accurately reporting remaining Shotcut scope.

**Architecture:** One new canonical `timeline::Project` in `studio::Studio`; frozen legacy APIs remain compatibility-only. Version-first schema migration and a shared FFmpeg timeline graph connect persistence, preview, playback and export. UI emits commands rather than editing state.

**Tech Stack:** Rust edition 2024, egui/eframe 0.33.3, external FFmpeg/ffprobe, cpal 0.16, rtrb 0.3, serde and thiserror.

**Spec and binding design:** [Rust Editor Expansion Design](../specs/2026-12-06-rust-editor-expansion-design.md). The design and source state the implementation's binding API and policies; this plan does not rely on external scratch records as public authority.

## Global constraints

- Worktree `D:/Project/rust/Shotcut/.worktrees/rust-mvp`, branch `rewrite/rust-mvp`; no other checkout, commits or index changes by workers.
- Preserve `domain`, `app`, `project_io`, legacy render APIs and the 106-pass/2-helper baseline expectations. Never weaken tests just to compile.
- Desktop uses Studio/timeline only, not a synchronized legacy shadow. Follow the committed design for binding interfaces and rulings; survey alternatives do not override it.
- Positions/rates use checked integer/rational arithmetic; SourceFrame is in project fps, not source-stream indices. Same-track overlap rejected.
- FFmpeg/ffprobe are external processes; arguments are typed, paths validated, no shell/user expression interpolation. No Qt/QML/MLT or additional codec backend.
- No silent overwrite: preserve sync/staging/no-replace publication, descendant media paths, bounded queues/stderr and cancellation cleanup.
- Mark capabilities verified only where fresh targeted or integrated evidence supports them. Tool skips are not media passes; screenshots alone are not playback proof.
- Controller alone owns `Cargo.toml`, `Cargo.lock`, `src/lib.rs`, `src/main.rs`, root integration and gate/review decisions. Documentation assignment owns only the three named design/plan/parity files.

## Review focus

1. NTSC and fractional-speed split/trim: no cumulative duration/sample drift or wrong effect offset (A/D tests).
2. Destination creation/symlink/path races: never clobber media or another writer's file; no staging leaks (B/D tests).
3. Delayed worker replies after undo/open/save: never mark wrong document clean, revive stale audio, or authorize dirty discard (E/F/G tests).
4. Missing audio device, underrun or decoder failure: explicit fallback/error, bounded memory and responsive stop/close (E tests and native GUI).
5. Text-input focus and drag cancellation in a small populated window: no destructive shortcuts, clipping or extra history commits (G tests and GUI review).

## Ownership and dependencies

| Owner | Exclusive implementation/test paths | Dependency |
| --- | --- | --- |
| A domain | `src/timeline/**`, `tests/timeline_tests.rs`, `tests/effects_tests.rs` | Frozen contract |
| B persistence | `src/document_io.rs` and subfiles; minimal private `src/project_io/mod.rs` helper; `tests/document_tests.rs` | A |
| C probe | `src/media/timeline_probe.rs`, `src/media/mod.rs` reexport; `tests/asset_probe_tests.rs` | A, existing media process API |
| D render | `src/render/timeline/**`, `src/render/mod.rs` reexport; internal reuse in `src/render/export.rs`; `tests/timeline_render_tests.rs`, `tests/timeline_export_tests.rs` | A |
| E playback | `src/playback/**`, `tests/playback_tests.rs` | D, controller dependencies |
| F Studio | `src/studio/**`, `tests/studio_tests.rs` | A/B/C/D/E |
| G UI | `src/ui/**`, including UI test updates | F |
| H integration | `tests/studio_integration.rs`; README/usage/verification updates only under separate integration ownership | Integrated A–G |
| Controller | Root glue/dependencies; design/plan/ledger; complete gate and native review | All owners |

A stabilizes the model first; B/C/D can then proceed independently. E consumes D jobs; F/G integrate only committed design interfaces. Temporary unexported modules are an integration dependency to report, not permission to edit another owner's files. Controller serializes root wiring and any private helper coordination. H does not overwrite this task's `docs/feature-parity.md` concurrently: hand off verified evidence and transfer ownership explicitly.

## Task 1 — A: canonical model and immutable edits

**Status:** [x] Implemented and covered by the final gate; 22 timeline and 7 effects tests passed. The initial broad behavioral RED is not claimed; see the explicit evidence note below.


**Produces:** committed design's `Profile`, `Asset`, `Track`, `Clip`, `SourceFrame`, `Project`, `Edit`, `validate`, `apply`, constructors and pure `Project::from_legacy`.

- [x] Add regression coverage for `timeline_tests` for default V1/A1/profile; exact legacy prefix migration/`legacy-clip-N`; duplicate IDs, overlap, locks, invalid source ranges and overflow rejection. Assert muted/hidden tracks still extend duration and gaps remain.
- Initial behavioral RED for the full first-pass model suite: **not claimed**. The domain report records an early compile block and later pre-fix behavioral regressions for batch and trim.
- [x] Implement model, validation and apply in focused `src/timeline/` files using committed public names. Pin tests for split at speed 1/2 and 3/2, ripple duration delta, empty-only track removal, atomic failing Batch and populated-fps-change rejection. Trim retains start; compute source-in displacement/speed exactly and reject nonintegral effect-clock deltas or negative resulting offsets (no rounding or clamping).
- [x] Run targeted GREEN plus `cargo test --test domain_tests --test app_state_tests`; preserve legacy tests unchanged. Report exact commands/results and interface readiness.

## Task 2 — A: effects, scalar sampling and edit continuity

**Status:** [x] Implemented and covered by the final gate; effects and timeline regression suites passed (7 and 22 tests). Standalone initial effects RED is not claimed.


**Produces:** contract `Effects::neutral`, scalar accessors, `Scalar::constant/sample`, typed Property/Crop/Keyframe/Hold/Linear.

- [x] Add regression coverage for `effects_tests` asserting neutral fixed-point units, bounds (scale 10000..4000000, whole-pixel position ±16384), at most 256 strictly ordered keys, Hold/Linear endpoints and signed rounding.
- Initial standalone effects-only behavioral RED: **not claimed**; the owner report records green effects coverage alongside model regressions.
- [x] Implement checked sampling/validation; test split preserving original fade clock, fractional trim offset policy, fade-sum bounds and rejection of unsupported nonneutral audio-track picture effects. Do not introduce survey-only gamma/negative offset.
- [x] Rerun `cargo test --test timeline_tests --test effects_tests`; check deterministic equality and unchanged input on failed apply.

## Task 3 — B: schema 2 and compatibility persistence

**Status:** [x] Implemented and covered; final gate passed 13 document and 13 legacy project-I/O tests. A focused missing-source case-alias regression was observed red then green; initial full-suite RED is not claimed.


**Consumes/produces:** `document_io::load(&Path) -> Result<(timeline::Project, Vec<MissingMedia>), DocumentError>`, `save_new(&Path,&Project)`, `rebase(&Project,&Path,&Path)` as frozen.

- [x] Add regression coverage for `document_tests` for a raw schema-1 fixture (NTSC, trimmed clip, Unicode/backslash paths), deterministic migration and byte-for-byte unchanged loaded file; schema-2 tracks/effects/keys/markers/notes round-trip; unknown version rejection before model decode.
- Initial full document-suite behavioral RED: **not claimed**; a later Windows missing-source case-alias regression was observed failing before its fix.
- [x] Implement version-first dispatch through existing `project_io::load` for v1; validate v2 and retain missing-media diagnostics. Share only the authorized minimal private byte-publication helper.
- [x] Add path/rebase tests for descendant escape, symlink escape, UNC/ADS/protocol rejection, missing media and publication-race no-overwrite; assert original destination bytes survive and stages are removed.
- [x] Run `cargo test --test document_tests --test project_io_tests`; report any filesystem/hard-link prerequisites explicitly.

## Task 4 — C: real video/audio/still probing

**Status:** [x] Implemented and covered; final gate passed 13 asset-probe and 19 legacy media tests, with 2 subprocess helpers ignored and no FFmpeg skips. Targeted metadata and cover-art regressions were observed red then green.


**Produces:** `media::probe_asset(&Path,&Toolchain,&CancelToken) -> Result<timeline::Asset,MediaError>`; leaves old probe API intact.

- [x] Add regression coverage for `asset_probe_tests` for real video preserving legacy duration policy, audio-only metadata without fake VideoInfo, exact audio duration grid, restricted still image with five-second 30-grid presentation and invalid stream errors.
- Initial full probe-suite behavioral RED: **not claimed**; targeted metadata and attached-cover-art regressions were observed failing before fixes.
- [x] Implement `timeline_probe.rs` using bounded/cancellable existing process helpers and checked tick/decimal parsing; initial stored path is the absolute input, not a guessed relative base.
- [x] Run `cargo test --test asset_probe_tests --test media_tests -- --nocapture`; report real-media runs separately from skips.

## Task 5 — D: positioned compositing graph and effects

**Status:** [x] Implemented and covered by final render/export/integration tests (13 timeline render, 4 timeline export, 9 legacy render, 9 legacy export, 6 Studio integration passed). Fractional-source regressions were observed red then green; the complete initially planned RED set is not claimed.


**Produces:** private immutable `TimelineRenderPlan`, `compile(&timeline::Project,&Path)`, frozen accessors, `preview`, `video_job`, `audio_job`. See the committed design for the binding render surface and limits.

- [x] Add regression coverage for `timeline_render_tests`: two colored layers with a gap, half-open end/no ghost, track reorder/hidden/mute behavior, audio-only black canvas, silent video, SAR preservation, nonzero AV offset and NTSC sample boundaries.
- Initial full render-suite behavioral RED: **not claimed**; fractional-source continuity regressions were observed failing before the renderer fix.
- [x] Compile one full-duration graph with validated local inputs, black/silence bases, fixed effect order and unnormalized audio mixing. Loop still inputs with a bounded graph; enforce resource caps before spawn.
- [x] Add actual pixel/PCM assertions for opacity, position, scale, rotation, crop, color/grayscale/sepia/blur/sharpen, gain/fades and 1/2–3/2 tempo/split continuity. Test representative Hold/Linear keys; reject unsupported animation pre-spawn instead of accepting a no-op.
- [x] Verify preview and a decoded export frame agree within declared codec tolerance. Verify streamed jobs start at requested project frame and sink unused graph output.
- [x] Run `cargo test --test timeline_render_tests --test render_tests -- --nocapture`; publish supported animation list and any unavailable filters, not an assumed full catalog.

## Task 6 — D: safe configurable export

**Status:** [x] Implemented and covered by 4 timeline-export and 9 legacy-export tests plus real-media integration in the final gate. Standalone initial export RED is not claimed.


**Produces:** frozen `ExportOptions`, `ExportPreset`, `start_export` and `start_export_with_cancel`, returning existing ExportHandle.

- [x] Add regression coverage for `timeline_export_tests`: H264Mp4 default CRF20/192kbps, project profile metadata/frame count, time/profile-based progress, cancellation and destination-created-during-job no-clobber.
- Initial standalone export-suite behavioral RED: **not claimed**.
- [x] Reuse export lifecycle/publication internals without changing legacy API/progress semantics. Validate codec/container/options and actual software capability; HEVC/VP9 either complete real encode/probe tests or return explicit unsupported errors.
- [x] Assert preexisting source/destination bytes survive failures, stderr stays bounded, child/drains finish and stage files disappear. Run `cargo test --test timeline_export_tests --test export_tests -- --nocapture`.

## Task 7 — E: bounded continuous playback and audio

**Status:** [x] Implemented and covered by 11 playback tests and the final integrated gate. A 55-frame compiled-plan playback smoke is reported; physical speaker output and measured A/V latency are not certified. Initial behavioral RED across the suite is not claimed.


**Consumes:** D's plan/job methods. **Produces:** contract `PlaybackStatus/Frame/Snapshot/Handle`, `start(plan,tools,at)`, nonblocking `poll`, cancel and cancel-on-drop.

- [x] Add regression coverage for `playback_tests` for frame ordering/start/end, bounded latest-frame delivery, cancellation/reaping, partial raw-frame failure, no-device explicit video-only fallback and stale-session rejection.
- Initial behavioral RED across the playback suite: **not claimed**; early failures included missing-module compile blocks. A separate immediate-cancellation mutation was observed failing before restoration.
- [x] Implement persistent video/audio decoder supervisors, 2–3-frame mailbox and ~0.5s PCM ring. Use cpal/rtrb; callback performs no allocation/blocking/IO. Negotiate device formats and expose failure/underrun state honestly.
- [x] Test audio-consumption clock and timestamped video selection with a deterministic sink, rapid restart/seek and backpressure cancellation. Make stop/drop nonblocking for UI; worker owns joins and kill/reap.
- [x] Run targeted GREEN plus real generated A/V playback. Record measured A/V behavior and device used; do not claim universal realtime or physical speaker output from unit tests.

## Task 8 — F: canonical Studio lifecycle/history/jobs

**Status:** [x] Implemented and covered by 9 Studio tests and 6 real-media Studio integration tests in the final gate. Initial behavioral RED across the planned Studio suite is not claimed.


**Consumes:** A–E contracts. **Produces:** exact Studio public fields/methods, Selection and bounded JobRecord/JobState bridge summarized in the committed design.

- [x] Add regression coverage for `studio_tests` for edit/undo/redo, 100-entry cap, redo clearing, failed-edit no history, ID nonreuse after undo, clipboard validation, saved-project dirty comparison and import completion history.
- Initial behavioral RED across the Studio suite: **not claimed**.
- [x] Implement Studio command dispatch and bounded IO/latest-only scrub workers. Open v1 via document_io migration; rebase save safely. Save guards duplicate/import; cross-base save clears history/clipboard with status.
- [x] Add deterministic stale-response tests: seek/open/edit/undo invalidates old preview/audio/export; stale save never marks a different document clean. Test one active export and terminal completed/cancelled/failed records retained within 100 jobs.
- [x] Assert playback poll advances from actual returned frames, preserves last good preview if possible, and no joins block UI. Run `cargo test --test studio_tests --test app_state_tests`.

## Task 9 — G: native Rust editor shell and usable timeline

**Status:** [x] Implemented; final gate passed 21 focused UI tests and headless layouts at both target sizes. Native evidence covers populated editing, preview, playback controls, save/open, export, and resizing; it is not exhaustive device or accessibility certification. Relevant geometry and pointer regressions were observed red then green.


**Files:** `src/ui/**` only. **Consumes:** Studio API, not legacy EditorApp. **Produces:** DesktopApp with preserved public new/set_tool_error integration signatures.

- [x] Add regression coverage for egui tests for Studio-backed populated views, focus-aware shortcuts, dirty New/Open/Close cancel/discard/save-failure, disabled busy actions and error visibility; migrate UI tests without weakening legacy app tests.
- Relevant UI regressions were observed failing before their fixes; this does not establish an initial RED for every planned UI behavior.
- [x] Implement compact resizable media/history, fitted real preview/transport, properties/filter/keyframe and jobs panels; modal path fallback; file-manager drops with validated import and dirty JSON-open guard. Expose only supported backend presets/effects/keys.
- [x] Test graphical timeline geometry, gaps, ruler/zoom/snapping, select/move/trim/drop and track flags. One drag commits one Edit; Escape commits none. TextEdit typing must not trigger project Delete/S/Space/Ctrl-Z shortcuts.
- [x] Run headless UI tests at 1280×900 and 1000×760; inspect actual native populated GUI at both sizes after controller integration. Never substitute nonempty shapes or mock screenshots for usability evidence.

## Task 10 — H/controller: integration, fresh gates, review and truthful handoff

**Status:** [x] Controller integrated the bounded expansion and recorded a coherent gate of 240 passing tests, 0 failures, 2 ignored subprocess helper tests, and no FFmpeg runtime skips; fmt/check, strict all-features Clippy and build also exited 0. The initial broad integration scenario is not claimed to have an initial behavioral RED. Native, review, and remaining-scope details are recorded in Final acceptance and handoff below.


**Files:** H `tests/studio_integration.rs` and separately owned README/usage/verification; controller root glue and evidence. This documentation task itself writes only design/plan/parity.

- [x] Controller exports new modules, wires DesktopApp to Studio and adds audio dependencies; preserve old public exports. Inspect git status/worktrees/diff before integration; do not erase concurrent worker changes.
- [x] Add regression coverage for integration test generating video, audio-only and still fixtures under `target/`: import → tracks/gaps/overlap → split/speed/effects/keys → undo/redo → save schema2 → reopen → preview → export → ffprobe. Include v1 migration equivalence and safe publication/cancel failure paths; final passing coverage is recorded below.
- [x] Run `cargo fmt --check`, `cargo test --all-targets -- --nocapture`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo build` with configured MSVC and FFmpeg/ffprobe; capture exit codes/logs and compare legacy suite expectations to baseline. Run doc tests separately if claiming them. No success based solely on an old baseline or a skip-enabled green test exit.
- [x] Launch freshly built native GUI. Interact with a populated two-video-plus-audio project at 1280×900 and 1000×760: import/drop, move/trim/snap, split, filters/keys, focus shortcuts, undo/redo, actual play/pause/seek/audio status, dirty guard, save/reopen and export cancel/success. Preserve screenshots and notes; verify output independently with ffprobe/pixel/audio checks.
- [x] Conduct fresh independent code review focused on public compatibility, bounds/overflow, async lifecycle, callback safety, no-clobber races and usable GUI. Resolve material findings and rerun affected plus integrated gates. Do not delegate from this documentation assignment; controller arranges later review.
- [x] Update parity/usage/verification only from exact fresh evidence: commands, test counts/skips, devices/presets checked and residual limitations. Leave unsupported transitions/full Shotcut features remaining. Inspect only owned diff; no worker commits/staging.

## Final acceptance record and handoff
- **Implementation and automated checks:** [x] the bounded expansion is implemented and the recorded coherent gate passed **240 passed, 0 failed, 2 ignored subprocess helper tests**, with no FFmpeg runtime skips. The two ignored child helpers are invoked by passing parent process tests.
- **Other gates:** [x] the controller reran fmt and fmt/check, strict `cargo clippy --all-targets --all-features -- -D warnings`, and `cargo build` before the local expansion commit; each exited 0. A separate fresh doc-test run exited 0 with zero tests. The documentation-only worker did not independently rerun those product gates.
- **Review:** [x] bounded core, Studio/UI, media, and final handoff reviews report their assigned findings closed or no new findings established within scope. These reviews do not prove absence of all defects.
- **Native GUI:** [x] final-binary evidence records populated editing, an actual filtered preview after waiting for preroll, playback with changing frames, pause/restart, save/open, export and a 1000x760 layout. The H.264 output was independently probed. Filtered seeks can take several seconds; sustained realtime is not promised. Physical speaker audibility, measured A/V synchronization and hardware latency are not certified. A fast-cancel desktop export reported cancelled without a destination or staging file; an earlier export that finished before cancellation is not counted as a cancellation.
- **Remaining product scope:** [x] public feature and verification documentation records the unsupported features and explicit limits. This is not full Shotcut parity and does not claim exhaustive device or realtime qualification.

The implementation and recorded checks are reconciled above. Initial behavioral RED is explicitly not claimed where owner evidence does not establish it; passing results do not retroactively prove a missing RED run. This is a bounded expansion handoff, not a claim that every Shotcut feature is implemented.