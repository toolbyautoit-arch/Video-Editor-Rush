# Missing-Media Search Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Checkboxes distinguish executed evidence from retained acceptance follow-ups, not blanket task approval.

**Goal:** Search an explicit in-base directory and reconnect unique exact-name/strict-metadata candidates as one paths-only Undo transaction.

**Architecture:** Safe bounded document scanner; Studio serial-worker diagnosis/probe/acceptance and lifetime; filesystem-free egui consent/report; independent atomic save cleanup correction.

**Tech Stack:** Rust 2024, current std/serde/egui/FFmpeg; no dependencies/schema changes.

**Spec:** `docs/superpowers/specs/2026-12-07-missing-media-search-design.md` (binding and unchanged). Task briefs under `.agentteam/nextwave/task-{1..5}-brief.md` supply assertions and commands; parent rulings below override earlier draft wording.

## Global Constraints

- Existing worktree `D:/Project/rust/Shotcut/.worktrees/rust-mvp`, branch `rewrite/rust-mvp`, base `d79ed49f8203498c45caf2789b232629de616ee8`. Parent alone commits exact reviewed files; no merge/push/worktree removal/unrelated cleanup.
- One editable canonical Project, unchanged MissingMedia/Studio.missing shapes, no Qt/QML/MLT. Keep Cargo.toml/Cargo.lock/inventory and historical verification/fixtures unchanged. Denominator 3203/1062/175/418/18, 174 Open/1 IN PROGRESS, 28 Partial/147 Missing, full conversion NOT COMPLETE.
- Fresh baseline `.agentteam/nextwave/baseline-tests.log`: actual exit0, 39 targets/476 passed/0 failed/5 ignored. Focused/repeated totals overlap. TDD distinguishes API compile RED, behavioral RED, harness errors and regression coverage.
- Scanner frozen `document_io::search::{Scan {files:Vec<PathBuf>,skipped_links:usize}, Observation {relative:PathBuf,canonical:PathBuf,length:u64,modified:SystemTime}}` derives Clone/Debug/Eq/PartialEq. Public `scan(base:&Path,root:&Path,cancelled:impl Fn()->bool)->Result<Scan,String>`, `observe(base:&Path,candidate:&Path)->Result<Observation,String>`, `validate_root(base:&Path,root:&Path)->Result<PathBuf,String>`. Scan/Observation.relative are BASE-relative portable paths; canonical/validate_root absolute. Observe existing regular file only, relative or safe ordinary absolute input. Root may equal base or relative `.` at controller.
- Reject linked/reparse lexical root/base/ancestors from volume root. Skip/count ALL encountered links without descent. Full sorted scan before probe, max10000 child entries (root excluded), DIRECTORY depth32 (files within depth32 allowed), max64 fresh unavailable IDs. Non-UTF8/cap/read/stat/probe/cancel/unsafe race abort ALL.
- Exact case-sensitive basename including extension using both stored separators; no ranking/hash/metadata ambiguity tie-break. >=2 candidates ambiguous WITHOUT probe; unique mismatch incompatible/skip; other probe failure aborts all. Each unique file probed once, compare independently to all referencing original assets.
- Private handshake spec: PendingSearch full Project/base/generation/revision/ticket/token; Work::MissingSearch root/project/base/tools/cancel; Done::MissingSearch base/result; MissingSearched project/missing/**eligible:BTreeSet<AssetId>**/report. Existing envelope stamps. Public report five usize fields matched/ambiguous/not_found/incompatible/skipped_links. Eligible set+changed paths/count partition checked in acceptance, not live UI diagnosis.
- Reobserve every probed candidate after last probe; original IDs still unavailable; whole-clone validate/diagnose, then root identity/candidate/original/token final checks. No immutable identity/hostile TOCTOU/snapshot-universe uniqueness/hard latency guarantee.
- relinking() means manual OR search; any changed/New/Open/Drop cancels both quietly and clears prior report. Explicit search cancel owns only its pending ticket and sets status; stale ack cannot clear newer state. Report installed AFTER changed() on commit. No-op changes report/status only, not history/revision/dirty/diagnostics/preview/redo.

## Review Focus
1. No canonicalization hiding lexical link/reparse ancestors; safe root equal base and zero-candidate checks (Task1).
2. Fresh diagnostics/duplicate-ID mapping and report partition, not stale public observations (Task2).
3. Ambiguity no-probe, strict classes, unique error aborts whole transaction (Tasks2/5).
4. Final root/candidate/original race, forged outcome, old ticket and cancellation cannot commit partial paths (Tasks2/5).
5. Actual UI consent/freshness/operational/modal guards and text ownership, not only disabled styling (Task3).

## Parent preflight rulings / builder check
- Builder B1: add private eligible BTreeSet; derive changed IDs independently, require subset/known/cap/count consistency, reconstruct exact full Project. Trusted worker observation, not independent UI filesystem proof.
- B2/B3: add validate_root shared helper, validate complete lexical base/root chains before/after and compare same canonical root. Observe stays file-only. Scanner owns all path details, UI no filesystem. Internally generated Windows base prefix adaptation only identity-preserving.
- B4/B5: take only matching pending; call changed before install success report; cancel wins whenever observed after an error; queued cancelled request does not probe.
- UI: exact modal heading `Search missing media`; buttons Cancel/Search and reconnect. Submission closes modal; active progress has explicit `Cancel media search`. No new global Escape shortcut; existing modal Escape pre-submit queues nothing. Native active Escape is NOT promised.
- Private cleanup closure is used by production write_new, not cfg(test)-only; no new public API. Real hard-link publication then injected cleanup error must succeed.
- Plan self-review completed by parent against entire spec: signatures consistent, directory-depth interpretation fixed, added eligible/root checks, removed unimplementable direct UI access to Studio private Work queue (tests must use an observable public/native boundary or record source-inspection-only limitation). No implementation started before this builder check and ruling.

## Disjoint ownership and task steps

All report/log references below are under `.agentteam/nextwave/` unless otherwise specified. Original briefs retain their assertions; checked items are bounded evidence, not a weakening of the binding contract.

### Task 1: Safe bounded scanner
**Files:** src/document_io.rs registration; src/document_io/search.rs; tests/missing_search_document_tests.rs. **Brief:** task-1-brief.md. **Evidence:** scanner-report.md.
- [x] Implement frozen scan/observe/validate_root, bounded sorted BASE-relative enumeration and full-prefix no-link checks.
- [x] Execute 13 tests covering sorted/root-equality/path safety, file/directory/dangling/ancestor links, link skips, hard-link multiplicity, 10000/10001 entries, directory32/33, cancellation, observation changes, induced enumeration/stat failure and immutable sentinels.
- [x] Record missing-API compile RED (E0432), then genuine stub behavior RED (9 failed/4 passed). Corrected fixture timing failure is not a scanner pass. Final scanner/document/relink_document regressions 13+13+6 passed, exit0; scoped fmt recorded in scanner-5188-* logs.
- [ ] Execute non-UTF-8 names on a capable host, a distinct Windows junction/reparse fixture and required-mtime metadata-provider failure. Existing symlink/entry-stat tests do not complete these cases; rejection requirements remain binding.

### Task 2: Cancellable Studio transaction
**Files:** src/studio/missing_search.rs, missing_search/worker.rs, tests/missing_search.rs, mod.rs/workers.rs/relink.rs/tests.rs. **Brief:** task-2-brief.md. **Evidence:** controller-report.md, worker-report.md, review-integration-final.md.
- [x] Implement public report/search/cancel APIs, pinned full-Project/base/stamp/ticket/token handshake and serial-worker fresh eligibility/scan/index/probe cache/final observations/whole-clone diagnosis.
- [x] Validate eligible/count/full Project paths-only delta; one Undo transaction, preserved selection/playhead, cleared preview/redo, report installed after changed(). No-op preserves diagnostics/history/revision/dirty/preview/redo.
- [x] Eight private controller tests exercise forged/stale outcomes, old acknowledgement/new ticket, explicit/lifecycle cancellation, queue failure and reciprocal guards; three private worker tests; all-Studio39 and manual-relink14 passed in scoped reports. Scoped fmt plus later parent gates cover final tree.
- [x] Record genuine controller missing-API compile RED. Subsequent behavior-labelled controller logs are concurrent compile gaps, NOT behavioral RED. Worker visibility failure is also compile-only; private worker tests first executed green. No artificial RED claimed.
- [x] Independent public eligibility/race follow-ups below close fresh-cache, 64/65-ID, no-op history and detectable final-observation evidence gaps.
- [ ] Add deterministic export jobs/active-export accounting assertions when rejected, and queued cancelled/obsolete search proof of zero probes after lifecycle invalidation. Final integration review source-inspects these lower-priority guards; active-child cancellation is not queued-before-probe coverage.

### Task 3: Explicit-consent egui workflow
**Files:** src/ui/media_bin/missing_search.rs, tests/missing_search.rs, media_bin.rs/dialogs.rs/shell.rs/tests.rs; tests/missing_search_ui_followup_tests.rs. **Brief:** task-3-brief.md. **Evidence:** ui-report.md, ui-followup-report.md, review-ui.md, review-new-tests-final.md.
- [x] Implement File action/modal exact heading/label/stable TextEdit/copy/buttons, generated default, untrimmed filesystem-free lexical validation, freshness/operational guards at opener and taken-modal submit, progress/active Cancel/five-count report. Preserve layout/text shortcut ownership; no global Enter/Escape addition.
- [x] Five private RawInput tests cover actual File opener at1000x760, pre-submit Cancel/Escape unchanged document/no enqueue, relative/empty disable, NBSP/trailing-space draft retention/text ownership at1280x900, Project/base/document-path/ABA freshness and genuine competing Help modal.
- [x] Genuine missing-widget behavioral RED (ui-red-opener-2.log,1 failed) precedes implementation; earlier compile error is not RED. Five focused tests first green against then-controller stubs. Early all-UI/lint compile failures remain failures; final-tree gate success is separately parent-attributed below.
- [x] Two public RawInput follow-ups exercise actual opener/submit/serial worker: visible `1 reconnected / 1 ambiguous / 1 not found / 1 incompatible / 0 links skipped`, and actual active Cancel after native-helper started marker. Twice2/0, scoped fmt/strict Clippy green. This is automated egui/native-helper evidence, not native-window Cancel, child reaping or private full-Project proof.
- [ ] Complete full tools/save/export/manual-relink/active-search/pending-save/AssetDrop operational matrix at BOTH opener and actual submit. Implemented guards and other-modal tests do not qualify every branch.
- [ ] Prove accepted exotic absolute root bytes (spaces/NBSP/trailing spaces) at an observable Studio queue boundary. Draft retention and source `PathBuf::from(draft.root.as_str())` are not that oracle; ordinary native absolute submission does not close it.
- [ ] Native-window active `Cancel media search` click while work is pending. Parent search finished too quickly; automated RawInput Cancel is checked above. Active-search Escape is NOT promised.

### Task 4: Atomic publication commit-point P2
**Files:** src/project_io/atomic.rs including private tests. **Brief:** task-4-brief.md. **Evidence:** atomic-report.md, review-atomic.md.
- [x] Real hard-link publication then injected cleanup failure via private production-used closure seam; assert successful result/exact destination, stage-only cleanup, Drop fallback and untouched media. Retain no-overwrite/collision/race tests.
- [x] Genuine cleanup behavior RED in atomic-task4-red-2.log: compiled/executed test fails required Ok after real publication (exit101). Earlier missing-cargo attempt is harness error, not RED.
- [x] After hard_link success ignore ordinary cleanup error/retain Drop; prepublication errors still Err, no destination removal/rollback/rename/overwrite fallback or new public API.
- [x] Final focused5/project_io17/document13 passed, exit0. Independent bounded source review approved; parent final gates supersede historical format/integration failures without erasing them. Persistent unlink denial/power-loss immunity is not established.

### Task 5: Independent worker tests and parent completion gates
**Files:** tests/missing_search_studio_tests.rs and support/missing_search_probe.rs; independent eligibility/race/media/UI-follow-up targets. Existing manual helper unchanged. **Brief:** task-5-brief.md. Parent owns GUI/public docs/final verification/commit. This task is NOT wholly complete while retained acceptance/closure items remain open.

#### Completed independent evidence
- [x] Three public serial-worker contracts: populated exact Project with four matched IDs including duplicate references, strict AV/audio/still parser classes and one-sample mismatch, ambiguity without probes/report partition/one revision/Undo/historical diagnostics; malformed JSON after earlier match aborts all; blocked native-child explicit cancellation then successful next search. Repeats3/0, existing manual8/0, immutable inputs checked (contracts-report.md).
- [x] Windows process witness holds the same child handle, proves alive before cancel and signalled termination without old release, twice. Not independent reaping/join or non-Windows termination evidence. JSON stand-ins qualify parser/worker contracts, not decoded media.
- [x] Honest public-contract chronology: first execution GREEN after concurrent APIs arrived; boolean syntax failure is test-harness error, not product/API RED. No fabricated TDD cycle.
- [x] Four public eligibility tests twice4/0: fresh diagnosis despite stale/empty public missing,64 IDs/one probe/one transaction versus65 rejection before probe, directory original, zero-eligible/not-found/ambiguous no-op preservation including redo/preview and immutable bytes (eligibility-report.md).
- [x] Four deterministic public races twice4/0: earlier compatible and incompatible candidate changes, original reappearance, ordinary root rename/replacement with detectable earlier observation change while final probe blocked. Exact rejection/full Project nonmutation. Not inode identity, general ancestor reparse replacement or preserved-stat hostile-race immunity (races-report.md).
- [x] Genuine FFmpeg AV/audio/still regression: original genuine missing-API RED and real fixture/decode enqueue behavioral RED against empty controller stub; harness/linker errors separate. Final preview-oracle target twice1/0 with FFmpeg9.0.1, actual new preview after search/Redo, None after Undo/error, exact red pixels and24000 stereo f32 frames byte-equal to pre-move decode. Full Project permits only three paths; no physical-device/export/independent mixer claim (real-media-report.md).
- [x] Parent independent per-scope reviews plus review-integration-final.md/review-new-tests-final.md provide bounded acceptance. Eligibility/race and preview/termination-oracle findings have concrete follow-ups; remaining gaps are not inferred passes.

#### Completed parent native and recorded gates
- [x] Parent native larger-window actual File/modal/relative-disabled click/pre-submit Escape; exact1000x760 client valid absolute submission. Hidden filter remains0/6; observed File report `2 reconnected / 1 ambiguous / 1 not found / 1 incompatible / 0 links skipped`. Undo/Redo, first NEW save, Open, SECOND NEW save observed on owned application. Parent-native-observations.md/screenshots supply GUI evidence, not the content auditor. No native active Cancel claim.
- [x] Retain initial persisted audit FAIL on untouched ambiguous.path separator. Existing SAVE document_io::rebase transports ALL asset paths to native spelling; load does NOT rebase. Corrected oracle constructs expected-only native frozen seed, then exactly two semantic path replacements; actual save data is never normalized/trimmed/resolved. Both saves fully compared/raw-identical; non-path data frozen.
- [x] Corrected checker146 memory self-tests and parent final content/selftest artifacts agree with fresh independent auditor review/exit0,13 frozen inputs +7 fixture hashes. Saves each10093bytes SHA256 `eaa118ed2034f4b221bce6aec7bce32fde10f49a133944a3f3856efcccc60d2d`. Checker GUI/process-oracle flags remain false; UI counts come from parent observations, not expected-report fields (review-native-auditor.md).
- [x] Recorded pre-/post-GUI fmt/check/all-target all-feature tests/strict Clippy/build/doc gates green:45 targets,527 passed/0 failed/5 intentional helper ignores, no runtime skips; doc0. See parent-search-verified-* / parent-search-post-gui-* logs and qualified-state JSON:135 Rust/test/Cargo fingerprints; qualified target/debug/shotcut.exe14092288bytes SHA256 `580151925db5d653ddd131b9ebc9f03df0244ddf38653a5c3e6537605778d588`. Repeated counts overlap, not additive; no new Cargo run in this reconciliation.

#### Retained acceptance and parent closure
- [ ] Complete Task3 operational opener/submit and accepted exotic absolute queue-byte matrices; native-window active Cancel remains unobserved. Automated two-test Cancel/report evidence does not close these.
- [ ] Complete Task1 non-UTF-8/distinct-junction/mtime-provider and Task2 export-accounting/queued-obsolete-before-probe cases. Broader lifecycle/ancestor-reparse/hostile preserved-stat matrices are not comprehensively tested. Binding contract unchanged.
- [x] Parent bounded public parity/usage/verification documentation reconciliation accepted by review-docs-public.md and review-docs-provenance.md. Parent goal_progress at exact revision2 advanced to revision3 Running, accepted=false (full criterion not met). Separate full-goal audit explicitly NOT requested because remaining evidence does not support it; this is not durable-goal completion.
- [x] Parent exact30-path local feature commit `07a6c97bcb2f2611806dad5458c713f6259b32df` (base `d79ed49f8203498c45caf2789b232629de616ee8`): committed paths/filtered blobs match staged-state records;135 qualified source/test/Cargo fingerprints,13 protected inputs and binary unchanged. Parent postcommit fmt/check/tests/strict Clippy/build/doc gates real exit0, marker `MISSING_MEDIA_SEARCH_POSTCOMMIT_ALL_GATES_PASSED`,45 groups527/0/5,doc0; content146 self-tests+13 inputs+7 fixture hashes exit0. Main tracked/index state remains unchanged; worktree/index checked read-only. No Cargo/GUI/staging/commit in this docs-only follow-up; no merge/push or full-goal completion.
- [ ] Continue remaining missing slices/full-family gates. Full Rust conversion NOT COMPLETE;18families and inventory unchanged.

## Execution reconciliation (2026-12-07)
Source base `d79ed49f8203498c45caf2789b232629de616ee8`, branch `rewrite/rust-mvp`. Checked items record implemented/executed bounded evidence, not unexecuted matrices; historical failures stay failures, concurrent first-green tests are not retroactive TDD. Sources: scanner/controller/worker/UI/UI-followup/contracts/eligibility/races/real-media/atomic reports, final integration/new-tests/native-auditor reviews, parent-native-observations and pre-/post-GUI gate/content artifacts under `.agentteam/nextwave/`. Only this plan and own report reconciled; binding design/source/Cargo/history/inventory unchanged. Local feature commit/postcommit checkpoint is recorded above; durable-goal closure remains parent-owned/open (Running revision3,accepted=false). Denominator3203/1062/175/418/18;174Open/1IN PROGRESS,28Partial/147Missing; whole conversion NOT COMPLETE.
