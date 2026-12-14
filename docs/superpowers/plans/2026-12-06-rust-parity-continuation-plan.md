# Rust Parity Continuation Implementation Plan

> For workers: test-driven development, disjoint parallel ownership, focused review then controller whole gate. No worker delegates, stages, commits, resets files or formats sibling code.

Goal: continue the actual conversion with explicit transitions, editable/burned subtitles, waveform/scopes and an upstream-derived durable conversion ledger. This wave is not completion of Shotcut parity.
Architecture: additive canonical Rust domain/Studio/egui, shared FFmpeg graph, isolated bounded analysis workers. Tech: Rust2024, serde/thiserror/std, eframe0.33.3, existing external FFmpeg9.0.1.
Spec: [continuation design](../specs/2026-12-06-rust-parity-continuation-design.md).

## Global constraints
- Existing literal Clip/Track/Effects/Asset/Selection/Toolchain/JobSpec interfaces unchanged; only additive Project fields and enums. Schema2 empty defaults.
- Original source phase/sample/effect-clock/path/no-replace/process cancellation rules retained. No shell/filter injection or silent unsupported behavior.
- Exact API and values in spec; worker reports actual RED/GREEN and owned paths/commands, no asserted broad qualification.
- Canonical worktree D:/Project/rust/Shotcut/.worktrees/rust-mvp branch rewrite/rust-mvp base91806d4. No merge/push/worktree removal.

## Review focus
- Adjacent transitions and fractional-rate audio: no triple overlap, exact absolute sample windows, reversible suffix shifts.
- Translucent/transformed crossfade over a lower layer: premultiplied color, no opaque-green leak.
- Plain hostile Unicode subtitle text and resource paths: no graph/expansion injection; clones/processes keep files alive.
- Replacement document while subtitle/analysis jobs active: late replies cannot mutate or relabel newer content; UI/drop nonblocking. Sidecar export captures a coherent immutable snapshot to a NEW file; stale/New/Open/Drop cancellation is best-effort. The final freshness-check/hard-link race is accepted/documented, not eliminated; do not claim strict fresh-at-link.
- Raw render JobSpec callers retain the originating plan/clone through child reap. Immutable graphs are shared by `(start,video,one)`, capped at 64 variants/16 MiB per plan with no eviction; compile a fresh plan at either cap.
- Playback scopes retain measured accepted-image results with their own epoch/image revision, not current-request labels; poll before replacement and accept only desired-sample/current-epoch replies. Paused scopes require exact current-image data; hide/New/Open clears work/results. Decode entities exactly once and reject unsupported ASS-like overrides after decoding too.
- Long PCM/large RGBA/import: independent actual byte/count limits, no read-to-end whole audio, no silent truncate.

## Task 1 — Domain and persistence [parallel foundation]
Files src/timeline/**; new tests/timeline_transition_tests.rs,subtitle_domain_tests.rs,subtitle_document_tests.rs.
- [x] Add tested transitions touching pair A[0,30),B[30,60),C[65,95),D10 -> B[20,50),C[55,85), remove exact equality; resize, chain, locks, orphan/triple overlap, invalid edits rollback.
- [x] Add cue/track typed style/edit API tests, exact duration/hidden/lock/split/id/text limits; old JSON defaults and new content roundtrip; populated fps guard.
- [x] Implement spec types and atomic validation/edit methods; run owned tests plus old domain/document suite. Do not edit root module exports.
Deliver: frozen types/edits per spec.

## Task 2 — Subtitle codec [parallel foundation]
Files src/subtitle_io.rs,tests/subtitle_io_tests.rs only. Consume frozen cue/style API, do not edit domain/lib.
- [ ] RED tests strict UTF8/BOM/CRLF/multiline, checked SRT/VTT timestamps/settings/tags/entities, limits/errors, NTSC ceil/tinycue warning, export style loss/timing tolerance.
- [x] Implement pure parse/to_timeline/encode API per spec. Run exact test target after controller exports module; record if initial compile-only RED vs behavioral RED.

## Task 3 — Analysis waveform backend [parallel foundation]
Files src/analysis/{mod,process,waveform,worker}.rs; tests/analysis_waveform_tests.rs,analysis_worker_tests.rs,analysis_real_media.rs.
- [ ] RED reducer fragmented/trailing/nonfinite/impulse/compaction/count/rms/cancel tests, direct args/path rejection, child deadline/kill/reap/backpressure/stale worker.
- [x] Implement bounded streaming48k stereo extraction with min/max/rms bins, source identity before/after, single latest/bounded worker and nonblocking Drop. No whole PCM via media::run.
- [x] Generated Unicode stereo WAV extraction/freshness, symlink-swap and no-audio checks passed.
- [ ] Additional linked nondefault stream-index/delay coverage is not certified by supplied evidence; retain as a qualification gap.
Deliver exact API brief for AnalysisUi; parent module declares pub mod scopes for scopes owner.

## Task 4 — Display scopes backend [parallel foundation]
Files src/analysis/scopes.rs; tests/analysis_scope_tests.rs. Own no parent mod.
- [ ] RED tiny RGB known histogram/mass/x geometry, invalid layout/4096sample cap/cancel, latest stamp replacement tests.
- [x] Implement RgbaSample bounded copy, FrameStamp, ScopeData, compute and latest-only ScopeHandle per analysis design. Separate error/result API from waveform owner's module if needed; publish API report immediately.
- [x] Public canonical real-preview test colors/gap/effects -> expected sample distributions; no second process for analysis.

## Task 5 — Shared transition+text renderer [starts after domain types available]
Files src/render/timeline/** only and tests/transition_render_tests.rs,subtitle_render_tests.rs.
- [ ] RED opaque red/blue midpoint/no-green leak, ordering, alpha, endpoints/gaps/transforms, PCM coherent level/missingaudio/NTSC/existing gain/seek suffix.
- [x] Implement transition segments premultiplied-alpha and exact per-sample gains without changing phase code/no-transition path.
- [ ] RED caption-only exact timing pixels, multiline/hostiletext/Unicode/path resource/clone/cancel cleanup/audiojob, preview rawstream equivalence and export probe tests.
- [x] Implement typed drawtext owned immutable resources+graphfile lifetimes; no injected strings/path or silent skips.

## Task 6 — Studio controls and asynchronous subtitle I/O [after frozen domain/codec]
Files src/studio/**; tests/studio_extras_tests.rs.
- [ ] RED selection/history/dirty transitions/captions, new/open clearing extras, ID nonreuse and analysis_epoch getter.
- [x] Implement API ExtraSelection/select_transition/selected_transition/select_subtitle/selected_subtitle/add_crossfade/set_crossfade_duration/remove_crossfade/add_subtitle_track/add_subtitle/update_subtitle; existing media select clears extras.
- [ ] RED worker subtitle import single undo/stale generation/revision/target rejects; export coherent captured snapshots with deterministic final-check/link race and late-reply tests; save guards, <=4MiB local file policy/no replace/source alias safety.
- [x] Implement Work/Done and APIs, run existing Studio tests unchanged. Export consumes immutable snapshot and no media dependencies beyond safety checks.

## Task 7 — GUI extras [after Studio API brief]
Files existing src/ui/** shared files plus new transition/subtitles UI/tests; excludes src/ui/analysis.rs.
- [ ] RED real pointer keyboard tests seam vs body/caption rows, one-apply undo, incident controls disabled, multiline focus suppresses clip shortcuts.
- [x] Implement real timeline seam/caption rows/selection, inspector styles/timing/text+Apply, import/export sidecar dialogs and menu. Keep existing gesture regression behavior when extras absent.
- [x] UI integration declarations/AnalysisUi field/sync/show/View menu using Task8 API; no fake controls/data. Existing Help wording updated honestly.

## Task 8 — Analysis presentation [after Task3/4 API brief]
Only new src/ui/analysis.rs + its inline tests. No existing UI file edits.
- [ ] RED headless actual data panels/empty/pending/errors/cancel/stale epochs/hidden work; real samples only.
- [x] Implement AnalysisUi::new(tools:Option<Toolchain>), public(super) visible bool, sync(&Studio), show(ctx); selected source waveform/histogram/luma/RGB tabs, correct labels/scoped normalization. Provide integration instructions to GUI owner. No Project mutations.

## Task 9 — Durable upstream ledger and fresh acceptance [parallel docs after inventory; final verification sequential]
Files docs/shotcut-conversion-status.md and docs/feature-parity.md/usage.md/parity-wave-verification.md/README; historical verification.md is not current evidence; copy no upstream product source/assets.
- [x] Record pinned upstream5364ad6b3cd083024ea21b6faa477feeeda2875d, source-derived families/filter/action inventory and individual missing statuses, provenance/license release gaps and full-parity finish rule.
- [x] Scoped domain/codec/renderer/Studio+GUI/analysis reviews and repairs; cross-feature integration/current automated tests. Sidecar race is accepted residual risk, not eliminated.
- [x] Parent post-P2 whole gate exit 0: fmt/fmt-check; 30 targets, 361 passed, 0 failed, 5 intentional subprocess-helper ignores, no runtime skips; strict all-target/all-feature Clippy/build. Extra check-all-targets and doc-tests (0 tests) exit 0.
- [x] Earlier `abf160...` binary: broad normal/minimum-size native workflows/export; independent and parent-rerun media audit 90/90, 21 children exit 0, seven hashes unchanged.
- [x] Final313cf native unchanged defaults/SRT/VTT/save/export, actual reopen/Vietnamese render; semantic equality with empty transitions omitted; new export-final.mp4 76,620 bytes. P2 independently CLOSED (2 targeted / 26 overlapping passes; final hashes matched). NEW fast cancel terminal #10 Cancelled/0%/“Export cancelled”, absent output/no processes/resources/stages; preceding completed attempt excluded.
- [x] Final313cf independent decoded audit143/143,34clean children; boundedresume13/13,3children; parent fullauditrerunexit0. Whole60RGBframes/96000nativePCMsamples per channel exact old/final; fresh semantic/defaultsidecar checks passed. Fresh postnativegate361/0/5/30targets/doc-tests0exit0. No staging/commit claimed.

## Current evidence reconciliation (not final acceptance)
Current parent gate: 361 passing tests. Final binary SHA-256 `313cf07bdf39c1b69a254e1ee1255ba6a24f3e4a9bb28d19f55e14217e2678a6`; 98 source fingerprints stored; rustc/Cargo 1.99.1 and FFmpeg/ffprobe 9.0.1 Gyan full Windows. Broad native/media evidence is tied to `abf160fbaefad376374dbaf06f708b39b65490a13dd82dbe73936a82188bfa26`, not final binary. Earlier cancel observed only Cancelling, absent output/no process; terminal Cancelled not observed in that run. Final313cf separately reached terminal Cancelled at a NEW fast-cancel destination; delayed first attempt completed and is excluded. Final GUI/P2 scopes closed; parent binary/final98 unchanged/diffcheck0. Final independent audit143/143 plus13/13boundedresume and parent fullauditrerunexit0/postnativegate/doc-tests0 close [verification](../../parity-wave-verification.md). Bounded entire continuation accepted; no final evidence slot pending. Full conversion NOT COMPLETE.

Checked implementation/test boxes reflect observed source/tests and supplied gate, not independently rerun historical RED steps. Unchecked RED bullets remain unverified process provenance, not implied implementation failure. Caption dragging and broad platform/HDR/font/acoustic/A-V-sync/license/package qualification remain open. Scope is the entire continuation, not full conversion.

## Completion meaning
These tasks complete a verified next wave; the user's entire repository-conversion objective remains open until the pinned workflow/filter/platform matrix is actually implemented/qualified. Never mark a future workflow as complete because this suite is green.
