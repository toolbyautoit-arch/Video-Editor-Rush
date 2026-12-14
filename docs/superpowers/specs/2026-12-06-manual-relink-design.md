# Manual Selected-Asset Relink Design

**Status:** Binding implementation contract; autonomous continuation already selected. Documentation-only design based on HEAD `35e0bf4` in `rewrite/rust-mvp`. This supersedes conflicting proposals in `.agentteam/relink/*-recon.md` (especially adding AssetId to MissingMedia, missing-only eligibility, or live Undo scans).

## Intent and selected approach

Reconnect one explicitly selected canonical `AssetId` to a manually supplied existing file inside the current project base. The old source may be **present or missing**. Every clip referencing that ID follows the same path-only update, preserving exact timing and all project metadata. The user confirms the source; this is not content/hash verification.

**Approaches:** The parent selected manual per-ID relink with strict modeled metadata equality except path. Automatic filename/hash/directory search would require fingerprints, ambiguity/traversal limits and batch history semantics that do not exist. General replacement/transcoding would require a different stream-map and rational retiming policy. Both are deferred rather than silently approximated.

**Non-goals:** No search, batch matching, copying/moving/renaming, media/document overwrite, autosave/recovery, fingerprint schema, retiming, clamping or native file picker. No dependencies, Qt/QML/MLT, second editable Project, global shortcut or claim of full Shotcut parity.

## Public contracts and safe paths

In `src/document_io.rs` expose:

```rust
pub fn replacement_path(base: &Path, candidate: &Path) -> Result<PathBuf>;
pub fn diagnose(project: &timeline::Project, base: &Path) -> Result<Vec<MissingMedia>>;
```

- `replacement_path` accepts portable relative controller input or local absolute chooser input; requires an existing regular file that is a **strict canonical descendant** of the existing canonical base; returns normalized portable relative storage spelling. A base directory itself is never a source.
- Reuse/factor `portable` and `guarded`, including checking every existing prefix. Reject either-separator traversal, protocols/ADS, nonlocal UNC/device forms, missing/non-file candidates, outside siblings/prefix-lookalikes, escaping links and dangling links. Canonical Windows local-drive spelling may be adapted only when removing its verbatim prefix is lexically identity-preserving across **every component of the full canonical path**, including the base. Reconnect must fail closed before probe for trailing-dot/space, reserved-device or other sensitive components; retaining/rewriting ambiguous user input is not a probe fallback. The existing import boundary remains unchanged in this slice. Do not apply generated-default presentation normalization to user input.
- `diagnose` exposes the current guarded `check_paths` behavior. Non-files/missing leaves produce observations; unsafe ancestors and other I/O errors remain errors. Do not introduce a weaker resolver.
- **Keep** `MissingMedia { stored_path: PathBuf, resolved_path: PathBuf }` unchanged. **Keep** public `Studio.missing: Vec<PathBuf>` containing resolved paths; no AssetId addition or public type change. Map structured results to resolved paths only in the worker boundary. Diagnose the whole project, not a filename-based removal; duplicate paths must remain represented correctly.
- Existing load/rebase/save-new validation, no-replace publication and media-destination protections remain intact.

In `src/studio/relink.rs` expose inherent methods:

```rust
pub fn relink(&mut self, asset: AssetId, candidate: PathBuf);
pub fn relinking(&self) -> bool;
```

There is one global pending relink. Start rejects saving, exporting, another pending relink, unavailable tools or unknown AssetId, without queuing or changing document/history. Save and Export reject while relink is pending; UI guards do not replace controller guards. Queue full/disconnected is a non-latching failure. Existing ordinary-import acceptance semantics are unchanged.

## Asynchronous transaction and lifetime

Use separate `Work::Relink` / `Done::Relink`, not import/new-ID behavior. Frozen internal handoff for the implementation teams:

- `PendingRelink { generation: u64, revision: u64, ticket: u64, asset: AssetId, original: Asset, base: PathBuf, cancel: CancelToken }` is controller-private; token is owned here and cloned into work.
- `Work::Relink { asset: AssetId, original: Asset, candidate: PathBuf, project: Project, base: PathBuf, tools: Toolchain, cancel: CancelToken }` uses existing `Job` generation/revision/ticket envelope.
- `Relinked { project: Project, missing: Vec<PathBuf> }` is worker-private output.
- `Done::Relink { asset: AssetId, original: Asset, base: PathBuf, result: Outcome<Relinked> }` uses the existing `Reply` envelope (`Outcome<T>` is the Studio string-error result type).

Worker sequence (all filesystem/probe work off the UI thread):

1. Check shutdown/cancellation/generation/revision before processing queued work. Resolve safe candidate with `replacement_path`; obtain regular-file length and modification time. Failure to obtain the comparison metadata fails closed.
2. Run cancellable `media::probe_asset` using existing local-drive `probe_path` handling. Compare full probed `Asset` to captured original after ignoring **only path**.
3. Reject any modeled difference with a useful incompatibility reason: duration/rate, still classification, video/audio presence, stream indices, geometry/fps, time bases/start PTS, audio codec/sample rate/channels. Both shorter and longer are incompatible. Never use float tolerance, `duration_at` alone, or rounded seconds to decide equivalence. Equal metadata is not equal content or equivalence of unmodeled video codec/color/rotation/unselected streams.
4. Recheck token/obsolescence, safe canonical relative path, regular-file status, length and modification time **after probe**. Reject disappearance, link/target/path change or changed stats. Clone captured current Project and change only `assets[asset].path`; call `timeline::validate`; run `diagnose` over that entire clone/base and return both project and resolved observations. Check token/obsolescence again before returning.
5. If existing original and candidate resolve to the same canonical normalized source with equal metadata, return the unchanged Project (retain original spelling): no-op, no history/revision/dirty/diagnostic update. Missing originals are not required to resolve and must not be probed.

Acceptance requires current generation **and revision**, matching pending ticket/target/base/original, current target still equal to the captured full Asset, same current base, token not cancelled, and neither saving nor exporting. No lookup of current UI selection on reply. Revalidate the returned Project with pure `timeline::validate`, confirm only the pinned path changed, then commit once. Take only the matching pending record before the commit lifecycle; an old reply must never clear a newer pending request or overwrite its status. Error/stale/no-op changes no Project/history/dirty/selection; status can explain the outcome.

Any `changed()` (including unrelated edits, Undo/Redo), New, Open and Drop cancels the owned token and removes pending immediately. Queued work sees cancellation before probing; an active child is terminated through existing cancellable process execution, freeing the serial worker without a manual release marker. Stale acknowledgement cannot remove a later ticket. UI-only selection/seek after submission does not retarget or inherently cancel the captured request. New/Open generation replacement remains authoritative even with identical AssetId/content.

**TOCTOU limit:** Canonical guards plus pre/post stat checks reduce detectable races; they are not handle-based immutable identity, hashing or a guarantee against a hostile concurrent filesystem mutator. No filesystem checks are added to GUI acceptance/`changed()`/Undo/Redo.

## History, diagnostics and presentation

- Success uses one validated full-Project clone and one history entry; clear redo and compute dirty normally. Preserve IDs, all clips and rational In/Out/speed/effects/keyframes/endpoints, source ranges (including implicit full range), profile, transitions/subtitles/notes, bins/order/memberships, unrelated assets, selection and playhead. Other IDs sharing an old path are untouched.
- Add `missing: Vec<PathBuf>` to private `Snapshot`; clone/restore it with its Project. Snapshot the old observations **before** installing relink diagnostics. Undo restores the old path and its observed missing state; Redo restores the replacement and its corresponding observations. These are historical observations, **not live filesystem truth**, and are never serialized.
- Open retains full-load diagnostics. New resets the empty project's observations without filesystem work. The relink worker diagnoses its full clone. Extend worker `Saved` with `missing: Vec<PathBuf>` obtained from `diagnose` on the successfully rebased Project/new base; install it together with accepted Save state. Do not retain pre-rebase resolved observations. Existing cross-base history policy remains unchanged.
- Clear displayed preview on asset path change and on Undo/Redo, not only pending requests (`invalidate_preview(false)` alone retains old pixels). Use ordinary revision/source identity invalidation for source monitor/stills/waveforms/scopes/analysis; do not build parallel caches or identities. Old preview replies must remain generation/revision/request guarded. Failed replacement decode must not leave old media displayed as current.
- Relink never writes media bytes or the original JSON. Persistence still requires Save New. Do not weaken no-overwrite/source-destination protections.

## Compact UI and exact copy

Inside the existing closed **Source metadata** disclosure, after the path, add one small **`Reconnect source...`** button. Preserve closed Manage bins, source monitor/range/append ordering and reachability at 1000x760. Hidden-by-filter and missing sources remain selectable/reconnectable.

Use the existing single editor modal, with a transient draft in `src/ui/media_bin/relink.rs` and `Dialog::Relink` integration:

```text
Reconnect source
Current source      [read-only stored path]
Replacement file    [single-line typed path]
Choose an existing file inside the workspace folder. Probing runs in the background.
All clips using this source will use the replacement. Clip timing and source ranges are preserved. Media files are not changed.
                                      Cancel   Reconnect
```

Stable TextEdit id: `relink-path`. Seed only generated default text via `generated_path_text(base.join(asset.path))`. Typed bytes, including leading/trailing spaces, NBSP and sensitive Windows spelling, are preserved **without trimming or presentation normalization**. UI validation is lexical nonempty + absolute only; existence, stat, canonicalization and probe belong to the worker. Optional draft length bounds must reuse existing limits, not invent path rewriting.

Opening cancels timeline gestures and captures `(gesture_stamp, base, profile, AssetId, full Asset, source range, selected_asset)`. Submit compares all captured provenance against current canonical state and selection; history ABA or same-ID replacement is stale. Bin/search visibility alone does not retarget. Use separate opening/submit predicates: `dialogs()` temporarily takes the active modal, so `dialog.is_none()` is not sufficient submit authorization.

Guard actual opening and final dispatch against tools unavailable, saving/exporting/relinking, pending-save intent, another modal and AssetDrop. Cancel/Escape enqueue nothing; typing retains shortcut ownership; no new global Enter/reconnect shortcut. On submit close modal and call the explicit captured ID API. After submission selection can change; acceptance remains pinned.

Exact status copy: `Probing replacement source...`; `Source reconnected`; `Cannot reconnect source: {reason}`; stale draft `Source/document changed. Reopen Reconnect source.`; stale result `Reconnect is obsolete; document or source changed.` Metadata mismatch reason: `Replacement metadata is incompatible; clip timing and source ranges must stay unchanged.` An optional known-missing hint uses observations only, never UI filesystem probing.

## Verification and ownership constraints

Five tasks and exact ownership are in the companion plan. Path owner: document_io/new document tests. Controller owner: Studio/private tests. UI owner: UI/widget tests. Independent acceptance owner: `tests/relink_studio_tests.rs` and `tests/support/relink_probe.rs`; deterministic native ffprobe stand-in compiled once per test process, explicit Toolchain, unique workspace-local scratch, no global environment mutation/discovery/codec dependency. Probe JSON is not decoded-media evidence. Parent alone builds/launches GUI, updates parity documentation and commits.

Accepted pre-change baseline is parent `baseline-02-tests.log`: **36 targets, 441 passed, 0 failed, 5 ignored, exit 0**. Earlier missing-directory/PowerShell-stderr attempts are not accepted evidence. This document does not claim a new test run.

Keep Cargo files/dependencies and `docs/shotcut-filter-inventory.json` unchanged; pinned inventory hash `fea65947d5b3e00553c355c02f2422828429bcae6448ef626bd7013d2ae889f3`, denominator **3203/1062/175/418/18**, overall **Partial / NOT COMPLETE**. Add only bounded manual-relink evidence; do not claim search/recovery/full parity, decoded quality or native interaction from headless tests. Parent-only staging/commit; no unrelated formatting or overlapping writes.
