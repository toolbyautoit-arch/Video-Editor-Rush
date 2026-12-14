# Track context and export-resolution verification

## Current status and identity

**2026-12-13: bounded Partial, not full Shotcut parity or release acceptance.** This guide records the current working candidate in `D:\Project\rust\Shotcut\.worktrees\rust-mvp`, branch `rewrite/rust-mvp`, based on committed HEAD **`20fa02e46ec26ba867ced9d048ec0c05a28b7733`**. The implementation described here was not yet committed at the recorded gate/native observations. Do not identify that base commit as containing these changes. Windows release `3d7b9f4`: `cargo build --release --locked --bin shotcut` succeeded; 32 release tests passed across 7 targets (subset of 803, not additional).

Contract: [approved design](superpowers/specs/2026-12-13-track-resolution-design.md), [implementation plan](superpowers/plans/2026-12-13-track-resolution-plan.md). Full denominator: [conversion status](shotcut-conversion-status.md). All 18 full-parity families remain open; the 175-record filter inventory (28 Partial / 147 Missing) is unchanged. This is not a percent-complete calculation.

## Behavior being qualified

### Clicked-track actions

Right-click a media-track header or eligible blank media row, not a clip, transition, subtitle or ruler. **Insert Video Track Above/Below** and **Insert Audio Track Above/Below** use the clicked stable track ID, not the selected track. The display reverses storage order: Above inserts at anchor vector index + 1; Below at anchor index. Existing append controls remain.

**Remove Track** removes an empty unlocked track immediately. A populated track requires a shared modal identifying its name and clip count. Confirm removes the track, its clips and every incident transition atomically in one undo step; Cancel/Escape changes nothing, with Escape taking priority over an armed Confirm release. Assets, media files, source ranges, bin membership, unrelated tracks/transitions, captions and markers are retained. Undo/Redo uses complete snapshots and repairs selection. Removing the final media track is allowed. Locked removal is blocked in UI and domain; insertion beside a locked track is allowed. The old `Edit::RemoveTrack` stays empty-only; intentional destructive removal uses `Edit::RemoveTrackWithContents`.

Menu/confirmation capture document epoch/revision and stable ID. Edits, undo/redo ABA, document replacement or removed anchors invalidate them. Background gestures/shortcuts/drops are blocked while the confirmation owns the modal. Implementation: `src/studio/tracks.rs`, `src/timeline/edit.rs`, `src/ui/track_context.rs`, `src/ui/timeline.rs`, `src/ui/dialogs.rs`.

### Source geometry is an export-only decision

`export_source_candidates` includes distinct moving-video assets actually referenced by clips on **all media tracks**, including hidden/muted/locked tracks and either track kind, sorted by AssetId. Catalog-only assets, **source-range-only references**, stills, audio-only and dangling references do not qualify. It does not choose the first/largest source or follow bin selection.

Configured GUI export captures: zero candidates => Project; one => that Source ID; multiple => **unresolved until an explicit named choice**. Labels expose path, dimensions and stable ID; **Project resolution** is always available. The summary shows output dimensions and retained project FPS. Unresolved, invalid or stale drafts disable Export; reopen after a document change. Missing or removed references do not silently select a replacement.

`project_for_export` clones the project, copies only the chosen source's width/height, then validates. Studio queues this prepared snapshot **before graph compilation**. Live profile, rational project FPS, sample rate, frame indices, source metadata, edits, dirty/history/selection/playhead and preview remain unchanged. Source-native FPS is not copied, including a source above 120 FPS with valid project FPS. Geometry must be exact, even and within **16..4096**; odd/oversized/undersized sources error without rounding, downscaling or fallback. Filesystem absence is reported downstream, not converted into success.

**API compatibility differs from the new GUI default:** legacy `Studio::export` and `export_with_settings` still use **Project** geometry. Explicit source callers use `export_with_resolution(..., ExportResolution::Source(id))`. Pure helper/API coverage is not itself encoded-output evidence. Existing settings/admission, new-only publication, cancellation and encoder behavior are retained, not strengthened by this change. Implementation: `src/render/timeline/resolution.rs`, `src/studio/mod.rs`, `src/ui/export_settings.rs`.

## Recorded automated evidence (parent-owned, not rerun by this documentation worker)

[Gate03 results](../.agentteam/track-native-resolution/precommit-gate03/results.json), [test summary](../.agentteam/track-native-resolution/precommit-gate03/test-summary.json) and [identity](../.agentteam/track-native-resolution/precommit-gate03/identity.json) record exit **0** for fmt, all-target/all-feature check, strict Clippy, focused real-media tests, all-target/all-feature tests, doc-tests and debug GUI build. Full suite: **803 passed / 0 failed / 6 intentional helper ignores across 63 targets; 0 runtime SKIP lines; 0 doc-tests**. The 190 source/test/Cargo fingerprint entries have **no mismatches across this gate**. These are working-candidate fingerprints, not equality to the committed base. The focused 2-test run overlaps the full suite and is **not added** to 803 or to prior 757/older totals.

Preserved failures matter:

- **Gate01 was RED:** `source.mp4` was both fixture input and the source-mode output name. Existing no-overwrite protection correctly rejected it. Test output now uses `export-source.mp4`/`export-project-override.mp4`, with distinct/nonexistent-destination preconditions. No source deletion or product workaround; full original output/state oracles retained. [Diagnosis and actual media results](../.agentteam/track-native-resolution/real-media-tests-report.md).
- **Gate02 was RED:** two caption tests failed an opaque-only rendered-ruler lookup when existing legitimate `Ui.disable` output used disabled alpha. The helper now recognizes only the exact normal color or that color multiplied by the style's exact disabled alpha. It still inspects actual rendered shapes; behavior assertions/pointer paths are intact. Gate02 is not retroactively green. [Narrow post-fixes review](../.agentteam/track-native-resolution/post-fixes-review.md) independently reconstructed the pre-fix hashes and found only the two test repairs, no product changes.
- Independent static reviews are bounded to their scopes, not new test/native/release runs: [tracks](../.agentteam/track-native-resolution/tracks-review.md), [resolution helper](../.agentteam/track-native-resolution/resolution-review.md), [Studio integration](../.agentteam/track-native-resolution/studio-review.md), [UI integration](../.agentteam/track-native-resolution/ui-review.md). The helper review's then-incomplete Studio stub was a concurrent intermediate snapshot, subsequently addressed by the Studio/UI review and Gate03; it is not a claim that the pure-helper review certified the integration.

### Real cut/export regressions

`tests/source_resolution_export_tests.rs` generates actual moving AV, imports/appends/splits/deletes the tail, exports using CPU H.264, probes streams and fully decodes all A/V without seek/time/frame limits. **Three exports across two tests**, not three independent tests or native GUI exports:

| Case | Output | Frames | FPS | Video/audio/container duration | Audio | Full decode |
|---|---|---:|---|---|---|---|
| 2048 source after cut | 2048x1080 | 18 | 30/1 | 0.600000 s | AAC, stereo 48000 Hz | exit 0, empty error stderr |
| Explicit Project override | 1280x720 | 18 | 30/1 | 0.600000 s | AAC, stereo 48000 Hz | exit 0, empty error stderr |
| 2560 source after cut | 2560x1440 | 12 | 30/1 | 0.400000 s | AAC, stereo 48000 Hz | exit 0, empty error stderr |

The retained log includes exact probe/decode/state records. Tests assert source full-byte equality plus FNV hash, unchanged live document/profile/dirty/epoch/revision/selection/playhead/preview pixels, and cut undo/redo snapshots. Fixture cleanup was reported with zero child directories. Synthetic helper/Studio/UI tests additionally cover invalid geometry, mixed orientations, deterministic used references, stale drafts, missing source failure, modal ownership, final-track removal, incident transitions and lock rejection; finite cases are not exhaustive native qualification.

## Bounded native debug evidence

[Actual identity](../.agentteam/track-native-resolution/native-debug-actual-identity.json): desktop Win+R launch, observed **PID 17184**, `target/debug/shotcut.exe`, **14,872,576 bytes**, SHA-256 **`e1f1ef4fd15f495f1a04a90ab18a31b12b02f8134db46f97838234a5a7f7b2e2`**. GUI displayed FFmpeg/ffprobe 9.0.1; process environment was not directly read. Initial Start-Process PID **15916** had no later observed process/window; its exit/cause is unknown, **not a successful launch or numeric-zero exit claim**. First fixture open failed for a missing schema envelope; corrected schema-2 portable JSON reopened successfully. This was fixture construction, not a product fix.

[16 retained screenshot records](../.agentteam/track-native-resolution/native-screenshots.json) cover single-source default 2048 geometry, completion, context menu, all four relative insert placements, populated confirmation/removal/Undo restoration, locked Remove disabled, mixed unresolved choice, named menu, 2560 source selection and explicit Project 1280x720 override. Parent additionally reports Cancel/Escape and removal Undo/Redo. **No isolated Redo PNG exists**: Redo is attributed observation, not separately screenshot-proven. Native coverage is bounded, not the complete automated matrix.

**Exactly one actual native GUI export** is independently content-verified: [native output verification](../.agentteam/track-native-resolution/native-fixture/native-output-verification.json). It is **2048x1080, 60 counted frames, 2.000000 seconds, 30/1 FPS, H.264 + AAC stereo 48000 Hz**, output **2,474,474 bytes**, SHA-256 **`bde73a3f4695549ba84c9bda22a1d467e4510412aa6c704acbbfc30678a559cd`**. Full error-strict decode maps all video/audio streams to null, exits **0** with empty stderr. Source files and SINGLE/MIXED documents match manifest byte counts/SHA-256; the SINGLE document remains schema 2, 1280x720/30/48000. This independent audit validates content and preserved inputs, **not GUI action/process provenance**. The 2560 and Project override native dialogs are choices observed, not additional native export outputs.

[Close record](../.agentteam/track-native-resolution/native-debug-close.json): CloseMainWindow succeeded; waited exit, numeric **0**, PID absent, no direct children, **no forced kill**. This is **not an all-descendant cleanup proof**.

## Replication commands and scope

Run from the actual worktree, with installed MSVC linker and FFmpeg/ffprobe configured. The local parent wrapper below sets those host-specific paths; it is scratch infrastructure, not a distributable dependency. Stop on nonzero exit; retain each output separately rather than overwriting RED logs.

```powershell
Set-Location 'D:\Project\rust\Shotcut\.worktrees\rust-mvp'
$env:CARGO_TARGET_DIR = "$PWD\target"
& '.\.agentteam\controller-cargo.cmd' fmt --all -- --check
& '.\.agentteam\controller-cargo.cmd' check --all-targets --all-features
& '.\.agentteam\controller-cargo.cmd' clippy --all-targets --all-features -- -D warnings
& '.\.agentteam\controller-cargo.cmd' test --test source_resolution_export_tests -- --test-threads=1 --nocapture
& '.\.agentteam\controller-cargo.cmd' test --all-targets --all-features -- --nocapture
& '.\.agentteam\controller-cargo.cmd' test --doc --all-features
& '.\.agentteam\controller-cargo.cmd' build --bin shotcut
```

Equivalent Cargo commands are recorded verbatim in Gate03 `results.json`. The real-media test must run with tools available and actual `SOURCE_RESOLUTION_VERIFIED` output; a discovery SKIP does not qualify it. For an existing native output, resolve the installed tools (the verifier JSON records exact executables), then inspect every stream and fully decode:

```powershell
$output = "$PWD\.agentteam\track-native-resolution\native-fixture\native-single-2048.mp4"
# FFMPEG_PATH and FFPROBE_PATH must name the actual installed executables.
& $env:FFPROBE_PATH -v error -count_frames -show_streams -show_format -of json $output
& $env:FFMPEG_PATH -hide_banner -nostdin -v error -xerror -err_detect explode -i $output -map 0:v -map 0:a -f null -
Get-FileHash $output -Algorithm SHA256
```

A fresh native reproduction must launch the built debug executable, record actual PID/executable hash, open valid schema-2 SINGLE/MIXED fixtures, exercise all four insert choices with a different selected track, Cancel/Escape/Confirm removal and Undo/Redo, lock rejection, single default/multiple unresolved/named choice/Project override, export to a **NEW** path, probe/decode, and record ordinary close/numeric exit. Existing output paths must not be overwritten. These instructions are a checklist, not evidence that every future run succeeds.

## Remaining gaps and nonclaims

- No packaging acceptance, other OS/DPI/accessibility/performance or complete native stale/modal/input matrix is established by this document.
- Source ranges are retained document data, **not source candidates by themselves**, and source-range timing behavior is not newly requalified end to end. Mixed-source geometry selection does not preserve every source's native geometry, aspect/orientation/SAR, VFR, HDR or bit depth. Current project FPS and rendered timeline timing remain authoritative; there is no retiming or automatic project-profile match.
- Exact dimensions and successful decoding are not original-source identity, perceptual quality, acoustic/A-V-sync or all-media correctness. No new quality/codec/backend preset, GPU compositor/decode qualification or hardware acceptance is claimed. Prior hardware evidence stays in its own wave.
- Native JSON is not Shotcut `.mlt`. No filter-inventory, 18-family/full-conversion, upstream-equivalence, provenance/license or platform gate is closed. Existing export cancellation/publication races and other historical gaps are not inferred fixed.

## Windows release test after commit 3d7b9f4

Executable: target/release/shotcut.exe (8,103,424 bytes), SHA256 1c37f822002da756580766c5e5d3fefcdb991d4a3e01feb687dd28de000a583a. Native PID 15340: opened SINGLE.json, exercised track insertion and Undo, then exported with default CPU High. Jobs completed at 100%. FFprobe counted 60 H.264 frames, 2048x1080 at 30/1, AAC stereo 48000 Hz, 2 seconds. Project stayed 1280x720. Full FFmpeg A/V decode with -xerror -err_detect explode returned 0. Normal window close returned 0. This tests one Windows configuration only.
