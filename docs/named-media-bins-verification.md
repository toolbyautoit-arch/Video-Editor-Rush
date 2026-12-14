# Persistent named media bins — bounded verification

**Date:** 2026-12-06. **Status:** bounded named-bin subworkflow **Partial**, not Done or full Shotcut parity. Worktree `D:/Project/rust/Shotcut/.worktrees/rust-mvp`, branch `rewrite/rust-mvp`, implementation base `4c1012ae6015f131ff3b74fc57174d6d3a5a96dc`. This record describes actual inspected artifacts, not an implementation plan or release certificate.

## Implemented contract

- Canonical schema-2 `Project.media_bins` is an insertion-ordered list of `{id,name}`; `asset_bins` maps each asset to at most one bin ID. No map entry means **Unfiled**. Empty bins persist; new imports are Unfiled regardless of the active view.
- Create/rename trims surrounding whitespace, then requires a nonblank name of at most **128 Unicode characters**, no control characters and exact case-sensitive uniqueness. There is no Unicode normalization/case folding. Persisted untrimmed names fail validation rather than being repaired. Names All/Unfiled are legal named identities, distinct from typed view sentinels.
- Limits: **128 bins / 4096 memberships**. IDs retain existing nonblank, at-most-128-character, within-bin-namespace uniqueness; Studio additionally reserves generated/loaded IDs for its lifetime. No stronger raw duplicate-JSON-map-key detector is claimed.
- Create/rename/move/remove are immutable canonical metadata edits with undo/redo. Equal/no-op commands preserve redo/history/stamps. **Unfile sources removes the bin and its memberships, never sources, files, clips or source ranges.** Metadata changes do not retime existing clips.
- **Manage bins defaults closed** to preserve compact source controls. Bin/search filters intersect and display visible/whole-catalog counts. Filtering never implicitly retargets selection: a hidden selected source is explicitly labelled and remains the source of Move/monitor/range/Add controls. Move-to selection is only a draft; explicit **Apply** commits it.
- Saving/modal/pending-save/source-drag guards and ordinary text focus remain in effect. Drafts recheck document/history stamps, exact canonical bin metadata and selected asset identity before dispatch; stale drafts reload rather than overwrite newer state.
- Bin fields default empty and are omitted when empty; schema stays **2**. Old schema-2 documents without fields and schema-1 migration yield no bins/memberships. Exhaustive canonical `Project` literals require the new fields or a default update; `Asset`/`Clip` literals are unchanged. **No lossless downgrade:** older binaries can ignore and lose new fields on re-save.

See [usage](usage.md#named-media-bins-active-wave), [design](superpowers/specs/2026-12-06-named-media-bins-design.md) and [plan](superpowers/plans/2026-12-06-named-media-bins-plan.md). Design/plan state intent; the evidence below determines what was actually verified.

## Fresh parent automated gate

The documentation worker inspected `.agentteam/named-bins/run-final-gate.cmd`, `final-gate.log`, `final-tests.log`, `final-fmt.log`, `final-check.log`, `final-clippy.log`, `final-build.log` and `final-doc.log`; it did **not** rerun Cargo. The runner stops on any failed command and the final log records `NAMED_BINS_ALL_GATES_PASSED`.

**Parent post-GUI reconciliation:** after closing the owned GUI, the parent independently ran the complete gate again using `run-post-gui-gate.cmd`; actual exit **0**, with the same **36 targets / 441 passed / 0 failed / 5 ignored**, successful fmt/check/strict Clippy/build and zero doc-tests. `post-gui-{gate,fmt,check,tests,clippy,build,doc}.log` is the later bundle. All **114 Rust/Cargo fingerprints** match `final-source-fingerprints.json`, and all **13 protected input/output entries** match the pre-implementation manifest. The binary hash remains the one below. These counts are separate from the auditor's nine frozen paths and are not extra tests. The parent also reran the corrected persisted-content checker with exit **0** into a new `parent-native-output-audit-corrected.json`, without overwriting the retained initial failure.

```powershell
cargo fmt --all -- --check
cargo check --all-targets --all-features
cargo test --all-targets --all-features -- --nocapture
cargo clippy --all-targets --all-features -- -D warnings
cargo build
cargo test --doc
```

| Gate | Inspected result |
| --- | --- |
| Format check, all-target/all-feature check | Parent gate passed; fmt log is empty, with success established by the fail-fast runner, not empty text alone |
| All-target/all-feature tests | **36 target summaries: 441 passed, 0 failed, 5 ignored**; no runtime skip messages |
| Strict all-target/all-feature Clippy and build | Finished successfully; parent gate passed |
| Doc-tests | **0 tests**, successful command; not documentation-test coverage |

The five intentional subprocess helpers are `analysis::process::tests::native_child_failure`, `native_child_flood`, `native_child_sleep`, `process_child_failure` and `process_child_sleep`. They are not counted as passes. The three new integration targets report **9 core + 8 document + 9 Studio = 26 passes**. These are included in 441, not additional passes.

Inspected binary `target/debug/shotcut.exe`: **13,746,688 bytes**, SHA-256 **`715e38002dac9abb096b9548241e17b531f6812a68a65c8f71370cc013847070`**. The docs worker independently recomputed this hash and both saved-JSON hashes; that is a file check, not independent native process observation.

## Independent reviews and focused evidence

Reports are private workspace evidence under `.agentteam/named-bins/`; they are not required public runtime files.

| Artifact | Actual scope and result |
| --- | --- |
| `review-core.md` | Independent bounded core **PASS**, no blocker found; fresh **106/0/0** focused/adjacent tests across two invocations. Not UI/native/full-suite approval |
| `review-ui.md` and `ui-report.md` | Bounded UI implementation accepted; inspected widget/source/freshness logs, no new blocking product defect. Owner closure: bins **8/0**, source **7/0**, interaction **38/0**, action-time freshness **1/0**. UI reviewer did not rerun Cargo/native |
| `lint-close-report.md` | Closes the UI review's then-open outside-scope `field_reassign_with_default` lint in the core test fixture, without weakening assertions; core target **9/0**, strict all-target Clippy success. Fresh parent strict gate follows it |
| `independent-tests-report.md` | Corrected a dangling transition endpoint in the loaded-ID fixture and retained import fixture/status isolation. Fresh recovery targets **8/0** document and **9/0** Studio, required real PCM probe tools, no successful skip path |
| `review-contract-tests.md` | Accepts credible bounded persistence/controller coverage from public APIs, filesystem and async workers. No rerun by reviewer; compile-plan equality is explicitly not decoded output proof |

The UI disclosure reachability failure was resolved by real wheel scrolling in the widget test; the disclosure had scrolled outside the viewport, not vanished. Management remains default-closed. Automated reachability at 1280x900 and 1000x760 does not prove native all-DPI/minimum-size coverage.

Historical development failures remain distinct: `core-01-api-red.log` is **compile/API RED**, not behavioral RED; `core-02-behavior-red.log` compiled and reported **0/7**, followed by focused **7/0** and extended **9/0**. Earlier broad UI failures and the invalid loaded-transition fixture were not historical passes. The zero-byte `independent-tests-focused-final.log` is not evidence. Recovery green and the final parent gate supersede those failures only for their actual scopes; no blanket TDD certificate is issued.

Review limitations remain: no complete widget/native same-label All/Unfiled collision exercise, not every text-field shortcut, no exhaustive limit cross-product/fuzz, and only representative persistence/rebase combinations. Loaded-ID tests do not independently isolate every allocator mechanism. No bin-specific decoded RGBA/PCM equivalence follows from render-plan graph/input/argument equality, even though the immutable render snapshot retains bin metadata.

## Parent-attributed fresh native observations

Source: `.agentteam/named-bins/final-native-observations.md`. The docs worker read the parent's record and saved files, not the desktop itself. The parent confirmed the actual worktree debug executable for owned **PID 14092**, launched after the fresh gate; initial ordinary-shell launcher attempts were not accepted as native evidence. Captures show a **1296x924** window (1280x900 requested client). Vietnamese glyph boxes are a native font/display limitation, not a data-corruption conclusion.

1. Opened private old-schema-2 `target/named-bins-gui/seed.json`: two catalog sources, green project preview, original caption, empty foreground V2.
2. Created `Nguồn chính`, created a second bin and renamed it to `Dự phòng Rust`; saved canonical Unicode is independently readable in the JSON and expected-name fixture.
3. Explicit Move-to draft then Apply moved selected `segments.mp4` between bins. Moving out of the active view produced **0/2** with the same hidden selected source still labelled; target view showed **1/2**. Source still/range controls stayed separate from the green project monitor.
4. **Unfile sources** removed populated bins without losing catalog/timeline; toolbar Undo restored bins/membership. Redo was clicked during the sequence, but not every intermediate history state was separately persisted or independently causally audited.
5. First-bin filter plus search `green` gave **0/2** and the explicit hidden-source notice; clearing search restored **1/2**, without observed implicit first-row selection.
6. Saved **NEW** `named-final.json`, opened that new file and observed both named options/first-bin view, then saved **SECOND NEW** `named-reopened.json`.
7. **After both saves**, a separate live-only regression collapsed management, selected empty V2 and double-clicked the filtered source row. Inspector showed `studio-clip-3`: **start 0, duration 60, source `[0,60)`, speed 1**. Project monitor became red over green V1. Undo removed it and restored the green project while the source still stayed red; title returned clean. **Neither saved JSON was modified by this append/Undo.**

Representative parent screenshot IDs: `1796573241640008100` (search/hidden selection), `1796573276719256100` (first NEW save), `1796573336913995000` (Open), `1796573379632156200` (second NEW save), `1796573516767675100` (double-click append), `1796573531086875200` (Undo). Capture storage is main-root `D:/Project/rust/Shotcut/.agentteam/computer/`, not this worktree's scratch directory. IDs identify the parent record; they are not a substitute for content checks or a public screenshot bundle.

## Saved-output checks and audit state

Both `target/named-bins-gui/named-final.json` and `named-reopened.json` are **5093 bytes**, SHA-256 **`78456358367e2d0382a0a07b5c3364668def990add6a3c9be512597e7a16c5d2`**. Saved names/order are `studio-bin-1` / `Nguồn chính`, then `studio-bin-2` / `Dự phòng Rust`; only `segments` belongs to bin 1, leaving the second bin empty. Byte equality and canonical metadata inspection support persistence, not executable/process provenance by themselves.

**Independent persisted-JSON audit: PASS, bounded to content/integrity.** The newly completed `.agentteam/named-bins/audit-native-final.json` reports exact type-sensitive parsed non-bin equality with the seed, **without omission/default normalization**; exact expected Unicode bin IDs/order/names/membership; reopened document equality; frozen input/media hashes unchanged; and no unknown outputs in the owned fixture directory. `audit-native-final-integrity.json` records checker exit **0**, empty stderr and protected artifacts unchanged, including the original checker failure. This is an independently produced report inspected by the docs worker, not a rerun by that worker.

Seed versus saved **raw bytes are not identical**: asset object insertion order, bin additions and trailing-newline formatting differ. Non-bin canonical UTF-8 bytes match (SHA-256 `fcc751cad01a6496110f246d2f0e2114fc529a39bd862c584d183b4dba65ccca`); no non-bin field was omitted, added, defaulted or coerced. List order stays strict. Both NEW saved documents themselves have the identical raw hash recorded above.

The initial parent checker exited **1** on runtime-created `.shotcut-rust-render`, before a content acceptance; `parent-native-output-audit.json` remains unchanged. The repaired scratch checker permits **only this exact ordinary empty directory**, rejecting other directories, nonempty runtime directories, regular files, symlinks/reparse points and unknown output files. `audit-native-final-checks.json` reports PASS for that checker validation, with directory edge cases using **in-memory Path doubles**, not physical Windows junction tests. The actual native runtime directory is empty (0 resource leaves).

**Audit limits:** persisted content only; no process/executable provenance, native/UI interaction or causal history is certified. There was no pre-GUI directory snapshot; unknown earlier edits outside frozen files/the owned fixture directory are not certified. Source/media preservation claims apply to the frozen manifest and checked owned directory, not every filesystem path.

Parent reports owned GUI 14092 closed at clean state, then a point-in-time scan found no Shotcut/FFmpeg/ffprobe/ffplay processes, no export stages and no private render-resource leaves; runtime base directory retained. Binary hash was unchanged. This is not a universal leak/reap or cancellation-timing guarantee.

## Local checkpoint closure

Parent committed exactly **22 intended paths (15 Rust/test + 7 docs)** as **`2279ec0d8adb0a674f40b9a4691f370779b9586f`**, `feat: add persistent named media bins`, on `rewrite/rust-mvp`. No scratch logs, private fixtures, target outputs, Cargo dependency changes or filter inventory changes were committed. Immediately afterwards, the tracked worktree and index had no changes; existing untracked `.agentteam/` evidence remained. Main `master` HEAD/ tracked state was unchanged; branch and worktree were retained without merge or push.

Fresh pre-commit `run-checkpoint-01-gate.cmd` exited **0**, again **36 targets / 441 passed / 0 failed / 5 ignored**, fmt/check/strict Clippy/build success and zero doc-tests. This is not an additional test total or a new GUI session. `checkpoint-01-doc-checks.json` checks all **7 UTF-8 documents / 53 local links / 0 errors**, all **114 source fingerprints / 13 protected entries** and the same binary hash. `checkpoint-01-native-audit.json` is a fresh persisted-content **PASS**, command exit **0**, with neither saved document overwritten. A failed inline Python checker attempt supplied no evidence; the corrected on-disk checker above completed successfully. Final plan closure text is a documentation-only follow-up; actual commit hashes and post-commit status are retained in the private progress ledger. No full Shotcut equivalence is implied.

## Explicit remaining gaps and non-goals

- No current native **Add-button** or source-to-timeline **drag/drop**; double-click does not certify them. Existing automated source/placement regressions are separate evidence.
- Native import under an active named filter, same-visible-label sentinels, invalid-name errors, physical same-batch staleness/modal behavior and 1000x760 resize were **not performed**.
- No named-bin decoded export/RGBA/PCM comparison. Graph equality is compile-plan evidence only; no export, acoustic output, A/V-sync, latency, stress, all-DPI/font/device/platform or universal glyph certification.
- Flat one-membership bins are not nesting, reordering, thumbnails, slideshow, proxies, recovery/relink, media deletion, source playback/audio audition or full upstream BIN/SOURCE behavior.
- [Caption/source verification](caption-source-verification.md) remains **historical**: af4 binary, **406/0/5**, 107 fingerprints, 147 content assertions and P2/reliability closure do not transfer to this wave. [Earlier checkpoint](parity-wave-verification.md) and [expansion history](verification.md) remain separate too.
- [Pinned conversion ledger](shotcut-conversion-status.md) remains open at upstream **`5364ad6b3cd083024ea21b6faa477feeeda2875d`**: **3203 tracked files / 1062 src files / 175 filter records / 418 static action IDs / 18 workflow families**. Filter inventory remains **174 Open / 1 IN PROGRESS, 28 Partial / 147 Missing, 0 accepted full-equivalence gates**. Root product license, provenance, redistribution/SBOM/runtime packaging and platform/performance gates remain open.
