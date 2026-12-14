# Chapter Text Implementation Plan
**For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development or superpowers:executing-plans. Unchecked steps are design-time, not evidence.
**Goal:** NEW text; unchanged FFmetadata.
**Architecture:** Sibling encoder/captured format/edit latch.
**Tech Stack:** Rust2024/thiserror/egui, no new dependencies.
**Spec:** `docs/superpowers/specs/2026-12-07-chapter-text-design.md` defines exact APIs/tokens/order.
## Global Constraints
5000-byte text/publisher4MiB; old code/tests/artifacts frozen. Parent alone Cargo/native/commit. Authors TESTS ONLY -> parent API RED -> compile-stubs -> parent assertion RED -> implement; C actual widgets first. No author Cargo/commit/spawn; builder review first/no menu.
## Review Focus
A timing/cap; B ABA; C paths/Escape: named tests below.
## Task 1: A — codec
**Files:** src/chapter_io.rs additive; NEW src/chapter_io/youtube.rs, tests/chapter_text_io_tests.rs.
**Interfaces:** spec ChapterFormat/default/extension, seven-variant YoutubeError/reexports, encode_youtube(&timeline::Project)->Result<Vec<u8>,YoutubeError>; no dispatcher.
- [x] Parent fresh builder review, resolve findings.
- [x] TESTS ONLY `youtube_goldens`:30/1+30000/1001,D900,scrambled600/0/300 C/A/B ->`00:00 A\n00:10 B\n00:20 C\n`, unchanged project. `youtube_validation_order`: Project first/duration/count0..2/tokens+indices/limits/invalid cue+notes.
- [x] `youtube_timing_precedence_and_tail`: both rates,D900:0/299/600 ->emitted_gap index1;0/301/600 ->short_interval index1;0/300/601 ->tail index2; D901 latter succeeds.0/301/600/899,D1200 ->later emitted_gap before true-short. `youtube_wide_boundaries`: recon hour/100h/D-beyond100h/i64::MAX/u32-wide vectors.
- [x] `youtube_titles`: representative edge whitespace/controls/U2028/29/angles, exact Unicode/interior NBSP/punctuation/terminal backslash. `youtube_exact_5000_utf8_boundary`:30/1,D900,0/300/600 labels 😀repeat1024,arepeat882,C ->4096+882+1+21=5000;883 ->OutputLimit. Pin enum default/extensions/derives.
- [x] Parent `cargo test --test chapter_text_io_tests`: API RED/stub/assertion RED/implement/GREEN; `cargo test --test chapter_io_tests`. Review arithmetic/allocation, no injection promise.
## Task 2: B — work
**Files:** src/studio/{chapters,chapter_files,workers}.rs; src/studio/tests.rs mod-only; NEW src/studio/tests/chapter_text.rs.
**Interfaces:** Spec B APIs; old Work/Done unchanged.
- [x] TESTS ONLY `format_capture`: old wrapper/full immutable inputs; `cross_format_aba`: late A success/error/own-stale/base+document/equal-project ABA; `text_queue_retry`: full/disconnected/guards/no video accounting.
- [x] `real_text_worker_protection`: actual Studio/bounded poll/exact bytes/no tools+history changes; sentinel/document/existing+missing media refusal/fresh-name success. `two_workers_one_winner`: independent captures/same path, whole winner/loser error/no stages.
- [x] Parent `cargo test --lib studio::tests::chapter_text`: RED/stub/assertion RED/implement/GREEN plus `cargo test --lib studio::tests::chapters`.
## Task 3: C — modal
**Files:** src/ui/chapter_export.rs; src/ui/dialogs.rs ChapterExport arm only; src/ui/tests.rs mod-only; NEW src/ui/tests/chapter_text.rs.
**Interfaces:** Spec C draft/labels/submit; SourceSnapshot unchanged.
- [x] TESTS ONLY super::markers::Editor: `actual_picker_roundtrip` radio/default/reset/generated switches; `actual_edited_paths` custom/empty/retyped-default/NBSP/spaces/mismatch, both switches exact/empty disabled.
- [x] `actual_text_submit_and_stale`: actual click/type/Export/worker bytes/no tools+history+video change/stale document+ABA/occupied owners. `actual_escape_release`: press Export then Escape+release same batch, no enqueue/output; Cancel no-op.
- [x] Parent `cargo test --lib ui::tests::chapter_text`: widget RED/stub/assertion RED/implement/GREEN plus old ui::tests::chapter_export and ui::tests::chapter_dispatch filters.
## Task 4: Scoped review
- [x] Fresh review spec/RED-GREEN/tokens/order/intent/envelope; parent old-code byte/ownership check; scoped fixes rerun.
## Task 5: Final gates
- [x] Parent runs ALL six commands below through unchanged controller wrapper, all fresh exit 0 before GUI, again post-GUI, and again post-source-commit at recorded HEAD; rerun after source fixes. Fail-fast: capture actual numeric exit immediately and propagate nonzero. Each command/phase records UTC start/end, full HEAD, exact argv/cwd, wrapper hash, tool versions and new slice-specific stdout/stderr logs. Cargo/fmt/Clippy versions use wrapper argv -V, fmt --version, clippy --version; rustc -Vv uses exact stable toolchain executable named by wrapper. Derive fresh target/pass/fail/ignore totals with explicit [regex]::Matches(...) Match objects, never ambient PowerShell $Matches state or baseline totals. Baseline/focused RED-GREEN do not substitute; FFmetadata consumer claim requires actual gate.
  ```text
  cmd.exe /d /c call .agentteam\controller-cargo.cmd fmt --all -- --check
  cmd.exe /d /c call .agentteam\controller-cargo.cmd check --all-targets --all-features
  cmd.exe /d /c call .agentteam\controller-cargo.cmd test --all-targets --all-features -- --nocapture
  cmd.exe /d /c call .agentteam\controller-cargo.cmd clippy --all-targets --all-features -- -D warnings
  cmd.exe /d /c call .agentteam\controller-cargo.cmd build --all-targets --all-features
  cmd.exe /d /c call .agentteam\controller-cargo.cmd test --doc --all-features
  ```
- [x] Parent new .agentteam/chapter-text/fixture+auditor: spec four-file35s native workflow/screenshots/independent readback/corruption checks; no FFmpeg/old edits.
- [ ] YouTube description/player gate OPEN: no authorized account/video, local parser not qualification.
## Task 6: Docs/commit
- [x] Parent new docs/chapter-text-verification.md/current discoverability links only; historical totals intact, MARKER/NOTES/INTERCHANGE Partial.
- [x] Parent status/diff/explicit staging (no target/cache/scratch), gated commit/evidence.

## Execution ledger - reconciled 2026-12-07

Checkmarks record executed local work, not independent RED of every assertion, external acceptance or full Shotcut parity. Binding APIs, contracts and six gate commands above are unchanged. Evidence paths below are under `.agentteam/chapter-text/`. Source-only commit `371668423bb485d8366883c5eb26bc19fd0e0014` contains exactly 12 scoped source/test files (+2176/-11). Full public-doc review and docs-commit evidence are not established here; Task 6 remains unchecked.

- **Tasks 1-3:** Builder/design review is recorded in `review-design.md` and `design-author-report.md`. A API RED lacked three public imports; behavior RED was 1 passed/10 failed, then GREEN 11/0. BC initial API RED also contained B test syntax trouble, not clean missing-API-only evidence. After narrow syntax repair B compiled behavior RED was 4/7, then GREEN 11/0. C first failed all 10 in an invalid legacy-success fixture prerequisite, not widgets. Correcting that prerequisite to assert exact existing terminal-backslash rejection preserved the text fixture/golden; fresh 0/10 RED reached missing radios before C production work. C implementation first ran 8/2; two lifecycle harness fixes (unrelated release-teardown seek; AssetDrop observation before egui end-pass cleanup) retained snapshots/feature assertions, then all 10 passed. Legacy codec/Studio/UI export/UI dispatch filters passed 14/10/2/3. See actual `parent-*-red.log`, `parent-*-green.log`, `task-C-fixture-fix-report.md`, `task-C-harness-fix-report.md`. Later vectors/assertions were not individually driven RED.

- **Task 4:** `review-A.md`, `review-B.md`, `review-C.md`, `review-whole-wave.md`, `review-alias-delta.md` and native/final-check review/delta reports record scoped review. Strict Clippy initially failed on exactly two new-test signature `type_complexity` diagnostics; test-only aliases repaired these without warning suppression/assertion removal. `task-clippy-alias-report.md` retains its reconstruction-based comparison limitation. No allocator-failure injection or exhaustive Unicode claim follows.

- **Task 5 gates:** `parent-pre-gui-exit.json`, `parent-post-gui-exit.json`, `parent-postcommit-exit.json` record fresh all-six exit-0 phases with separate logs/UTC/HEAD/argv/cwd/wrapper hash/versions. Each all-target run has 51 targets, 641 passed, 0 failed, 5 intentional ignores, no runtime SKIP; doc-tests 0. Last phase is at full source HEAD `371668423bb485d8366883c5eb26bc19fd0e0014`. The 158-source fingerprint and binary are identical pre-GUI/post-GUI/post-source-commit (`parent-postcommit-final-check.json`), not a post-docs final-clean claim. Earlier prefix refusal/toolchain-log sharing failure had no successful six-stage run; bounded stable shared-reader correction is recorded in `gate-runner-log-fix-report.md`. Earlier partial fmt/check/test success followed by Clippy failure did not qualify all gates.

- **Task 5 native:** The 35-second fixture, real format/path controls at both specified sizes, actual text export, two NEW Save/Open cycles (`saved.json`, `roundtrip.json`) and independent exact 47-byte UTF-8/LF readback are recorded in native screenshots/readbacks and `parent-native-final-audit.json`. Initial native Open failed on seed ACL read access; a seed-file-only interactive-user Read grant preserved bytes (`native-access-diagnosis.md`, `parent-fixture-read-acl.json`). Tool Unicode typing dropped the astral pair; actual TextEdit clipboard paste/readback matched exact UTF-16 (`parent-native-typed-readback.json`, `parent-native-pasted-readback.json`), not direct-keyboard astral qualification. Immediate inputs-only dismissal inventory **FAILED** on the empty product-created `.shotcut-rust-render` parent. After product closure/process absence, only that verified empty directory was removed by `Directory.Delete(path,false)`, nonrecursively, zero files removed (`parent-native-empty-helper-cleanup.json`). Subsequent final local auditor passed exact four files/all 29 protected hashes; independent builder check passed. No later post-final helper cleanup or post-docs final-clean audit is claimed.

- **Still OPEN:** Authorized YouTube saved-description/player acceptance, all full-parity criteria (MARKER/NOTES/INTERCHANGE remain Partial), and Task 6 complete public-doc review/explicit docs commit. Local output/parser/Rust gates do not discharge external acceptance. Current protected design/historical files were not modified here; no font certification is claimed.

Current checkpoint: review-docs.md records completed independent review of all six public docs plus the design and plan; the upcoming local docs-commit audit checkpoint has not yet occurred.

Local closure checkpoint (point-in-time): source commit `371668423bb485d8366883c5eb26bc19fd0e0014` has recorded successful post-source-commit six-gate evidence; exact eight-file docs commit `59678506026de18e76e6f8835c8c323f1ae22cc1` has `phase:commit`, `ok:true`, `exit:0` evidence in `.agentteam/chapter-text/parent-docs-commit-check.json`, with main tracked clean and the 158-source fingerprint/binary unchanged. This closes only the local Task 6 commit/evidence checkbox: a further docs-only closure commit is upcoming, no Cargo run at the docs HEAD is claimed, checkpoint-tool/helper cleanup remains pending, YouTube acceptance remains unchecked, all full-parity criteria remain OPEN, goal acceptance remains false, and full conversion is incomplete.
