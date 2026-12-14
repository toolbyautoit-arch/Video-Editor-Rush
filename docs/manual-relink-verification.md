# Manual selected-source relink verification

**December 7, 2026 — bounded Partial; full Shotcut conversion NOT COMPLETE.** This page records the selected-AssetId reconnect slice, not automatic recovery, search/batch matching, content equivalence or broad platform qualification. [Usage](usage.md#manual-selected-source-reconnect), [feature status](feature-parity.md) and the [pinned full conversion matrix](shotcut-conversion-status.md) remain the public scope. The binding [design](superpowers/specs/2026-12-06-manual-relink-design.md) defines the contract.

## Identity and evidence levels

Worktree base: `35e0bf4353166d16ec239f9b5209db3504c23f8f`, branch `rewrite/rust-mvp`. Parent final debug `target/debug/shotcut.exe` SHA-256: **`3dc3a5a238a8cd365361d4e679e4b0fa7dd5f0cbd4b9165f3c2172a6c10c0a8e`**; independently rehashed during this documentation update. Owner/reviewer/parent observations below are attributed recorded runs, not fresh Cargo or native execution by the documentation worker. Scratch `.agentteam/relink/` artifacts are local evidence, not required public links or portable release artifacts.

1. **Model/path and headless RawInput/widget tests** establish bounded transaction, validation and UI behavior. Private injected replies/seeded pixels are not decoding.
2. **Deterministic native ffprobe stand-ins** run real child processes and cancellation but emit synthetic probe JSON/black preview bytes. They are not decoded-media or native-window proof.
3. **Genuine FFmpeg media regression** probes/decodes actual media and checks direct/public scrub RGBA, without a native window or audio device/export.
4. **Parent-operated native window** establishes only the interactions actually observed below. Content audits do not certify process/native-action provenance; identical JSON hashes alone are not an audit.

The 18 workflow families remain unclosed. Upstream pin `5364ad6b3cd083024ea21b6faa477feeeda2875d` and denominator **3203 files / 1062 src files / 175 metadata records / 418 static action IDs / 18 families** are unchanged. Inventory remains **174 Open / 1 IN PROGRESS; 28 Partial / 147 Missing**, SHA-256 `fea65947d5b3e00553c355c02f2422828429bcae6448ef626bd7013d2ae889f3`. No Cargo files/dependencies, Qt/QML/MLT bridge or inventory changes belong to this slice.

## Local checkpoint

Local feature commit **`f6fcafbd43de55a9339019728e727cf186b8f13a`** (`feat: add guarded manual source relinking`) records exactly **22 paths**, with parent `35e0bf4353166d16ec239f9b5209db3504c23f8f`, on branch `rewrite/rust-mvp` in retained worktree `D:/Project/rust/Shotcut/.worktrees/rust-mvp`. The actual commit, path list and staged-blob evidence were verified read-only. Immediately after that feature commit, tracked/index changes were empty and only local `.agentteam/` evidence was untracked. No merge, push or worktree removal was performed. This is a local feature checkpoint, not a release/full-parity claim or an anticipated hash for this later documentation-only update; older base and historical evidence above remain unchanged.

## Parent post-GUI repeat and current identity

After owned PID 1840 was closed, the parent reran the **entire same gate**, not only a selected test: actual **exit 0**, `post-gui-gate.log` marker `MANUAL_RELINK_ALL_GATES_PASSED`. The `post-gui-{fmt,check,tests,clippy,build,doc}.log` records cover the same commands listed below. Independently parsing the repeated test log yields **39 targets / 476 passed / 0 failed / 5 intentional helper ignores**, **no runtime SKIP**; doc-tests remain 0. This repeats, rather than adds to, the earlier count and does not expand native/media/platform certification.

The final source/Cargo manifest contains **122 fingerprints**, all freshly matched during this documentation relocation; `.agentteam/relink/final-source-fingerprints.json` SHA-256 is **`6451405aca9b185b025da8f1f24f2e7dce7ac8008cd3958399c1d8b9871cfb95`**. Current debug binary remains **13,815,296 bytes**, SHA-256 **`3dc3a5a238a8cd365361d4e679e4b0fa7dd5f0cbd4b9165f3c2172a6c10c0a8e`**, independently rehashed. All **12 protected-input** manifest entries also match. The parent reports main-checkout tracked/index changes **0**, with unrelated main-checkout untracked files preserved; this is workspace hygiene, not additional behavior acceptance.

Parent repeated the corrected auditor against the actual saves: `--require-saves` **exit 0**, `parent-native-content-final.json` reports `native_saves_content_verified`, **13 frozen inputs** and `gui_interaction_verified: false`. The separate memory-only `parent-native-selftest-final.json` reports **45/45**, actual exit 0. This reconfirms the bounded persisted-content closeout below; it does not erase the retained initial separator-expectation failure or establish GUI/process provenance. The documentation worker inspected these artifacts and hashes, but did not rerun Cargo, GUI or the native auditor.

## Current public contracts and implemented boundary

Source-inspected APIs:

```rust
// src/document_io.rs
pub fn replacement_path(base: &Path, candidate: &Path) -> Result<PathBuf>;
pub fn diagnose(project: &timeline::Project, base: &Path) -> Result<Vec<MissingMedia>>;
// Inherent Studio methods in src/studio/relink.rs
pub fn relink(&mut self, asset: AssetId, candidate: PathBuf);
pub fn relinking(&self) -> bool;
```

`MissingMedia { stored_path: PathBuf, resolved_path: PathBuf }` and public `Studio.missing: Vec<PathBuf>` are unchanged. The controller accepts portable relative or local absolute candidate input; the UI deliberately accepts **only exact nonempty local absolute typed paths**. UI input is not trimmed or passed through generated-default normalization. Filesystem checks and probe run off the UI thread. Resolver containment is not, alone, permission to strip Windows verbatim prefixes: the relink worker also rejects sensitive components across the **entire canonical path including base** before probe. Ordinary import semantics are unchanged.

The old source may be present or missing. One global pending request captures ID/full Asset/base/generation/revision/ticket and owns cancellation. Start and reciprocal Save/Export guards are controller-enforced; unavailable tools, unknown ID, queue-full/disconnected and overlapping operations reject without document/history mutation. Any document edit, Undo/Redo, New/Open/Drop cancels pending immediately. Post-submit selection/seek does not retarget the captured ID; stale replies cannot clear newer pending requests.

Strict full modeled Asset equality ignores **only path**: exact rational duration/rate, stream time bases/start PTS, video/audio/still classification, stream indices, geometry/fps and modeled audio codec/rate/channels. Both longer and shorter replacements reject. There is no tolerance, retiming/clamping, hashing or guarantee for unmodeled video codec/color/rotation/unselected streams. Candidate canonical identity/regular-file status/length/required mtime are observed before and after cancellable probe.

Success validates a full Project clone with only the selected Asset path changed, diagnoses all sources (including duplicate missing paths), and commits one history entry. IDs, all referring clips/effects/timing/keyframes/endpoints, rational explicit/implicit source ranges, ordered bins/memberships, notes/profile, selection and playhead are preserved; another ID sharing the old path is untouched. A safe same-canonical-source no-op retains original spelling and does not alter history/dirty/diagnostics. Undo/Redo restore historical missing observations, **not live filesystem truth**, with no GUI filesystem scan. Accepted Save installs rebased observations. Preview clearing and ordinary stale-request identity guards remain; the source monitor is still-only, not source playback/audio audition. Media and original JSON are untouched; persistence requires a **NEW destination**.

## RED/GREEN taxonomy and bounded focused evidence

Do not add these counts: focused sets overlap all-UI/Studio and the full gate; repeated reviewer runs are not additional distinct tests.

| Recorded evidence | Classification and actual bounded result |
| --- | --- |
| `path-api-red-20261207-003744849.log` | API RED, exit 101: 14 missing `replacement_path`/`diagnose` E0425 errors, not behavioral proof |
| `path-behavior-red-retry-20261207-003857064.log` | Behavior RED against rejecting stub, exit 101: 3 passed / 3 failed; positive acceptance/sensitive spelling/safe-link assertions fail |
| `path-green-20261207-004027955.log` | Exit 0, 6/0/0; explicit Windows symlink capability confirms escaping, missing-descendant, re-entry, dangling and in-base cases executed |
| `path-existing-green-20261207-004049520.log` | Existing document 13 and bin-document 8 pass; separate regression targets, not a new summed certification |
| `controller-red-01.log` | API/type RED, exit 101: absent relink methods/handoff types; later compatibility/lifecycle/preview tests were post-implementation regressions |
| `controller-sensitive-red-01.log` → `controller-sensitive-green-01.log` | Actual native marker behavior RED for sensitive canonical base, then 12/0/0 exit 0, including distinct trailing-dot and trailing-space bases **2/2 exercised** |
| `controller-save-closeout-red-01.log`, `-red-02.log`, `-green-02.log` | Actual post-publication late-base/diagnosis RED reproduced; final corrected preparation ordering yields Studio **35/0/0**, exit 0. A failed first edit/GREEN attempt remains recorded, not relabeled pass |
| `ui-01-red.log` | Behavior RED, exit 101, absent Reconnect widget after metadata disclosure |
| `ui-02` through `ui-07` logs | Concurrent compile/syntax and widget locator/scroll/focus harness failures; not all missing-feature RED. Corrected using actual wheel scrolling and each shape's own clip, preserving assertions |
| `ui-closeout-focused.log`, `ui-closeout-all-ui.log` | Fresh recovery closeout: 6/0/0 and all-UI **68/0/0**, exit 0, scoped fmt and strict Clippy exit 0. Original 62 UI tests remain; old unfinished UI report is not current closeout |
| `logs/contracts-01.log` → `contracts-03.log`, `contracts-04.log` | No absent-API RED observed: implementation arrived first. Initial 0/8 failure includes canonical-Windows-path harness mistakes and concurrent behavior failures; corrected final **8/0/0**, exit 0 twice. Marker-verified native processes test pinned acceptance, strict mismatch, detectable deletion/stat change, cancellation/New/Open/edit-Undo ABA and retry |
| `real-media-report.md` | Explicit **post-implementation regression**, not manufactured TDD RED; 1/0/0 exit 0 twice |

Transient other-owner compilation failures, path spelling harness errors and corrected UI locator failures remain distinct from API/behavior RED. These runs do not establish that every eventual assertion was written or failed before implementation.

## Genuine decoded-media evidence

`tests/relink_media_tests.rs::genuine_moved_media_relinks_path_only_and_red_preview_survives_undo_redo` uses actual discovered FFmpeg/ffprobe **9.0.1 Gyan full Windows**, not stand-ins or runtime skips. A private 160x90/30fps red FFV1/BGRA + 48-kHz tone fixture is copied byte-identically to an in-base path with spaces and the original removed. Public Studio Open/relink/Undo/Redo preserves exact seeded Project metadata, two bins/membership, notes and rational `15/2..45/2` clip/source ranges; only path changes. Seed/replacement bytes remain unchanged and the old path stays missing.

Actual timeline decode at frame 7 and public scrub previews after relink and Redo produced **four observations with center RGBA `[253, 0, 0, 255]`**, checking five locations in each image. Both focused runs exited 0 (0.22s and 0.23s test time); explicit private-root removal and point-in-time zero suite child processes were recorded. Final integration reviewer reran it: **1/0/0, exit 0**, alongside the two save-closeout tests **2/0/0, exit 0**. These overlap the full gate.

The red source is temporally uniform: fractional timing is protected by exact model equality, not a color-varying trim oracle. Five locations are not every pixel/frame. Generated/probed tone is **not** physical audibility, audio-decode parity, device output, A/V sync, sustained playback or export. No export/audio-device test is claimed.

## Parent full integration gate

The parent `run-final-gate.cmd` only emits `MANUAL_RELINK_ALL_GATES_PASSED` after all commands succeed; `final-gate.log` contains that marker and the parent records actual exit **0**. Inspection of all `final-tests.log` result lines independently totals **39 targets, 476 passed / 0 failed / 5 intentional subprocess-helper ignores**, with **no runtime SKIP**. Explicit link capability and sensitive-base execution are retained. Baseline `baseline-02-tests.log` was 36 targets / 441/0/5; focused runs above are subsets/repeats, not an extra aggregate.

| Parent command | Recorded actual result / local evidence |
| --- | --- |
| `cargo fmt --all -- --check` | exit 0, `final-fmt.log` |
| `cargo check --all-targets --all-features` | exit 0, `final-check.log` |
| `cargo test --all-targets --all-features -- --nocapture` | exit 0, **39 targets / 476/0/5**, `final-tests.log` |
| `cargo clippy --all-targets --all-features -- -D warnings` | exit 0, `final-clippy.log` |
| `cargo build` | exit 0, `final-build.log`; binary hash above |
| `cargo test --doc` | exit 0, 0 tests, `final-doc.log` |

Independent path/controller/contracts/UI reviews were read with the UI recovery closeout. Final integration review accepts the bounded slice with no new blocking P1/P2; it closes the controller's new late Save diagnosis/base-identity failure by moving preparation before publication. It does **not** close the inherited atomic cleanup P2 below or expand UI/media qualification.

## Parent native observations, retained audit failure and content closeout

Parent `final-native-observations.md` identifies fresh owned Shotcut **PID 1840**, created from the final binary. Larger window and actual **1000x760 client** size were operated; this is not a screenshot-only inferred size. The parent closed PID 1840 afterward. Point-in-time process inspection found no Shotcut/FFmpeg/ffprobe/ffplay; the render runtime directory was ordinary and empty, not universal leak proof.

Observed actions: Open the seed with a missing selected source; scroll to closed Source metadata and open Reconnect; type relative input (Reconnect disabled), Escape; submit incompatible green source (metadata rejection); at 1000x760 reach source controls and exact read-only `15/2..91/2` range; submit absolute `relocated/segments relocated.mp4`; see red project and `Source reconnected`; toolbar Undo restores missing/failed preview and clean title, Redo restores replacement/red/dirty; Save **NEW** `reconnected.json`, Open it, Save **SECOND NEW** `reconnected-reopened.json`. Source preview was transiently decoding in the final save capture: no settled final-source-pixel claim. Manage bins remained closed. This is not native Add/drop/caption/speaker/export acceptance.

Both actual NEW saves are **7064 bytes**, SHA-256 **`a35926112fae0560deebdd00291af348fdde112f789de1afe4effccb96c791cf`**. The first actual `parent-native-audit.json` reports **exit 1**, retained: expected fixture uses `relocated/segments relocated.mp4`, while Windows PathBuf JSON stores `relocated\\segments relocated.mp4`. The new `native-audit-closeout.md` and actual `logs/native-audit-closeout-require-saves.json` were subsequently read: **actual full audit exit 0**, `native_saves_content_verified`, **13 frozen inputs**, `gui_interaction_verified: false`. This is a bounded **persisted-content audit PASS**, not independent GUI/process provenance. Hash equality alone did not substitute for that audit; historical named-bin PASS was not transferred.

The correction changes **only the scratch auditor's selected-path expectation**, by deep-cloning immutable expected JSON and setting that one leaf to exact native `str(Path(RELOCATED))`. Actual saves/input bytes are never normalized or rewritten; no mixed/separator alternatives or fallback paths are accepted. Immutable seed/expected documents and all seven existing fixture files (including both saves and SHA256 manifest) stayed unchanged. Exact typed full-document comparison found only `project.assets.segments.path` changed from seed; all profile/asset/clip/timing/range/bin/caption/note fields are preserved. The original missing path remains absent; ordinary runtime directory was exactly empty at verification time.

New checker regression RED preceded the narrow correction; then **45 self-checks (20 unchanged historical + 25 new) passed**, actual exit 0 with warnings-as-errors. New checks reject traversal, noncanonical/mixed separators, absolute/drive paths, wrong types, unrelated asset changes/extra keys and unequal raw bytes. The original 74-byte failed audit is unchanged. `logs/native-audit-closeout-verification.json` records actual frozen-file/runtime/binary checks. This closeout ran neither Cargo nor a new GUI session and does not expand native, playback/audio/export or concurrency acceptance.

## Known limits, residual findings and history

- Canonical/prefix guards plus pre/post regular-file/path/length/mtime observations reduce detectable TOCTOU races, not handle-based immutable identity, hashing or hostile concurrent filesystem immunity. Sensitive Windows paths are rejected rather than supported through ambiguous rewriting.
- **Inherited, nonblocking P2 remains unfixed:** `src/project_io/atomic.rs` hard-links destination then propagates stage-unlink failure as ordinary error. Destination can already exist when cleanup reports failure. This lower-layer window is source-reachable and unchanged, not runtime-reproduced by this review; the new Save preparation fix does not eliminate all post-publication failure modes.
- Two nonblocking UI oracle gaps: exact typed dispatch bytes are source-inspected rather than independently observed at queue boundary; a replacement-modal final-submit test duplicates pending-relink instead of exercising another modal. Production guards are present; gaps are not claimed passes.
- Controller blocked-probe symlink swaps/alias/escape, mtime-only/equal-length changes and hostile preserved-stat replacement remain unexecuted. Document symlink capability is not controller race coverage. Successful audio-only/still reconnects, fully nonneutral project matrices, all reciprocal active-Save/Export public races and end-to-end waveform/scope/source-monitor stale-cache cases are not newly certified.
- Physical stale/edit/modal interleavings, blocked-probe native interaction, platform clipboard variants, broad devices/OS, HDR/fonts/performance/provenance/package/legal gates remain open. Source monitor stays still-only. No search, batch, media relocation/copy, automatic recovery or full parity claim.

Preserved historical records: [named-media bins](named-media-bins-verification.md) (**441/0/5**, 715e binary, separate native/JSON audit PASS), [caption/source](caption-source-verification.md) (**406/0/5**, af4 binary, 107 fingerprints/147 final-content checks), [prior accepted checkpoint](parity-wave-verification.md) and [earlier expansion](verification.md). Their certifications and anchors are not rewritten or transferred. This documentation worker's own UTF-8/link/diff checks are recorded in `.agentteam/relink/docs-report.md`; they are not Cargo, GUI or media verification.
