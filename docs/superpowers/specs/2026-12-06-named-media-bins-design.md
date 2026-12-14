# Persistent Named Media Bins Design

Date: 2026-12-06. Binding bounded slice at `4c1012ae6015f131ff3b74fc57174d6d3a5a96dc`, branch `rewrite/rust-mvp`, worktree `D:/Project/rust/Shotcut/.worktrees/rust-mvp`. The user opted for autonomous continuation without approval loops. This document freezes the implementation contract; it does not claim implementation or verification. Full Shotcut conversion remains **Partial / NOT COMPLETE**.

## Intent, approach and boundaries

Organize the existing source catalog into persistent, flat named bins, with at most one named membership per asset. Filtering is a view of the catalog, not a different editable document or a change to the source monitor's identity. Empty bins persist. Removing a bin unfiles sources; it never deletes sources, timeline clips or media files.

**Approach:** additive canonical project metadata, existing immutable `timeline::apply` transactions/Studio snapshots, and transient egui filter/draft state. A per-asset field would change the existing `Asset` literal interface; a multiple-membership list would introduce ambiguity the requested one-bin model excludes; a UI-only map would not survive save/Open or history. No nesting, bin reordering, thumbnails, slideshow, proxy/cache/relink/media deletion, source playback/audio audition, dependencies or manifest changes. No broad UI redesign or claim of upstream parity.

## Controller rulings — frozen verbatim

```text
Project.media_bins:Vec<MediaBin> and Project.asset_bins:BTreeMap<AssetId,String>, serde default/omit-empty schema2. MediaBin{id:String,name:String}, insertion order Vec; <=128 bins. Unique bin IDs within bin namespace existing validation id <=128chars nonblank, no universal cross-kind restriction. Names canonical trimmed, nonblank <=128 Unicode chars, no char::is_control, exact case-sensitive unique, no Unicode normalization; domain Edit Add/Rename trims inputs then validates, raw persisted untrimmed invalid. Membership omitted = Unfiled, one map entry max per AssetId; validate existing asset/bin, <=4096 entries. Duplicate raw JSON map keys existing serde behavior not stronger guarantee. Edits AddMediaBin{bin:MediaBin},RenameMediaBin{bin:String,name:String},RemoveMediaBin{bin:String},SetAssetBin{asset_id:AssetId,bin:Option<String>}. Project::media_bin(&str)->Option<&MediaBin>, Project::asset_bin(&AssetId)->Result<Option<&MediaBin>,Error>. Delete removes all membership entries for bin, never sources/clips/files. New imports default Unfiled. Studio::create_media_bin(name:String)->Option<String>,rename_media_bin(bin:String,name:String),remove_media_bin(bin:String),set_asset_bin(asset:AssetId,bin:Option<String>); all saving guarded, lifetime bin IDs integrated. No-op equality preserves history/redo/stamp. UI new src/ui/media_bin/named_bins.rs, src/ui/tests/media_bins.rs; state transient All/Unfiled/named filters plus name drafts with generation/revision AND canonical bin snapshot staleness guard. Filter switch preserves explicitly labelled hidden selected source (do not silently retarget source monitor); search intersects filter; counts filtered/total, bins can have same visible label as All/Unfiled because typed enum identities. Controls create/rename/delete selected named filter; selected-source Move to combobox with explicit Apply to avoid accidental selection mutation. Delete button says Unfile sources, not media deletion. Guard saving/modal/pending-save/AssetDrop, normal text-focus handling. Source controls, append/doubleclick/DnD preserved. Full render unchanged valid metadata but snapshot retained. Dependencies/manifests/inventory unchanged.
```

## Grounded integration seams

- `src/timeline/mod.rs` owns canonical `Project`, `Edit`, `Error` and module exports. `model.rs` has the two exhaustive constructors, `Default` and `from_legacy`; initialize both new collections in both. `src/domain/project.rs` and `src/project_io/schema.rs` describe the separate legacy model/codec and remain unchanged.
- `src/timeline/edit.rs::apply` preflights, validates input, clones and validates every edit/intermediate/output. Batches retain the existing 256 non-root-node/depth-8 limits and rollback semantics. `validation.rs::id` already permits any nonblank identifier of at most 128 Unicode scalar values; do not silently strengthen that policy for bins.
- `src/studio/mod.rs::{commit,changed,snapshot,remember_ids,allocate}` already handle whole-project equality, history, dirty/savepoint and lifetime allocation. Generic `Studio::edit` is not saving-guarded: guard the new wrappers, not all generic edits. `source_range.rs::gesture_stamp` supplies generation/revision, including history ABA.
- `src/ui/media_bin.rs` owns search, selected-source controls, row double-click and `AssetDrop`; `src/ui/mod.rs` owns `selected_asset` and calls `Studio::poll` before UI sync. Existing `source_controls_enabled` is the saving/dialog/pending-save/AssetDrop predicate. `src/ui/actions.rs::shortcuts` already respects normal text focus.
- `src/document_io.rs::{load,save_new,rebase}` validate at their boundaries; rebase clones the full project and changes only asset paths. `src/render/timeline/graph.rs::compile` validates the full project, uses only clip-referenced media and retains `project.clone()` in the render plan. The source monitor's temporary projection intentionally uses empty default bin metadata.
- Recon input: `.agentteam/named-bins/verification-recon.md` (worker68). Workers66/67 timed out without reports; they supply no findings or review verdict. Recon/source inspection is not a test run.

## Canonical domain contract

Add `src/timeline/media_bins.rs`, privately declared by `mod.rs`, with public re-export `MediaBin`. Derive `Clone, Debug, Eq, PartialEq, Serialize, Deserialize`. `Project` fields are public, with `#[serde(default, skip_serializing_if = "Vec::is_empty")]` for `media_bins` and the corresponding `BTreeMap::is_empty` attribute for `asset_bins`. No custom raw-key decoder or new schema version.

```rust
pub struct MediaBin { pub id: String, pub name: String }
// Methods on canonical timeline::Project:
pub fn media_bin(&self, bin: &str) -> Option<&MediaBin>;
pub fn asset_bin(&self, asset: &AssetId) -> Result<Option<&MediaBin>, Error>;
// New timeline::Edit variants:
AddMediaBin { bin: MediaBin },
RenameMediaBin { bin: String, name: String },
RemoveMediaBin { bin: String },
SetAssetBin { asset_id: AssetId, bin: Option<String> },
```

- `media_bin` is an exact ID lookup. `asset_bin` first requires an existing asset; absence of its map entry returns `Ok(None)`, not a fabricated bin. A dangling referenced bin is an error, not Unfiled. `validate` checks the complete metadata, including unused/empty bins.
- Reuse `validation::id` for bin IDs unchanged: do not trim IDs or require them to differ from asset/clip/track/subtitle IDs. Duplicate bin IDs are invalid. Studio's cross-kind lifetime reservation is intentionally stronger than persisted domain identity uniqueness.
- Canonical names satisfy `name == name.trim()`, are nonblank, have at most 128 `.chars()`, contain no `char::is_control`, and are exactly case-sensitive unique across bins. No Unicode normalization/case folding. `"News"` and `"news"`, and canonically equivalent but byte-distinct Unicode spellings, may coexist. `"All"` and `"Unfiled"` are legal names. Add/Rename trim **before** applying those checks; raw persisted untrimmed names fail validation rather than being repaired on load.
- Add appends to the Vec. Rename preserves ID/order/membership and excludes the bin itself from duplicate-name comparison. Remove requires an existing bin, removes it and every map entry naming it, and preserves other bins' relative order. Set requires an existing asset and, for `Some`, existing bin; insert replaces prior membership, `None` removes the key. Missing-bin remove/rename and unknown-asset unfile are errors, not no-ops.
- Reuse error families: `Error::Limit` for count/length bounds, `Error::Invalid` for duplicate identities/names or malformed canonical names, `Error::NotFound` for missing referenced/requested asset/bin. Error text and competing-error precedence are not public contracts. At document boundaries malformed JSON types/required fields yield `DocumentError::Json`; decoded domain-invalid metadata yields `InvalidProject`.
- Enforce `<=128` bins and `<=4096` membership entries. A BTreeMap represents at most one membership per asset; never claim that validation detects duplicate raw JSON keys already collapsed by serde. Explicit `null`, wrong types and missing required `MediaBin` fields are not empty defaults.
- Actual metadata changes are immutable edits. Failed edits/batches leave the input unchanged. Same canonical rename, same assignment and repeated unfile of an existing Unfiled asset produce an equal Project. They must not consume history, clear redo or advance gesture stamps. Bin edits do not change source ranges, clip references/effects/timing, tracks, captions, markers, notes, duration or files.

## Studio contract

Add `src/studio/media_bins.rs` and register it in `src/studio/mod.rs`:

```rust
pub fn create_media_bin(&mut self, name: String) -> Option<String>;
pub fn rename_media_bin(&mut self, bin: String, name: String);
pub fn remove_media_bin(&mut self, bin: String);
pub fn set_asset_bin(&mut self, asset: AssetId, bin: Option<String>);
```

Each wrapper rejects while `saving`, exposes an `Error:` status and otherwise uses the canonical Edit path. Creation uses the existing lifetime allocator with kind `"bin"`, returns its ID only after a successful changed commit, otherwise `None`. Add all current bin IDs to `remember_ids`; neither New/Open nor Undo/remove permits lifetime reuse. Do not assert an exact numeric sequence or retrofit universal cross-kind domain validation.

One changed command is one snapshot/undo; redo restores full metadata. Preserve selected clip/extra selection/track/playhead and the current base/path/missing diagnostics. Retain existing `changed` preview/playback/export behavior; no media-render optimization is needed. Same-base save keeps history; cross-base save keeps metadata but retains existing history/clipboard clearing. New clears bins. Accepted imports clone the **current** Project and add only an asset, hence are Unfiled irrespective of the current UI filter; ordinary bin revisions must not invalidate queued imports. Existing generation-based New/Open invalidation remains.

## Transient UI contract

New `src/ui/media_bin/named_bins.rs` owns `NamedBinsState` and typed `BinFilter { All, Unfiled, Named(String) }`; add one state field/init/sync hook in `src/ui/mod.rs`. No UI state is serialized or stored as a second editable membership map.

```text
Bin: [All | Unfiled | <named bins in insertion order>]
New bin name [________________] [Create bin]
(selected named bin) Bin name [____________] [Rename bin] [Unfile sources]
Search media...                    <visible>/<total> source files
<existing source rows>
Selected source is hidden by the current bin/search filter: <filename>  (when applicable)
Move to [Unfiled | <named bins>] [Apply]
<existing source monitor / source range / Add / metadata controls>
```

- IDs, not displayed labels, identify filter/combobox widgets (`All`/`Unfiled` cannot collide with named bins of the same visible name). Search retains existing case-insensitive path substring behavior and intersects the active filter. Count numerator is the resulting visible asset count; denominator is the whole catalog count, including missing/unused sources. Empty-filter and empty-search results explain the view, not a deleted catalog.
- Switching filter/search never changes `selected_asset` or implicitly selects the first visible row. Preserve and explicitly label a valid hidden selected source; source-monitor and Move controls still target that labelled source. Existing explicit row selection still changes the source normally. A nonexistent source is not an actionable selection.
- Controls create/rename/Unfile sources live under the **default-closed Manage bins disclosure**; the typed filter remains visible. Ruling after actual regression: always-expanded management displaced existing Apply range/Add at supported sizes, so keep management scroll-reachable while preserving the default source workspace. This is a bounded layout adjustment, not extra persisted state or a redesign. Opening management may reposition the existing outer scroll viewport; scroll upward to the disclosure and downward to source controls as needed.
- Create uses the draft and selects its new named filter only after `Some(id)` success. Rename and `Unfile sources` are available only for the active named filter and target its captured ID. Rename retains the filter; successful removal falls back to All and states that the bin was removed and sources became Unfiled. Explain beside the action that clips/media are not deleted; do not label it media deletion.
- Move-to is a transient `Option<String>` destination for the selected source, with Unfiled plus named choices, never All. Changing/opening the combobox does **not** edit. Only explicit `Apply` calls `set_asset_bin` once; do not change row selection as a side effect. Reload the destination when the selected source or canonical membership changes. After moving out of the active filter, retain and label the newly hidden selected source.
- Name drafts capture `gesture_stamp()` **and** an exact canonical snapshot `(media_bins.clone(), asset_bins.clone())`, with the relevant named ID. Move draft additionally binds selected `AssetId` and its canonical `Asset` identity. Compare again immediately before an action, not just at frame start: stamp catches generation/history ABA; snapshot catches same-ID/direct canonical replacement without a revision. On mismatch discard/reload drafts with a visible notice, never overwrite newer data.
- Sync after poll, including when Media is hidden. Generation change resets to All and clears old drafts; ordinary revision/snapshot change preserves an existing named filter but reloads drafts. A vanished named filter falls back to All. A filter-only change reloads the relevant rename draft without editing Project; do not reset the source-monitor selection.
- Reuse the saving/dialog/pending-save/`AssetDrop` guard for all new mutation widgets and their final dispatch. Existing normal TextEdit focus owns Delete/S/clipboard/Undo text handling; add no global key interception. Keep existing source still/range controls, Add, row double-click, AssetDrop payload and timeline placement semantics. New controls remain scroll-reachable at 1280x900 and 1000x760; no product layout redesign.

## Persistence, rendering and evidence boundaries

Schema stays 2. Old schema-2 missing fields and schema-1 migration produce no bins/memberships, with source inputs unchanged. Save/reopen preserves exact IDs, Vec order, names and map entries; empty collections are omitted. No lossless downgrade promise: older binaries can ignore new fields and lose them on re-save. Exhaustive external `Project` literals require both fields or `..Project::default()`; existing Asset/Clip/Track/Effects interfaces remain unchanged.

Existing validate/load/save/rebase boundaries must reject invalid metadata without publication or silent repair. Rebase changes only `Asset.path`; retain bins and all other ancillary metadata. Existing no-replace, source-as-destination, path containment, missing-source diagnostics and media-byte preservation remain in force.

Valid metadata alone changes no render inputs/arguments/filtergraph/duration; the immutable `TimelineRenderPlan::project()` still contains it. Invalid metadata still fails full validation. Compare graphs using a scene without captions/transitions, whose private per-plan resource paths otherwise differ. Compile-plan equality is not decoded RGBA/PCM/native evidence.

## Ownership and acceptance

1. **Core owner:** `src/timeline/{mod,model,edit,validation,media_bins}.rs`, `src/studio/{mod,media_bins}.rs`, new `tests/media_bins_tests.rs`. Own domain, constructors, wrappers, saving guards, allocator and focused core tests.
2. **UI owner:** `src/ui/{mod,media_bin,tests}.rs`, new `src/ui/media_bin/named_bins.rs`, new `src/ui/tests/media_bins.rs`. Own real-widget tests; no source-monitor/timeline rewrite or core edits.
3. **Independent persistence/controller test owner:** create only `tests/media_bins_document_tests.rs` and `tests/media_bins_studio_tests.rs`; consume frozen public interfaces, report product gaps without editing src or other owners' tests.
4. **Independent reviewers:** separately review core, UI, and persistence/controller evidence; no overlapping product writes. Require concrete findings/closure evidence, not implementation-author self-approval.
5. **Parent:** integration, complete automated gate, fresh-binary native NEW-output save/Open/re-save checks, product evidence/docs and exact-file local checkpoint. This planning task writes only this spec, the matching plan and `.agentteam/named-bins/progress.md`; no Cargo/GUI/delegation/staging/commit.

Acceptance requires the plan's domain boundaries, Unicode/name rules, atomic/no-op/history/saving/ID tests, old-v1/v2/malformed/roundtrip/rebase/media-safety/render-snapshot tests, actual egui filter/draft/Move/guard/source-placement regressions, independent reviews and parent gates. Keep compile/API RED distinct from **compiling behavioral RED**, first-run GREEN and historical evidence; no skips counted as real-media coverage. Missing tools or timeouts are gaps, not passes.

Keep `Cargo.toml`, `Cargo.lock` and `docs/shotcut-filter-inventory.json` byte-identical. Inventory baseline SHA-256: `fea65947d5b3e00553c355c02f2422828429bcae6448ef626bd7013d2ae889f3`. Preserve the upstream denominator (3203 files / 1062 src / 175 filter records / 418 static action IDs / 18 workflow families); bounded BIN/SOURCE evidence cannot close all remaining children or the full conversion.
