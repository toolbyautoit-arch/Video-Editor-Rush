# Rust Shotcut MVP Design

**Date:** 2026-12-05
**Status:** Approved by requester

## Intent

Create the first working slice of a Shotcut-like desktop video editor rewritten in Rust. The application code, editor state, persistence, and UI are Rust-owned. FFmpeg/ffprobe are the only media backend and are invoked as child processes; Qt, QML, MLT, and MLT++ are not used.

The first milestone is intentionally a vertical slice that can import real local media, edit a deterministic timeline, preview the resulting sequence, persist it, and export it. It is not a claim of feature parity with the mature Shotcut application.

## Goals

- Build a Windows-first Rust desktop application with an egui/eframe UI.
- Import local media and display metadata obtained from ffprobe.
- Maintain a versioned project with a media bin and one sequential video track with linked audio.
- Support append, select, trim, split-at-playhead, reorder, and ripple-delete operations.
- Preview edited media using FFmpeg-generated RGBA frames with generation-aware cancellation/stale-result rejection.
- Save and reopen projects as versioned JSON without silently changing timeline semantics.
- Export a complete sequence through FFmpeg to a new MP4 with progress and cancellation.
- Keep frame/timestamp semantics deterministic using integer frames and rational frame rates.
- Add unit tests for domain edits, JSON round trips, command construction, and output-protection behavior.

## Non-goals for this milestone

- Compatibility with Shotcut/MLT project files.
- Reimplementation of MLT, a new codec engine, or an FFmpeg Rust binding layer.
- Overlapping compositing tracks, transitions, effects/filter/keyframe UI, scopes, HDR/color management, capture devices, subtitle editing, advanced audio mixing, hardware-acceleration controls, or plugin ecosystems.
- A full reproduction of Shotcut's existing visual layout.

## Anti-goals

- Do not shell out through a command string or interpolate untrusted paths into a shell.
- Do not overwrite source media or an existing output path by default.
- Do not use floating-point seconds as the source of truth for edit boundaries.
- Do not block the UI thread on probe, preview, or export work.
- Do not present placeholder frames as a completed media workflow.

## Constraints

- Rust edition 2024; use the existing Cargo package as the starting point.
- eframe/egui is the proposed desktop UI stack; FFmpeg and ffprobe are external executables discovered from configured paths or PATH.
- The Windows desktop application discovers external FFmpeg/ffprobe via PATH or explicit configuration; executables are not bundled in the MVP.
- The default profile is 1280×720 at 30/1 fps with yuv420p video and AAC stereo 48 kHz audio; timeline preview is video-frame/scrub only, and export preserves audio without playing it in the preview.
- Saved projects store paths relative to the project file; missing media produces an explicit diagnostic and is not silently substituted.
- FFmpeg process arguments are built as typed `Vec<OsString>` values and executed with `std::process::Command`.
- Local input paths must be validated; generated filter arguments may only contain validated typed values.
- Media operations must report stderr and non-zero exits as structured errors.
- Project positions use integer frames; frame rate is a reduced rational `num/den`; clip ranges are half-open `[in, out)`.
- Save/export use staging and no-replace publication semantics so an existing destination is never silently truncated.
- The repository currently contains only `Cargo.toml` and `src/main.rs`; the implementation must establish the module and test structure.

## Approaches considered

### 1. Keep Qt/MLT and expose them through Rust bindings

This would preserve the most Shotcut behavior, but it violates the requested removal of Qt/MLT and requires a large unsafe FFI surface plus native build dependencies. Rejected.

### 2. Rust application with FFmpeg/ffprobe process backend (selected)

Rust owns the domain model, editing operations, persistence, UI, process lifecycle, preview scheduling, and export orchestration. FFmpeg remains responsible for media decoding/encoding. This provides a useful runnable product early, keeps the native boundary small, and permits incremental replacement of Shotcut features. Selected because it matches the request while retaining real media functionality.

### 3. Fully native Rust media engine

This would avoid external media executables but requires reimplementing or replacing decoding, encoding, synchronization, and container behavior. It is substantially larger than the requested application rewrite and would delay every user-visible feature. Rejected for this milestone.

## Architecture

- `src/domain/`: pure Rust identifiers, rational frame rates, media assets, clips, projects, validation, and undoable edit operations.
- `src/media/`: ffprobe JSON parsing, executable discovery, process specifications, bounded stderr/error handling, and cancellation primitives.
- `src/render/`: one source of truth for converting a validated project into preview/export render plans and FFmpeg filter arguments.
- `src/playback/`: asynchronous preview requests, generation IDs, bounded frame delivery, and UI-facing playback events. Audio playback may initially be represented by the export/preview contract if platform output cannot be integrated in the first slice.
- `src/project_io/`: versioned JSON schema, migrations, missing-media diagnostics, atomic save/load, and no-replace output publication.
- `src/ui/`: eframe application shell, media bin, preview surface, transport controls, timeline, and export status. UI dispatches typed commands and never constructs FFmpeg arguments.
- `src/main.rs`: executable setup and dependency wiring only.

The domain boundary is frozen before feature work. A future implementation should preserve these contracts:

```text
probe(path: &Path) -> Result<MediaInfo>
apply(project: &Project, edit: Edit) -> Result<Project>
validate(project: &Project) -> Result<()>
compile(project: &Project, assets: &AssetCatalog) -> Result<RenderPlan>
load(path: &Path) -> Result<Project>
save_new(path: &Path, project: &Project) -> Result<()>
start_export(plan: Arc<RenderPlan>, destination: &Path) -> Result<ExportHandle>
```

The exact Rust module signatures may add typed configuration/error parameters, but must preserve the invariants and responsibilities above.

## User workflow and acceptance

1. Launch the Rust editor.
2. Import one or more local video files; metadata appears in the media bin.
3. Append media to the sequential track, select a clip, split/trim/reorder/ripple-delete, and scrub the playhead.
4. Preview at least one real decoded frame from the edited sequence.
5. Save to a new JSON project path, close/reopen, and observe equivalent media/timeline state.
6. Export to a new MP4 path, observe progress, and verify FFmpeg completed successfully.
7. Attempting to overwrite an existing source or destination is rejected with a user-visible error.

Automated tests must cover deterministic frame arithmetic (including non-integer rates such as 30000/1001), half-open clip ranges, invalid edits, JSON round trips, Unicode paths, FFmpeg argument separation, cancellation/error propagation, and existing-output protection. An integration smoke test may be skipped when FFmpeg is unavailable, but the application must report the missing executable clearly.

## Later milestones

After this vertical slice, add multiple tracks/compositing, transitions, filters and keyframes, richer audio, subtitles, scopes, capture, hardware acceleration, and any compatibility importer as separate designs and plans. Each milestone must retain the no-shell, no-silent-overwrite, rational-timebase, and non-blocking-UI invariants.
