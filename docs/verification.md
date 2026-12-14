# Rust Editor Verification

> **Historical expansion record below; not current certification.** The December 7 [chapter-text contract and verification](chapter-text-verification.md) is the current bounded wave: actual parent pre-GUI, post-GUI and post-source-commit six-gate runs each recorded 51 targets / 641 passed / 0 failed / 5 intentional helper ignores, no runtime SKIP and zero doc-tests. These are separate overlapping runs, not summed. Native observations, exact output hashes, retained failures, external-pin trust boundaries and P3 limits are separated there. Historical metrics remain unchanged; no YouTube acceptance is claimed. Local export is not YouTube saved-description/player acceptance. The historical metrics and scope below are preserved unchanged.

**Date:** December 6, 2026. **Scope:** bounded Rust/FFmpeg editor expansion; not full Shotcut parity. The tested worktree is `D:/Project/rust/Shotcut/.worktrees/rust-mvp`, branch `rewrite/rust-mvp`. The recorded gate ran against an uncommitted worktree at base HEAD `c1c68df`; that commit alone does not identify the expanded source tree.

## Automated gate

The controller reran formatting, all-target tests, strict all-target/all-feature Clippy and a build on the staged product source before the local expansion commit. The gate exited 0 with `ALL_GATES_PASSED`; a separate fresh doc-test invocation exited 0 with zero tests. The counts below are from that coherent controller run, not an independent rerun by the documentation-only worker.

| Check | Recorded result |
| --- | --- |
| `cargo fmt` and `cargo fmt --check` | Exit 0 |
| `cargo test --all-targets -- --nocapture` | **240 passed, 0 failed, 2 ignored subprocess helper entries; no FFmpeg runtime skips** |
| `cargo clippy --all-targets --all-features -- -D warnings` | Exit 0 |
| `cargo build` | Exit 0 |
| `cargo test --doc` | Exit 0; zero doctests |

Breakdown: library **54**; binary **0**; app state **10**; asset probe **13**; document **13**; legacy domain **27**; effects **7**; legacy export **9**; legacy integration smoke **1**; legacy media **19 passed + 2 ignored**; playback **11**; legacy project I/O **13**; legacy render **9**; Studio integration **6**; Studio **9**; timeline export **4**; timeline render **13**; timeline **22**. The two ignored process-child entry points are invoked by passing parent tests; they are not omitted user-feature tests.

## Implementation and focused regression coverage

The desktop routes UI commands through `src/ui/`, `src/studio/`, and the canonical `src/timeline/` model. Persistence, asset probing, shared timeline rendering, and playback are implemented in `src/document_io.rs`, `src/media/timeline_probe.rs`, `src/render/timeline/`, and `src/playback/`. Legacy `domain`, `app`, `project_io`, and render APIs remain compatibility surfaces; the expanded GUI uses one canonical document model rather than a shadow legacy project.

Relevant integration/regression targets are `tests/timeline_tests.rs`, `tests/effects_tests.rs`, `tests/document_tests.rs`, `tests/asset_probe_tests.rs`, `tests/timeline_render_tests.rs`, `tests/timeline_export_tests.rs`, `tests/playback_tests.rs`, `tests/studio_tests.rs`, and `tests/studio_integration.rs`. The final gate includes real-media tests and no FFmpeg runtime skips.

`tests/studio_integration.rs` generates short video, audio-only and PNG fixtures under `target/`, then exercises public probing and editing workflows: layered preview, gaps, opacity/position, speed, audio PCM, silence/gain/fades, still-image looping, schema-1 migration without rewriting the original, schema-2 save/reopen, Studio history, H.264/AAC export and metadata. Six integration tests passed in the recorded gate. Timeline export tests also encoded and probed H.264/AAC MP4, HEVC/AAC MP4 and VP9/Opus WebM on the configured FFmpeg build. These tests do not establish universal codec, project-combination or performance coverage.

Targeted tests cover schema validation and no-clobber save/export, audio-only versus attached-cover-art classification, source phase across fractional-speed splits, exact effect timing, keyframe rendering, edit/undo/import lifecycle, playback cancellation and bounded queues, and GUI pointer-driven move/trim/drop interactions. Independent code reviews closed the eight originally reported Important findings; that bounded review evidence does not prove absence of all defects.

## Native GUI observations

The final native QA used the freshly built Windows application with a populated project. Observed actions included frame-0 preview after allowing filtered preroll to complete, playback/pause/restart with changing frames, project edits and save/reopen, and resizing to a 1000×760 client area. The final H.264 export completed; its media metadata was independently checked as 1280×720, 30/1 fps, 177 video frames, AAC stereo at 48 kHz, and 5.9 seconds. A fast-cancel export reported cancellation and left no destination or staging file. An earlier live export finished before its cancel request and is not counted as a successful cancellation.

These bounded desktop observations are not exhaustive platform/accessibility qualification. Physical speaker audibility, measured A/V synchronization and hardware latency, long-duration resource bounds, device-loss behavior, and sustained high-resolution realtime playback are not certified. Filtered seeks may require preroll from the graph start.

## Environment, semantics and limits

Recorded environment: Windows 11 Pro 10.0.26100, stable `x86_64-pc-windows-msvc`, rustc/cargo 1.99.1, Visual Studio C++ tools/Windows SDK, and external FFmpeg/ffprobe 9.0.1. This does not establish an exact minimum FFmpeg version, compatibility with older builds, hardware encoding, Linux/macOS qualification or broad device support. Missing encoders, filters or tools must be treated as explicit errors/skips, not successful media verification.

Implemented software export presets use `libx264`/AAC MP4, `libx265`/AAC MP4 and `libvpx-vp9`/Opus WebM. Playback audio output requires a supported stereo 48-kHz f32/i16/u16 device format; arbitrary device-rate resampling is not implemented, and unsupported devices use an explicit video-only fallback. Its callback-consumption clock is not a hardware DAC timestamp.

Important bounded behaviors: timeline duration/source arithmetic is checked and rational; same-track overlap is rejected; fractional trim effect-clock deltas and negative resulting offsets are rejected rather than rounded/clamped; speed changes do not automatically retime effects. Renderer limits include 256 clips per plan, 64 keys per scalar, a 1-MB generated graph and transformed geometry up to 8192 pixels. Animated scale combined with any nonneutral rotation is rejected before spawning FFmpeg. Model-valid projects can exceed renderer-supported bounds.

Media paths are descendant-only and Save As/Export do not overwrite existing destinations. Publication relies on staging, sync and no-replace filesystem support. Point-in-time path checks are not a hardened sandbox against hostile concurrent directory replacement. Cross-base Save As can reject media outside the new base.

Same-track transitions, the full Shotcut filter/title/plugin catalog, subtitles, scopes, capture, proxies, HDR/color management, hardware acceleration and Shotcut/MLT project compatibility remain outside this expansion. No full-parity, universal realtime, physical-audio or measured-sync claim is made. For the feature-by-feature ledger, see [feature parity](feature-parity.md) and [usage](usage.md).

## Reproduction commands

With compatible MSVC tools and FFmpeg/ffprobe available, close the running app before rebuilding on Windows:

```powershell
cargo fmt --check
cargo test --all-targets -- --nocapture
cargo test --test studio_integration -- --nocapture --test-threads=1
cargo test --test timeline_render_tests --test timeline_export_tests -- --nocapture
cargo clippy --all-targets --all-features -- -D warnings
cargo build
cargo test --doc
```

Inspect `--nocapture` output: a tool-discovery skip is not a real-media pass. On Windows, a live `target/debug/shotcut.exe` may prevent replacement during a build.

The December 6 MVP baseline at `c1c68df` recorded 106 passed, 0 failed and 2 ignored process-helper entries for its then-current sequential-track/schema-1 scope. That historical result is separate from, and cannot substitute for, the 240-pass expansion gate.

The exact effect units, edit semantics and resource caps are specified in the self-contained [expansion design](superpowers/specs/2026-12-06-rust-editor-expansion-design.md); see the [implementation plan](superpowers/plans/2026-12-06-rust-editor-expansion-plan.md) for bounded task scope.
