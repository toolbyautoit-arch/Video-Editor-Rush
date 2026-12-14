# Rust Shotcut MVP Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a testable Rust desktop video-editor MVP that imports local media, edits a deterministic timeline, previews real FFmpeg-decoded frames, saves/reopens JSON projects, and exports a new MP4 without Qt, QML, MLT, or MLT++.

**Architecture:** Keep a pure Rust domain model at the center and isolate all FFmpeg/ffprobe process work behind typed service boundaries. Eframe/egui renders and dispatches UI commands; worker threads perform probe/preview/export work and return structured events. Persistence is a versioned JSON format with project-relative paths and no-replace publication.

**Tech Stack:** Rust edition 2024; `eframe`/`egui` for the desktop UI; `serde`/`serde_json` for the versioned project format; `thiserror` or equivalent typed errors; `std::process::Command` for ffmpeg/ffprobe; standard channels/threads for non-blocking workers. FFmpeg and ffprobe are discovered through PATH or explicit configuration and are not bundled.

**Spec:** `docs/superpowers/specs/2026-12-05-rust-shotcut-mvp-design.md`

## Reconciliation snapshot — 2026-12-05

See [verification evidence and limitations](../../verification.md). Checked implementation/test steps reflect evidenced current behavior and integrated coverage, not proof that every historical command ran in its planned order. Unsupported initial RED steps remain unchecked as **execution-evidence gaps, not unfinished product work**. The documented initial integration compile failure is not a complete assertion-level RED run.

- Actual commits: Task 1 `55b4039`; Tasks 2–3 combined `5ca73cf`; services precision/path follow-up `5357132`; coherent render/app/UI/root integration and tests `d364e38`. Git history confirms Tasks 4–5 code committed together, not as the originally proposed separate commits. Task 6 integration code is included there; documentation and final verification are recorded separately.
- Structure deviations: UI is `src/ui/mod.rs` plus `src/ui/tests.rs`; preview worker is in `src/app.rs`; runtime fixtures are generated under `target/`, not committed media under `tests/fixtures/`. Existing artifact ignore rules suffice.
- Fresh controller gate: `ALL_GATES_PASSED`, exit 0; fmt check, strict all-target/all-feature Clippy, build, and **106 passed / 0 failed / 2 ignored child helpers**. Helpers run through parent tests; no FFmpeg skip occurred. Documentation reconciliation read logs, not independently rerun product gates.
- Collected whole-branch review's I1/I2 fixes are acceptable in `.agentteam/whole-branch-rereview.md`: shared display-aspect fitting now gives centered 960-pixel content in public preview and actual MP4; pending saves reject Import/duplicate Save with UI disabling and deterministic cleanup/stale-reply coverage. This scoped re-review closes those findings, not an exhaustive second branch audit.
- FFmpeg must support scale `reset_sar`, `force_original_aspect_ratio`, `force_divisible_by` and required encoders/filters. Tested 9.0.1; no exact older minimum/support claim. Saving temporarily disables Import/Save; wait for status before retrying. Repeated pending imports may still redundantly probe before deduplication.
- Prior GUI preview/scrub/split/export evidence remains valid; latest corrected source is rebuilt and automatically verified, without claiming a new post-fix interactive smoke. Controller QA confirmed committed source, build, intended artifact boundaries and unchanged master. Documentation is recorded in the final docs commit; no merge/push is authorized here.

## Global Constraints

- Rust edition 2024; use the existing Cargo package as the starting point.
- eframe/egui is the proposed desktop UI stack; FFmpeg and ffprobe are external executables discovered from configured paths or PATH.
- FFmpeg process arguments are built as typed `Vec<OsString>` values and executed with `std::process::Command`.
- Local input paths must be validated; generated filter arguments may only contain validated typed values.
- Media operations must report stderr and non-zero exits as structured errors.
- Project positions use integer frames; frame rate is a reduced rational `num/den`; clip ranges are half-open `[in, out)`.
- Save/export use staging and no-replace publication semantics so an existing destination is never silently truncated.
- Windows is the first supported target; preview is video frame/scrub only in this milestone; default project profile is 1280×720, 30/1 fps, yuv420p video with AAC stereo 48 kHz audio.
- Project media paths are relative to the project file; missing media is diagnosed and listed, not silently substituted.
- Audio is preserved in export; audio playback in the preview is out of scope for this MVP.
- The repository currently contains only `Cargo.toml` and `src/main.rs`; implementation establishes the module and test structure.

## Review Focus

- Unicode and non-ASCII paths must remain intact through JSON, ffprobe, and FFmpeg process arguments — test in Task 2 and Task 3.
- Non-integer frame rates such as 30000/1001 must not drift at clip boundaries — test in Task 1.
- Missing audio streams and missing media files must produce diagnostics without panics or silent timeline mutation — test in Tasks 1 and 3.
- Existing output paths and cancellation races must never truncate or publish partial output — test in Tasks 2, 4, and 6.
- FFmpeg stderr, malformed JSON, and non-zero exits must be surfaced as typed user-visible errors — test in Tasks 2 and 4.

---

### Task 1: Pure timeline domain and edit semantics

**Files:**
- Modify: `Cargo.toml` (add serde/serde_json and error dependencies needed by domain serialization)
- Modify: `src/main.rs` (declare the library modules without UI wiring yet)
- Create: `src/domain/mod.rs`
- Create: `src/domain/time.rs`
- Create: `src/domain/media.rs`
- Create: `src/domain/project.rs`
- Create: `src/domain/edit.rs`
- Create: `tests/domain_tests.rs`

**Interfaces:**
- Produces `Rate`, `Frame`, `AssetId`, `MediaInfo`, `Clip`, `Track`, `Project`, `Edit`, `apply(project, edit)`, and `validate(project)` for all later tasks.
- `Rate` stores a reduced positive `num/den`; timeline positions are integer frames; clip ranges are half-open `[in, out)`.
- `Project` contains the fixed default profile (1280×720, 30/1 fps, yuv420p, AAC stereo 48 kHz), an asset catalog, and one sequential linked A/V track.

- [ ] **Step 1: Write failing tests** for rational-rate reduction and checked frame arithmetic; append, split at playhead, trim, reorder, and ripple-delete; reject zero-length/out-of-range edits; preserve missing-audio metadata; validate that total duration is frame-exact.
- [ ] **Step 2: Run `cargo test --test domain_tests`** with the direct stable Cargo executable if PATH lacks Cargo; confirm failures are caused by missing domain types/behavior rather than test errors.
- [x] **Step 3: Implement the pure domain modules** with no process, filesystem, UI, or floating-point timeline dependency. Keep edit operations immutable (`&Project -> Project`) and return typed validation errors.
- [x] **Step 4: Run the focused test and then the complete `cargo test` suite**; confirm all domain assertions pass and no existing tests regress.
- [x] **Step 5: Commit** `feat: add deterministic timeline domain` with only Task 1 files staged.

### Task 2: FFmpeg/ffprobe process boundary and media probing

**Files:**
- Create: `src/media/mod.rs`
- Create: `src/media/process.rs`
- Create: `src/media/probe.rs`
- Create: `src/media/error.rs`
- Create: `tests/media_tests.rs`

**Interfaces:**
- Consumes `MediaInfo`/asset types from Task 1.
- Produces `Toolchain`, `JobSpec`, `CancelToken`, `probe(path, toolchain) -> Result<MediaInfo>`, and a process runner that accepts an executable plus `Vec<OsString>` arguments (never shell text).
- Probe parses ffprobe JSON into validated stream metadata, including duration, dimensions, rational frame rate, audio presence, and source timestamps.

- [ ] **Step 1: Write failing tests** for argument separation with spaces/Unicode paths, ffprobe JSON parsing, absent audio, malformed JSON, non-zero exit plus captured stderr, missing executables, cancellation, and bounded stderr handling using an injected fake runner.
- [ ] **Step 2: Run `cargo test --test media_tests`** and confirm the expected missing-boundary failures.
- [x] **Step 3: Implement typed process specifications and probe parsing**. Validate local input paths, drain stdout/stderr without deadlock, propagate exit status and stderr, and make cancellation kill and reap child processes.
- [x] **Step 4: Run focused media tests and complete `cargo test`**; additionally run a real `ffprobe` metadata smoke test when the discovered executable is available, otherwise verify the structured “tool unavailable” error.
- [x] **Step 5: Commit** `feat: add safe ffmpeg process and probe boundary`.

### Task 3: Versioned JSON project persistence

**Files:**
- Create: `src/project_io/mod.rs`
- Create: `src/project_io/schema.rs`
- Create: `src/project_io/paths.rs`
- Create: `src/project_io/atomic.rs`
- Create: `tests/project_io_tests.rs`

**Interfaces:**
- Consumes `Project`, `AssetCatalog`, and validation from Task 1.
- Produces `load(path) -> Result<Project>`, `save_new(path, &Project) -> Result<()>`, missing-media diagnostics, schema versioning/migration hooks, and project-relative path resolution.
- Save writes a private staging file, flushes it, and publishes only to a non-existing destination; `save_new` rejects an existing path rather than truncating it.

- [ ] **Step 1: Write failing tests** for JSON round trips, schema version rejection/migration, project-relative paths, Unicode filenames, moved projects with missing-media diagnostics, invalid clip data, and existing destination protection.
- [ ] **Step 2: Run `cargo test --test project_io_tests`** and confirm failures occur before persistence implementation.
- [x] **Step 3: Implement serde schema and path handling**. Keep IDs stable through round trips, normalize only validated relative paths, reject traversal/absolute paths for stored asset references, and clean staging artifacts on failure.
- [x] **Step 4: Run focused and complete `cargo test`**, including Windows path fixtures available on the target host.
- [x] **Step 5: Commit** `feat: add versioned project persistence`.

### Task 4: Render plan, frame preview, and FFmpeg export orchestration

**Files:**
- Create: `src/render/mod.rs`
- Create: `src/render/plan.rs`
- Create: `src/render/filtergraph.rs`
- Create: `src/render/preview.rs`
- Create: `src/render/export.rs`
- Create: `tests/render_tests.rs`

**Interfaces:**
- Consumes validated `Project`/assets from Task 1 and `JobSpec`/process boundary from Task 2.
- Produces `compile(project, assets) -> Result<RenderPlan>`, `RenderPlan::preview_job(frame) -> Result<JobSpec>`, `RenderPlan::export_job(output) -> Result<JobSpec>`, preview generation events, and `ExportHandle` with progress/cancellation.
- Preview and export share one timeline-to-filtergraph mapping and the fixed 1280×720@30/yuv420p/AAC stereo 48 kHz profile.

- [ ] **Step 1: Write failing tests** for exact source-to-project frame mapping at 30000/1001, half-open clip boundaries, trimming/splitting, filtergraph argument construction, no shell metacharacter interpolation, export defaults, progress parsing, cancellation, and existing output refusal.
- [ ] **Step 2: Run `cargo test --test render_tests`** and confirm the expected unimplemented failures.
- [x] **Step 3: Implement render compilation and process jobs**. Keep filter values typed, use safe temporary staging and no-replace publication, reject missing assets before spawning, parse progress defensively, and expose stale preview generations for UI rejection.
- [x] **Step 4: Run focused and complete `cargo test`**; when FFmpeg is available, generate a small fixture and run a real preview/export smoke test, otherwise retain a deterministic skip with a clear diagnostic.
- [x] **Step 5: Commit** `feat: add ffmpeg render preview and export plans`.

### Task 5: Eframe/egui desktop editor shell

**Files:**
- Modify: `Cargo.toml` (add eframe/egui and UI support dependencies)
- Modify: `src/main.rs` (toolchain discovery, app startup, and error exit)
- Create: `src/app.rs`
- Create: `src/ui/mod.rs`
- Create: `src/ui/media_bin.rs`
- Create: `src/ui/preview.rs`
- Create: `src/ui/timeline.rs`
- Create: `src/ui/transport.rs`
- Create: `tests/app_state_tests.rs`

**Interfaces:**
- Consumes the domain, media, persistence, and render APIs from Tasks 1–4.
- Produces a non-blocking editor state machine: import files, append/select/split/trim/reorder/ripple-delete, frame-step/scrub, save/open, start/cancel export, and visible structured errors/progress.
- UI code may dispatch commands and consume worker events but must not build FFmpeg arguments or perform blocking filesystem/process work on the UI thread.

- [ ] **Step 1: Write failing app-state tests** for command dispatch, selection/playhead updates, stale preview generation rejection, missing-media display state, and error/progress transitions.
- [ ] **Step 2: Run `cargo test --test app_state_tests`** and confirm the state machine is absent/incomplete.
- [x] **Step 3: Implement the eframe app and panels**. Use worker threads/channels for probe, preview, and export; render an actual RGBA preview frame when available; keep audio playback explicitly out of this milestone.
- [x] **Step 4: Run focused and complete `cargo test`; run `cargo check`/`cargo build` with the discovered absolute Cargo path**. Launch the app in a Windows desktop smoke check when the environment permits and verify startup/tool-unavailable errors are readable.
- [x] **Step 5: Commit** `feat: add rust editor desktop shell`.

### Task 6: End-to-end fixtures, documentation, and release verification

**Files:**
- Create: `tests/fixtures/` (small generated media metadata/project fixtures only)
- Create: `tests/integration_smoke.rs`
- Create: `docs/usage.md`
- Modify: `README.md`
- Modify: `.gitignore` (ignore build and staging artifacts only)

**Interfaces:**
- Consumes the complete application from Tasks 1–5.
- Produces a documented Windows-first workflow and a repeatable integration check that imports, edits, saves/reopens, previews, and exports when FFmpeg is installed.

- [ ] **Step 1: Write failing integration assertions** for a generated short fixture, project round trip, real preview frame, MP4 export, cancellation cleanup, and no-overwrite behavior; mark only genuinely tool-dependent cases as explicit skips.
- [x] **Step 2: Implement fixture generation and usage documentation** without committing large binaries or copying external repositories.
- [x] **Step 3: Run the integration tests using FFmpeg/ffprobe paths supplied via environment/configuration**; record tool-dependent skips explicitly rather than silently passing.
- [x] **Step 4: Run the full verification set**: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` where supported, `cargo test --all-targets`, `cargo build`, and the FFmpeg smoke test. Read exit codes and summarize any environment-only skips.
- [x] **Step 5: Commit** integration code in `d364e38` and usage/verification documentation in the final docs commit (grouped rather than the originally proposed `test: add end-to-end editor verification and usage docs`).

## Verification and handoff

After all tasks, inspect `git status --short`, `git diff --check`, and the commit range. Confirm no Qt/QML/MLT dependency was introduced, no binaries or generated `target/` contents are tracked, and the README accurately states MVP limitations. Perform one fresh whole-branch code review before claiming completion. The full Shotcut feature set remains future work and must be reported as such.
### Outstanding controller finalization gates

- [x] Collect the whole-branch review and acceptable I1/I2 fix re-review; retain the recorded evidence limits.
- [x] Inspect final product/documentation diff and commit range, run final whitespace/artifact checks, and confirm no Qt/QML/MLT dependency or generated binaries are staged.
- [x] Record remaining documentation in its own commit, verify final status, and confirm master unchanged.
- [x] Prepare final handoff with verified scope and limitations; no merge or push is authorized here.
