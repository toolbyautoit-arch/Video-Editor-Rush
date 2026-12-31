# Bắt đầu nhanh: Shotcut Rust trên Windows

## Rush v0.2.8

1. Chọn clip, bật **Ripple** nếu muốn các clip sau dịch theo, rồi bấm **Properties → 2x**. Xem nhãn **PROXY** để biết khi nào ảnh tĩnh được thu nhỏ cho màn hình xem trước.
2. Vào **Filters → Zoom** và chọn mức phóng. Kéo thanh trượt rồi thả để ghi một lần chỉnh. Chọn **Reset zoom** để trở về 100%. Các keyframe Scale vẫn có hiệu lực từ mốc đầu tiên.
3. Kéo video từ Media xuống A1 để lấy riêng âm thanh. Để tách tiếng của clip trên timeline, kéo từ thân clip xuống A1. Hình giữ nguyên, tiếng gốc tắt và tiếng tách ra nằm ở nơi bạn thả. Kéo thẳng xuống để giữ đồng bộ. Rãnh cần mở khóa và đủ chỗ trống. Có thể chọn nhiều clip cùng rãnh và hoàn tác một lần bằng **Ctrl+Z**.
4. Mở **Export** và kiểm tra kích thước nguồn. Chọn **H.264 / MP4 → NVIDIA NVENC**. Ứng dụng kiểm tra GPU khi khởi động. Nếu vừa đổi driver, dùng **Refresh encoders**. Chế độ **Source lossless** giữ nguyên điểm ảnh các khung được chọn ở tốc độ nguyên, với video tương thích cùng FPS, không có khoảng trống hay hiệu ứng hình. Zoom thay đổi điểm ảnh nên cần dùng chế độ khác như **High** hoặc **Visually lossless**, cả hai đều có hao hụt.

Xem [kết quả đo thực tế](benchmarks/2026-12-31-speed.md). Các mục bên dưới lưu hướng dẫn và kết quả của bản trước.

## CURRENT — menu track và kích thước export (2026-12-13)

Xem [kiểm chứng track/resolution](track-resolution-verification.md). **Windows release `3d7b9f4`: 32/32 tests.** `start-shotcut-release.vbs`; không dùng release/hash/PID editor-upgrade cũ để chứng nhận wave này. Các nhãn “hiện tại” và bằng chứng editor-upgrade bên dưới là **HISTORY**, không phải HEAD/artifact hiện tại. **18 nhóm full parity vẫn OPEN**.

- Nhấp phải **header track video/audio** để **Insert Video/Audio Track Above/Below** hoặc **Remove Track**. Menu dùng track được nhấp, không dùng lựa chọn cũ. Above/Below theo chiều nhìn thấy (UI đảo thứ tự lưu: Above = index + 1, Below = index); track mới được chọn. Track trống xóa ngay, track có clip cần xác nhận; **Cancel/Escape không đổi dự án**. Xóa track cùng clip/transition liên quan là **một edit nguyên tử, một Undo/Redo**, không xóa asset trong bin hay tệp media. **Track khóa không được xóa**.
- Trong **Export > KEEP SOURCE RESOLUTION (default)**, nguồn là moving-video đã có clip tham chiếu, distinct theo **AssetId**, lặp clip cùng nguồn chỉ tính một. Mọi track kind/cờ hidden, muted, locked đều tính; không tính still, audio-only, dangling reference, nguồn chưa dùng trong bin hoặc chỉ có source In/Out. **0 nguồn dùng Project; 1 tự chọn nguồn đó; nhiều nguồn để trống**, phải chọn dòng tên/path/ID hoặc **Project resolution (explicit override)**, không tự lấy nguồn đầu/lớn nhất.
- Xem **Output: width x height | num/den fps** trước khi gửi. Chỉ snapshot export đổi width/height; project live và **FPS rational project hiện tại** giữ nguyên, không lấy FPS native/retime. Nguồn **240 fps** vẫn cấp geometry được với project hợp lệ. Kích thước phải **chẵn, 16..4096** mỗi chiều; không tự round/downscale/fallback Project. Chưa chọn/lỗi geometry/draft hết hiệu lực sẽ chặn export; mở lại khi dự án thay đổi. Default mới thuộc GUI; **legacy API vẫn Project**. Giữ kích thước không có nghĩa giữ nguyên chất lượng/pixel/HDR/metadata nguồn.

Parent [precommit gate03](../.agentteam/track-native-resolution/precommit-gate03/results.json) / [summary](../.agentteam/track-native-resolution/precommit-gate03/test-summary.json): mọi gate fmt/check/strict Clippy/test/doc/debug build exit 0; **803 pass / 0 fail / 6 intentional helper ignore / 63 targets / 0 runtime SKIP / 0 doc-tests**, **190 source entries** không đổi. Native **debug PID17184**, [16 ảnh](../.agentteam/track-native-resolution/native-screenshots.json), chỉ smoke giới hạn: SINGLE mặc định **2048×1080** dù project **1280×720**, Jobs Completed; [probe/full decode output](../.agentteam/track-native-resolution/native-fixture/native-output-verification.json) H.264/AAC **60 frame / 2 s / 30 fps** exit 0, nguồn/JSON fixture không đổi. MIXED chọn 2560 hoặc Project 1280 là quan sát settings, không phải export đã chạy. [Close](../.agentteam/track-native-resolution/native-debug-close.json) exit 0, không direct child, không chứng nhận mọi descendant. Đây là bằng chứng parent, không phải người sửa docs chạy Cargo/GUI/media; không full GUI/release/performance acceptance.

## Hướng dẫn chung và lịch sử editor-upgrade

Đây là **trình dựng video Rust còn Partial**, không phải bản chuyển đổi hoàn chỉnh của Shotcut gốc. Giao diện dùng egui/eframe; giải mã, probe và xuất video dùng **FFmpeg/ffprobe bên ngoài**, không phải bộ codec thuần Rust. Dự án dùng JSON riêng, **không tương thích `.mlt`**.

**HISTORY — editor-upgrade:** xem [bằng chứng/gate và giới hạn lịch sử](editor-upgrade-verification.md). Có native smoke giới hạn trên binary cũ **PID16852**, gồm export H.264 NVENC/High và Follow cuộn trang; **không phải GUI acceptance đầy đủ hoặc certification của track/resolution**. Harness public API kiểm tra media là bằng chứng riêng, không phải chạy GUI exe. Các tổng/hash/PID của wave seek cũ được giữ ở mục lịch sử cuối trang.

**Chạy ở worktree Rust bên dưới, không ở root `D:\Project\rust\Shotcut`: root chỉ là Rust stub in “Hello, world!”, không phải upstream C++ hoặc editor.** Bản đang bàn giao còn thay đổi chưa commit; không có cam kết chỉ checkout HEAD là tái tạo được artifact.

## 1. Build release và mở ứng dụng

Checkout đang bàn giao:

```text
D:\Project\rust\Shotcut\.worktrees\rust-mvp
```

**Đã có `target\release\shotcut.exe` phù hợp thì mở VBS/exe ngay, không cần Cargo hay build lại** (vẫn cần FFmpeg/ffprobe và runtime của máy). Chỉ khi build từ source mới cần Rust stable MSVC, Visual Studio C++ Build Tools và Windows SDK. Khi đó mở **Developer PowerShell/Developer Command Prompt của Visual Studio**, vào đúng worktree rồi build:

```powershell
Set-Location 'D:\Project\rust\Shotcut\.worktrees\rust-mvp'
cargo build --release
```

Sau khi build thành công, khuyến nghị nhấp đúp **[start-shotcut-release.vbs](../start-shotcut-release.vbs)**. Launcher này đặt thư mục làm việc về checkout và gọi trực tiếp `target\release\shotcut.exe`, **không mở cửa sổ CMD/PowerShell**. Nó không build, tải xuống hay cài đặt gì. Khi đã có exe phù hợp, chạy ứng dụng không cần Rust/Cargo; vẫn cần FFmpeg/ffprobe và các phụ thuộc chạy của máy.

Có thể chạy trực tiếp `target\release\shotcut.exe`. Khi đó **workspace ban đầu là thư mục làm việc hiện tại**, không tự động là thư mục chứa exe. Với VBS, workspace ban đầu là checkout. Hãy chọn workspace riêng ở bước 3 trước khi nhập để tránh lưu media quản lý trong cây mã nguồn.

## 2. Chuẩn bị FFmpeg và ffprobe

Cần cả `ffmpeg.exe` và `ffprobe.exe`. Hai biến tùy chọn **`FFMPEG_PATH` / `FFPROBE_PATH` phải trỏ tới từng tệp exe**, không phải thư mục. Giá trị được đặt nhưng không hợp lệ sẽ báo lỗi, **không thử fallback**. Ví dụ cho phiên Developer PowerShell hiện tại:

```powershell
$env:FFMPEG_PATH = 'C:\tools\ffmpeg\bin\ffmpeg.exe'
$env:FFPROBE_PATH = 'C:\tools\ffmpeg\bin\ffprobe.exe'
.\start-shotcut-release.vbs
```

Nếu không đặt override, **ứng dụng** tìm công cụ một lần khi khởi động, theo thứ tự:

1. `tools\ffmpeg\bin` cạnh exe; với bố cục Cargo, tiếp tục qua các thư mục tổ tiên trong `target` đến gốc checkout, không tìm vượt gốc checkout.
2. Các thư mục trong `PATH`.
3. Các thư mục gói Gyan FFmpeg đã tồn tại trong `%LOCALAPPDATA%\Microsoft\WinGet\Packages`, chấp nhận tên thư mục phiên bản khác nhau. Đây không phải thao tác cài WinGet, cũng không hứa chọn phiên bản mới nhất.

Đóng/mở lại ứng dụng sau khi sửa cấu hình. Việc tìm thấy tệp không bảo đảm codec/filter tương thích; xuất H.264/AAC cần `libx264` và `aac`. Không có cam kết tương thích mọi phiên bản FFmpeg.

**Phân biệt launcher CMD:** [start-shotcut-release.cmd](../start-shotcut-release.cmd) chạy release, còn [start-shotcut.cmd](../start-shotcut.cmd) chạy debug (`cargo build` để tạo debug). Hai wrapper này vẫn tự tìm tại checkout `tools\ffmpeg\bin`, rồi PATH, rồi vị trí Gyan WinGet **ghim `ffmpeg-9.0.1-full_build`** và truyền các biến công cụ cho ứng dụng. Chúng không dùng cùng toàn bộ thuật toán discovery mới của exe/VBS. Chạy CMD trong terminal đang mở để đọc lỗi; wrapper không pause. Biến đặt trong terminal chỉ áp dụng cho tiến trình kế thừa, không tự áp dụng cho lần nhấp đúp Explorer khác; không cần dùng `setx` hay sửa môi trường lâu dài.

## 3. Chọn workspace và profile

Tạo một thư mục có quyền ghi, ví dụ `D:\Video\Demo`. Khi dự án còn trống, chọn **File > Workspace folder**, điền thư mục vào **Full path**, rồi bấm **Workspace folder**. Workspace là gốc media của dự án; thư mục đích phải tồn tại.

Chọn **File > Project profile** trước khi dựng, hoặc bấm thông tin kích thước/fps trên toolbar. Mặc định là **1280 × 720, 30/1 fps, stereo 48 kHz**; chỉnh thủ công rồi **Apply profile**.

Để khớp nguồn, chọn rõ một video chuyển động trong **Media bin** hoặc một media clip trên timeline, rồi mở **Project profile > Match source reference**. Xem **Reference** (nguồn, đường dẫn/ID) và **Proposed** trước khi bấm **Match selected source**. Nếu lựa chọn ở bin và timeline khác nhau, có hai nút riêng **Match timeline clip: … / Match media bin: …**; chọn đúng nguồn, không có “nguồn đầu tiên” tự chọn. Audio-only/still/metadata không hợp lệ không dùng để match.

- Chỉ có catalog assets hoặc track trống: có thể đổi cả geometry và FPS, miễn **không có clip, subtitle cue, marker, transition hoặc source In/Out đã lưu**.
- Có bất kỳ dữ liệu thời gian nào nêu trên, **kể cả chỉ marker hoặc source range**: FPS bị khóa. Nếu FPS nguồn khác, **Match geometry only** (hoặc nút mang tên nguồn khi có hai lựa chọn) chỉ đổi kích thước, giữ nguyên FPS/lưới thời gian. Không tự retime và không lách guard bằng cách gõ FPS thủ công.
- Một profile không thể khớp mọi nguồn trộn. Khớp theo metadata không bảo đảm VFR, orientation/SAR, HDR hay pixel gốc; chất lượng xuất cao hơn không khôi phục chi tiết đã mất do scale/frame conversion. Trong hộp Export có **Review project profile...** để quay lại kiểm tra.

## 4. Nhập hoặc thả media

Bấm **+ Import** hoặc Ctrl+I. Trong **Full path**, dán đường dẫn tuyệt đối tới tệp, ví dụ `D:\Nguon\clip 01.mp4`, **không bọc ngoặc kép**, rồi bấm **Import media**. Có thể kéo/thả các tệp media cục bộ vào cửa sổ. Để mở JSON bằng thả tệp, thả **một JSON riêng**, không trộn JSON với media hoặc nhiều JSON.

Cả hộp nhập và thả media đều dùng luồng `import_external`:

- Tệp đã nằm trong workspace được **tham chiếu tại chỗ**, không sao chép.
- Tệp ngoài workspace được sao chép vào thư mục riêng cho mỗi lần nhập dưới **`.shotcut-media\import-…`** trong workspace. Kiểm tra đường dẫn, copy, đồng bộ tệp và probe chạy ở worker nền; chờ trạng thái hoàn tất trước khi thao tác tiếp. **Nguồn không bị sửa hoặc di chuyển**; cần đủ dung lượng cho bản sao.
- Bản sao đã được chấp nhận được giữ để **Undo/Redo** còn dùng được; không có tự động thu gom media không dùng. Đừng xóa `.shotcut-media` chỉ vì đã Undo hoặc xóa clip.
- Chỉ gộp đường dẫn trùng **chính xác** trong batch/đang chờ. Không deduplicate theo nội dung hay danh tính tệp, không gộp mọi bí danh hoa/thường Windows; nhập lại nguồn ngoài sau khi hoàn tất có thể tạo bản sao mới.
- Nhập lỗi hoặc kết quả lỗi thời được dọn **best-effort** ở nền. Khóa tệp, lỗi quyền hay tắt tiến trình đột ngột có thể để lại tệp. Kiểm tra đường dẫn không phải sandbox chống kẻ thay thư mục/reparse point đồng thời.

Chọn track đích trên timeline, nhấp đúp nguồn trong **Media bin**, hoặc chọn nguồn rồi bấm **+ Add to selected track** để nối vào cuối track. Cũng có thể kéo nguồn xuống timeline. Dùng **+ Video / + Audio** để thêm track.

## 5. Cắt, sắp xếp và chỉnh nhẹ

- Muốn bỏ một đoạn ở giữa, đặt đầu phát ở đầu đoạn và nhấn **S** để tách clip. Chọn phần bên phải, đưa đầu phát đến cuối đoạn rồi nhấn **S** lần nữa. Chọn đoạn vừa tách ở giữa và nhấn **Delete**. Các clip phía sau trên cùng rãnh sẽ tự dịch lên để khép chỗ vừa xóa. Các khoảng trống có sẵn, rãnh khác, phụ đề và mốc đánh dấu vẫn được giữ nguyên.
- **X**, **Shift+Delete** và **Ctrl+X** cũng tự khép chỗ vừa xóa. **Ctrl+X** lưu các clip vào bộ nhớ tạm để dán bằng **Ctrl+V**. Muốn giữ lại chỗ trống, hãy chọn một clip và bấm **Lift**. Kéo mép trái hoặc phải của một clip để chỉnh điểm đầu hoặc cuối.
- Giữ **Ctrl** và nhấp để chọn thêm từng clip hoặc **Shift** và nhấp để chọn một dải trên cùng rãnh. Thả phím rồi kéo bất kỳ clip nào trong nhóm. Khi kéo về đầu dòng thời gian, clip đầu tiên dừng ở khung hình 0 và các clip trong nhóm giữ khoảng cách tương đối. Nếu vị trí đầu đã có clip chắn chỗ, Rush dịch các clip khác trên rãnh đích để chèn nhóm vào. Một lần **Ctrl+Z** hoàn tác cả thao tác. Dùng **Ctrl+Y** để làm lại.
- Trong **Inspector > Properties**, chỉnh **Volume dB** (0 dB là gốc) hoặc **Opacity %**. **Filters** có **Grayscale**, Sepia và các hiệu ứng giới hạn; **Enable clip effects** bật/tắt hiệu ứng. Các thay đổi này không có nút Apply chung; riêng **Speed x** cần **Apply speed**.
- Dùng transport dưới preview để phát/dừng và tua trên timeline. **Tua (seek) luôn dừng phát**; bấm **Play** hoặc **Space** để phát tiếp, không tự resume. Preview cần FFmpeg; đồng hồ mức âm không tự chứng minh loa phát tiếng hay A/V đồng bộ.
- **Follow playhead** mặc định bật: timeline cuộn **ngang theo trang** khi playhead gần mép, không đổi zoom hay vị trí dọc. **Center** hoặc **F** (không modifier, khi không nhập text/hộp thoại/gesture) đưa playhead về giữa viewport mà không đổi thời gian hay trạng thái phát.
- Cuộn ngang/thanh cuộn thủ công tạm ngưng Follow, hiện **Follow paused**. Play, seek, Center hoặc bật lại Follow cho phép tiếp tục; có thể tắt checkbox để giữ viewport. Khi đang giữ pointer, kéo/trim clip/caption, kéo/thả hoặc mở hộp thoại, capture/thao tác thủ công được ưu tiên, không tự cuộn giành con trỏ. Seek vẫn dừng phát, không tự resume.
- Wave này giảm việc xử lý pixel trước mốc seek và tránh khởi động lại preview hiện tại trùng hợp lệ; **không phải tua đầu vào/giải mã nguồn nhanh hay tăng tốc audio**. Video nén vẫn có thể phải giải mã phần trước mốc. Plan có transition, hoặc clip video hiển thị + bật effects có rotation không trung tính hay **bất kỳ scale key nào**, dùng lại **toàn bộ graph gốc**, nên không hứa cùng mức tăng tốc. Xem [số đo và giới hạn](seek-latency-verification.md).

## 6. Save As JSON mới và mở lại

Chọn **File > Save as** hoặc Ctrl+S; điền đường dẫn JSON **mới, chưa tồn tại**, ví dụ `D:\Video\Demo\project-001.json`, rồi bấm **Save project as** và chờ hoàn tất. Lần sau dùng `project-002.json`: **Ctrl+S cũng là Save As, không ghi đè**. Không lưu khi import còn đang chờ.

**Đặt JSON tại gốc chung phù hợp của toàn bộ media**: mọi media tham chiếu phải nằm dưới thư mục chứa JSON đích. Với ví dụ này, `D:\Video\Demo` phải chứa cả `.shotcut-media` lẫn các nguồn tham chiếu tại chỗ. Đặt JSON vào thư mục con không bao chứa media có thể bị từ chối. Save As thành công đổi project base sang thư mục chứa JSON; mở JSON cũng dùng thư mục đó làm base. JSON chỉ lưu tham chiếu tương đối, **không đóng gói media bên trong**. Giữ nguyên các tệp/thư mục media, kể cả `.shotcut-media`, khi chuyển dự án.

Chọn **File > Open** / Ctrl+O, nhập đường dẫn rồi bấm **Open project** để mở lại.

## 7. Xuất video mới và kiểm tra Jobs

Bấm **Export** ở bên phải toolbar (**không phải File > Export video**). [Ảnh settings thực tế](../.agentteam/editor-upgrade/native/07-nvenc-settings-before-submit.png) cho thấy các lựa chọn sau, không còn combo Encoder gộp định dạng:

1. **Định dạng/container:** chọn **H.264 / MP4**, **HEVC / MP4**, **VP9 / WebM (CPU)** hoặc **Rendered master (CPU)**. Container theo lựa chọn, **không theo hậu tố đường dẫn**; ứng dụng không tự sửa đường dẫn. Dùng `.mp4`, `.webm` hoặc `.mkv` phù hợp.
2. **Encoding:** chọn **CPU** (mặc định), hoặc **NVIDIA NVENC / Intel QSV / AMD AMF** cho H.264/HEVC khi nút khả dụng. VP9 và rendered master chỉ dùng CPU.
3. **Quality:** chọn **Standard / High / Visually lossless / Custom quantizer**; có thanh **Audio kb/s** riêng. Mặc định **High = 18, audio 320 kb/s**. CPU dùng CRF, NVENC dùng constant QP, QSV dùng ICQ, AMF dùng QP; con số bằng nhau **không có nghĩa chất lượng ngang nhau**. **Visually lossless vẫn là lossy**, không phải lossless toán học, cũng không bảo đảm chất lượng nguồn ban đầu. Đây không phải ô nhập video bitrate.
4. Trong **Full path**, điền đường dẫn tuyệt đối **mới, chưa tồn tại**, ví dụ `D:\Video\Demo\output-001.mp4`, rồi bấm **Export video**. Kiểm tra **Output** (kích thước/FPS thực sẽ xuất), **Current project** và cảnh báo trước khi gửi.

**Hardware:** chờ kiểm tra nền hoặc bấm **Refresh encoders**, mở **Encoder diagnostics** để xem lý do khả dụng/lỗi. Có tên encoder trong FFmpeg chưa đủ: cần driver/device khởi tạo được. Probe chỉ thử **320×240, 30 fps, High 18**; profile/kích thước/FPS/session khác vẫn có thể thất bại. Chọn hardware là chọn chính xác backend đó, **không có fallback CPU tự động khi lỗi**; muốn CPU phải chọn lại rõ ràng. Máy được ghi nhận có NVENC chạy được; QSV/AMF không khởi tạo được ở lượt này, không phải kết luận về mọi máy. **GPU chỉ tăng tốc mã hóa, không phải decode/filter/compositor/preview chạy GPU**, không hứa nhanh hơn CPU.

**Rendered master (CPU)** dùng **Matroska / FFV1 + PCM float stereo 48 kHz**, không có điều khiển bitrate PCM. Nó bảo toàn output compositor **8-bit SDR** đã render (có scale/effects/subtitle), **không bảo toàn identity của nguồn gốc**, HDR/10-bit, metadata hay chi tiết đã bị mất. Master có thể rất lớn; không gọi H.264/HEVC hoặc Visually lossless là master lossless.

Mở **Jobs** và chờ trạng thái kết thúc: **Completed**, **Failed** (kèm thông báo lỗi) hoặc **Cancelled**. Hộp thoại đóng hoặc có tệp xuất hiện chưa đủ chứng minh thành công. **Cancel** chỉ đóng hộp thoại trước khi gửi; **Cancel active export** yêu cầu hủy job đang chạy. Giữ JSON và media để chỉnh sửa tiếp; video xuất không thay cho dự án.

Save/xuất chỉ tạo tệp mới, cần thư mục đích đã tồn tại, có quyền ghi và hệ thống tệp hỗ trợ hard-link. Không chọn đích trùng nguồn/dự án. Trong ô **Full path**, dùng đường dẫn tuyệt đối không bọc ngoặc kép dù có dấu cách.

## HISTORY — release editor-upgrade và phạm vi khi đó

Các tổng/hash/PID tiếp theo chỉ thuộc snapshot editor-upgrade cũ. Xem [kiểm chứng lịch sử](editor-upgrade-verification.md) và [parent final evidence](../.agentteam/editor-upgrade/parent-final-evidence.json). Người cập nhật hướng dẫn chỉ đọc evidence/source/ảnh và kiểm tra docs, **không chạy lại Cargo, GUI hay hardware**.

- [Check final04](../.agentteam/seek-latency/gates-checks-editor-upgrade-final04/results.json) / [summary](../.agentteam/seek-latency/gates-checks-editor-upgrade-final04/test-summary.json): fmt/check/strict Clippy/test/doc đều **exit 0**, **757 pass / 0 fail / 6 intentional helper ignore / 58 target summaries / 0 runtime SKIP / 0 doc-tests**. [Release final01](../.agentteam/seek-latency/gates-release-editor-upgrade-final01/results.json) / [summary](../.agentteam/seek-latency/gates-release-editor-upgrade-final01/test-summary.json): build exit 0, smoke **23 pass / 4 targets**, chồng lấp, **không cộng vào 757**. Hai gate giữ manifest **182 source entries** không đổi; parent ghi không mismatch với source hiện tại.
- [Release identity](../.agentteam/seek-latency/gates-release-editor-upgrade-final01/release-identity.json): **7,958,016 byte**, SHA-256 `94c68d1f3f7dcdbb3d95cf77fb1a508afbb1e30acb6b773e556c3f35d2abd93a`, PE subsystem **2**; [native identity PID16852](../.agentteam/editor-upgrade/native/identity.json) khớp binary. Đây là release cục bộ, không phải installer/package hay build tái tạo chỉ từ HEAD.
- [Explicit shared-target compile](../.agentteam/editor-upgrade/real-validation/final-shared-target-compile.json) exit 0; artifact build và harness thực thi khớp SHA-256 `721a3cf9cb94e00bddb101e0aa6b8971ccf37899178f7bdd5a77bc2add316068`. Final05 thay thế association hardware final04 đã build/chạy khác target, không gọi final04 là freshly rebuilt executed harness. [Public API hardware harness freshly rebuilt, parent-serial-final05](../.agentteam/editor-upgrade/real-validation/runs/parent-serial-final05/evidence.json): **PASS**, bốn export `ffv1`, `libx264`, `h264_nvenc`, `hevc_nvenc` ở **1280×720, 30/1 fps, 90 frame**; master khớp mọi RGBA frame và PCM chính xác. Đây **không phải test GUI `shotcut.exe`**, không phải CPU/GPU quality/performance equivalence; chưa có full media export QSV/AMF trong lượt này.
- **Native GUI trên final binary, riêng với harness:** [ảnh settings](../.agentteam/editor-upgrade/native/07-nvenc-settings-before-submit.png), [Jobs Completed](../.agentteam/editor-upgrade/native/09-nvenc-export-completed.png), [export evidence](../.agentteam/editor-upgrade/native/export-evidence.json), [probe](../.agentteam/editor-upgrade/native/gui-export-probe.json): **H.264 NVENC / High, 65 s / 1950 frame, 1280×720, 30/1 fps, AAC stereo 48 kHz**; probe/full-decode exit 0. Follow có [11 trước resume](../.agentteam/editor-upgrade/native/11-before-follow-resume.png) → [12 Playing 38.23 s](../.agentteam/editor-upgrade/native/12-follow-paged-playing.png), ruler **0–32 → 20–54 s**; [manifest 12 PNG](../.agentteam/editor-upgrade/native/screenshots.json). Không thấy error overlay trong các capture hiện tại, không khẳng định đã sửa overlay lịch sử chưa rõ nguyên nhân.
- [Close](../.agentteam/editor-upgrade/native/close.json) ghi **numeric exit 0**, không force-kill; **ngay lúc đóng còn một direct FFmpeg child**. [Follow-up](../.agentteam/editor-upgrade/native/close-followup.json) sau đó ghi parent vắng mặt, không còn direct child/FFmpeg. Không suy thành cleanup tức thì/mọi descendant. [Acceptance audit](../.agentteam/editor-upgrade/reviews/final-acceptance-audit.md) / [native output audit](../.agentteam/editor-upgrade/reviews/native-output-audit.md) giữ giới hạn review.

**Chưa có GUI acceptance đầy đủ** cho mọi thao tác import/drag/trim/move/filter/save/cancel, mọi DPI/thiết bị/backend/launcher, loa thực, A/V sync, GUI latency hay realtime/performance chung. **18 nhóm full parity và licensing/phân phối vẫn mở** trong [ledger](shotcut-conversion-status.md); không inventory nào được nâng Done, không tương thích MLT. Các quan sát cũ không được chuyển sang hash mới.

<details>
<summary>Lịch sử seek/P2 — không phải gate, hash hoặc native acceptance của editor-upgrade hiện tại</summary>

Các nhãn “FINAL/hiện tại” và giới hạn native bên dưới chỉ có nghĩa tại snapshot seek/P2 cũ; giữ nguyên bằng chứng để tra cứu, không thay cho mục CURRENT phía trên.

## Lịch sử release seek và phạm vi khi đó

- **FINAL sau GUI, parent chạy 03:37–03:39 ngày 2026-12-12 +07:** [check results](../.agentteam/seek-latency/gates-checks-final-delivery/results.json), [summary](../.agentteam/seek-latency/gates-checks-final-delivery/test-summary.json), [identity](../.agentteam/seek-latency/gates-checks-final-delivery/identity.json): fmt/check/clippy/all-target test/doc đều exit0, **685 pass / 0 fail / 5 helper ignore / 56 targets / 0 runtime SKIP / 0 doc-tests**. [Release results](../.agentteam/seek-latency/gates-release-final-delivery/results.json), [summary](../.agentteam/seek-latency/gates-release-final-delivery/test-summary.json), [identity](../.agentteam/seek-latency/gates-release-final-delivery/identity.json): build **1.107 s**, smoke **26.766 s / 23 pass / 4 targets**, đều exit0; smoke chồng lấp, không cộng vào685. Cả hai manifest giữ **172 entries không đổi trong gate**. [Final release identity](../.agentteam/seek-latency/gates-release-final-delivery/release-identity.json) vẫn **7,846,912 byte**, hash `2f9e13fe…6bc66`, subsystem2, khớp native artifact nhưng **không phải full acceptance**.
- **PID10400 đã đóng, theo parent:** [close record](../.agentteam/seek-latency/native/native-current-close.json) ghi responding lúc **03:37:13.3249896 +07**, `CloseMainWindow=true`, `wait_exit=true`, **numeric exit0**, PID absent sau đó, **0 direct children**, `force_kill_used=false`. Parent báo giữ `Process.Handle` để đọc exit; không chứng minh all-descendant cleanup hay exit của PID16996. [Closeout](../.agentteam/final-delivery/closeout.md) / [JSON](../.agentteam/final-delivery/closeout.json).

Các record hậu review dưới đây là **lịch sử trước GUI**, không thay cho FINAL sau GUI ở trên; người sửa docs không chạy lại gate.


- **Release seek được gate ghi nhận:** **7,846,912 byte**, SHA-256 `2f9e13fef1ed668b691ae77bf252ea01dc500eb86c2e893b3e42ed328936bc66`, PE subsystem 2; [identity](../.agentteam/seek-latency/gates-release-post-review/release-identity.json). Build release **66.228 giây** và smoke **23 pass / 0 fail / 0 ignore trên 4 targets** đều exit 0; xem [release results](../.agentteam/seek-latency/gates-release-post-review/results.json) và [summary](../.agentteam/seek-latency/gates-release-post-review/test-summary.json).
- [Check results](../.agentteam/seek-latency/gates-checks-post-review/results.json), [test summary](../.agentteam/seek-latency/gates-checks-post-review/test-summary.json), [identity](../.agentteam/seek-latency/gates-checks-post-review/identity.json): **685 pass / 0 fail / 5 helper ignore có chủ đích, 56 targets, 0 runtime SKIP, 0 doc-tests**, **172 entries không đổi** trong gate. Đây là gate tự động, không chứng minh mọi bước GUI trên.
- Harness frozen-03: raw video seek 30 s **2515.201 → 202.650 ms**; 40 s **3397.276 → 253.119 ms (13.42x)**. Studio đang phát 30 s → seek/dừng đúng 40 s **286.002 ms**; đây **không phải số đo GUI**, không phải “0 lag” hay chứng nhận realtime chung. [Kiểm chứng seek](seek-latency-verification.md) giữ đủ 30 cases khớp byte baseline, lệnh tái lập và giới hạn.
- **Native release seek lịch sử:** [identity PID10400](../.agentteam/seek-latency/native/native-current-identity.json) ghi desktop Win+R → VBS, **03:23:07–03:34:14 ngày 2026-12-12 +07** trong identity ban đầu; close0 sau đó ở record nêu trên; không explicit overrides nhưng không đọc lại môi trường/tool identity. Fixture **1950 frame / 65 s** mở được, Play tiếp tục phát, seek khi phát chuyển Pause. Burst40/30/10/40 [ngay sau](../.agentteam/seek-latency/native/burst-immediate.png) còn frame0; [sau đó](../.agentteam/seek-latency/native/burst-settled.png) hiện burnt-in **40.000 / frame1200**, transport **40:00**, paused. [Manifest ảnh](../.agentteam/seek-latency/native/screenshots.json). **Overlay `ffmpeg.exe - Application Error` đã có trước launch, vẫn hiện; ownership/cause chưa biết**, không quy lỗi hay tuyên bố Rust đã sửa. Không suy từ smoke thành GUI latency, byte equality, loa thực hoặc A/V sync. PID16996 trước đó có cause/exit chưa biết ([report](../.agentteam/seek-latency/native-investigation/report.md)).
- **Chưa có GUI acceptance đầy đủ.** Nhập hai clip/copy quản lý, Split/Undo/Redo, Save As/mở lại, export Completed 100% ở PID12064 là **lịch sử binary trước P2**, không phải mọi đường thao tác. Chưa xác lập native hiện tại cho kéo/thả Explorer, trim/move/ripple/filter, nhập ảnh/âm thanh rời, cancel active export, loa thực, realtime A/V sync hoặc mọi DPI/thiết bị/launcher.
- **Lịch sử sau P2, trước seek:** **665 pass / 55 targets**, smoke **18 pass / 4 targets**, **0 doc-tests**; exe **7,817,728 byte**, SHA-256 `69815513e0f574f1fadb4ac292eb4752f039f3023e2a3f86ec4fe7a851b83a5d`. [Gate cũ](../.agentteam/native-resume/final-gates/results.json), [summary cũ](../.agentteam/native-resume/final-gates/test-summary.json), [identity cũ](../.agentteam/native-resume/final-gates/release-identity.json); không phải tổng/hash hiện hành. Shell/discovery P2 đã có review source giới hạn; [discovery review](../.agentteam/native-resume/discovery-fix-review.md) không thay cho GUI. Checkpoint **660/659** còn cũ hơn được giữ ở [lịch sử bàn giao](rust-delivery-verification.md).
- [Ledger chuyển đổi lịch sử](shotcut-conversion-status.md) vẫn để mở **18 nhóm full parity**; không inventory nào được nâng thành Done. Đây vẫn là editor Rust **Partial**, không phải hoàn tất Shotcut rewrite hay tương thích MLT.

</details>
