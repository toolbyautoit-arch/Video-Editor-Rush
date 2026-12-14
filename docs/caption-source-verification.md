# Caption gestures and source ranges — active verification

**2026-12-06: bounded caption/source observations accepted; overall conversion remains Partial.** Caption body move/edge trim, canonical source In/Out shared by append/drop, and a separate decoded still source monitor have automated, review and bounded final-binary evidence. Acceptance is limited to the cases below, not every native event or workflow. Full Rust/FFmpeg, no Qt/QML/MLT bridge. All 18 conversion families / 175 filter metadata records remain unclosed.

## Identity and evidence boundary

Worktree `D:/Project/rust/Shotcut/.worktrees/rust-mvp`, branch `rewrite/rust-mvp`, prior accepted checkpoint `5430fd445febb4e7c0fc3467a3f7917db20acbd4`. [Prior-wave verification](parity-wave-verification.md) remains history: 361/0/5 tests across 30 targets, `313cf...` binary and 143/143 decoded checks do not qualify this wave. [Earlier expansion](verification.md) is historical too.

| Integrated snapshot | Recorded evidence | Boundary |
| --- | --- | --- |
| Initial caption/source | Parent gate: **400 passed / 0 failed / 5 intentional helper ignores, 33 targets**, no runtime skips; fmt/check/doc-tests (0 tests)/strict Clippy/build passed. Binary SHA-256 `f9d78e8b246d03ba35c5b304b4f33d367cc1b92a7be43e4c2f3977c74cdd8cc2` | Initial native/export audit **135 = 103 + 32** belongs to this binary only |
| After source-monitor P2 fix | Parent reports **403/0/5 across 33 targets**, binary prefix `5089...` | Later caption P2 source fixes invalidate this as the final gate; no transfer of initial-binary native certification |
| Final frozen sources, post-GUI gate | Parent reran `.agentteam/final-gate.cmd`, `check --all-targets` and `test --doc` after closing the GUI: all exit 0. **406 passed / 0 failed / 5 intentional helper ignores across 33 targets**, no runtime SKIP lines; `ALL_GATES_PASSED`. fmt/fmt-check, strict all-target/all-feature Clippy `-D warnings`, build/check passed; doc-tests **0 tests** | Final binary SHA-256 **`af4c8dda192d4c85333362cdc973ed3a87390bc1d974226836c46b8c08656a26`**; all **107** frozen Rust/Cargo fingerprints still match. Bounded native observations and final-file audit are separate evidence below |

Current logs: `.agentteam/caption-source/closure-{gate,check,doc}-20261206.log` and `.agentteam/final-{tests,clippy,build}.log`. Previous versions of those three final logs are archived under `.agentteam/caption-source/pre-closure-gate-20261206/`; earlier controller logs remain historical. The documentation worker parsed the current 33 test summaries and found **406/0/5**, with no runtime skips; the five ignores are intentional subprocess helpers, not five additional passed top-level tests. Zero doc-tests is not documentation test coverage. Numeric command exits and GUI closure are parent-reported; the retained logs show the success marker and successful profiles/summaries.

Source identity is recorded in `.agentteam/caption-source/final-source-fingerprints.txt`; this reconciliation rehashed all 107 entries and the executable without changing them. Hashes establish on-disk identity, not a cryptographic build or running-process attestation. This documentation task read the current docs, review/closure reports, logs and saved contact sheets; it ran no Cargo, native GUI or media decoding.

## Bounded test and review evidence

| Gate | Observed/supplied evidence | Remaining boundary |
| --- | --- | --- |
| Backend ranges / persistence / placement | Independent backend review **PASS**: 74 existing tests plus 5 public-API harness tests (**79 total**) and 1,600 rational combinations. Covers default/normalization, exact bounds, atomic rollback, old-document/save/rebase, unchanged clips, neutral shared placement and guards | Automated/API evidence does not independently establish native insertion history |
| Source controls / still worker | Source reviewer P2 **CLOSED** for reviewed bytes. Same-frame old-paint bug: owner behavioral RED 2 failures to GREEN 2; independent unchanged regression and private harness **7/7** passed after fix. Full stale-identity/origin matrix, latest-only cancellation, Drop, guards, fractional controls and clipping exercised | Injected pixels/thread harness do not prove process-reap timing; real decode and bounded native observations are separate |
| Caption gesture / cancellation | Both P2 findings **independently CLOSED**: same-batch Escape ordering and i64::MAX ruler overflow. Original private probes **7/0**, interaction suite **38/0**, focused regressions **2/0**, exit 0; reviewed hashes match owner fixes. Owner RED 2 → GREEN 2 and UI 74/0 precede this closure | Automated coalesced-event coverage is not a physical same-batch Escape demonstration; no decoded ghost-pixel or successful async Open-ordering claim |
| Self-contained source-color reliability | Owner **1/0** focused real-FFmpeg test and **74/0** UI suite; independent reliability follow-up **accepted, 1 passed / 0 failed / 0 ignored**, exit 0, no runtime SKIPs. Required configured tools, exclusive private RAII fixtures, finite waits/12-second operation watchdogs; source red/blue at 320x180 is distinct from independently rendered project green. Fixture directories **0 before / 0 after**; production worker prefix unchanged | **First-run GREEN reliability refactor, not a demonstrated behavioral RED→GREEN fix.** Independent follow-up accepted; one finite synthetic media case, not stress/acoustic/platform certification |

Closure sources: `.agentteam/caption-source/review-source-ui.md:66-72`, `continuation-evidence-review.md` and `closure-reconciliation-audit.md`. Their stale-doc finding concerns the now-accepted reliability follow-up, not a reopened source-monitor P2. Their earlier native-pending qualifications were outside those read-only reviews; the later parent observations below are assessed separately.

## Final-binary native observations — accepted only within these cases

The parent directly observed **af4c8...**, PID **16104**, worktree `target/debug/shotcut.exe`, creation time **17:19:02**, and reports NEW final Save As/export/Open/re-save operations. Process identity and operation history are **parent attribution**. Neither the output audit nor a screenshot independently establishes the complete executable-to-process-to-output chain.

| Bounded parent-native case | Readable result / corroboration |
| --- | --- |
| Caption left trim / body move / right trim / Undo | Original `[10,40)`; left `[15,40)`, body `[15,45)`, right `[10,45)`, Undo `[10,40)`. Inspector values are readable in `.agentteam/caption-source/closure-caption-inspectors.png`, from screenshots `1796557684871241100`, `1796557707176090500`, `1796557719615013800`, `1796557735495689000` respectively |
| Source cursor / Apply / Reset / Undo | `.agentteam/caption-source/closure-source-controls.png`: cursor40, blue source, In0/Out60 (`1796557195198852300`); parent Apply gives In31/Out60, cursor0/red (`1796557209503320300`); Reset gives 0..60 (`1796557225852513500`); Undo restores 31..60 (`1796557341536832700`). Reset/Undo captures show a pending decoded still, not an additional color result |
| Existing clip stays fixed | All four source captures show selected **`studio-clip-3`**, project start45, duration30, source `[30/1,60/1)`, speed1 unchanged. This is a bounded existing-clip observation, not a new insertion test |
| Separate project monitor / layout | Independent bounded screenshot review v2 sees blue source at cursor40 and red at cursor0 alongside **green project preview** in `computer_1796555764445602700.png` / `computer_1796555785633394000.png`. Parent reached source controls by scrolling at **1000x760 client size**; not all minimum sizes or DPI settings |

The earlier `.agentteam/caption-source/continuation-native-review-v2.md` could not read its two caption attachments; it corroborates the source/project separation, not caption drag causality. The newer readable caption contact sheet supplies the inspector endpoints above without rewriting that review. Action causality remains parent-observed. The opened baseline already contained the appended/dropped clip: **no fresh final-binary append/drop is claimed**; initial-binary insertion history stays below.

### Final saved/reopened/exported content — independent 147-check audit

`.agentteam/caption-source/final-native-output-audit.{md,json,log}` records **147 = 103 existing checker + 44 additional bounded assertions**, exit 0, on these files under `target/caption-source-gui/`:

| Final artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `final-native.json` and `final-native-reopened.json` | 6,798 each | `dfd90c42a835c78c7c8cd0792b877afdfbde6869c329bd03240e8f6f7f8e28e3` |
| `final-native.mp4` | 42,766 | `a8fc59a92fe1f39de6387a6ae1cde5d6cd8c876a9b6345411df6f8a69191d34f` |

- Saved/reopened bytes and whole parsed documents match. Relative to seed, only canonical `segments` range `[30/1,60/1)` and neutral unit-speed `studio-clip-3` at project `[45,75)` are added; other document state is preserved. Caption remains `[10,40)` with exact Unicode `Mốc phụ đề Rust\nDòng thứ hai` (one actual newline).
- H.264 640x360, 30/1 fps, **90 frames / 3 s**, AAC stereo48kHz. Sampled output frames **44/75 green**, **45/60/74 blue**; a finite digital PCM window has dominant **660Hz on both channels**. This is not speaker audibility or measured A/V synchronization.
- Exact decoded caption samples: absent9/40, present10/39, supporting half-open `[10,40)`. Unicode JSON equality is separate from glyph/font fidelity; native text includes missing-glyph boxes. No OCR or universal typography claim.
- **20 allowlisted inputs unchanged** by hash and byte count. The continuation reviewer independently rehashed those inputs, reran the no-write 103-check checker and corroborated whole-document/probe/caption samples; it did not rerun the protected 147-check wrapper.

These are **147 audit assertions, not 147 frames**. Final files equal their historical f9 counterparts byte-for-byte; deterministic equality neither proves copying nor establishes fresh generation by af4. The parent supplies the new operation history; the independent audit verifies **content, not process provenance**. Keep this final 147-check audit distinct from initial f9 **135** and prior-checkpoint **143** checks.

After closing PID16104, the parent reports no shotcut/ffmpeg/ffprobe processes, **0 helpers**, **0 private render-resource files / 0 export stages**, with base directories retained. This point-in-time cleanup observation is not a universal leak/process-reap timing guarantee.

## Initial-binary native and decoded output

The parent directly operated the **f9d78... binary in this historical initial run**: source cursor 0 showed red, cursor 40 blue while project preview stayed green; range Apply/Undo/Redo; double-click append; drop at frame 45; caption body/left/right drags and undo; Save As/Open/Save As; export; and source controls reachable by scrolling at 1000x760 client size. These observations predate both P2 fixes and are not final-binary acceptance.

Independent read-only output audit was collected: **103 existing + 32 additional checks**, exit 0. It verified artifacts, not the GUI history or executable-to-export provenance (which is parent-reported).

- Canonical source range `[30,60)`; one neutral unit-speed foreground clip at timeline `[45,75)`, source `[30,60)`. Whole saved/reopened JSON is byte-equal, both SHA-256 `dfd90c42a835c78c7c8cd0792b877afdfbde6869c329bd03240e8f6f7f8e28e3`.
- Export SHA-256 `a8fc59a92fe1f39de6387a6ae1cde5d6cd8c876a9b6345411df6f8a69191d34f`: H.264 640x360, 30 fps, 90 frames / 3 s; AAC stereo 48 kHz. Frames 45/60/74 blue, 44/75 green; digital PCM fixture shows 660 Hz on both channels, not physical audibility.
- Caption absent at frames 9/40 and present at 10/39, matching restored `[10,40)` cue. Exact Unicode JSON text preserved; some accented native UI glyphs displayed as squares. No OCR/typographic-fidelity or universal-font claim.
- Three baseline hashes rechecked; all nine allowlisted audit inputs unchanged. This is a narrow artifact immutability check, not source-worktree immutability or final process/resource certification.

## Unperformed checks and reproduction

The final automated gate, independent P2/reliability closures, bounded final-native caption/source cases, parent-attributed new-file save/reopen/export and independent final-content checks are accepted within the limits above. They are **not blanket native certification**. Fresh final-binary add/drop, physical same-batch Escape/coalesced inputs, every async boundary, minimum-size/all-DPI layouts, source audio audition, exhaustive fonts and long/high-resolution stress are unclaimed. Future source/build changes require a new identity and affected checks; historical native certification never transfers by assumption.

Commands for parent reproduction, **not executed by this documentation task**:

```powershell
cargo test --test source_range_tests -- --nocapture
cargo test --test source_range_document_tests -- --nocapture
cargo test --test source_range_studio_tests -- --nocapture
cargo test --lib ui::tests:: -- --nocapture
cargo fmt --check
cargo check --all-targets
cargo test --all-targets -- --nocapture
cargo test --doc
cargo clippy --all-targets --all-features -- -D warnings
cargo build
Get-FileHash target/debug/shotcut.exe -Algorithm SHA256
```

Close the executable before rebuilding on Windows. A successful Cargo exit containing runtime skips is not a real-media pass. [Usage](usage.md#source-inout-and-still-monitor-active-wave) describes implemented controls with these evidence limits.

## Compatibility and nonclaims

`Project::source_ranges` is an additive serde-default/omit-empty map; schema stays 2. Old schema-1/2 documents default to full source ranges. `Asset` and `Clip` Rust literals are unchanged; exhaustive `Project` literals need the new map or `..Default::default()`. Exact rational ranges are not implicitly rounded. No lossless downgrade guarantee to older binaries is made.

Still monitor only: source playback/audio audition is not implemented. No acoustic/device, measured A/V-sync/latency, sustained-performance, HDR/color-managed, universal-font, legal/provenance or packaging/platform qualification is claimed. Broader missing workflows remain in the [conversion matrix](shotcut-conversion-status.md) and [feature status](feature-parity.md).
