# Basic Shotcut Implementation Plan — bounded closeout
**Goal:** Deliver the existing Rust editor's basic import/edit/preview/save/export workflow with a Windows developer entry point and honest evidence.
**Architecture/stack:** Existing Studio, Rust, egui/eframe, external FFmpeg/ffprobe and JSON; no Qt/QML/MLT or new editor.
**Spec:** `docs/superpowers/specs/2026-12-07-basic-shotcut-design.md`.
**Closeout (2026-12-07):** Execution is finished with the limitations below: bounded developer delivery is supported by automated real-media evidence, not full native acceptance. Unchecked observations are explicitly unqualified, not an expanded product backlog or a request for another implementation wave. Parent staging/commit remains a separate actual action.
## Constraints retained
- Keep fixtures/logs/outputs inside this worktree; preserve historical evidence.
- Save As/Ctrl+S, video export and sidecars require NEW paths.
- External FFmpeg/ffprobe are not bundled. Invalid explicit overrides are errors, not PATH fallback; restart after configuration changes.
- Default profile remains 1280 × 720, 30/1 fps, stereo 48 kHz; choose fps before timed edits. Native observation used 320 × 180/30 fps.
- Captions are optional; full parity and YouTube qualification are not basic gates.
- No source, dependency or schema changes in this documentation reconciliation.
## Review Focus retained
1. Spaces/Unicode and descendant inputs; rejection of outside-base media.
2. Existing Save As/export destinations and source bytes protected.
3. Missing/broken tools and fresh-start override errors; runtime SKIP is not media success.
4. Unsupported/missing inputs, encoder failures and unwritable outputs; dismissal is not completion.
5. Actual device availability/fallback honesty; no invented audibility or sync claim.
## Evidence and files
- Public entry points: `start-shotcut.cmd`, `docs/quickstart-vi.md`, `docs/basic-verification.md`, README basic section.
- Connected test: `tests/basic_workflow_tests.rs::basic_two_clip_edit_save_reopen_and_decoded_h264_aac_export`.
- Recorded command logs and bounded audit: `.agentteam/basic-shotcut/basic-evidence-audit.md`; public summary links the relevant records.
- Recorded automated counts overlap with focused execution: never add the focused pass to the all-targets totals.
### Task 1: Essentials, guide, launcher and connected E2E
- [x] Inspect connected test against Studio and compile: `cargo test --test basic_workflow_tests --no-run`; executable creation recorded in `parent-basic-compile.log` (no standalone numeric exit recorded there).
- [x] Run `cargo test --test basic_workflow_tests basic_two_clip_edit_save_reopen_and_decoded_h264_aac_export -- --exact --nocapture` with real tools: focused log 1 passed/0 failed, no printed SKIP; also executed successfully in the numeric-zero all-targets gate. Exact project reopen, protected bytes, 54 frames at 160 × 90/30 fps H.264/yuv420p and AAC stereo/48 kHz, gray/blue RGBA and quiet/normal RMS 0.18..0.33 are asserted. Standalone focused numeric exit was not printed.
- [x] Write/review guide and launcher, including actual English controls, NEW paths, toolbar Export and tool/device caveats; this is documentation/static completion, not every GUI instruction tested.
- [ ] Qualify different-cwd/space-checkout successful launch and child-exit propagation. **Disposition: partial only.** Six negative launcher cases from space-containing paths exited 1 before product invocation; no successful space-checkout product run or successful child-exit propagation was proven.
- [ ] Complete Review Focus 1–5 across automated/native evidence. **Disposition: partial.** Automated Unicode/space imports, errors, byte protection and cleanup are evidenced. Fresh native missing/broken-tool errors, native outside-base/input/output errors, Windows ACL permission-denied output and unavailable-device fallback remain unobserved; no new product work is implied.
### Task 2: Gates and actual native workflow
- [x] Record each separate gate below: all six actual numeric exits are 0 in `qualified-gate-exits.json`. Parent records no GUI running during gates; this docs reconciliation did not independently witness closure or rerun Cargo.
```text
cargo fmt --all -- --check
cargo check --all-targets --all-features
cargo test --all-targets --all-features -- --nocapture
cargo test --doc --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo build --all-targets --all-features
```
- [x] Review skips/counts and real focused execution: 52 target headers/successful summaries, 642 passed, 0 failed, 5 intentional child-helper ignores; 0 doctests and 0 printed runtime SKIP diagnostics. A silent symlink PermissionDenied return is not independently qualified; zero printed skips does not prove every capability branch ran.
- [ ] Complete native video + separate audio + still workflow through edits, preview, history, JSON Save As/Open and MP4 export. **Disposition: incomplete, closed with limitation.** PID 2656 reached workspace/profile 320 × 180/30 fps and one red AV source import only; empty timeline. Blue-path typing did not reach the intended field because of desktop input/focus limits. No native project save/reopen or export is qualified.
- [ ] Observe native Review Focus 1–4. **Disposition: incomplete.** Automated checks and negative launcher cases do not substitute for native UI observations, fresh-start errors or permission-denied output.
- [ ] Observe actual device/playback or unavailable-device fallback. **Disposition: incomplete.** Automated playback negotiated audio with 54 frame updates; physical audibility, sync and forced unavailable-device behavior were not observed.
- [ ] Independently probe/decode native-generated MP4, picture order/filter and PCM/gain. **Disposition: no native artifact qualified.** The decoded 54-frame/1.8-second automated MP4 is genuine but is not a native-generated export; verifier preparation/synthetic checks do not close this item.
### Task 3: Parent integration and handoff
- [x] Parent reviewed the final intended diff/worktree and bounded acceptance disposition in `review-final-delivery.md`: no Critical or Important findings; two non-blocking Minor documentation/packaging findings. This review does not perform staging or commit.
- [x] Parent staged exactly the seven intended public/test/launcher paths and created the local delivery commit after the final review and six numeric-zero gates. No binaries, media or scratch logs were staged; no merge or push occurred.
- [x] Parent read back the actual commit/stat and remaining status, with launcher/guide and explicit native limits. The exact final identity is recorded in the local handoff receipt and final response, not embedded recursively in this commit. Only retained `.agentteam/` evidence remains untracked; the worktree/branch stay in place.
