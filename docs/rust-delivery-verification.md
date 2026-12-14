> **HIỆN HÀNH — editor upgrade, evidence parent 2026-12-13 +07:** đọc [chỉ mục kiểm chứng mới](editor-upgrade-verification.md). Gate `editor-upgrade-final04`: **5 exit0, 58 targets, 757 pass / 0 fail / 6 helper ignores / 0 runtime SKIP / 0 doc-tests**; release-final01 **7,958,016 byte**, SHA-256 `94c68d1f3f7dcdbb3d95cf77fb1a508afbb1e30acb6b773e556c3f35d2abd93a`, subsystem2. Smoke riêng **23 pass / 4 targets**, chồng lấp, không cộng757. Native **PID16852** quaVBS đúng hash có bounded NVENC High export65s/1950 frames và Follow paging observations; không broad native/latency acceptance. Close exit0 **còn một child ngay lúc đóng**, follow-up lúc sau none; không immediate-cleanup claim.
>
> **Hardware association correction:** current [final05 evidence](../.agentteam/editor-upgrade/real-validation/runs/parent-serial-final05/evidence.json) matches [explicit shared-target compile](../.agentteam/editor-upgrade/real-validation/final-shared-target-compile.json) SHA `721a3cf9cb94e00bddb101e0aa6b8971ccf37899178f7bdd5a77bc2add316068` exactly, PASS4 exports. Final04 built the independent manifest default target but executed an older worktree-target harness; do not call final04 freshly rebuilt/executed. Old evidence retained; product182/0 source mismatches, release hash and nativePID16852 unchanged. This remains public-API harness evidence, not GUI EXE replay.
>
> **TOÀN BỘ nội dung từ tiêu đề cũ bên dưới là HỒ SƠ LỊCH SỬ, kể cả các chữ “hiện hành”, “FINAL”, “release hiện tại”, seek metrics, gate685, PID10400 và hash2f9e…** Không phần nào của hồ sơ seek hay checkpoint trước đó chứng minh binary/editor-upgrade hiện hành. Bằng chứng cũ được giữ nguyên, không xóa/ghi đè hay chuyển GUI/close0 sang hash mới. Chỉ mục mới phân biệt public-API harness với GUI EXE, disclosure metric serial02, review độc lập và giới hạn còn mở. Đây vẫn là **Rust Partial + external FFmpeg**, không hoàn tất Shotcut, `.mlt`, legal/license hay package qualification.

---

# Kiểm chứng bàn giao Rust giới hạn — wave seek 2026-12-12

## Hiện hành: FINAL sau GUI, native smoke và close0 có giới hạn

Worktree `D:\Project\rust\Shotcut\.worktrees\rust-mvp`, nhánh `rewrite/rust-mvp`, HEAD `61c8f48` **cùng thay đổi chưa commit**. Đây vẫn là **trình dựng Rust Partial**, egui/eframe + **FFmpeg/ffprobe bên ngoài**, không phải hoàn tất Shotcut rewrite, codec thuần Rust, tương thích `.mlt` hay full parity. [Bắt đầu nhanh](quickstart-vi.md) · [Kiểm chứng seek, giới hạn và lệnh tái lập](seek-latency-verification.md).

**Release hiện tại có native smoke giới hạn PID10400, không phải GUI acceptance đầy đủ.** Không coi harness headless, automatic gates, source review hay GUI PID12064/PID16052 lịch sử là current-binary GUI pass.

### FINAL sau GUI — parent chạy mới 03:37–03:39 ngày 2026-12-12 +07

- [Check results](../.agentteam/seek-latency/gates-checks-final-delivery/results.json), [summary](../.agentteam/seek-latency/gates-checks-final-delivery/test-summary.json), [identity](../.agentteam/seek-latency/gates-checks-final-delivery/identity.json): fmt/check/clippy/all-target test/doc **5/5 exit0**, **685 pass / 0 fail / 5 intentional helper ignores / 56 targets / 0 runtime SKIP / 0 doc-tests**. Thời gian lần lượt **1.815 / 1.191 / 1.256 / 85.969 / 1.531 s**.
- [Release results](../.agentteam/seek-latency/gates-release-final-delivery/results.json), [summary](../.agentteam/seek-latency/gates-release-final-delivery/test-summary.json), [identity](../.agentteam/seek-latency/gates-release-final-delivery/identity.json): build **1.107 s**, smoke **26.766 s**, cả hai exit0; **23 pass / 0 fail / 0 ignore / 4 targets / 0 runtime SKIP**, chồng lấp, **không cộng vào685**. Cả hai gate manifest ghi **172 source entries không đổi** trong lượt chạy; docs không thuộc source manifest.
- [Final release identity](../.agentteam/seek-latency/gates-release-final-delivery/release-identity.json), lúc **03:39:14.5841079 +07**: **7,846,912 byte**, SHA-256 `2f9e13fef1ed668b691ae77bf252ea01dc500eb86c2e893b3e42ed328936bc66`, **subsystem2**. Hash/size không đổi so với native smoke, nên quan sát native khớp final artifact, **không biến thành GUI acceptance đầy đủ**.
- [Parent-attributed close](../.agentteam/seek-latency/native/native-current-close.json): PID10400 còn responding lúc **03:37:13.3249896 +07**, `CloseMainWindow=true`, `wait_exit=true`, **numeric exit0**, PID absent lúc **03:37:13.5195717 +07**, **0 direct children**, `force_kill_used=false`. Parent báo giữ `Process.Handle` để đọc exit; JSON ghi kết quả số nhưng không encode cách giữ handle. Không phải all-descendant cleanup hay exit của PID16996.

[Scoped closeout](../.agentteam/final-delivery/closeout.md) / [JSON](../.agentteam/final-delivery/closeout.json). Người sửa docs chỉ đọc các record này, không chạy lại gate/process/GUI.

### Gate hậu review trước GUI — lịch sử, không phải FINAL

Các artifact này thuộc snapshot hậu review **03:12:43–03:19:52 ngày 2026-12-12 +07**, trước lượt native PID10400; không chạy lại trong đợt docs. “Không đổi” là so sánh manifest trong từng gate, không phải tuyên bố các tài liệu sau cập nhật vẫn khớp manifest cũ.

- [Check results](../.agentteam/seek-latency/gates-checks-post-review/results.json), [test summary](../.agentteam/seek-latency/gates-checks-post-review/test-summary.json), [identity](../.agentteam/seek-latency/gates-checks-post-review/identity.json): fmt/check/clippy/test/doc **5/5 exit0**, thời gian lần lượt **1.681 / 3.028 / 3.662 / 114.077 / 1.642 s**. **56 targets, 685 pass, 0 fail, 5 intentional helper ignores, 0 runtime SKIP; 0 doc-tests**. Manifest ghi **172 entries không đổi trong gate**.
- [Release results](../.agentteam/seek-latency/gates-release-post-review/results.json), [summary](../.agentteam/seek-latency/gates-release-post-review/test-summary.json), [source identity](../.agentteam/seek-latency/gates-release-post-review/identity.json): build release **66.228 s**, smoke **26.472 s**, cả hai exit0. Smoke riêng **23 pass / 0 fail / 0 ignore / 0 runtime SKIP trên 4 targets**: seek renderer, playback, basic workflow và Windows console. Chồng lấp suite all-target, **không cộng vào 685**; không phải native GUI.
- [Release identity](../.agentteam/seek-latency/gates-release-post-review/release-identity.json) ghi `target\release\shotcut.exe` **7,846,912 byte**, SHA-256 `2f9e13fef1ed668b691ae77bf252ea01dc500eb86c2e893b3e42ed328936bc66`, **PE subsystem 2**, lúc `2026-12-12T03:19:52.9402261+07:00`. Source identity cũng ghi **172 entries không đổi**, branch/HEAD như trên; không chỉ dựa vào commit HEAD để nhận diện dirty source.

### Seek: số đo và giới hạn hiện tại

[Final performance audit](../.agentteam/seek-latency/performance-analysis-final.md) / [JSON](../.agentteam/seek-latency/performance-analysis-final.json) đo **harness frozen-03**, không phải release EXE/GUI: raw first-frame video 30 s **2515.201 → 202.650 ms (12.41x)**, 40 s **3397.276 → 253.119 ms (13.42x)**, trung vị n=3. Studio đang phát30 → seek/dừng đúng40 **286.002 ms** là headless software-preview latency, **không phải GUI latency**. **30/30 cases và 30 output lưu khớp byte baseline**, không suy thành mọi media hay whole-stream parity. Raw producers bị kill có chủ đích sau chunk đầu (inner exit1), không phải clean whole-stream exit. Audit ghi release pending ở handoff của nó; release gate riêng nêu trên đã hoàn tất tự động; **native smoke giới hạn bên dưới không phải GUI acceptance đầy đủ**.

Tối ưu là **pixel-work window sớm**, giữ pha source/FPS/speed/pad, không phải input `-ss`, tăng tốc decode prefix hay audio. Studio gộp preview hiện tại cùng danh tính hợp lệ, không phải cache mọi target. **Seek vẫn Pause; Play/Space phát tiếp.** Media nén vẫn có thể phải giải mã prefix. Có transition, hoặc clip video **hiển thị + bật effects** có rotation không trung tính hoặc **bất kỳ scale keys nào** (kể cả neutral/Hold/ngoài đoạn seek), thì **fallback cả plan về graph gốc**; không hứa số tăng tốc cho fallback. Không tuyên bố “0 lag”, realtime chung, loa thực hoặc A/V sync.

[Renderer rereview](../.agentteam/seek-latency/renderer-rereview.md) **scoped APPROVE** containment bằng original-graph fallback; không chứng minh animated scale window-safe. [Studio review](../.agentteam/seek-latency/studio-review.md) **PASS / APPROVE** dedup trong phạm vi và ghi 13 focused tests pass; không phải đo decoder/GUI. Final audit đối chiếu **113 product entries** frozen-03/gate/current và **172 gate entries** hash/size tại thời điểm đọc; harness không phải release binary identity.

### Native release hiện tại — PID10400

[Identity](../.agentteam/seek-latency/native/native-current-identity.json) ghi đúng hash `2f9e13fe…6bc66`, **7,846,912 byte**, khởi động desktop **Win+R → `start-shotcut-release.vbs`** lúc **03:23:07**, còn responding ở lần đọc **03:34:14 ngày 2026-12-12 +07**. Không explicit tool overrides; **environment không đọc lại**, không chứng minh biến kế thừa trống hoặc phiên bản/đường dẫn tool cụ thể. Exit code chưa được ghi trong identity ban đầu; [close record của parent](../.agentteam/seek-latency/native/native-current-close.json) sau đó ghi **numeric exit0 lúc03:37:13 +07**, như mục FINAL ở trên. Không chứng nhận thời gian sống vô hạn.

- [Launcher](../.agentteam/seek-latency/native/launcher-start.png), [project loaded](../.agentteam/seek-latency/native/project-loaded.png): fixture **1950 frame / 65 s** mở được. [Playing resume](../.agentteam/seek-latency/native/playing-resume.png) và [seek40 paused](../.agentteam/seek-latency/native/seek40-paused.png) ghi phát tiếp rồi ruler seek khi phát chuyển Pause như thiết kế; ảnh near30/near40 không phải exact-target assertion.
- Burst40/30/10/40: [immediate](../.agentteam/seek-latency/native/burst-immediate.png) có label40 nhưng còn hình frame0; [settled](../.agentteam/seek-latency/native/burst-settled.png) sau đó hiện burnt-in **00:00:40.000 / frame1200**, transport **00:00:40:00**, paused. Wait1200 ms và tool roundtrip **không phải phép đo GUI latency** hoặc bảo đảm “0 lag”. [Manifest đủ 11 PNG + SHA-256](../.agentteam/seek-latency/native/screenshots.json); [chi tiết và giới hạn](seek-latency-verification.md#native-pid10400).
- **Overlay `ffmpeg.exe - Application Error` đã tồn tại trước PID10400 launch**, còn trong [ảnh đầu](../.agentteam/seek-latency/native/empty-maximized.png) và ảnh settled, không được dismiss. Ownership/cause **chưa biết**; không khẳng định Rust gây ra, đã giải quyết, hoặc overlay vô hại. Đây không phải clean-error-free acceptance.
- [Investigation PID16996](../.agentteam/seek-latency/native-investigation/report.md) giữ kết luận **cause và numeric exit unknown**; PID10400 qua VBS không chứng minh VBS sửa crash/cleanup. Không gộp hai PID với native lịch sử hoặc 665 tests cũ.

Đây chỉ là **bounded observed native smoke** trên một fixture: không quantitative GUI latency, general parity, byte equality từ GUI, physical audio/A/V sync, workflow Save/Export mới hay mọi media/DPI/thiết bị.

Đợt tài liệu này chỉ sửa `README.md`, `docs/quickstart-vi.md`, tài liệu này và `docs/seek-latency-verification.md`; không sửa source/tests/launcher, không build/GUI/commit. Chi tiết tái lập, evidence paths và measurement caveats nằm trong [hướng dẫn kiểm chứng seek](seek-latency-verification.md).

## Lịch sử trước wave seek — giữ nguyên bằng chứng, không phải gate hiện hành

**Checkpoint 2026-12-09/10:** gate sau P2 bên dưới là **665 pass / 55 targets + 18 smoke riêng**, hash `698155…a5d`, không phải release seek hiện tại. Native **PID12064** là binary còn cũ hơn, trước hai P2; **PID16052** là quan sát lỗi Open giới hạn trên binary `698155…a5d`. Không dùng hai PID này để đóng current-release GUI acceptance. Shell P2 và discovery P2 có review source/regression giới hạn, không thay cho native desktop acceptance.

**Checkpoint pre-P2 còn cũ hơn:** [summary tổng kết](../.agentteam/continuation-closeout/final-test-summary.json) giữ **660 pass / 0 fail / 5 helper ignore, 55 targets**; [summary trung gian](../.agentteam/continuation-closeout/integration-tests-summary.json) ghi **659**. [Release smoke lịch sử](../.agentteam/continuation-closeout/release-smoke-tests.log) có **15 test riêng**, chồng lấp, không cộng tổng. Các checkpoint 660/659 không phải 665 sau P2 hay 685 của wave seek.

## Snapshot lịch sử và phạm vi

- Worktree: `D:\Project\rust\Shotcut\.worktrees\rust-mvp`; nhánh `rewrite/rust-mvp`; HEAD Git quan sát: **`61c8f48`**. Đây là baseline cùng thay đổi working tree, **không phải chứng nhận chỉ cho nội dung commit HEAD**. Có mã nguồn/launcher/test chưa commit; đợt sửa tài liệu này không commit và không sửa chúng.
- Sản phẩm là **trình dựng Rust Partial** dùng egui/eframe với **FFmpeg/ffprobe bên ngoài**, không phải codec thuần Rust hay toàn bộ Shotcut upstream. JSON riêng, **không tương thích `.mlt`**.
- Các kết quả dưới đây được đọc từ **artifact do parent giữ lại** trong `.agentteam/continuation-closeout` và `.agentteam/native-resume`, không suy ra từ các đợt `.agentteam` khác. Người sửa tài liệu không chạy lại Cargo hay workflow GUI. Review mã nguồn độc lập không đồng nghĩa chạy lại gate.
- [Hướng dẫn chạy của checkpoint lịch sử](quickstart-vi.md) và [README](../README.md) phân biệt bản release cục bộ với bộ cài/phát hành được hỗ trợ rộng rãi. Không tuyên bố hiệu năng realtime, loa thực, đồng bộ A/V, mọi thiết bị/DPI hoặc full parity.

## 1. Gate lịch sử sau P2 — trước wave seek

Nguồn chính: [results.json](../.agentteam/native-resume/final-gates/results.json), [test-summary.json](../.agentteam/native-resume/final-gates/test-summary.json), [release-identity.json](../.agentteam/native-resume/final-gates/release-identity.json). Bảy lệnh và mã thoát được ghi chính xác:

| Gate | Lệnh đã ghi | Exit | Giây đã ghi | Log |
|---|---|---:|---:|---|
| fmt | `cargo fmt --all -- --check` | 0 | 1.56 | [fmt.log](../.agentteam/native-resume/final-gates/fmt.log) |
| check | `cargo check --all-targets --all-features` | 0 | 2.96 | [check.log](../.agentteam/native-resume/final-gates/check.log) |
| clippy | `cargo clippy --all-targets --all-features -- -D warnings` | 0 | 3.54 | [clippy.log](../.agentteam/native-resume/final-gates/clippy.log) |
| test | `cargo test --all-targets --all-features -- --nocapture` | 0 | 95.03 | [test.log](../.agentteam/native-resume/final-gates/test.log) |
| doc | `cargo test --doc --all-features` | 0 | 1.47 | [doc.log](../.agentteam/native-resume/final-gates/doc.log) |
| release | `cargo build --release --all-targets --all-features` | 0 | 61.82 | [release.log](../.agentteam/native-resume/final-gates/release.log) |
| release-smoke | `cargo test --release --all-features --test basic_workflow_tests --test managed_import_tests --test tool_discovery_tests --test windows_console_tests -- --nocapture` | 0 | 2.84 | [release-smoke.log](../.agentteam/native-resume/final-gates/release-smoke.log) |

[Test summary](../.agentteam/native-resume/final-gates/test-summary.json) ghi **55 targets, 665 passed, 0 failed, 5 helper ignores có chủ đích, 0 dòng runtime skip**. [Doc record](../.agentteam/native-resume/final-gates/test-summary.json) ghi **0 doc-tests**. Năm ignore là helper subprocess có chủ đích, không phải năm workflow bị bỏ qua:

- `analysis::process::tests::native_child_failure`
- `analysis::process::tests::native_child_flood`
- `analysis::process::tests::native_child_sleep`
- `process_child_failure`
- `process_child_sleep`

## 2. Smoke release lịch sử riêng — không cộng vào 665

[release-smoke.log](../.agentteam/native-resume/final-gates/release-smoke.log) và [test-summary.json](../.agentteam/native-resume/final-gates/test-summary.json) ghi các test executable trong profile **release [optimized]**:

| Lượt smoke riêng | Targets | Passed | Failed | Ignored |
|---|---:|---:|---:|---:|
| release smoke | 4 | 18 | 0 | 0 |

Đây là các test **chồng lấp** với suite all-target; không báo 683 test độc lập. Báo cáo smoke bao phủ workflow/media, managed import, discovery và Windows console/subsystem; đây là test controller/media/process, **không phải thao tác GUI native từ đầu đến cuối**.

## 3. Danh tính binary release lịch sử sau P2

[release-identity.json](../.agentteam/native-resume/final-gates/release-identity.json) ghi artifact sau khi hoàn tất gate cuối:

```text
path: D:\Project\rust\Shotcut\.worktrees\rust-mvp\target\release\shotcut.exe
bytes: 7817728
sha256: 69815513e0f574f1fadb4ac292eb4752f039f3023e2a3f86ec4fe7a851b83a5d
subsystem: 2
source_files: 169
source_unchanged_during_gates: true
branch: rewrite/rust-mvp
head: 61c8f4882b9ec441ba2ea3ce4ef4d9199b5b0af6
```

Đây là identity của **exe sau P2, trước wave seek**, do gate lịch sử ghi nhận; không phải bằng chứng một lượt native GUI mới. PID12064 và hash `8bc267…` ở mục 6 còn cũ hơn, trước P2; cả hai hash lịch sử đều không mô tả release seek hiện tại.

## 4. Review P2 lịch sử và regression có giới hạn

- **P2 shell/status:** [báo cáo parent](../.agentteam/native-resume/status-fix-parent.log) ghi `tool_status` **2 passed / 0 failed**; [rereview độc lập](../.agentteam/native-resume/status-fix-review.md) kết luận **source-review approval for the scoped fix; no new actionable regression found**. Đây là source review và test record trong phạm vi, không phải native desktop acceptance.
- **P2 discovery:** [regression report](../.agentteam/native-resume/discovery-fix-report.md) ghi **9 passed / 0 failed / 0 ignored**; report xác nhận các ancestor chỉ được dùng theo bố cục có `Cargo.toml` và output layout được hỗ trợ, còn bố cục portable dưới `target` không liên quan dùng adjacent/PATH. [Review độc lập](../.agentteam/native-resume/discovery-fix-review.md) kết luận **Resolves the reported P2 without a must-fix regression in the scoped behavior**. Đây là review source/test chỉ đọc, không chạy lại Cargo, smoke hay GUI; các fixture kiểm bố cục đường dẫn, không chứng minh exe được Cargo build hay bao phủ mọi lỗi filesystem/quyền.

Các review và regression này cùng với final gates không biến bằng chứng native PID12064 thành native acceptance của exe mới. Không tuyên bố full Shotcut parity; ledger vẫn giữ 18 nhóm full conversion mở.

## 5. Ghi chú triển khai giữ từ checkpoint sau P2

### Release và discovery không đồng nhất với wrapper CMD

- Build từ MSVC developer shell tại worktree bằng `cargo build --release`; khuyến nghị [start-shotcut-release.vbs](../start-shotcut-release.vbs). VBS đặt cwd về checkout và gọi **trực tiếp** `target\release\shotcut.exe`, không gọi CMD/PowerShell, không build/download/install. Đây là hành vi theo mã launcher, **không phải khẳng định đã chụp/quan sát native một lượt VBS thành công**.
- [src/main.rs](../src/main.rs) lấy workspace ban đầu từ `current_dir`; gọi exe trực tiếp không tự chuyển cwd về checkout. Discovery chỉ chạy lúc startup. Đổi cấu hình cần khởi động lại.
- `FFMPEG_PATH` / `FFPROBE_PATH` phải chỉ **từng tệp exe**. Override đã đặt nhưng sai, kể cả rỗng ở mức môi trường exe, không fallback. Với biến chưa đặt, [discovery Rust](../src/media/discovery.rs) tìm `tools/ffmpeg/bin` cạnh exe; với bố cục Cargo tìm tiếp các tổ tiên qua `target` đến checkout; rồi PATH; rồi các gói Gyan WinGet đã tồn tại dưới LOCALAPPDATA, chấp nhận tên phiên bản khác nhau. Không đi lên trên checkout trong bố cục Cargo bình thường, không cài/tải hay đổi môi trường lâu dài. Thứ tự thư mục WinGet được sắp xếp, không cam kết chọn bản mới nhất hay hỗ trợ mọi phiên bản/codec.
- [start-shotcut-release.cmd](../start-shotcut-release.cmd) và [start-shotcut.cmd](../start-shotcut.cmd) vẫn tự lookup tại checkout `tools\ffmpeg\bin` → PATH → vị trí Gyan `ffmpeg-9.0.1-full_build\bin`; wrapper dùng biến đã chọn để gọi release/debug tương ứng. **Không tuyên bố unified discovery**. Trong CMD, biến trống được coi là chưa đặt.

### Import/drop và lưu media

GUI dialog và drop gọi `import_external` ([dialog](../src/ui/dialogs.rs), [drop](../src/ui/actions.rs), [controller](../src/studio/mod.rs), [managed worker](../src/studio/managed_import.rs)):

- Trong workspace: tham chiếu tương đối tại chỗ. Ngoài workspace: worker nền kiểm tra/copy/sync/probe vào thư mục riêng dưới **`.shotcut-media`**, không đổi nguồn; không thay tệp đích đang tồn tại.
- Copy được chấp nhận **giữ lại qua Undo/Redo**, không tự garbage-collect. JSON không nhúng các byte media; cần giữ/chuyển cả cây media.
- Exact duplicate pending/batch coalescing không phải dedup nội dung; dọn lỗi/lỗi thời là best-effort, với giới hạn race nêu trên.
- Chọn workspace trước khi nhập. Save As JSON **mới** phải nằm ở thư mục cha chung thích hợp bao chứa tất cả media; thư mục chứa JSON trở thành base khi Save As thành công hoặc mở dự án. Không tự đóng gói/sao chép mọi nguồn khi Save As. **Ctrl+S không overwrite**.
- **Export** nằm trên toolbar; xuất video chỉ tới **tệp mới**. Chờ trạng thái kết thúc trong **Jobs** (`Completed`, `Failed`, `Cancelled`); **Cancel** trước submit khác **Cancel active export** đang chạy. Các thao tác xuất/lưu no-replace cần hard-link support; kiểm tra đường dẫn không tạo sandbox chống sửa thư mục đồng thời.

## 6. Native PID12064 lịch sử — workflow quan sát được, giới hạn rõ

[native-workflow-identity.json](../.agentteam/native-resume/native-workflow-identity.json) ghi PID **12064**, path và command line chỉ chứa `D:\Project\rust\Shotcut\.worktrees\rust-mvp\target\release\shotcut.exe`, **7,830,528 byte**, SHA-256 **`8bc267f6fc039f794b8ae218ac45864ad99ab962302aea621a86916a9f9fa22c`**. Capture maximized `[0, 0, 1920, 1040]`; **DPI không đo**. Đây là exe **trước sửa hai P2**, không chứng minh binary đã chứa các sửa đang diễn ra hoặc đã thử VBS/CMD. PID 11356/15060/7116 trong manifest cũ không dùng làm acceptance lượt này.

[native-screenshots.json](../.agentteam/native-resume/native-screenshots.json) giữ đường dẫn, byte và SHA-256 cho **9 PNG** trong `.agentteam/native-resume/screenshots`; cả 9 khớp manifest khi đọc lại. Bằng chứng theo bước, không gộp thành nghiệm thu mọi chức năng:

| Bước | Bằng chứng đã giữ | Giới hạn |
|---|---|---|
| Mở cửa sổ | `01-maximized.png`, identity PID12064 | Một capture maximized; không đo DPI/hiệu năng hay mọi launcher. |
| Nhập hai clip đỏ/xanh | `02-imported-red.png`, `03-imported-blue.png`; JSON chứa `.shotcut-media\import-12064-1\red clip.mp4` và `.shotcut-media\import-12064-2\blue.mp4` | Hai bản copy quản lý khớp nguồn; chưa chứng minh kéo/thả Explorer, ảnh/âm thanh rời hoặc mọi alias/đường lỗi. |
| Split / Undo / Redo | `04-split.png`, `05-undo.png`, `06-redo-save.png`; V1 lưu đỏ `[0,30)`, đỏ `[30,60)`, xanh `[60,120)` | Có bằng chứng lịch sử thao tác này; không suy ra trim/move/ripple/filter đã thử. |
| Save As / mở lại | `06-redo-save.png`, `07-reopened.png` hiển thị `Project opened`; `workspace/project.json` schema 2, hai asset, ba đoạn, A1 rỗng | Không phải mọi đường Save/Open, rebase hoặc missing-tool mode đã thử. |
| Export | `08-export-completed.png`: job **#5 · Completed · 100%**, đích `workspace\export.mp4` | Thành công của output này; chưa có native cancel active export hay kiểm mọi codec. |
| Save As trùng đích | `09-save-no-replace.png`: lỗi đích đã tồn tại, OS error 183 | Kiểm tra JSON đích này; không suy thành nghiệm thu mọi tình huống no-replace/export. |

[Native content summary](../.agentteam/native-resume/native-content-summary.json) ghi profile 1280 × 720, 30/1 fps, 48 kHz; [source-before.json](../.agentteam/native-resume/source-before.json) / [source-after.json](../.agentteam/native-resume/source-after.json) cho bốn nguồn `blue.mp4`, `green.png`, `red clip.mp4`, `tone.wav` có hash không đổi. Đọc lại cũng khớp; đây là **nội dung của checkpoint lịch sử không đổi**, không chứng minh metadata hay không từng sửa tạm. Green/tone không được coi là đã nhập native.

[native-output-hashes.json](../.agentteam/native-resume/native-output-hashes.json) khớp tệp hiện có dưới `.agentteam/native-resume/workspace`:

| Tệp | Byte | SHA-256 |
|---|---:|---|
| `project.json` | 7457 | `27599b7bd34eb0f1d31cc466c3c048b7f92be7450226ab78e533a723a0d424b6` |
| `export.mp4` | 106664 | `181db9a99801087ea446d870c2a06c67b9111fb90d9d8bc6d1331b5d52f6ab94` |

[Probe của parent](../.agentteam/native-resume/native-export-probe.json) ghi H.264 1280 × 720, 30/1 fps, 120 frame, 4 giây; AAC stereo 48 kHz. [Decode log](../.agentteam/native-resume/native-export-decode.log) rỗng; exit probe/full decode 0 lấy từ summary, không suy từ log rỗng. [Audio log](../.agentteam/native-resume/native-export-audio.log) ghi mean −24.1 dB, peak −20.7 dB.

[Review nội dung độc lập mới](../.agentteam/native-resume/content-review.md), [chi tiết JSON](../.agentteam/native-resume/content-review.json), đã chạy lại ffprobe/full decode và giải mã raw RGB/audio bằng công cụ có sẵn: tất cả exit 0; **đủ 120 frame**, mean RGB sau thu nhỏ của **frame 0–59 đỏ `(254,0,0)`, frame 60–119 xanh `(1,0,255)`**. Không phải kiểm từng pixel. Audio giải mã **stereo 48 kHz**, hai kênh có tín hiệu khác 0 trong cả hai nửa 0–2 s/2–4 s; RMS khoảng 0.062288, peak 0.09194, có AAC tail padding. Review xác minh nội dung/hash, không độc lập replay GUI hay chứng minh provenance capture-time PID.

[native-exit.json](../.agentteam/native-resume/native-exit.json) ghi PID12064 `exited: true`, `remaining_child_processes: []` lúc `2026-12-10T06:46:11.3245566+07:00`; đây là bản ghi thời điểm đó, không phải kiểm process mới. **Loa thực, realtime A/V sync, continuity/performance, DPI/thiết bị khác và full parity chưa qualified.** Gate tự động hậu sửa P2 đã hoàn tất ở mục 1–3; không chuyển workflow lịch sử PID12064 thành native acceptance cho binary mới.

## 7. Giới hạn giữ mở — full parity

[Ledger chuyển đổi lịch sử](shotcut-conversion-status.md) vẫn để mở **18 nhóm full conversion**; [filter inventory](shotcut-filter-inventory.json) không được sửa hay nâng Done trong đợt này. Những lịch sử chapter/caption/marker trong README và tài liệu cũ vẫn là lịch sử, không phải chứng nhận release này hay hoàn thành upstream rewrite.

Đợt đồng bộ **lịch sử trước seek** chỉ sửa `README.md`, `docs/quickstart-vi.md` và `docs/rust-delivery-verification.md`; không sửa source, tests hay launcher. Đợt đó đã kiểm tra UTF-8, liên kết cục bộ, diff và đối chiếu các review P2 cùng JSON gate/test/release đã giữ; không chạy lại Cargo/build/test, GUI hay commit. Đây không phải checklist xác minh mới của wave seek.

## Phụ lục lịch sử: PID16052 mở JSON lỗi trên binary sau P2, trước seek

Sau khi kiểm toán read-only ở trên, mở trực tiếp `target/release/shotcut.exe` làm PID **16052**. Đã lưu capture duy nhất tại [`pid16052-open-error.png`](../.agentteam/native-resume/final-native/pid16052-open-error.png) và metadata/hash tại [`pid16052-open-error-evidence.json`](../.agentteam/native-resume/final-native/pid16052-open-error-evidence.json). Quan sát trên cửa sổ là thông báo `Error opening: invalid document JSON: expected ident at line 1 column 2`; cũng thấy `FFmpeg/ffprobe unavailable` và dự án trống. Process được ghi nhận đang phản hồi khi đọc metadata; sau đó cửa sổ đã đóng và PID không còn chạy.

Capture là bằng chứng cho một lần quan sát UI, **không phải acceptance test**: đường dẫn/tệp thực tế được đưa vào Open, nội dung tệp và việc mở thành công một dự án JSON hợp lệ chưa được xác lập; không có workflow media, save, export hoặc kiểm tra lỗi FFmpeg thực hiện trong lần này. Exit code, DPI và environment override kế thừa không được xác lập. SHA-256 exe đã đọc trực tiếp khớp với identity ở trên; capture/hash cùng metadata giữ lại để phân biệt lần quan sát này với PID12064 lịch sử. Vì có lần quan sát GUI giới hạn này, câu ở phần trước về việc không chạy lại GUI chỉ mô tả phạm vi kiểm toán read-only đó, không mô tả toàn bộ phiên.
