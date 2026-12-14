# Track context actions and source-resolution export design

Date: 2026-12-13. Status: user-approved behavior and approach implemented for Tasks 1-5; bounded independent track/resolution/Studio/UI and post-fix reviews approve their stated scopes. Parent precommit gate03 records 803 passed / 0 failed / 6 ignored plus bounded debug-native and real-media qualification. Feature commit and post-commit release qualification remain pending. Scope: the Rust editor in `.worktrees/rust-mvp`, not full upstream Shotcut parity or exhaustive acceptance coverage.

## Intent and approaches
Make track operations relative to the track the user actually clicked, and stop configured GUI exports from silently using smaller project geometry than their source. Keep document editing and export-only decisions separate.

Approved approach: explicit destructive track edit plus existing snapshot history; source geometry applied to an immutable export clone before graph compilation. Retaining empty-only deletion cannot satisfy populated-track removal. Implicitly picking the first/largest source makes mixed-source output surprising. Mutating the live profile would change preview/document state; scaling an already compiled project graph would not render directly at the chosen output geometry. These alternatives are not selected.

Non-goals: retiming, automatic FPS matching, automatic geometry rounding/downscaling, new encoder presets, file deletion, overwrite support, arbitrary-resolution support, or source-identical quality/HDR/VFR claims. Exact width/height is not proof of pixel or quality identity after edits and encoding.

## Grounded current structure
- The active multitrack domain is `src/timeline`, not the legacy single-track `src/domain`. `timeline::Edit::RemoveTrack` currently accepts empty unlocked tracks only; `AddTrack` accepts an insertion index.
- `Studio::edit`, snapshot history and selection clamping already provide the mutation/undo path. `add_track` currently appends.
- `Studio::export_with_settings` queues `Work::Export` with a project clone; workers compile that snapshot. Legacy `export` delegates to this API.
- `src/ui/export_settings.rs` and `Dialog::ConfiguredExport` hold session-only settings. Timeline gestures already use a document epoch/revision stamp.
- `timeline::validation::profile` requires even dimensions in `16..4096`, FPS `1..120`, and sample rate `48000`. `profile_from_source` validates native FPS too, so it is not the geometry-only export helper.

## Track interaction contract
Right-click a media-track header (Video or Audio, not a subtitle row, clip, transition or ruler) to open:

```text
Insert Video Track Above    Insert Video Track Below
Insert Audio Track Above    Insert Audio Track Below
Remove Track…
```

Visual “Above” means insertion at the clicked track's current vector index + 1; visual “Below” means insertion at its vector index, independent of kind. `src/ui/timeline.rs` displays `project.tracks.iter().rev()`: preserve that display order and the existing storage/compositing order. Resolve the anchor by stable track ID, never selected track or cached row index. Inserting next to a locked track is allowed; removing a locked track is blocked at both UI and domain layers. Existing toolbar append behavior remains available.

Empty-track removal can execute immediately. Removing a populated track requires an explicit modal confirmation identifying track name and clip count and saying that clips/transitions leave the timeline, not media files. Cancel/Escape changes nothing. Confirm removes that track, its clips and every transition incident to any removed clip, atomically as one undo step. Assets, source ranges, media-bin membership, other tracks, subtitles and markers remain untouched. Undo/redo restores/removes the entire snapshot, including transitions and selection. Removing the last media track is allowed; use existing empty-selection/clamping behavior, without inventing a replacement track.

Keep `Edit::RemoveTrack { track: String }` empty-only. Add `Edit::RemoveTrackWithContents { track: String }` for intentional populated removal. Both reject unknown/locked tracks without partial mutation. Studio exposes inherent methods in new `src/studio/tracks.rs`:

```rust
pub enum TrackPlacement { Above, Below }
pub fn insert_track_relative(&mut self, anchor: &str, kind: TrackKind, placement: TrackPlacement);
pub fn remove_track_with_contents(&mut self, track: &str);
```

Methods use existing IDs, `edit`/history/error-status conventions and selection repair. These are controller actions returning `()`, like `add_track`; confirmation belongs to UI, not domain.

Capture track ID plus `gesture_stamp()` when opening the menu/confirmation. Revalidate epoch, revision, existence and lock state at activation. Any intervening document replacement, edit, undo/redo or anchor removal invalidates the captured action; dismiss with no mutation. Reopen to act on current state. A context menu must not start primary-button drag, selection or seeking, and existing gesture/caption ownership stays intact.

## Shared confirmation-modal ownership
Populated-track confirmation MUST use the existing `DesktopApp.dialog`/`Dialog` modal owner, not an independent `TimelineState` modal. The track-UI owner defines `pub(super) struct TrackRemovalDraft` in `src/ui/track_context.rs`, capturing track ID and `gesture_stamp()` plus display name/count, and implements `fn track_removal_modal(&mut self, ui: &mut egui::Ui, draft: &mut TrackRemovalDraft) -> bool`: `true` keeps the dialog, `false` closes it. Context-menu dispatch sets `self.dialog = Some(Dialog::RemoveTrackConfirm(Box::new(draft)))` after validating the captured target; it never overwrites an existing modal.
The Task 5 shared-dialog owner adds `Dialog::RemoveTrackConfirm(Box<super::track_context::TrackRemovalDraft>)` and its match arm in `src/ui/dialogs.rs`. That arm checks Escape **before invoking the callback**: Escape sets keep to `false` and skips `track_removal_modal`, including a same-frame armed Confirm release. Otherwise the callback's boolean controls keep/close. Keep confirmation state exclusively in `Dialog`; only ephemeral context-menu state may live in `TimelineState`. Existing `self.dialog` guards must prevent background shortcuts, media drops, seeking and gesture activation for the entire modal lifetime. Tests must exercise those background inputs plus Escape/Confirm priority with one persistent egui context.

## Export geometry contract
New `src/render/timeline/resolution.rs`, registered/re-exported by its owner:

```rust
pub enum ExportResolution { Project, Source(AssetId) }
pub fn export_source_candidates(project: &Project) -> Vec<AssetId>;
pub fn project_for_export(project: &Project, resolution: &ExportResolution)
    -> Result<Project, RenderError>;
```

Candidates are distinct assets referenced by clips in **all media tracks**, including hidden, muted and locked tracks, regardless of track kind. Include only assets with `video: Some(_)` and `still_image == false`; ignore catalog-only assets, source-range-only references, stills, audio-only assets and dangling IDs. Return ascending `AssetId` order, independent of track/clip order, with duplicates removed. Inclusion of hidden/muted references is deliberate: reference choice must not change implicitly with visibility or mute flags.

`Project` clones the project without overriding geometry. `Source(id)` must still be an eligible referenced candidate; unknown, removed, unreferenced, still or audio-only IDs are errors, never a substitute source. Read **only** `asset.video.width/height`, assign those two fields to a clone's profile, validate the resulting project and return the clone. Preserve rational project FPS, sample rate, all frame indices, source metadata, edits and other project fields exactly. A valid current FPS with source-native FPS above 120 must work: do not call the full-profile matching helper. Invalid geometry (odd, below 16, above 4096 or absent video metadata) errors without rounding, downscaling or fallback. This pure helper does no filesystem I/O; existing compile/export checks must report missing source files rather than silently selecting another reference.

Studio integration adds:

```rust
pub fn export_with_resolution(&mut self, path: PathBuf, settings: ExportSettings,
                              resolution: ExportResolution);
```

`export_with_settings(path, settings)` delegates with `ExportResolution::Project`, preserving existing API/tests; legacy `export` retains that behavior. The new entrypoint validates/prepares the clone **before** queuing/compiling `Work::Export`; workers receive that prepared project. Retain settings validation, encoder checks, new-only atomic publication, job progress/cancel, resource ownership and child cleanup. Failure must not mutate the live project, profile, dirty/history/selection/playhead or preview revision, or admit a bogus running job.

## Configured GUI export draft
On opening the configured export dialog, capture a document stamp, candidate IDs and `Option<ExportResolution>`: zero candidates => `Some(Project)`; one => `Some(Source(id))`; multiple => `None` until explicit choice. Do not use a bin selection, first/largest asset, or a previous document's source. Present each source by filename plus dimensions and stable ID (disambiguates equal names); include explicit “Project resolution” override.

Show actual proposed output `W × H` and retained project FPS; this is an export summary, not a mutation of the preview surface. Invalid or unresolved selection disables Export and displays the reason. Changing selections updates the summary through the same helper used for admission. Source ID remains captured; never silently reselect if its reference disappears. Invalidate stale drafts on document epoch/revision change and require reopening; Studio/helper also recheck eligibility at enqueue. A missing filesystem source must produce the existing concrete export error, with no fallback or published success.

## Ownership and verification
Use the disjoint file map and red/green tasks in `../plans/2026-12-13-track-resolution-plan.md`. Domain/track owner does not register Studio modules. Studio integration owner registers `tracks` and re-exports `TrackPlacement`. Resolution owner alone edits `render/timeline/mod.rs`. Export-UI owner alone edits `ui/mod.rs`, `dialogs.rs` and `ui/tests.rs`, including track module/test registration and the confirmation variant/match supplied by the track-UI owner. Task 5 also owns only the minimal `src/ui/tests/interaction.rs` compatibility change to match `Dialog::ConfiguredExport { path, settings, .. }` when draft fields expand.

Tests pin all four insertion combinations, clicked-vs-selected anchors, populated confirmation/cancel, incident transitions, asset retention, lock rejection, final-track removal, undo/redo, mixed portrait/landscape explicit references, high native FPS, deterministic used-source candidates, invalid geometry and stale menu/draft safety. Parent qualification imports, cuts and exports real `2048x1080` and `2560x1440` video, checks exact dimensions/current FPS and cut duration with ffprobe, and fully decodes every output. These are acceptance requirements, not results from this documentation pass.

Preserve the existing worktree/baseline and unrelated dirty documentation. Parent-reported baseline `757 passed / 0 failed / 6 ignored` is historical input, not a new test run. Workers do not commit. Parent runs full gates, obtains independent review, fixes findings, then commits approved paths and builds/verifies the release.
## Implementation closeout boundary (2026-12-13)
The original design contract remains the acceptance target; this status update does not weaken it. See the implementation plan's **Precommit closeout** for exact recorded counts, source/native identities, output probe/full-decode evidence, approved ownership deviations and incomplete granular UI/filesystem cases. The 803-pass parent run is precommit qualification, not proof that every listed acceptance permutation ran. The standalone real-media rerun is 2 passes, not extra tests added to that total; doc tests executed zero tests. Independent static reviews are bounded approvals, not release certificates.
Task 3 added internal queued-snapshot tests in `src/studio/tests/export_resolution.rs` with registration in `src/studio/tests.rs`. Task 5's compatibility-only interaction-test allowance was extended with parent approval after gate02 diagnosis to recognize exact normal/disabled ruler paint; that repair changed no product behavior or behavioral assertions. Dedicated filesystem-existence assertions after UI removal and other partial UI cases listed in the plan are not claimed complete. The reviewed feature commit, post-commit release build/identity and release CLI/native/probe/full-decode qualification remain parent work.
