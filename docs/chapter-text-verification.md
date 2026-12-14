# Chapter-text export: contract and verification

**December 7, 2026 — bounded Windows development-build evidence, not full Shotcut conversion or YouTube acceptance.** The existing **Export marker chapters...** dialog now offers **YouTube chapter text (.txt)** alongside the unchanged default **FFmetadata (.ffmetadata)**. This is local, export-only interchange: no media embedding, upload, platform API, chapter import or schema change.

All **18 full-conversion families remain open**. The unchanged filter inventory contains **175 metadata records: 174 Open / 1 IN PROGRESS, 28 Partial / 147 Missing, 0 accepted full-equivalence gates**. Marker/notes/interchange remain bounded Partial capabilities. Historical [caption-find](caption-find-verification.md) and [marker/chapter](marker-chapters-verification.md) results are not replaced or added to this wave's counts. See the [conversion matrix](shotcut-conversion-status.md) and [inventory](shotcut-filter-inventory.json).

## Use and format selection

Open **File > Export marker chapters...**. Each new dialog starts in FFmetadata mode. Select **YouTube chapter text (.txt)** for plain text, enter an absolute **NEW-file** destination without quotes, and choose **Export chapter sidecar**. Validation and writing run in the background; this route requires neither FFmpeg nor ffprobe. Cancel or Escape before submission dismisses the draft without exporting. This is not active cancellation of an already accepted worker request.

The generated candidate changes between `chapters.ffmetadata` and `chapters.txt` only while the path remains untouched and equals the prior generated candidate. An actual TextEdit change latches user intent, including deletion to empty or retyping the original default. Thereafter format switches retain the exact typed spelling: spaces, NBSP and mismatched suffixes are not trimmed or rewritten. Empty/relative paths cannot submit. **The selected format, not the filename extension, selects the encoder.** Reopening resets to the FFmetadata default. A changed project/base/document or conflicting operation/input owner can prevent submission; cancel and reopen rather than relying on a stale draft.

The existing FFmetadata encoder, its title restrictions, exact rational tick convention, legacy worker route and 4-MiB publisher bound are unchanged. Its `.txt` suffix does not turn it into chapter text. Text has its own stricter timing/list contract and a separate 5000-byte cap.

## All-markers-or-reject text contract

The pure encoder is `chapter_io::encode_youtube`; the explicit selector is `chapter_io::ChapterFormat`. The controller captures format, project, base, document, path and request identity immutably. No marker is silently removed, merged, truncated, repaired, renamed or supplemented with an invented Intro; the project is not edited.
1. Validate the whole canonical project, then obtain a positive duration **D**. Clips/cues, including hidden ones, establish duration; markers do not. Require at least **3** markers. Canonical limits still apply, including at most **4096** markers and **1024 Unicode scalars** per label.
2. Sort borrowed marker references by `(frame, original index)` without changing storage. Starts must be distinct and inside `[0,D)`; the first original frame must be exactly **0**. Errors retain original marker index/frame.
3. For project rate **N/Q**, emit each start as **floor(frame × Q / N)** whole seconds, using checked wide integer arithmetic, not floating-point rounding. A timestamp may be less than one second early. Every emitted start must be below **360000 seconds (100 hours)**; duration D itself is not capped at 100 hours.
4. Complete the entire emitted-gap pass first: adjacent emitted starts must differ by at least **10 seconds**. Then check every true interval exactly: `(end_frame - start_frame) × Q >= 10 × N`. The last interval ends at the original **D**, not a floored duration. Passing emitted gaps alone is insufficient, including for the tail.
5. Validate all titles before output. Reject empty labels, Unicode whitespace at either edge, control characters, U+2028/U+2029 and `<`/`>`. Preserve accepted Unicode, combining sequences, emoji, interior non-control whitespace, repeated spaces, equal labels, punctuation and terminal backslashes exactly. There is no escaping, trimming, normalization or blanket rejection of format characters.
6. Produce UTF-8 without BOM, CR, header or blank extra line: `MM:SS title` below one hour, otherwise `HH:MM:SS title`, with one **LF after every line, including the last**. The complete output must be **at most 5000 UTF-8 bytes**, including timestamps, spaces and LF. Exactly 5000 is allowed; 5001 is rejected, never truncated. This is a conservative **list-only byte/resource budget**, not validation of a platform's full-description character budget, room for surrounding prose, account eligibility or player acceptance.

Validation is deliberately ordered: whole project/duration/count; structural starts; all timestamp limits; all emitted gaps; all true intervals/tail; all titles; output size/emission. The ten marker reason tokens are `duplicate_start`, `outside_duration`, `first_start`, `timestamp_limit`, `emitted_gap`, `short_interval`, `blank_title`, `edge_whitespace`, `title_control` and `title_angle`. Other errors distinguish project validation, duration, marker count, arithmetic, output limit and allocation.

## Publication, ownership and cancellation boundary

Both formats use the existing protected NEW-only publisher: existing destinations, the current document and present/missing media spellings are protected. No overwrite, external copy or video render is performed. Publication relies on hard-link no-replace support; point-in-time path checks are not a hostile-directory sandbox or stronger power-loss durability guarantee. A successful hard-link is the commit point; stage cleanup is best-effort, with a Drop retry, and persistent cleanup denial can leave a stage file.

A new chapter request rejects conflicting pending operations, but an accepted chapter request does not reciprocally block every legacy Save/video-export/reconnect/search admission. It is a coherent immutable snapshot that may finish after edits/New/Open/Drop. Invalidation and stale cancellation are best-effort: the final freshness-check/publication race is accepted, not eliminated, and there is **no universal no-file-after-cancellation guarantee**. Request envelope identity is checked before pending ownership is taken; late or stale replies cannot mutate newer content. Export does not add history, change the savepoint or count as a video-export job.

## Actual parent gates and source identity

The documentation worker read recorded evidence and ran documentation/hash/log checks; it did **not** run Cargo or the native application. The parent owns the executions below. All three phases ran the six commands listed under reproduction, each with numeric exit **0**:

| Parent phase | Actual UTC interval, December 7 | Source identity | Tests, separately per run |
| --- | --- | --- | --- |
| Pre-GUI | 12:17:23–12:18:57 | Worktree at base `a41a26af014fc2d69d9627d636fa62f7535f74a2` | **51 targets; 641 passed / 0 failed / 5 intentional helper ignores** |
| Post-GUI | 12:40:05–12:41:31 | Same base and same 158-file source fingerprint | **51 targets; 641 / 0 / 5** |
| Post-source-commit | 12:49:03–12:50:28 | `371668423bb485d8366883c5eb26bc19fd0e0014` (`feat: add bounded YouTube chapter text export`) | **51 targets; 641 / 0 / 5** |

Each has **no runtime SKIP**, successful fmt/check/strict Clippy/build, and a separate successful **0-test doc target**. These overlapping runs are **not summed**. The source commit contains the twelve source/test files; its existence alone is not execution evidence. All three state records contain identical **158-file fingerprints** and the identical **14,424,064-byte** executable, SHA-256 `b673a65fb225cc6d8ef0f0d4630241fb2189c6bf33abd90ed64917777291766d`. Native observations used that exact executable, not merely the base commit name.

Evidence is under `.agentteam/chapter-text/`: `parent-pre-gui-{exit,state}.json`, `parent-post-gui-{exit,state}.json`, `parent-postcommit-{exit,state}.json`, their separate `*-{fmt,check,tests,clippy,build,doc}.log` files, and `progress.md`. The exit records retain exact argv/cwd/UTC, numeric exits, tool versions and wrapper SHA-256 `6422e759652c11e79b2e12f714633168e91c14ae9e0e84357f3a53ed0c798fb2`. Recorded Rust is 1.99.1, stable MSVC; Windows development builds are the qualified scope, not Linux/macOS or a supported release.

The observed parent post-GUI `final-check.py` record (`parent-post-gui-final-check.json`) exited **0**, checking live sources, binary, logs and protected content. The checker requires externally identified raw state/exit hash pins and exact expected HEAD. Its trust boundary is explicit: **caller-trusted evidence identity, not signed provenance, authenticated runner origin or cryptographic runner-to-state attestation**. The runner did not record source snapshots or a state hash; fabricated evidence with newly chosen matching pins would not prove origin. Optional comparison is informational, not another phase or GUI proof. See `final-check-provenance-report.md` and `review-final-check-delta.md`.

The actual `parent-postcommit-final-check.json` records **exit 0**, `ok:true`, **phase `check`**, exact source HEAD `371668423bb485d8366883c5eb26bc19fd0e0014`, **158 sources**, the same binary and six zero stage exits. This is the Cargo source-commit gate result; it is tied to source HEAD `3716684`, not to the documentation commit. The separate parent documentation-commit checker `parent-docs-commit-check.json` records **exit 0**, `ok:true`, **phase `commit`**, exact HEAD `59678506026de18e76e6f8835c8c323f1ae22cc1`, 158 sources checked, the same 14,424,064-byte binary, and a read-only check with the main repository tracked/index clean. Its recorded state fingerprint is `f9295c99e67ff7710154aa2c16b5b4f0f343f233e77faf7cab38b6d5f3d05ee0`. This is point-in-time documentation-commit closure evidence, not another Cargo run or a claim that Cargo ran at HEAD `5967850`. This final wording is a documentation-only follow-up: closure uses the exact recorded source fingerprint and binary identity above, without another Cargo gate. The 609/50 and 579/49 historical results remain unchanged; actual YouTube saved-description/player acceptance remains unclaimed.

## Focused tests and bounded review

There are **32 new tests**, counted independently by file/scope, not inferred solely from the aggregate increase and not added again to 641:

| Slice | Actual parent focused result | Coverage |
| --- | --- | --- |
| A — `tests/chapter_text_io_tests.rs` | **11 / 0 / 0**, `parent-A-first-green.log` | Exact rational/Unicode goldens; validation precedence and original indices; floor/gap/tail; hour/100-hour/i64/u32-rate boundaries; exact 5000/5001-byte cases; public format/error contract; unchanged input |
| B — `src/studio/tests/chapter_text.rs` | **11 / 0 / 0**, `parent-B-first-green.log` | Immutable capture; legacy wrapper; cross-format ABA and envelope-before-take; own-stale replies; full/disconnected retry and guards; real no-tools worker; protected existing/document/present/missing media; two independent workers with one complete winner and no stages |
| C — `src/ui/tests/chapter_text.rs` | **10 / 0 / 0**, `parent-C-harness-green.log` | Actual picker/widgets; reset/generated changes; retyped-default/empty/custom spaces/NBSP/suffix mismatch; exact text submit; source/document/ABA guards; occupied owners; Cancel, detached Escape and same-batch Escape/export release |

Separate legacy focused results are codec **14**, Studio chapters **10**, UI export **2** and UI dispatch **3** passed, in the corresponding `parent-legacy-*-green.log` files. The full gate also executes the old real-media FFmetadata consumer target; it is not an external YouTube consumer test.

Retained development failures matter: API RED was followed by assertion RED, but not every later assertion was independently reached. A's first behavior run was **1 passed / 10 failed**, B's **4 / 7**. C first failed at a fixture assumption about legacy terminal-backslash rejection; after correcting only that assumption, all ten actual-widget cases failed at the missing radios. Its first implemented run was **8 passed / 2 failed**: unrelated full-timeline release sought frame 75 and egui end-pass drag cleanup invalidated two harness observations. Narrow new-test harness corrections retained the assertions before the recorded ten-pass run. An initial runner attempt failed before stages on shared-log reading; a later source-qualified attempt passed tests but Clippy exited **101** on two new-test type-complexity signatures, so build/doc were not run. Test type aliases, not warning suppression, fixed it before the fresh pre-GUI six-gate run. These failed/partial attempts are not relabeled as successful gates.
`review-A.md`, `review-B.md`, `review-C.md`, `review-whole-wave.md` and `review-alias-delta.md` report bounded acceptance without blocking integration defects, not universal absence of defects. Open nonblocking **P3** evidence/maintenance gaps remain:
- Hour formatting and exact 5000/5001 cap are tested separately, not in one mixed/hour exact-boundary case.
- Untouched generated-path switching after base retarget/staleness is correct on inspection but not directly covered; no permanent-stale latch guarantee is inferred.
- Owner acquisition uses ruler color/row geometry; exact TextEdit readback uses public egui undoer stabilization. Layout/egui changes may require harness maintenance.
- Full history contents, forced simultaneous publication contention, allocation-failure injection, exhaustive Unicode, performance and the native layout/ownership matrix were not established. Arithmetic/allocation errors are structurally pinned, not both induced by resource fault injection.

## Native observations, exact outputs and retained failures

The parent actually operated **PID 13176**, executable `D:/Project/rust/Shotcut/.worktrees/rust-mvp/target/debug/shotcut.exe`. Guarded resize records measured **1000×760 and 1280×900 client areas at DPI 96**, selecting the real decorated application window and rejecting auxiliaries. See `parent-native-process.json`, `parent-native-1000x760.jsonl`, `parent-native-1280x900.jsonl` and the action ledger in `progress.md`.

At 1000×760 the parent observed default FFmetadata, text -> FFmetadata -> text generated-path changes, then Cancel. At 1280×900 reopening restored FFmetadata/default; retyping the default latched intent across a suffix-mismatching format switch, and a Unicode path remained unchanged when switched to FFmetadata. Escape dismissed that draft. The parent then explicitly chose text and exported to the exact Unicode path, saved NEW `saved.json`, opened it, saved NEW `roundtrip.json`, opened that, and observed the original profile/markers. Native Cancel/Escape here are ordinary pre-submit dismissals, **not** a native same-frame Escape/release race or forced stale-job cancellation experiment.

The 30/1 project has cue `[0,1050)` (35 seconds) and markers at frames 0/300/600. The emitted starts are 0/10/20 seconds; true intervals are 10/10/15 seconds. The exact exported file `target/chapter-text-gui/chapters café 😀.txt` is **47 bytes**, SHA-256 `78fc27f143b0298f7c8c8e561fc6bcbd3a04378f399c835c9f1ce29855ea931d`:
```text
00:00 Intro café
00:10 A=B;C#D
00:20 Fin 😀
```

There is one final LF, no BOM/CR/extra blank line. Both actual NEW saves are **1291 bytes**, SHA-256 `9f3461cda42b87810d3bc68986fef712a8c35c2a90ee380d97d041ca98f78eea`. The frozen seed remains **1384 bytes**, SHA-256 `4c5bff699592a32550124f290747de76f17ee339fa7e9faf3605ab5d36b31754`. Independent full typed JSON comparison accounts only for omission of the four exact empty serde fields `source_ranges`, `media_bins`, `asset_bins`, `transitions`; it does not merely compare marker count/profile. `review-native-execution.md` separates content comparison from parent-attributed GUI/process provenance.

The following failures and interventions are retained, not rewritten as successful first attempts:
- **First native Open: access denied (OS error 5).** Read-only Win32 token/AccessCheck diagnosis proved the exact seed's protected DACL denied FILE_GENERIC_READ to the medium-integrity limited native token (Administrators SID deny-only), while the elevated parent could read it. Ancestor traversal/output creation were already allowed. The parent added **Read only** for interactive SID `S-1-5-21-2374936327-1532681059-851821055-1001` to **that exact seed file only**, recording before/after SDDL and identical seed SHA-256. No recursive grant, directory/product edit or elevation workaround is credited. See `native-access-diagnosis.md`, `parent-fixture-read-acl.json`.
- **Synthetic emoji input failed.** Actual TextEdit Ctrl+A/C readback after SendInput Unicode typing lost U+1F600 (`parent-native-typed-readback.json`, `matches:false`). Subsequent OS clipboard paste and actual TextEdit readback preserved the exact UTF-16 sequence (`parent-native-pasted-readback.json`, `matches:true`), followed by the exact Unicode output filename. This qualifies pasted path preservation, **not** native keyboard astral entry, a proven SendInput/winit cause or universal font/glyph coverage.
- **Immediate dismissal audit failed exact inventory.** `parent-native-dismissal-audit.json` records failure, not PASS: the subtitle preview created an empty `.shotcut-rust-render` shared runtime parent. It was not a chapter publication stage. The application later closed; the parent confirmed its process absent and removed **only that ordinary empty directory**, nonrecursively with `Directory.Delete(path,false)`, **zero files removed**. No recursive cleanup, ignored path or automatic app-cleanup guarantee is claimed. See `native-runtime-directory.md`, `parent-native-empty-helper-cleanup.json`.

Only after that explicit cleanup did `parent-native-final-audit.json` pass with **exactly four fixture files**, complete seed/saved/roundtrip JSON and literal 47-byte text checks, plus **29 protected historical entries unchanged**. `parent-native-builder-check.json` also records success. The independent auditor explicitly reports `content_only:true`, `gui_verified:false`, `process_verified:false`, `product_verified:false`: it neither launches the app nor proves artifact origin. Its memory-only selftest has **21 positive cases / 349 rejected mutations**, not filesystem-safety, GUI or platform qualification.

## Reproduction and remaining acceptance gates

Close the running Windows executable before rebuilding. The parent's unchanged controller wrapper ran each command below in each recorded phase, with separate logs and freshly parsed totals:
```powershell
cmd.exe /d /c call .agentteam\controller-cargo.cmd fmt --all -- --check
cmd.exe /d /c call .agentteam\controller-cargo.cmd check --all-targets --all-features
cmd.exe /d /c call .agentteam\controller-cargo.cmd test --all-targets --all-features -- --nocapture
cmd.exe /d /c call .agentteam\controller-cargo.cmd clippy --all-targets --all-features -- -D warnings
cmd.exe /d /c call .agentteam\controller-cargo.cmd build --all-targets --all-features
cmd.exe /d /c call .agentteam\controller-cargo.cmd test --doc --all-features
```

The equivalent public commands are `cargo` followed by the same arguments; the `.agentteam` wrapper/evidence are local development artifacts, not packaged runtime dependencies. Inspect output: a successful Cargo exit with runtime SKIP is not real-media verification. Do not overwrite frozen evidence or existing destinations when repeating a native run; use a separately bounded fresh fixture and preserve failed attempts.

**OPEN:** actual YouTube saved-description/player acceptance requires an authorized account/video and a separate observed external-consumer gate. No such run occurred. Local exact bytes, a local parser, a UI label or an FFmetadata consumer cannot establish platform eligibility, saved-description preservation or automatic player chapters. Full Shotcut/MLT interchange, universal Unicode display/input, cross-platform qualification and complete conversion remain outside this evidence.

Related: [general usage](usage.md), [historical marker/chapter contract](marker-chapters-verification.md), [historical caption-find evidence](caption-find-verification.md), [verification history](verification.md), [chapter-text design](superpowers/specs/2026-12-07-chapter-text-design.md), [implementation plan](superpowers/plans/2026-12-07-chapter-text-plan.md).
