# Editor usability and export design

Date: 2026-12-12. Requirements: `.agentteam/editor-upgrade/acceptance.md`.
Status: implementation choices delegated by user; this is not a claim of human approval of the document.
Scope: playback follow, explicit profile matching, typed export controls and rendered master; not full Shotcut conversion.

## Approaches and choices
- Continuous centering moves the view constantly and fights inspection; choose default-on margin/edge paging to keep playback visible without continual motion.
- Extending legacy `ExportOptions` risks breaking callers; choose new typed settings alongside unchanged legacy CPU APIs.
- GPU processing of the entire graph changes compositor compatibility; choose encode-only GPU acceleration using shared project composition/profile.
- Source-identical output is not possible after edits/composition or lossy encoding. A rendered master preserves rendered output, not original metadata, HDR/10-bit or pre-edit pixels.

## Follow contract
- Follow pages near viewport margins; manual viewport inspection and native gesture capture take priority.
- Follow off disables automatic paging; one-shot Center uses F; seek remains paused.
- Clamp offsets. Viewport-only operations never change document/history, playhead or vertical scroll.

## Profile contract
- Match an explicitly selected reference, never an implicit first/largest source; preserve rational FPS.
- Catalog-only FPS matching requires no clips, captions, markers, transitions or source-ranges.
- Edited timelines may match geometry through undoable edits, never silently reinterpret time.

## Export and capability contracts
- Preserve `ExportOptions` and public export functions; introduce validated typed settings APIs.
- CPU default; explicit NVENC/QSV/AMF selection with H264/HEVC combinations validated independently; reject unsupported tuples.
- High UI default: quantizer18/audio320 kb/s; Standard CPU20/HW23; visually lossless14 is not mathematical losslessness.
- Selected hardware failure is an error, never a silent CPU retry.
- Async runtime initialization probes run off UI thread, with bounded deadlines, cancellation and child kill/reap; compiled encoder names alone cannot enable hardware.
- Rendered master: Matroska/FFV1/BGRA plus PCM f32; verify decoded frames/samples against shared RGBA/audio graph, including layout conversion.
- Preserve new-only atomic publication, progress/cancel, resource lifetime and child cleanup for every export.

## Ownership and integration interfaces
- 14: `ui/timeline.rs`, `ui/geometry.rs`, dedicated tests; Follow/Center interaction.
- 15: `timeline/mod.rs`, `edit.rs`, `profile_match.rs`, profile tests; selected-reference matching/guards.
- 16: `render/timeline/mod.rs`, `export.rs`, `settings.rs`, configured export tests; settings/validation/argv/master and capability-module registration.
- 17: new `render/timeline/capabilities.rs`; runtime usability results consumed by Studio/UI.
- 18: `studio/mod.rs`, `workers.rs`, configured-export tests; settings/probe worker plumbing, no UI.
- 19: other UI files, excluding timeline/geometry; export draft and seek routing consume renderer/probe/Studio contracts.
- 13: baseline safety (`subtitle_io`, `project_io/atomic`, focused tests); complete per parent update.
- Exact new signatures stay with owners; consumers coordinate interfaces without editing another owner's files.

## Evidence and limits
- Persistent-context follow tests; rational-FPS/profile guards; settings/encoder argv; unusable-GPU, deadline/cancel and no-fallback tests.
- Real CPU, rendered-master frame/sample oracle, and actual NVENC H264/HEVC exports on observed RTX2060 SUPER; record codec/resolution/FPS/integrity.
- Parent runs fmt/check/strict Clippy/all-target tests/doc/release and focused release smoke, obtains independent review and fixes serious findings.
- Baseline correction supplied by parent: agent13 fixed test-fixture timestamp collision, NOT an actual subtitle-writer bug; `.agentteam/editor-upgrade/baseline-safety/report.md`.
- Do not claim historic685 as current baseline or promise broad quality/performance gains.
- Preserve dirty edits, baseline evidence and existing GUI PID14016; no commits/merges/installs.
