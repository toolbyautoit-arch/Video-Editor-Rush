# Video Editor Rush
[English](#english) · [Tiếng Việt](#tiếng-việt) · [Releases](https://github.com/toolbyautoit-arch/Video-Editor-Rush/releases)
## English
An independent Rust video editor inspired by [Shotcut](https://github.com/mltframework/shotcut).
**Windows x64 portable:** Download the ZIP from Releases, extract the entire archive, then double-click `Video Editor Rush.exe`. Keep `tools/ffmpeg/bin/` beside the app in its original folder structure. It contains `ffmpeg.exe` and `ffprobe.exe`. No installer, Rust or `PATH` changes required.
Version 0.2.8 includes faster speed edits and NVENC exports, Filters Zoom, audio track drops, ripple deletion and group dragging. Changes from the earlier local builds below are included in this release.
1. Import a video, add it to a video track and select it. In **Properties**, use **Apply speed** or **Detach audio**.
2. Save as **JSON** to keep editing. Keep the original media in place. For a finished video, choose **Export → MP4 (H.264)**.
**File → Export Shotcut XML** supports basic 1× cuts only. Save a new `.mlt` beside the JSON. MLT import, effects, transitions, subtitles and detached audio are not supported in this interchange format. Use JSON v3 for detached audio.

### v0.2.8 - December 31, 2026

- Select **Properties → 2x**. Rush can reuse the first picture and seek directly to later source frames. **Ripple** shifts subsequent clips when the duration changes. Leave it off to keep their original positions. A **PROXY** still reduces monitor detail only. Playback uses the project canvas and export reads the original files.
- Select a video clip and open **Filters → Zoom**. Drag the slider and release, or pick **125%**, **150%** or **200%**. Use **Properties → Position X/Y** to reframe. **Reset zoom** restores the base scale to 100% and keeps scale keyframes. Source size and rotation can limit the maximum zoom.
- Drag from **Media** onto **A1** to use just the audio from the selected In/Out range. Drag one or several video clips from the timeline to an unlocked audio track to detach their sound in one undoable edit. The video stays put and its original audio is muted. Drop straight down to keep sync. Dragging files from Explorer still imports them to Media.
- Rush checks hardware encoders at startup and keeps the results for this session. Use **Refresh encoders** to retest after a driver or device change. NVENC can use GPU decoding for compatible integer speeds, forward cuts and simple gaps. Centered Zoom can use CUDA on a single compatible native-size clip. Other effects, layers and audio can still need the CPU.
- For compatible native-size H.264 NVENC exports, **Source lossless** preserves each selected source picture at integer speeds from 1× to 16×. At 2× the timeline uses every other frame at the same FPS. Edited audio is encoded to AAC. Gaps, Zoom and other visual edits require a rendered export. **High** uses lossy QP 18.

See the [speed and NVENC measurements](docs/benchmarks/2026-12-31-speed.md) for results and limitations. A first encoder check can still take several seconds.

### v0.2.7 - included in v0.2.8

- **Split** keeps the current monitor picture when it remains valid. If the next picture requires decoding, the monitor shows **Updating** while keeping the previous image visible. Export settings are unchanged.
- **Delete** or **Ctrl+X** closes the removed interval on the selected track. **Lift** leaves a gap. Existing gaps and other tracks keep their timing relative to their own content.
- **Move a group** by selecting clips on one track with Ctrl+click or Shift+click, then dragging any selected clip. Drop at frame zero to insert ahead of existing clips. The group keeps its spacing, so inserting a disjoint selection can lengthen the timeline. Press **Ctrl+Z** once to undo.

### v0.2.6 - included in v0.2.8

- Monitor caching now supports integer CFR conversions such as 60 fps media on a 30 fps timeline. Neutral split and undo operations can reuse the same source pictures.
- Source seeks preserve the exact project-frame grid while avoiding unnecessary decoding before the requested position. Play/Pause restores a missing or outdated paused picture.
- Preview proxies remain limited to the monitor. Export rendering, source resolution selection and quality settings are unchanged. See the [preview measurements](docs/benchmarks/2026-12-29-preview.md) for timing scope and limitations.

### v0.2.5 - included in v0.2.8

- **Keep the original video pixels.** In **Export…**, select the source size, then **H.264 / MP4 → NVIDIA NVENC → Source lossless**. The default High setting uses lossy QP 18. Source lossless uses lossless tuning and QP 0. It produces large files and some players cannot decode the H.264 High 4:4:4 Predictive profile.
- This mode checks for contiguous 1× cuts, matching dimensions, pixel aspect and project FPS, and compatible progressive 8-bit 4:2:0 MP4 video with a regular frame clock. It stops if the source needs resizing, rate conversion, compositing, effects or caption rendering. Compatible untouched full-length stereo 48 kHz AAC is copied. Trimmed, mixed or edited audio is encoded to AAC.
- **Project monitor** can use smaller cached previews for more sources, including portrait video on a landscape timeline. The proxy stays in memory and export always opens the original media.

### v0.2.4 - included in v0.2.8

- **Select clips on one track.** Hold **Ctrl** and click to add or remove individual clips. Hold **Shift** and click to select a range. A plain click returns to one clip. Selected clips have a teal outline.
- **Copy and paste a group.** Press **Ctrl+C** to copy or **Ctrl+X** to cut. Move the playhead, choose a destination track of the same type and press **Ctrl+V**. Clips are pasted back to back in timeline order, without the original gaps. One **Ctrl+Z** undoes the whole paste. Copy keeps each clip’s effects but skips transitions between clips. Remove any attached transitions before cutting.
- **Append clips.** Click the empty timeline just past the final clip, then press **Ctrl+V**. This inserts the group after the last frame.
- **Reduce CPU use during export.** Rush starts with CPU encoding selected. In **Export…**, choose **H.264 / MP4** or **HEVC / MP4**, wait for the encoder check, then select **NVIDIA NVENC**. For compatible 1× cuts, Rush can decode and resize the video on the GPU, even after reordering clips. This works best with one continuous video layer and no visual effects, transitions or subtitles. Audio, complex edits and projects over the GPU memory budget still use CPU processing. If GPU decoding fails, Rush can retry with CPU decoding and keep NVENC selected.

### v0.2.3 - included in v0.2.8

- **Paste:** Copy a clip with **Ctrl+C**, select the destination track, then press **Ctrl+V** to paste at the playhead. If the gap is too short, Rush shifts later clips right by just the difference. Pasting inside a clip can split it at the playhead.
- **Undo:** Press **Ctrl+Z** once to undo the entire paste, including any split or shift. Rush blocks pastes on locked tracks or where they would break a transition.
- **Snap:** When you drag a clip, either end can snap to the edge of a nearby clip. Turn off **Snap** to move freely.

### v0.2.2 - included in v0.2.8

- **Preview:** Scrubbing reuses a video decoder and recent frames. After a seek, pre-roll prepares playback in the background.
- **Project monitor:** When you scrub or seek through eligible 1× cuts without effects, **PROXY** marks a reduced-resolution preview (up to 480×270). Up to four sources share the cache (960 frames, 192 MiB). Exports use original media at full project resolution.
- **Rendering:** Rush passes long FFmpeg filter graphs through temporary files and groups compatible adjacent cuts for rendering only. Your timeline keeps every cut.
- **Export:** Eligible projects with a single opaque video layer skip compositing.

[Benchmark notes](scripts/bench/README.md)

### v0.2.1 - included in v0.2.8

These changes are included in the [Windows release v0.2.8](https://github.com/toolbyautoit-arch/Video-Editor-Rush/releases/tag/v0.2.8).

- **Tracks:** Drag a track header up or down to reorder tracks.
- **Clip menu:** Right-click a timeline clip to split or remove it.
- **Clipboard:** Added clip copy (**Ctrl+C**), cut (**Ctrl+X**) and paste (**Ctrl+V**).
- **Preview:** When you scrub quickly, the preview prioritizes the latest playhead position.
- **Export:** NVIDIA NVENC accelerates H.264 encoding during export, not timeline preview. It requires a compatible NVIDIA GPU and driver, plus FFmpeg with `h264_nvenc`. Use CPU encoding if NVENC is unavailable.

## Tiếng Việt
Trình dựng video độc lập viết bằng Rust, lấy cảm hứng từ [Shotcut](https://github.com/mltframework/shotcut).
**Bản Windows x64 chạy ngay:** Tải tệp ZIP từ Releases, giải nén toàn bộ rồi nhấp đúp vào `Video Editor Rush.exe`. Giữ nguyên cấu trúc thư mục `tools/ffmpeg/bin/` chứa `ffmpeg.exe` và `ffprobe.exe`. Không cần cài đặt ứng dụng, cài Rust hay chỉnh `PATH`.
Bản 0.2.8 có các tối ưu tăng tốc clip và xuất NVENC, Filters Zoom, kéo lấy tiếng, xóa khép khoảng trống và kéo cả nhóm. Các thay đổi của những bản thử nghiệm trước bên dưới đều có trong bản phát hành này.
1. Nhập video, đưa lên rãnh video rồi chọn clip. Trong **Properties**, chọn **Apply speed** để đổi tốc độ hoặc **Detach audio** để tách tiếng.
2. Lưu dự án dưới dạng **JSON** để chỉnh sửa tiếp. Giữ nguyên vị trí tệp nguồn. Để xuất video, chọn **Export → MP4 (H.264)**.
**File → Export Shotcut XML** chỉ xuất các đoạn cắt cơ bản ở tốc độ 1×. Lưu tệp `.mlt` mới cạnh tệp JSON. Ứng dụng chưa hỗ trợ nhập MLT hoặc xuất hiệu ứng, chuyển cảnh, phụ đề và âm thanh đã tách sang MLT. Dùng JSON v3 nếu đã tách tiếng.

### v0.2.8 - ngày 31 tháng 12 năm 2026

- Chọn **Properties → 2x**. Rush có thể giữ khung hình đầu và tua thẳng tới vị trí cần giải mã. Bật **Ripple** để các clip sau dịch theo khi thời lượng thay đổi. Nếu tắt, chúng giữ nguyên vị trí. Ảnh **PROXY** chỉ dùng để xem trước. Khi phát, Rush dùng kích thước dự án và khi xuất, Rush đọc tệp gốc.
- Chọn clip video rồi mở **Filters → Zoom**. Kéo và thả thanh trượt hoặc chọn **125%**, **150%**, **200%**. Chỉnh tâm hình ở **Properties → Position X/Y**. **Reset zoom** đưa tỷ lệ cơ sở về 100% và giữ các keyframe. Mức tối đa tùy kích thước nguồn và góc xoay.
- Kéo từ **Media** xuống **A1** để lấy riêng tiếng trong vùng In/Out. Kéo một hoặc nhiều clip từ rãnh video xuống rãnh âm thanh chưa khóa để tách tiếng. Hình vẫn ở vị trí cũ và tiếng trên clip gốc tự tắt để tránh phát trùng. Kéo thẳng xuống để giữ đồng bộ. Bấm **Ctrl+Z** để hoàn tác cả nhóm. Kéo tệp từ Explorer vẫn nhập vào Media.
- Rush kiểm tra bộ mã hóa khi khởi động và lưu kết quả trong phiên. Chọn **Refresh encoders** để kiểm tra lại sau khi thay thiết bị hoặc driver. NVENC có thể giải mã bằng GPU với tốc độ nguyên, các đoạn cắt xuôi và khoảng trống đơn giản. Zoom ở giữa hình có thể dùng CUDA khi xuất một clip tương thích ở kích thước gốc. Hiệu ứng khác, ghép lớp và xử lý tiếng vẫn có thể dùng CPU.
- Khi xuất H.264 NVENC ở kích thước gốc, **Source lossless** giữ nguyên điểm ảnh của từng hình được chọn ở tốc độ nguyên từ 1× đến 16× trên nguồn tương thích. Tốc độ 2× lấy cách một khung hình và giữ nguyên FPS. Tiếng đã chỉnh được mã hóa lại bằng AAC. Khi có khoảng trống, Zoom hoặc hiệu ứng hình ảnh, hãy chọn chế độ kết xuất khác. **High** dùng QP 18 và có hao hụt.

Xem [kết quả đo tốc độ và NVENC](docs/benchmarks/2026-12-31-speed.md) để biết phạm vi đo và giới hạn. Lần kiểm tra GPU đầu tiên vẫn có thể mất vài giây.

### v0.2.7 - đã tích hợp trong v0.2.8

- **Nhấn S để chia clip.** Rush giữ hình hiện tại khi nội dung tại đầu phát không đổi. Nếu cần giải mã hình mới, monitor vẫn hiện hình trước đó kèm chữ **Updating**. Thiết lập xuất video giữ nguyên.
- **Nhấn Delete hoặc Ctrl+X để bỏ đoạn giữa.** Các clip phía sau trên cùng rãnh tự dịch lên đúng bằng phần vừa bỏ. Các rãnh khác giữ nguyên vị trí. Dùng **Lift** khi muốn để lại khoảng trống.
- **Kéo cả nhóm về đầu timeline.** Giữ Ctrl rồi nhấp từng clip hoặc giữ Shift rồi nhấp để chọn một dải trên cùng rãnh. Thả phím rồi kéo bất kỳ clip nào trong nhóm về mốc 0. Nếu đầu rãnh đã có clip, Rush chèn nhóm lên trước. Khi chọn các clip rời nhau, việc giữ khoảng cách trong nhóm có thể làm timeline dài thêm. Nhấn **Ctrl+Z** một lần để hoàn tác.

### v0.2.6 - đã tích hợp trong v0.2.8

- Cache của monitor hỗ trợ chuyển FPS nguyên lần, chẳng hạn nguồn 60 fps trên timeline 30 fps. Cắt và hoàn tác không đổi hình có thể dùng lại ảnh nguồn đã giải mã.
- Tua sát vị trí cần hiển thị và giữ đúng lưới khung hình của dự án. Play/Pause khôi phục ảnh tạm dừng bị thiếu hoặc đã cũ.
- Proxy chỉ dùng trên monitor. Bộ kết xuất, lựa chọn độ phân giải nguồn và chất lượng xuất video giữ nguyên. [Báo cáo preview](docs/benchmarks/2026-12-29-preview.md) ghi rõ phạm vi đo và giới hạn.

### v0.2.5 - đã tích hợp trong v0.2.8

- **Giữ nguyên điểm ảnh video.** Trong **Export…**, chọn kích thước tệp nguồn rồi chọn **H.264 / MP4 → NVIDIA NVENC → Source lossless**. Mức High mặc định dùng QP 18 và có hao hụt. Source lossless dùng QP 0 cùng chế độ mã hóa không hao hụt. Tệp xuất lớn và một số trình phát không hỗ trợ cấu hình H.264 High 4:4:4 Predictive.
- Chế độ này nhận các đoạn cắt liền nhau, tốc độ 1×, cùng kích thước, tỷ lệ điểm ảnh và tốc độ khung hình của dự án. Video MP4 phải tương thích, có khung hình đều, quét liên tục và màu 8 bit 4:2:0. Rush dừng nếu cần đổi kích thước, đổi tốc độ khung hình, ghép lớp, áp hiệu ứng hình hoặc kết xuất phụ đề. Rush sao chép nguyên luồng AAC stereo 48 kHz tương thích nếu giữ trọn bản âm thanh gốc. Âm thanh đã cắt, trộn hoặc chỉnh sửa được mã hóa lại bằng AAC.
- **Project monitor** có thể dùng ảnh xem trước thu nhỏ trong RAM cho cả video dọc trên dự án ngang. Khi xuất, Rush luôn đọc tệp gốc.

### v0.2.4 - đã tích hợp trong v0.2.8

- **Chọn nhiều đoạn trên cùng một rãnh.** Giữ **Ctrl** rồi nhấp từng đoạn để chọn thêm hoặc bỏ chọn. Giữ **Shift** rồi nhấp để chọn một dải. Các đoạn đã chọn có viền xanh ngọc. Nhấp bình thường để trở về chọn một đoạn.
- **Sao chép và dán cả nhóm.** Nhấn **Ctrl+C** để sao chép hoặc **Ctrl+X** để cắt. Đưa đầu phát đến vị trí cần dán, chọn rãnh đích cùng loại rồi nhấn **Ctrl+V**. Rush dán các đoạn sát nhau theo thứ tự trên dòng thời gian và bỏ khoảng trống giữa chúng. Nhấn **Ctrl+Z** một lần để hoàn tác cả lượt dán. Bản sao giữ hiệu ứng của từng đoạn và bỏ qua chuyển cảnh giữa các đoạn. Hãy gỡ chuyển cảnh liên quan trước khi cắt.
- **Dán vào cuối video.** Nhấp vào khoảng trống sau đoạn cuối cùng trên dòng thời gian rồi nhấn **Ctrl+V**. Rush sẽ chèn cả nhóm ngay sau khung hình cuối.
- **Giảm tải CPU khi xuất video.** Khi mới mở ứng dụng, Rush mặc định mã hóa bằng CPU. Trong **Export…**, chọn **H.264 / MP4** hoặc **HEVC / MP4**, đợi kiểm tra bộ mã hóa xong rồi chọn **NVIDIA NVENC**. Với các đoạn tương thích ở tốc độ 1×, Rush có thể giải mã và đổi kích thước trên GPU, kể cả khi đảo thứ tự các đoạn. Cách này phù hợp nhất với một lớp hình liên tục, không có hiệu ứng hình ảnh, chuyển cảnh hay phụ đề. Âm thanh, cảnh phức tạp và dự án vượt giới hạn bộ nhớ GPU vẫn cần CPU xử lý. Nếu GPU gặp lỗi giải mã, Rush có thể thử giải mã bằng CPU và vẫn dùng NVENC để mã hóa.

### v0.2.3 - đã tích hợp trong v0.2.8

- **Dán clip:** Nhấn **Ctrl+C** để sao chép clip, chọn rãnh đích rồi nhấn **Ctrl+V** để dán tại vị trí đầu phát. Nếu khoảng trống không đủ, Rush chỉ đẩy các clip phía sau sang phải đúng bằng thời gian còn thiếu. Nếu đầu phát nằm trong một clip, Rush có thể tách clip đó làm hai tại vị trí dán.
- **Hoàn tác:** Nhấn **Ctrl+Z** một lần để hoàn tác cả việc dán, tách và dịch chuyển clip. Rush không cho dán vào rãnh đã khóa hoặc khi việc dán sẽ làm hỏng chuyển cảnh.
- **Snap:** Khi kéo clip, cả điểm đầu và điểm cuối đều có thể tự động khớp với mép clip gần đó. Tắt **Snap** để kéo tự do.

### v0.2.2 - đã tích hợp trong v0.2.8

- **Xem trước:** Khi bạn kéo đầu phát, Rush dùng lại bộ giải mã video và các khung hình gần đây. Sau khi bạn tua, Rush chuẩn bị phát trong nền (pre-roll).
- **Màn hình xem trước:** Khi bạn tua qua các đoạn cắt 1× không có hiệu ứng, Rush có thể hiển thị hình có độ phân giải thấp hơn (tối đa 480×270) với nhãn **PROXY**. Tối đa bốn nguồn dùng chung bộ nhớ đệm (960 khung hình, 192 MiB). Rush xuất video từ tệp gốc ở độ phân giải đầy đủ của dự án.
- **Kết xuất:** Rush dùng tệp tạm cho các sơ đồ bộ lọc FFmpeg dài và chỉ gộp các đoạn liền kề tương thích khi kết xuất. Dòng thời gian vẫn giữ mọi điểm cắt.
- **Xuất video:** Rush có thể bỏ qua bước ghép lớp nếu dự án chỉ có một lớp video không trong suốt.

[Ghi chú đo hiệu năng](scripts/bench/README.md)

### v0.2.1 - đã tích hợp trong v0.2.8

Các thay đổi này đã có trong [bản Windows v0.2.8](https://github.com/toolbyautoit-arch/Video-Editor-Rush/releases/tag/v0.2.8).

- **Rãnh:** Kéo tiêu đề rãnh lên hoặc xuống để đổi thứ tự các rãnh.
- **Trình đơn clip:** Nhấp chuột phải vào clip trên dòng thời gian để cắt hoặc xóa clip.
- **Bộ nhớ tạm:** Thêm thao tác sao chép (**Ctrl+C**), cắt (**Ctrl+X**) và dán (**Ctrl+V**) clip.
- **Xem trước:** Khi bạn tua nhanh, phần xem trước ưu tiên hiển thị hình ảnh tại vị trí mới nhất của đầu phát.
- **Xuất video:** NVIDIA NVENC tăng tốc mã hóa H.264 khi xuất video, không tăng tốc xem trước. Cần GPU NVIDIA và trình điều khiển tương thích cùng bản FFmpeg hỗ trợ `h264_nvenc`. Nếu không dùng được NVENC, hãy chọn mã hóa bằng CPU.

## Build from source / Biên dịch từ mã nguồn
Install stable Rust (Windows x64 MSVC) and Visual Studio C++ Build Tools. Run PowerShell in the repository root. For packaging, set `-FFmpegRoot` to the folder containing `bin/ffmpeg.exe` and `bin/ffprobe.exe`.
Cài Rust ổn định (Windows x64 MSVC) và Visual Studio C++ Build Tools. Mở PowerShell tại thư mục gốc dự án. Khi đóng gói, đặt `-FFmpegRoot` trỏ đến thư mục chứa `bin/ffmpeg.exe` và `bin/ffprobe.exe`.
cargo build --locked --release --bins
cargo test --locked
.\scripts\package-portable.ps1 -FFmpegRoot 'C:\ffmpeg'
### CLI: JSON → MLT
cargo run --locked --release --bin shotcut-mlt -- project.json timeline.mlt
