# Parity Continuation Verification - Bounded Wave Accepted

**Snapshot: December 6, 2026.** The parent reports the post-P2 whole gate **passed**, with **361 passed, 0 failed, 5 intentional subprocess-helper ignores across 30 targets**, and no runtime-skip lines. Final-binary native workflows and independent generated-path P2 closure are now recorded. Final independent decode audit and fresh post-native parent gates now pass. The bounded continuation wave is accepted on the recorded Windows fixture/workflow evidence; no final-wave evidence slot remains pending. Full Shotcut conversion is NOT COMPLETE. The documentation worker inspected supplied artifacts, not reran Cargo or native GUI.

Full Shotcut conversion remains **incomplete** against upstream **`5364ad6b3cd083024ea21b6faa477feeeda2875d`**, the [18-family conversion matrix](shotcut-conversion-status.md) and [175-record filter inventory](shotcut-filter-inventory.json). The scope is the entire assigned continuation wave, not a reduced-MVP or full-conversion completion claim. [Earlier expansion verification](verification.md) is historical.

## Current automated snapshot - parent-supplied evidence

Worktree: `D:/Project/rust/Shotcut/.worktrees/rust-mvp`, branch `rewrite/rust-mvp`, dirty HEAD `91806d4c49df815ca80cbf9f8d165fb6f89c69dd`. HEAD alone does not identify the continuation bytes. The parent stored **98 source fingerprints** in `.agentteam/parity/final-source-fingerprints.txt`.

- Built executable SHA-256: **`313cf07bdf39c1b69a254e1ee1255ba6a24f3e4a9bb28d19f55e14217e2678a6`**.
- Reported tools: **rustc/Cargo 1.99.1**, **FFmpeg/ffprobe 9.0.1 Gyan full Windows build**. This is Windows development-build evidence, not a minimum-version or platform matrix.

| Gate | Parent-reported result | Command / inspected artifact |
| --- | --- | --- |
| Sequential whole gate | **Exit 0, `ALL_GATES_PASSED`** | `.agentteam/final-gate.cmd`; `.agentteam/parity/controller-gate-final.log` |
| Formatting | **Exit 0** | `cargo fmt`, then `cargo fmt --check`, in the parent gate |
| All-target tests | **361 passed, 0 failed, 5 intentional subprocess-helper ignores; 30 targets; no runtime-skip lines** | `cargo test --all-targets -- --nocapture`; `.agentteam/final-tests.log`. The helper entry points are intentionally ignored in normal enumeration, not tool-dependent runtime skips. |
| Additional compilation | **Exit 0** | `cargo check --all-targets`, supplied separately by the parent |
| Doc-tests | **Exit 0; 0 tests** | `cargo test --doc`; `.agentteam/parity/controller-doctests.log` |
| Strict lint | **Exit 0** | `cargo clippy --all-targets --all-features -- -D warnings`; `.agentteam/final-clippy.log` |
| Build | **Exit 0** | `cargo build`; `.agentteam/final-build.log`; binary identity above |

The earlier 357- and 359-pass checkpoints are superseded as the current automated result. No test was fabricated or rerun by this documentation worker. Local Markdown checks are documentation checks only.

## Final `313cf...` native retest - parent-supplied; GUI scope closed
On **PID 22648**, the parent opened fresh `target/parity-gui/final-defaults/seed.json`, submitted unmodified generated **SRT, WebVTT, Save/project.json and export.mp4** defaults, then actually opened saved project.json and observed rendered Vietnamese multiline text after cue selection. Sidecars: **101/107 bytes**; caption-only default export: **14,485 bytes**. Save differed only by omitted empty `project.transitions: []`; semantic equality was independently asserted by the parent, not byte equality.
The parent then opened `project-fixed.json` and created **export-final.mp4, 76,620 bytes**. Its independent full-decode equality and fresh semantic checks are recorded below; size alone was not treated as decoded evidence.
- First `cancelled-final.mp4` attempt **COMPLETED** before the delayed cancel interaction. It is **not cancellation/no-publication evidence**.
- A separate **NEW `cancelled-final-fast.mp4`** used the same ten-minute 1920x1080 fixture; cancel was clicked within **250 ms**. Actual terminal **#10 Cancelled, 0%, “Export cancelled”** was observed repeatedly, including after maximize/scroll, in native screenshots **1796548535922352100** and **1796548558672077700**.
- Parent assertions: fast-cancel destination **ABSENT**, no FFmpeg/ffprobe processes, no resources/stages. This proves this tested outcome, not every cancellation race.
Parent reports final binary and **98 source fingerprints unchanged**, diff-check exit 0. Owned final-native GUI scope is closed. Earlier broad native/media evidence remains separately tied to abf160; its numbers are not final-output audit results.
## Bounded native GUI evidence - earlier 359-test binary

The parent recorded real native operations in `.agentteam/parity/native-gui-observations.md` on binary **`abf160fbaefad376374dbaf06f708b39b65490a13dd82dbe73936a82188bfa26`**, **not** the final `313cf...` binary:

- Open; unchanged ordinary generated SRT/WebVTT defaults; Save As/default path and reopen; both sidecar imports and one-step undo.
- Crossfade default 10, creation, seam selection, duration change 10 to 12, undo, removal/cut restoration, redo and incident geometry guards; effects remained available.
- Caption absolute timing/style Apply, undo/redo, persisted end 40/font 32.
- Source waveform and Histogram/Luma/RGB tabs; play/pause, measured scope updates and hide. A **1000x760 client minimum** was exercised with caption/analysis controls reachable.
- Native export completed. Cancel was clicked on a separate running export; **Cancelling** was observed, then destination absence and no FFmpeg process. A terminal **Cancelled was not observed** and is not claimed.

This broad native evidence is useful but does not silently transfer to the changed final binary. Seven source/seed/sidecar baseline hashes remained unchanged.

## Independent decoded native-export audit - same earlier binary

`.agentteam/parity/native-media-audit.md` and its read-only Python helper audit `target/parity-gui/export.mp4`, not the older `GUI-new.mp4`. The independent audit passed **90/90**; the parent reran it with **90/90**, helper exit **0**, and **21 external children all exit 0**. The parent rerun is retained in `.agentteam/parity/controller-native-media.json`.

- Export SHA-256: `6e0809f03aebe4671d3f827d6968e9436d187a814778c427ee16aabb561881c3`.
- Probe: **H.264, 640x360, 30/1 fps, 60 decoded frames, 2 seconds; AAC stereo 48 kHz**.
- Video overlap is **[20,30)**. The midpoint is bracketed by frames **24/25** (weights 4/9 and 5/9), not assumed to be one 50/50 frame. Maximum sampled RGB error **3.112 < 12**; foreground green was **0**, with no lower-green leak.
- Caption white-glyph pixels fell from **5,019 at frame 39 to 0 at frame 40**; frame 40/41 caption-region bytes matched, supporting the sampled half-open end.
- Decoded stereo PCM progressed **440 Hz -> mixed -> 660 Hz**. Mid-window normalized gains were **0.4961/0.5039**; maximum sampled gain error **0.01319 < 0.08**; the sampled tail was silent.
- All **seven baseline hashes** remained unchanged. Cancelled destination absence and an empty render-resource container were inspected; these do not prove a terminal GUI event.

These are bounded decoded pixel/PCM samples, not every frame/sample, subjective audibility, physical output, font-shaping, realtime or measured A/V-sync qualification. They remain tied to the earlier `abf160...` native export.

## Review disposition and final evidence slots

Inspected scoped rereviews closed the reported analysis playback/presentation findings, renderer resource-growth finding, and Studio/UI chain/draft/exact-path findings. The codec minor is addressed by exactly-once decoding/post-decode ASS-like rejection regressions; **21 codec tests passed in the current whole gate**. The sidecar final-check/link race is **accepted residual risk under captured-snapshot semantics, not fixed or eliminated**.

**Generated-path P2: independently CLOSED.** The collected follow-up appendix in `.agentteam/parity/review-native-default-path.md` supersedes the historical finding. The original reviewer ran `.agentteam/controller-cargo.cmd test --lib ui::tests::interaction::review_p2 -- --nocapture` (2 passed, exit 0) and `.agentteam/controller-cargo.cmd test --lib ui::tests::interaction -- --nocapture` (26 passed, exit 0). These overlap; not 28 distinct tests. Three reviewed SHA-256 values matched final98. This is narrow P2 closure, not exhaustive Windows path qualification.
## Final decoded-output audit and post-native closure
Independent `.agentteam/parity/native-final-audit.md` / `.json` records **143/143 checks**, audit exit **0**, **34 children all exit 0 with empty stderr**. A separate bounded resume recheck passed **13/13**, with **3 children exit 0 / empty stderr**; it did not rerun the full decode. Binary **313cf07bdf39c1b69a254e1ee1255ba6a24f3e4a9bb28d19f55e14217e2678a6** was independently verified.
The parent subsequently ran `python .agentteam/parity/native-final-audit.py`; the audit process itself exited **0**, repeating the full 143-check/34-child decode. A later summary parser failed by treating the `checks` object as an array; that reporting error does not turn the successful audit into a failed run. Documentation validation read the actual `checks.total/passed/failed` schema and child records; no decode was rerun by this worker. The helper writes only its JSON, not fixtures.
- Final `export-final.mp4`: **76,620 bytes**, SHA-256 **`6e0809f03aebe4671d3f827d6968e9436d187a814778c427ee16aabb561881c3`**, directly byte-identical to older export.mp4. Fresh final probe: **H.264 640x360, 30/1 fps, 60 decoded frames, 2 seconds + AAC stereo 48 kHz**.
- Complete old/final RGB24: **all 60 frames, 41,472,000 bytes**; direct byte equality and all per-frame hashes matched. Complete native PCM: **96,000 samples/channel, 768,000 bytes**, finite and byte-exact old/final, with no `-ar`/`-ac` conversion.
- Fresh final semantic samples, not inherited old assertions: maximum RGB error **3.1111 < 12**, no foreground green; caption white pixels **5,019 at frame 39 -> 0 at 40**; PCM midpoint gains **0.49612/0.50387**, maximum error **0.0131857**, minimum two-tone power **0.99245**, sampled silent tail.
- Default JSON differs only by omission of empty transitions; exact UTF-8/LF SRT/VTT preserve Vietnamese multiline text and **[0,2000) ms**. Default caption-only export has all-zero native PCM, black sampled top canvas and **5,108/5,109 white caption pixels at frames 0/59**.
- All **seven baseline hashes** and **35 allowlisted size/hash/mtime fingerprints** stayed unchanged. Whole decode equality applies to this fixture pair and decoder; semantic composition remains explicitly sampled. This audit did not inspect cancellation artifacts or operate GUI; native cancellation remains the parent's separate evidence above.
After native close, the parent freshly reran `.agentteam/final-gate.cmd`: **exit 0 / ALL_GATES_PASSED**, **30 targets / 361 passed / 0 failed / 5 intentional subprocess-helper ignores**, no runtime-skip lines; strict Clippy/build passed. Fresh doc-tests: **exit 0, 0 tests**. Logs: `.agentteam/parity/controller-gate-post-native.log`, `.agentteam/parity/controller-doctests-post-native.log` and current `.agentteam/final-{tests,clippy,build}.log`. Binary/final98 fingerprints remained unchanged. Final native notes are `.agentteam/parity/native-final-gui-observations.md`.
**Bounded continuation acceptance recorded; no final evidence slot pending. Full Shotcut conversion remains NOT COMPLETE.** The entire assigned wave is not universal input/device/platform/font/HDR/performance/acoustic/A-V-sync/license/package qualification.

## Preserved contracts and open qualification

Crossfades shift only the right clip/same-track suffix; captions/markers/other tracks stay fixed. Caption text/absolute timing/style commit through **Apply subtitle**; **caption dragging is unimplemented**. Sidecar export captures a coherent immutable snapshot to a **NEW file**, may finish after edits/New/Open/Drop, and has best-effort stale cancellation before atomic no-replace publication. The final freshness-check/hard-link race remains accepted/documented; late replies cannot mutate newer content. Entities decode **exactly once** and unsupported ASS-like overrides are rejected after decoding too.

Feature-plan stream graphs are immutable/shared by `(start, video, one)`, capped at **64 distinct variants / 16 MiB per plan**, without eviction; compile a fresh plan at either cap. Raw render `JobSpec` callers retain the originating plan or a clone **through child reap**, including cancellation.

Waveforms are **source/pre-effects 48-kHz stereo downmix**, not a timeline waveform/cache/proxy workflow. Scopes sample accepted displayed RGBA, <=256x144, SDR/Rec.709 approximation, alpha ignored, playback submissions <=10 Hz. Retained measured data carries its **own epoch/image revision**, never the current request/playhead label; desired-sample/current-epoch acceptance and exact paused-image presentation remain required. Hide/New/Open clears work/results.

Platform/HDR, exhaustive fonts, acoustic output, measured A/V sync, sustained performance and license/provenance/package gates remain open. All full-conversion acceptance gates in the pinned matrix remain open regardless of this wave's automated result. See [usage](usage.md) and [bounded feature status](feature-parity.md).
