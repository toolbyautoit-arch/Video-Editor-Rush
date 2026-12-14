# Missing-media search: bounded verification record

**2026-12-07 — Partial, not full Shotcut parity.** The qualification below
historically covered the edited `rewrite/rust-mvp` tree based on
**d79ed49f8203498c45caf2789b232629de616ee8**. That bounded feature is now
locally committed as **07a6c97bcb2f2611806dad5458c713f6259b32df**.
Historical verification documents are unchanged. Neither the earlier documentation
reconciliation nor this checkpoint-only update ran Cargo or interacted with the
GUI; implementation executions, including postcommit gates, and native observations
are attributed to their recorded owners.

## Qualified artifact and gate

The parent qualified the tree before and after its native session: **527 passed,
0 failed, 5 intentional child-helper ignores, 45 targets/result groups, no runtime
SKIP lines** in each full run. Ignored helpers are `native_child_failure`,
`native_child_flood`, `native_child_sleep`, `process_child_failure` and
`process_child_sleep`; they are not missing-search coverage. Earlier whole-suite
milestones were **476**, then **517**, not the final 527. Focused counts below
are overlapping subsets of the suite, not additional totals.

Both parent gates exited **0**: `cargo fmt --all -- --check`,
`cargo check --all-targets --all-features`,
`cargo test --all-targets --all-features -- --nocapture`,
`cargo clippy --all-targets --all-features -- -D warnings`, `cargo build`, and
`cargo test --doc`. Doc-tests ran **0 tests**, successfully, not API-example
coverage. Scripts/logs use `parent-search-verified-*` and
`parent-search-post-gui-*` under `.agentteam/nextwave/`.

The qualified `target/debug/shotcut.exe` is **14,092,288 bytes**, SHA-256
`580151925db5d653ddd131b9ebc9f03df0244ddf38653a5c3e6537605778d588`.
The [qualified-state manifest](../.agentteam/nextwave/parent-search-qualified-state.json)
contains **135 Rust/test/Cargo fingerprints** from the historical qualification;
these remain unchanged at the local checkpoint. Selected scoped-review source identities:

| File | SHA-256 |
|---|---|
| `src/document_io/search.rs` | `3a443911ad2bb596b234b1021c7f60448caf334568650c546031ab8fb1429fac` |
| `src/studio/missing_search.rs` | `6b75036bf445441b579eddd1676aff2bf33f56e51ccef12d792fc018fbe0981d` |
| `src/studio/missing_search/worker.rs` | `73791f256a9ba753d2bde767ce2b6c4d181a8fb63a759814396ba9b71c104cdd` |
| `src/ui/media_bin/missing_search.rs` | `e50ae1a86ee4d9be1fc24fb5c6dd7159271e435dc5eadc3db6057a194785e506` |
| `src/project_io/atomic.rs` | `0ae3e18c5a299c03366a0cf95775a344a04222d0f4bfa27ef30e88e5c8ba9ee7` |
| `tests/missing_search_studio_tests.rs` | `49fbe2b1570324e5a55283991931c1d01b4ecaf540ddca2815858f1024a53983` |
| `tests/missing_search_media_tests.rs` | `5abdaf090ec0a6a7ba4c0525804a8387b40071e9693ea380d05c8746d96936ff` |
| `tests/missing_search_eligibility_tests.rs` | `822d720463bf533c4b93cb40465a44191a4d58523856f8c26e997760e75823e0` |
| `tests/missing_search_race_tests.rs` | `b419f39cb3bafdc574a8e5f5ed1ac3b93049d44c0d711f77c30516cffa412cde` |
| `tests/missing_search_ui_followup_tests.rs` | `9ac7f3f3dbf04eba7c4f22e206dc8a340ca87539530e5624123a5e1b79c97f5a` |

Native fixture `target/missing-search-gui/seed.json`: **10,085 bytes**, SHA-256
`62a011db59e42ddb58f5a2ce3009666392e071079c48f2926ade7d6b44ee9991`;
its `SHA256.json`: `c9578a901d5319bbccba0377abeb03e88b68a113dbadb7cc78be3faca88d13a0`.
Older review snapshots remain historical, not current-source identities.

## Local checkpoint (parent-owned commit and postcommit proof)

Local feature commit **07a6c97bcb2f2611806dad5458c713f6259b32df** has parent
**d79ed49f8203498c45caf2789b232629de616ee8**. Its exact **30-path** diff agrees
with `parent-search-staged-state.json`: every committed Git blob matches the
recorded staged **filtered** blob identity, and all 30 raw file hashes/lengths
matched before this docs-only follow-up. The two documentation files updated
here consequently differ from their committed snapshots; no source changes,
staging, commit, merge or push occur in this follow-up. Read-only checks also
confirm all **135** qualified source/test/Cargo fingerprints, **13** protected
inputs and the qualified executable hash/length above remain unchanged. The
qualified manifest's 135 count is distinct from any broader final file inventory.

The parent reports real postcommit exit **0** and marker
`MISSING_MEDIA_SEARCH_POSTCOMMIT_ALL_GATES_PASSED`. Read-back of
`run-parent-search-postcommit-gate.cmd` and `parent-search-postcommit-*` logs
confirms the same six gate commands listed above: **45** result groups,
**527 passed / 0 failed / 5 intentional helper ignores**, no runtime SKIP lines;
doc-tests **0**. Counts overlap earlier runs, not additional coverage.
Postcommit content/selftest JSON records **146** memory-only self-tests and
**13** frozen inputs + **7** fixture hashes, both `ok: true`; the parent records
exit **0**. Both saves retain the exact hash/length recorded below. This is content proof,
not GUI/process provenance, and does not erase the retained initial audit FAIL.

This local checkpoint closes only the feature commit/postcommit bookkeeping.
Remaining matrices below stay open; full conversion is **NOT COMPLETE**.
The durable goal remains **Running, revision 3, accepted=false**; no full-goal
finish/audit is asserted or requested by this documentation update.

## Behavior and evidence boundary

The [binding design](superpowers/specs/2026-12-07-missing-media-search-design.md)
defines explicit one-phase consent: search an existing directory equal to or
beneath the project base and reconnect only a unique exact, case-sensitive
filename whose complete modeled Asset metadata matches, ignoring only path.
Filename/metadata equality is **not content identity**. No schema/dependency,
second editable project/catalog, copy, overwrite or media-content change is added.

The scan completes before probes; metadata/relative paths do not rank ambiguity.
Unsafe roots/ancestors are rejected; encountered links/reparse entries are skipped.
Limits are **10,000 entries, directory depth 32, 64 freshly unavailable AssetIds**.
Duplicate old paths retain distinct IDs. Errors/cancellation abort the batch,
never publish partial success. Controller roots may be safe relative paths;
the UI requires absolute input and preserves typed bytes without trimming.

Acceptance checks ticket/generation/revision/base/token/full Project provenance,
reconstructs paths-only equality, and commits one Undo transaction. A successful
no-op installs only transient status/counts, not new diagnostics/history/dirty
state/revision. Reports are neither serialized nor historical filesystem truth.
Selection, seek and media filters do not narrow scope. Stat/chain checks reduce
detectable races; no immutable-handle snapshot, preserved-stat hostile immunity,
current-universe uniqueness after enumeration, or hard latency bound is claimed.

## Focused executed coverage (overlapping suite subsets)

| Area | Tests | Recorded scope |
|---|---:|---|
| Public scanner API | 13 | Guarded roots, deterministic traversal, limits/links/errors |
| Private controller | 8 | Provenance, forged replies, history/no-op/cancel/guards |
| Private worker | 3 | Worker-specific classification and execution |
| UI unit/RawInput | 5 | Actual File/modal dispatch, stale draft and scoped guards |
| Public native contracts | 3 | Mixed transaction, parser-failure atomicity, cancellation |
| Fresh eligibility | 4 | Fresh diagnosis, 64/65 IDs, non-file originals, no-ops |
| Concurrent races | 4 | Blocked-probe candidate/original changes; atomic rejection |
| Public UI follow-up | 2 | Actual report and active Cancel through widget dispatch |
| Genuine FFmpeg media | 1 | AV/audio/still metadata and post-search/Redo decoding |

The independent atomic module has **five actual tests**: cleanup-failure success,
stage-only cleanup, existing-destination refusal, competing publication, and
staging/destination collision. Successful hard-link publication is the commit
point: subsequent unlink failure returns success, preserves exact destination
bytes, and uses best-effort Drop cleanup. Pre-publication errors still fail; no
copy/rename/overwrite fallback or stronger power-loss durability claim follows.

### Test-first chronology and independent review

Retained logs distinguish **API RED** (missing methods/types), **behavior RED**
(executed assertions against incomplete behavior), **harness errors** (PATH,
linker, syntax/fixture setup), and **concurrent first-green/regression** coverage.
Scanner and genuine-media records include API/behavior RED; controller files
named `behavior-red` are concurrent compile gaps, **not** executed behavior RED.
The UI opener and atomic cleanup have actual assertion RED. Native contracts,
private worker and race tests do not invent a behavior-RED execution. All earlier
failures remain retained; none is relabeled as the final integrated PASS.

Independent scanner, UI, atomic, final integration and new-test reviews were
bounded approvals, not whole-product certification. Two **P2 test-oracle findings
were fixed and re-reviewed**: fresh preview now requires immediate/post-error
Undo `None`, then actual newly published `Some` beyond the acceptance/Redo clear
revision; cached red or a clear-only bump cannot pass. Windows cancellation opens
the blocked child **while alive**, retains the **same process handle** across
cancel, and requires `WAIT_TIMEOUT` → `WAIT_OBJECT_0`. This proves that child's
termination, not generic cross-platform kill/reap, wait/join correctness or PID
reuse safety from numeric PID alone. Neither oracle strengthening is production
behavior RED. Fresh focused runs supplement the parent full gates.

## Genuine-media evidence, separate from native screenshots

Real FFmpeg **9.0.1-full_build** generated AV **FFV1 + PCM**, audio WAV and PNG;
actual ffprobe/full Asset matching accepted **three** paths. Full Project equality
preserved **15/2..45/2** source range and non-path fields. This is a different
fixture from the GUI seed's **15/2..91/2**. Frozen sources/JSON remained unchanged.

After search and Redo, newly published public preview and timeline decode centers
were **[253,0,0,255]**, 160×90. Undo cleared pixels and remained `None` after the
missing-source error. Search publication was **revision 3 > 2** clear baseline;
Redo **6 > 5**. Real audio was **24,000 stereo f32 frames / 192,000 bytes**,
finite/non-silent/bounded and byte-equal to the materialized pre-move reference:
**RMS 0.069894743; peak 0.132082313**. This is unchanged-decoding regression,
not independent analytic mixer correctness, physical listening/A/V sync or
export audibility. The hidden still is referenced/probed, not visually qualified.

## Parent-attributed native interaction

The parent operated a larger window and exact **1000×760 client**. Direct
launcher **PID 9744** did not survive the command-host boundary: no GUI proof.
Detached **PID 9472** was the valid responding application, subsequently closed.
Two SendInput clicks failed with **OS87**; corrected tool-supported background
**PostMessage** clicks produced screenshot-observed widget effects, not proof of
physical pointer delivery. Keys/Unicode used the ordinary key/type tools.

With `no-such-source` hiding media (**0/6**), relative input was invalid,
disabled submit left the modal unchanged, and pre-submit Escape closed it.
Absolute-root submission produced the visible report **2 matched / 1 ambiguous /
1 not found / 1 incompatible / 0 links skipped**, 3 missing and red monitor.
Undo showed **5 missing, blank/error preview**; Redo **3 missing, red**. Native
search was too fast for active Cancel; helper/RawInput tests are separate proof.

The parent saved to NEW `target/missing-search-gui/search-reconnected.json`,
opened it, then saved to SECOND NEW `search-reopened.json`. Both initially absent
outputs are **10,093 bytes**, raw-byte equal, SHA-256
`eaa118ed2034f4b221bce6aec7bce32fde10f49a133944a3f3856efcccc60d2d`.
Screenshots establish actions; persisted-content audit cannot establish origin.

### Retained failure and corrected strict persisted-content oracle

The initial parent audit **FAILED** at `$.project.assets.ambiguous.path`;
`parent-search-native-content.json` retains it. Existing **SAVE** rebases **all**
Asset paths into native separator spelling, including unmatched IDs; **LOAD does
not** perform this transformation. Only the scratch expectation was corrected:
apply native transport to all frozen seed Asset paths, then the **two semantic
path changes**. Actual saves were **never normalized, rewritten or substituted**.

Corrected checker SHA-256:
`532d53c091bf35602e8292b781ff5d551d198c4bada793b817a84c5d05f91889`.
The prior `ec8b6eee791b9e83d0a42bc99043af5979b8dc1ae1a190efd030bbcd6bb94a90`
is different, not the corrected script identity. The corrected checker passed
**146 memory-only self-tests** and strict full typed/allowlist audits of **13
original inputs + 7 fixture files**, plus both actual saves: parent and independent
reruns exited **0**. Exact keys/types/values/order/raw-byte equality/frozen hashes
are checked. It explicitly disclaims GUI/process provenance. Initial FAIL remains.

Parent cleanup recorded **40 generated helper files** removed from
`target/missing-search-contract-tests`, `target/missing-search-race-tests` and
`target/missing-search-ui-followup-native`, no live helper in those roots.
The owned GUI was closed; the follow-up process scan found no Shotcut/FFmpeg/
ffprobe/helper left. Frozen `target/missing-search-gui` and both saves remain.

## Remaining gaps and parity accounting

- Full opener **and** submit guard matrix: tools, Save/Export/manual/search,
  pending-save intent, alternate modal and AssetDrop is not all executed.
- Exact exotic accepted absolute spellings at the queued UI-root boundary remain
  incomplete; rejected-input tests do not prove accepted-byte transport.
- Export-job accounting and queued cancelled/obsolete search before any probe
  remain source-inspected, not complete runtime coverage.
- Junction-specific, non-UTF-8 and specific `modified()`-provider failure cases
  were unexecuted; symlink/length-change tests are not those cases.
- No full native slow-scan/cancel/race/export, all-DPI/device, physical playback/
  listening/sync or general still-content quality qualification.

Upstream remains pinned to **5364ad6b3cd083024ea21b6faa477feeeda2875d**.
Unchanged **18-family / 175-record** inventory: **174 Open / 1 IN PROGRESS**,
**28 Partial / 147 Missing**, **0 accepted full-equivalence gates**. This bounded
slice does not close those denominators or complete the Rust conversion.

## Evidence navigation

Primary records: [native observations](../.agentteam/nextwave/parent-native-observations.md),
[genuine media](../.agentteam/nextwave/real-media-report.md),
[contracts](../.agentteam/nextwave/contracts-report.md),
[eligibility](../.agentteam/nextwave/eligibility-report.md),
[races](../.agentteam/nextwave/races-report.md),
[native fixture](../.agentteam/nextwave/native-fixture-report.md),
[final integration](../.agentteam/nextwave/review-integration-final.md),
[new tests](../.agentteam/nextwave/review-new-tests-final.md), and
[auditor review](../.agentteam/nextwave/review-native-auditor.md).
Local scratch links supplement this self-contained public record, not its scope.
