# Kiểm chứng giảm trễ seek — wave hậu review 2026-12-12

**Phạm vi:** trình dựng Rust **Partial**, egui/eframe + **FFmpeg/ffprobe bên ngoài**; không phải hoàn tất Shotcut rewrite, codec thuần Rust, tương thích `.mlt` hay full parity. Worktree `D:\Project\rust\Shotcut\.worktrees\rust-mvp`, nhánh `rewrite/rust-mvp`, HEAD `61c8f48` **cùng thay đổi chưa commit**. [Bắt đầu nhanh](quickstart-vi.md) · [Bàn giao và lịch sử](rust-delivery-verification.md).

**Release hiện tại có bounded native smoke PID10400 (mục 4), không phải GUI acceptance đầy đủ.** Gate tự động, harness headless, review và quan sát native là các lớp bằng chứng riêng; PID12064 và PID16052 là lịch sử binary trước wave seek.

## 1. Thay đổi và giới hạn sử dụng

- Renderer cắt cửa sổ **trước phần xử lý pixel tốn kém** trên đường video đủ điều kiện. Vẫn giữ pha ánh xạ nguồn/FPS/speed/pad của graph đầy đủ, clock effects/caption và vị trí timeline; không đặt input `-ss` tổng quát. **Nguồn nén vẫn có thể phải giải mã prefix** trước mốc seek. Không tuyên bố tăng tốc input seek, giải mã nguồn hoặc đường audio.
- **Fallback toàn plan về graph gốc** nếu có bất kỳ transition nào, hoặc có clip video trên track hiển thị, effects đang bật, với **rotation không trung tính hoặc bất kỳ scale key nào**. Kể cả key có giá trị trung tính, Hold, hoặc clip ngoài đoạn seek cũng fallback. Không ghép nửa graph tối ưu với nửa graph gốc; graph gốc và giới hạn vốn có vẫn giữ nguyên. Plan chỉ có scale hằng không key và rotation trung tính có thể đủ điều kiện nếu không có transition. Không áp dụng số tăng tốc bên dưới cho các plan fallback.
- Studio chỉ gộp **preview hiện tại có cùng danh tính hợp lệ** (generation/revision/request/render target, chưa hủy): đang chờ, đang chạy hoặc đã thành công. Target khác thay thế yêu cầu cũ; lỗi/hủy cho phép thử lại; edit/refresh vô hiệu hóa reuse. Đây không phải cache mọi frame hay dedup nội dung media.
- **Seek vẫn Pause**, cả khi đang phát hoặc seek cùng target. Bấm **Play/Space** để phát tiếp; không tự resume. Không có cam kết “0 lag”, realtime chung, loa thực hay A/V sync.

[Renderer rereview](../.agentteam/seek-latency/renderer-rereview.md) kết luận **scoped APPROVE**: P1 animated-scale được chặn bằng fallback graph gốc, không phải chứng minh animated scale window-safe. Bốn focused test độc lập pass; không phải gate/GUI đầy đủ. [Studio review](../.agentteam/seek-latency/studio-review.md) **PASS / APPROVE** dedup trong phạm vi, 13 focused test pass; mailbox giả lập không phải đo decoder/GUI/OS scheduling.

## 2. Số đo cuối — frozen-03, không phải release GUI

Nguồn chính: [performance-analysis-final.md](../.agentteam/seek-latency/performance-analysis-final.md) và [JSON](../.agentteam/seek-latency/performance-analysis-final.json); **không dùng số frozen-02 làm số cuối**. Chương trình đo là [`postfix/frozen-03/build/probe.exe`](../.agentteam/seek-latency/postfix/frozen-03/build/probe.exe), liên kết rlib riêng của run; **không phải `target/release/shotcut.exe`**. [Binary/tool identity](../.agentteam/seek-latency/postfix/frozen-03/binary-identity.json), [build record](../.agentteam/seek-latency/postfix/frozen-03/build.json).

Fixture duy nhất: MP4 H.264/AAC tổng hợp 65 s, 1280×720 30 fps, stereo 48 kHz, **52,036,282 byte**, SHA-256 `fe7e5dd7e86394a8a00ff3d009ce39cb06ac5378885b781e5304654cc9302382`. Tools giữ lại là FFmpeg/ffprobe **9.0.1-full_build-www.gyan.dev**. Đây là plan neutral không scale key, đủ điều kiện tối ưu.

Đơn vị **ms**, trung vị **[min–max]**, n=3; ratio = trung vị baseline / trung vị frozen-03. Raw video tính từ trước spawn đến đủ **3,686,400 byte RGBA** của frame đầu, không gồm import/probe/compile plan/tạo job:

| Raw video seek | Baseline | Frozen-03 | Ratio |
|---|---:|---:|---:|
| 0 s | 50.894 [50.288–56.053] | 46.371 [45.380–50.447] | 1.10x |
| 30 s | 2515.201 [2402.982–2845.743] | 202.650 [200.327–210.562] | **12.41x** |
| 40 s | 3397.276 [3361.907–3547.926] | 253.119 [248.005–254.515] | **13.42x** |

- **Studio đang phát 30 s → seek/dừng đúng 40 s:** **286.002 [283.486–317.524] ms**, n=3, từ seek đến preview đúng pixel, playhead frame 1200 và `playing=false`. Harness trước đó xác nhận playback tiến từ frame 900 đến 901, revision 3→5, pixel đổi. Đây là public Studio API/software preview **headless, không phải độ trễ input/presentation GUI hay audio vật lý**. Synchronous call 0.026 ms không phải số đo hiển thị.
- Studio single seek30/40: **231.325 / 283.266 ms**; burst đến 40: **298.754 ms** tính từ seek cuối. Baseline/final khác vòng đời Studio, thứ tự/cache và mốc đồng hồ, nên không coi ratio Studio là benchmark trạng thái giống hệt. Sau khi đúng preview còn quan sát 300 ms; không chứng minh mọi lịch race hay tương lai vô hạn. Hai request cùng40 không phân biệt được generation chỉ bằng pixel.
- Raw audio đủ **8192 byte / 1024 stereo f32le frames**: **49.025 / 77.847 / 87.547 ms** ở 0/30/40 s. Sai khác số đo nhỏ không phải bằng chứng thuật toán audio prefix đã được tăng tốc.
- **30/30 cases**, **30/30 output lưu khớp byte baseline**: 9 raw RGBA + 9 audio chunk + 3 natural preview + 9 Studio frame. [Summary](../.agentteam/seek-latency/postfix/frozen-03/summary.json), [cases.csv](../.agentteam/seek-latency/postfix/frozen-03/cases.csv), [output-hashes.csv](../.agentteam/seek-latency/postfix/frozen-03/output-hashes.csv). Mỗi thư mục case giữ `result.txt`, timing, parity và stderr.
- Tất cả 30 outer probe exit0, không timeout, private Windows Job ghi **0 process trước/sau cleanup**. Raw stream **cố ý bị kill sau chunk đầu**, inner FFmpeg exit **1**, không gọi là clean whole-stream exit. Ba natural preview tự hoàn tất, inner exit không được log riêng. Không suy exact first-frame/chunk thành whole-stream equivalence.

Đối chiếu của final audit: **113 product entries** khớp frozen-03/gate/current; manifest harness **118 entries** (thêm 5 support files); toàn bộ **172 gate entries** khớp hash/size tại thời điểm audit. Chỉ n=3 fixed-order trên fixture này, không có ngưỡng latency acceptance, percentile, cold-cache hay cam kết arbitrary media/VFR/nonzero-PTS.

## 3. Gate tự động và identity release seek

### FINAL sau GUI — parent chạy mới 03:37–03:39 ngày 2026-12-12 +07

[Check results](../.agentteam/seek-latency/gates-checks-final-delivery/results.json), [summary](../.agentteam/seek-latency/gates-checks-final-delivery/test-summary.json), [identity](../.agentteam/seek-latency/gates-checks-final-delivery/identity.json): fmt/check/clippy/all-target test/doc **5/5 exit0**; **685 pass / 0 fail / 5 intentional helper ignores / 56 targets / 0 runtime SKIP / 0 doc-tests**. Thời gian **1.815 / 1.191 / 1.256 / 85.969 / 1.531 s**.

[Release results](../.agentteam/seek-latency/gates-release-final-delivery/results.json), [summary](../.agentteam/seek-latency/gates-release-final-delivery/test-summary.json), [identity](../.agentteam/seek-latency/gates-release-final-delivery/identity.json): build **1.107 s**, smoke **26.766 s**, cả hai exit0; **23 pass / 0 fail / 0 ignore / 4 targets / 0 runtime SKIP**. Smoke chồng lấp, **không cộng vào685**. Cả hai gate manifest ghi **172 source entries không đổi** trong lượt chạy; docs ngoài source manifest. Đây là parent-run evidence, không phải lệnh người sửa docs chạy.

[Final release identity](../.agentteam/seek-latency/gates-release-final-delivery/release-identity.json) lúc **03:39:14.5841079 +07**: **7,846,912 byte**, SHA-256 `2f9e13fef1ed668b691ae77bf252ea01dc500eb86c2e893b3e42ed328936bc66`, **subsystem2**. Không đổi so với native identity/close-before; smoke khớp final artifact, **không phải full GUI acceptance**. [Scoped closeout](../.agentteam/final-delivery/closeout.md) / [JSON](../.agentteam/final-delivery/closeout.json).

### Gate hậu review trước GUI — lịch sử, không phải FINAL

Các artifact gate được giữ từ **03:12:43–03:19:52 ngày 2026-12-12 +07**, trước native PID10400; đợt docs không chạy lại chúng. “Không đổi” dưới đây chỉ nói về manifest trong từng gate, không chứng nhận các tệp docs sau cập nhật vẫn khớp manifest cũ.

Năm gate hậu review đều exit0: [results](../.agentteam/seek-latency/gates-checks-post-review/results.json), [summary](../.agentteam/seek-latency/gates-checks-post-review/test-summary.json), [identity](../.agentteam/seek-latency/gates-checks-post-review/identity.json). Thời gian fmt/check/clippy/test/doc: **1.681 / 3.028 / 3.662 / 114.077 / 1.642 s**. Test: **685 passed, 0 failed, 5 intentional helper ignores, 56 targets, 0 runtime SKIP; 0 doc-tests**. Năm ignore là subprocess helper, không phải workflow bị bỏ qua. [Source-before](../.agentteam/seek-latency/gates-checks-post-review/source-before.json) và [source-after](../.agentteam/seek-latency/gates-checks-post-review/source-after.json): **172 entries**, không đổi trong gate.

Hai gate release sau review cũng exit0: [results](../.agentteam/seek-latency/gates-release-post-review/results.json), [summary](../.agentteam/seek-latency/gates-release-post-review/test-summary.json), [source identity](../.agentteam/seek-latency/gates-release-post-review/identity.json). Build **66.228 s**; smoke **26.472 s**, **23 pass / 0 fail / 0 ignore / 0 runtime SKIP trên 4 targets** (`seek_render_tests`, `playback_tests`, `basic_workflow_tests`, `windows_console_tests`). Smoke chồng lấp suite, **không cộng vào 685** và không phải native GUI.

[release-identity.json](../.agentteam/seek-latency/gates-release-post-review/release-identity.json) ghi lúc `2026-12-12T03:19:52.9402261+07:00`:

```text
path: D:\Project\rust\Shotcut\.worktrees\rust-mvp\target\release\shotcut.exe
bytes: 7846912
sha256: 2f9e13fef1ed668b691ae77bf252ea01dc500eb86c2e893b3e42ed328936bc66
PE subsystem: 2
branch: rewrite/rust-mvp
HEAD: 61c8f4882b9ec441ba2ea3ce4ef4d9199b5b0af6 + dirty worktree
```

Final performance audit ghi release validation còn pending ở handoff của nó; **gate release riêng trên đã có kết quả tự động**. Không sửa lời kết lịch sử của audit thành release-EXE benchmark hay GUI pass. **Native smoke ở mục 4 không phải GUI acceptance đầy đủ**. Lịch sử **665/55 + 18 smoke**, hash `698155…a5d` và native PID12064/PID16052 giữ riêng tại [bằng chứng bàn giao](rust-delivery-verification.md).

<a id="native-pid10400"></a>
## 4. Native smoke release hiện tại — PID10400

Nguồn: [native-current-identity.json](../.agentteam/seek-latency/native/native-current-identity.json), [screenshots.json — 11 PNG/SHA-256](../.agentteam/seek-latency/native/screenshots.json). Identity ghi exe **7,846,912 byte**, SHA-256 `2f9e13fef1ed668b691ae77bf252ea01dc500eb86c2e893b3e42ed328936bc66`, khớp release gate. Parent launch từ desktop **Win+R → `start-shotcut-release.vbs`**, start **2026-12-12T03:23:07.2520799+07:00**, còn responding tại **03:34:14.1760509+07:00**. Đây là identity/observation ban đầu. [Close record sau đó của parent](../.agentteam/seek-latency/native/native-current-close.json) ghi PID10400 responding lúc **03:37:13.3249896 +07**, `close_main_window_requested=true`, `wait_exit=true`, **numeric exit0**, PID absent lúc **03:37:13.5195717 +07**, **0 remaining direct children**, `force_kill_used=false`. Parent báo đã giữ `Process.Handle` để đọc numeric exit; JSON ghi kết quả nhưng không encode handle retention. Đây không phải process check mới của người sửa docs, all-descendant cleanup hay exit của PID16996.

Không explicit tool overrides trong route này; **`environment_read_back=false`**: không suy rằng biến kế thừa chắc chắn unset, hoặc đã xác minh native dùng tool/version nào. Project là `baseline/seek-postfix-gui-01.shotcut.json`, SHA-256 `469a3099f7c253cbc86d31f79078e52688a2cd1c46790a35fcc4c2fdcaf6078b`; fixture hash trùng fixture nêu ở mục 2.

| Quan sát native được giữ | PNG chính xác | Giới hạn |
|---|---|---|
| Desktop Run gọi VBS; GUI mở | [launcher-start](../.agentteam/seek-latency/native/launcher-start.png), [empty-maximized](../.agentteam/seek-latency/native/empty-maximized.png) | Identity đọc sau liên kết PID10400; không environment readback. |
| JSON mở, timeline **1950 frames / 65 s**, monitor frame0; Fit về 0–65 s | [project-loaded](../.agentteam/seek-latency/native/project-loaded.png), [fit-timeline](../.agentteam/seek-latency/native/fit-timeline.png) | Phải click **Open project**; Enter không kích hoạt nút trong lượt này. |
| Playback gần30 tiến; Play tiếp tục phát | [near-30-playing-first](../.agentteam/seek-latency/native/near-30-playing-first.png), [playing-resume](../.agentteam/seek-latency/native/playing-resume.png), [near30-playing-repeat](../.agentteam/seek-latency/native/near30-playing-repeat.png) | Không phải exact30 assertion, GUI latency hay audio-device evidence. |
| Ruler seek khi đang phát chuyển transport về **Play/paused** gần40 | [near-40-first](../.agentteam/seek-latency/native/near-40-first.png), [seek40-paused](../.agentteam/seek-latency/native/seek40-paused.png) | Coordinate rounding/one-frame Right; riêng các ảnh này chưa xác lập exact40 content. |
| Home rồi burst40/30/10/40, các wait30 ms: label40 nhưng **vẫn hình0** | [burst-immediate](../.agentteam/seek-latency/native/burst-immediate.png) | Không ready/no-lag evidence; playhead label không chứng minh accepted image. |
| Ảnh sau wait1200 ms: burnt-in **00:00:40.000 / frame1200**, transport **00:00:40:00**, paused | [burst-settled](../.agentteam/seek-latency/native/burst-settled.png) | Đúng nội dung nhìn thấy tại capture; wait/tool roundtrip không cho quantitative GUI latency, byte equality hay unique request-generation proof. |

**Overlay chưa giải quyết:** `ffmpeg.exe - Application Error` đã hiện trong window list **trước** PID10400 launch theo parent record/identity, còn thấy ở ảnh đầu và ảnh settled, không được dismiss. **Ownership/cause chưa biết**; không khẳng định Rust gây ra, đã sửa, hoặc overlay vô hại. Vì vậy đây không phải clean-error-free native acceptance.

**PID16996 là lượt riêng:** [native-investigation/report.md](../.agentteam/seek-latency/native-investigation/report.md) xác nhận đã vắng mặt nhưng **exit cause/numeric exit code unknown**. Lượt PID10400 sống qua desktop/VBS không chứng minh lỗi trước là crash, command cleanup hay đã được VBS chữa; không gộp với PID12064/PID16052 lịch sử.

Kết luận chỉ là **bounded observed native smoke** cho một fixture và các thao tác trên. Không đo quantitative GUI input/presentation latency, physical audio/A/V sync, GUI pixel-byte equality, general parity, toàn bộ workflow Save/Export, mọi media/thiết bị/DPI hay mọi race; không biến số harness mục 2 thành số GUI.

## 5. Lệnh tái lập (không chạy trong đợt sửa tài liệu)

Dùng MSVC Developer PowerShell, FFmpeg/ffprobe đã cài, không chạy đồng thời với source writer. Thay đường dẫn tools bằng tệp có thật; đóng exe trước build. Các lệnh này tạo artifact mới, **không bảo đảm lặp lại cùng thời gian/hash**:

```powershell
Set-Location 'D:\Project\rust\Shotcut\.worktrees\rust-mvp'
$env:FFMPEG_PATH = 'C:\tools\ffmpeg\bin\ffmpeg.exe'
$env:FFPROBE_PATH = 'C:\tools\ffmpeg\bin\ffprobe.exe'
cargo fmt --all -- --check
cargo check --all-targets --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features -- --nocapture
cargo test --doc --all-features
cargo build --release --all-targets --all-features
cargo test --release --all-features --test seek_render_tests --test playback_tests --test basic_workflow_tests --test windows_console_tests -- --nocapture
(Get-Item .\target\release\shotcut.exe).Length
Get-FileHash .\target\release\shotcut.exe -Algorithm SHA256
```

Focused tests: `cargo test --test seek_render_tests -- --nocapture --test-threads=1` và `cargo test --lib studio::tests::seek:: -- --test-threads=1`. Kiểm tra log runtime SKIP, không chỉ Cargo exit0.

Harness [run.ps1](../.agentteam/seek-latency/postfix/run.ps1) dùng fixture/baseline giữ lại và tự tạo thư mục run mới; từ chối overwrite. [build-probe.cmd](../.agentteam/seek-latency/postfix/build-probe.cmd) hiện ghim đường dẫn MSVC/Rust và hash dependency rlibs cục bộ; cần các dependency đúng, không phải script portable. Chỉ dùng `-SourceFrozen` sau khi mọi source writer đã dừng:

```powershell
$toolBin = Split-Path -Parent $env:FFMPEG_PATH # thư mục phải có cả ffprobe.exe
$runName = 'verify-' + (Get-Date -Format 'yyyyMMdd-HHmmss')
& .\.agentteam\seek-latency\postfix\run.ps1 -ToolBin $toolBin -SourceFrozen -RunName $runName
Get-Content ".\.agentteam\seek-latency\postfix\$runName\summary.json"
Import-Csv ".\.agentteam\seek-latency\postfix\$runName\cases.csv"
```

Không truyền `GuiProjectPath` để giữ đúng 30-case headless matrix; frozen-03 có `gui_project` rỗng. Kiểm `source-before/built/after`, binary/tool identity, output hashes/parity, raw kill/reap, outer exit/timeout/private-job counts và từng timing; không ghi đè frozen-03. [Baseline timings](../.agentteam/seek-latency/baseline/timings.csv) cần đọc cùng [baseline-review.md](../.agentteam/seek-latency/baseline-review.md), không dùng demux/trim controls làm timeline speedup.

Đợt tài liệu này chỉ đọc bằng chứng và kiểm docs; **không chạy Cargo/build/harness/GUI**. Full parity vẫn mở trong [ledger lịch sử](shotcut-conversion-status.md); không nâng inventory Done.
