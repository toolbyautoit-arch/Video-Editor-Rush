# Video Editor Rush

## v0.2.8 - English - December 31, 2026

- Reuse eligible monitor frames at integer playback speeds. Seek close to the requested source picture and share decoders for compatible fast-forward cuts.
- Add **Filters → Zoom** with presets, a slider and reset. Keep scale keyframes and support combined Zoom and Grayscale.
- Start hardware checks in the background, reuse session results and retry transient failures. Stop speculative monitor decoding on playback and export. Extend NVENC acceleration to compatible speed edits, cuts, gaps and centered zoom. Support lossless encoding of selected source pictures at integer speeds.
- Drag video from Media to insert audio only, or drag timeline clips to an existing audio track to detach their sound without moving the picture.

## v0.2.8 - Tiếng Việt - ngày 31 tháng 12 năm 2026

- Dùng lại hình xem trước ở tốc độ nguyên, tua sát khung hình nguồn và dùng chung bộ giải mã cho các đoạn tăng tốc tương thích.
- Thêm **Filters → Zoom**, các mức phóng nhanh, thanh trượt và nút đặt lại. Giữ keyframe và cho phép dùng cùng Grayscale.
- Kiểm tra GPU từ lúc khởi động, lưu kết quả trong phiên và thử lại khi lỗi tạm thời. Dừng giải mã dự phòng khi phát hoặc xuất. Mở rộng tăng tốc NVENC cho tăng tốc clip, cắt, khoảng trống và phóng giữa hình ở các dự án tương thích. Có thể xuất không hao hụt các khung hình nguồn được chọn ở tốc độ nguyên.
- Kéo video từ Media xuống rãnh âm thanh để lấy riêng tiếng hoặc kéo clip từ timeline xuống rãnh đó để tách tiếng và giữ nguyên hình.

[Kết quả đo 2× và NVENC](docs/benchmarks/2026-12-31-speed.md)

## v0.2.7 - English (included in v0.2.8)

- Keep the existing monitor texture across a split and reuse a matching decode in progress. Cache recent filtered frames across cuts and undo. Check source timestamps before shortening decoder preroll on compatible media.
- Delete and Cut close the removed intervals on the selected track. Lift leaves a gap. Undo restores selection and playhead.
- Drag a selection from any member, including insertion at occupied frame zero. Preserve spacing and reject locked destinations or edits that would break a transition.

## v0.2.7 - Tiếng Việt (đã tích hợp trong v0.2.8)

- Giữ hình khi chia clip, tiếp tục giải mã nếu đang xử lý đúng khung hình và dùng lại các hình có hiệu ứng vừa xem khi xóa hoặc hoàn tác. Kiểm tra mốc thời gian nguồn trước khi rút ngắn đoạn cần giải mã.
- Delete và Cut tự khép chỗ vừa xóa trên cùng rãnh. Lift để lại khoảng trống. Hoàn tác khôi phục cả vùng chọn và đầu phát.
- Kéo cả nhóm bằng bất kỳ clip đã chọn nào, kể cả về mốc 0 đã có clip. Giữ khoảng cách giữa các clip trong nhóm và chặn thao tác làm hỏng chuyển cảnh hoặc sửa rãnh đã khóa.

[Kết quả đo thao tác cắt và kiểm tra video xuất](docs/benchmarks/2026-12-31-cuts.md)

## v0.2.6 - English (included in v0.2.8)

- Reuse monitor previews for integer CFR conversions such as 60 fps sources on a 30 fps timeline, including trimmed cuts and undo. Check native timestamps before displaying cached frames.
- Seek close to the requested source position while retaining keyframe preroll and the final held picture. Audio-only changes and effects on other cuts keep compatible preview images cached.
- Restore the correct paused picture after a pending seek or edit is interrupted by Play/Pause. Export rendering and quality settings are unchanged.

## v0.2.6 - Tiếng Việt (đã tích hợp trong v0.2.8)

- Dùng lại ảnh xem trước khi chuyển FPS nguyên lần, chẳng hạn nguồn 60 fps trên timeline 30 fps, kể cả sau cắt và hoàn tác. Kiểm tra thời gian khung hình gốc trước khi hiển thị ảnh trong cache.
- Tua sát vị trí cần giải mã, giữ phần giải mã từ keyframe và ảnh cuối đúng thời gian. Chỉnh âm lượng hoặc hiệu ứng trên đoạn khác vẫn giữ được cache tương thích.
- Khôi phục đúng ảnh tạm dừng khi Play/Pause ngắt một lần tua hoặc chỉnh sửa đang chờ. Giữ nguyên bộ kết xuất và các lựa chọn chất lượng xuất video.

[Đo hiệu năng preview](docs/benchmarks/2026-12-29-preview.md)

## v0.2.5 - English (included in v0.2.8)

- Prioritize the requested monitor frame, reuse verified timestamps and fit preview proxies to the project canvas.
- Preserve native pixel geometry for compatible NVENC cuts. Add **Source lossless** to H.264 NVENC with frame timing checks and direct AAC copying for eligible full-length tracks.

## v0.2.5 - Tiếng Việt (đã tích hợp trong v0.2.8)

- Ưu tiên khung hình đang tua, dùng lại kết quả kiểm tra thời gian và căn ảnh xem trước theo khung dự án.
- Giữ kích thước và tỷ lệ điểm ảnh gốc với các đoạn cắt NVENC tương thích. Thêm **Source lossless** cho H.264 NVENC, kiểm tra thời gian từng khung hình và sao chép nguyên luồng AAC khi đủ điều kiện.

## v0.2.4 - English (included in v0.2.8)

- Use **Ctrl+click** to toggle clips on the same track and **Shift+click** to select a range. Copy or cut the selection, then paste at the playhead in timeline order without gaps. One undo restores the whole edit and the previous selection.
- Compatible NVENC exports now use GPU decoding and scaling. Reordered 1× cuts can skip per-clip compositing. Export limits decoder threads and keeps the selected encoder when retrying a GPU decoding failure.

## v0.2.4 - Tiếng Việt (đã tích hợp trong v0.2.8)

- Dùng **Ctrl+nhấp chuột** để chọn hoặc bỏ chọn từng đoạn trên cùng rãnh và **Shift+nhấp chuột** để chọn một dải. Có thể sao chép hoặc cắt cả nhóm rồi dán liền nhau tại đầu phát theo thứ tự trên dòng thời gian. Một lần hoàn tác sẽ khôi phục cả nội dung lẫn vùng chọn trước đó.
- Khi xuất bằng NVENC, Rush có thể giải mã và đổi kích thước video tương thích trên GPU. Các đoạn 1× đã đảo thứ tự có thể bỏ qua bước ghép lớp riêng cho từng đoạn. Rush giới hạn số luồng giải mã khi xuất và giữ nguyên bộ mã hóa đã chọn nếu phải thử lại do lỗi giải mã trên GPU.

## v0.2.3 - English (included in v0.2.8)

- Copy a clip with **Ctrl+C** and paste with **Ctrl+V** at the playhead on the destination track. Rush can split the clip under the playhead and shifts later clips only as far as needed. One **Ctrl+Z** undoes the paste. Rush blocks pastes that would modify a locked track or break a transition.
- Either end of a moving clip can snap to nearby clip edges. Turn off **Snap** to disable snapping.

## v0.2.3 - Tiếng Việt (đã tích hợp trong v0.2.8)

- Sao chép clip bằng **Ctrl+C** rồi nhấn **Ctrl+V** để dán tại vị trí đầu phát trên rãnh đích. Rush có thể tách clip tại đầu phát và chỉ đẩy các clip phía sau vừa đủ chỗ để dán. Nhấn **Ctrl+Z** một lần để hoàn tác toàn bộ thao tác dán. Rush không cho dán nếu việc này sẽ thay đổi rãnh đã khóa hoặc làm hỏng chuyển cảnh.
- Khi di chuyển clip, cả điểm đầu và điểm cuối đều có thể khớp với mép clip gần đó. Tắt **Snap** để kéo tự do.

## v0.2.2 - English (included in v0.2.8)

- Playback and export fall back to temporary files when an FFmpeg filter graph could exceed the Windows command-line limit.
- The renderer coalesces compatible, contiguous cuts from the same source only when audio boundaries align. The project keeps every cut.
- Scrubbing reuses a persistent decoder and cached frames. Playback pre-roll runs in the background after a seek.
- For eligible single-layer 1× cuts matching the project size and frame rate, the monitor caches previews up to 480×270 (960 frames, 192 MiB across up to four sources). **PROXY** marks reduced resolution. Cache misses render normally. Exports retain full project resolution.
- Export skips compositing for eligible single-layer video that fills the canvas.

[Benchmark notes](scripts/bench/README.md)

## v0.2.2 - Tiếng Việt (đã tích hợp trong v0.2.8)

- Khi phát hoặc xuất video, Rush chuyển sang dùng tệp tạm nếu sơ đồ bộ lọc FFmpeg có thể khiến dòng lệnh vượt giới hạn của Windows.
- Khi kết xuất, Rush chỉ gộp các đoạn liền nhau từ cùng nguồn nếu chúng tương thích và các mốc âm thanh khớp nhau. Dự án vẫn giữ mọi điểm cắt.
- Khi bạn kéo đầu phát, Rush dùng lại bộ giải mã đang chạy và các khung hình đã lưu trong bộ nhớ đệm. Sau khi bạn tua, Rush chuẩn bị phát trong nền (pre-roll).
- Với các đoạn cắt 1× một lớp khớp kích thước và tốc độ khung hình của dự án, Rush có thể lưu đệm hình xem trước tới 480×270 (960 khung hình, 192 MiB cho tối đa bốn nguồn). Nhãn **PROXY** báo độ phân giải thấp hơn. Khung hình chưa lưu đệm được kết xuất như bình thường. Video xuất ra giữ nguyên độ phân giải của dự án.
- Khi xuất video, Rush có thể bỏ qua bước ghép lớp nếu chỉ có một lớp video phủ kín khung hình.

[Ghi chú đo hiệu năng](scripts/bench/README.md)

## v0.2.1 - English (included in v0.2.8)

- Drag a track header up or down to reorder tracks. Right-click a timeline clip to split or remove it.
- Added a clip clipboard. Copy (**Ctrl+C**) or cut (**Ctrl+X**) a clip, then paste it at the playhead with **Ctrl+V**.
- When you scrub quickly, the preview prioritizes the latest playhead position.
- NVIDIA NVENC accelerates H.264 encoding during export, not timeline preview. It requires a compatible NVIDIA GPU and driver, plus FFmpeg with `h264_nvenc`. Use CPU encoding if NVENC is unavailable.

## v0.2.1 - Tiếng Việt (đã tích hợp trong v0.2.8)

- Kéo tiêu đề rãnh lên hoặc xuống để đổi thứ tự các rãnh. Nhấp chuột phải vào clip trên dòng thời gian để cắt hoặc xóa clip.
- Thêm bộ nhớ tạm cho clip. Sao chép (**Ctrl+C**) hoặc cắt (**Ctrl+X**) clip, sau đó nhấn **Ctrl+V** để dán tại vị trí đầu phát.
- Khi bạn tua nhanh, phần xem trước ưu tiên hiển thị hình ảnh tại vị trí mới nhất của đầu phát.
- NVIDIA NVENC tăng tốc mã hóa H.264 khi xuất video, không tăng tốc xem trước. Cần GPU NVIDIA và trình điều khiển tương thích cùng bản FFmpeg hỗ trợ `h264_nvenc`. Nếu không dùng được NVENC, hãy chọn mã hóa bằng CPU.

## v0.2.0 - English
- Windows x64 portable: extract the entire ZIP and run `Video Editor Rush.exe` directly. `tools/ffmpeg/bin/` includes `ffmpeg.exe` and `ffprobe.exe`.
- New graphite interface. The timeline can follow the playhead and scroll when you drag a clip near either edge.
- Optimized seeking. Playback status now distinguishes audio initialization from unavailable audio.
## v0.2.0 - Tiếng Việt
- Bản Windows x64 không cần cài đặt: giải nén toàn bộ tệp ZIP rồi chạy trực tiếp `Video Editor Rush.exe`. Thư mục `tools/ffmpeg/bin/` có sẵn `ffmpeg.exe` và `ffprobe.exe`.
- Giao diện mới màu than chì. Dòng thời gian có thể tự cuộn theo đầu phát và khi kéo clip đến gần hai mép.
- Tua nhanh hơn. Trạng thái phát phân biệt lúc đang khởi tạo âm thanh với lúc không thể phát tiếng.
## v0.1.0 - English
- Pause and resume without restarting the decoder when the playhead has not moved.
- Seek directly to nearby keyframes for supported video clips. Keep the preceding frame across sparse variable-frame-rate gaps.
- Decode audio separately from video. Slow video startup no longer causes the player to discard ready audio.
- Press **S** to split a selected clip, then **X** to remove the selected segment and close the gap on its track. **Ctrl+Z** undoes the edit.
Windows x64 required FFmpeg and ffprobe on `PATH` in v0.1.0.
## v0.1.0 - Tiếng Việt
- Tạm dừng và phát tiếp mà không khởi động lại bộ giải mã nếu đầu phát chưa di chuyển.
- Tua đến khung hình chính gần đó trên clip được hỗ trợ. Giữ hình trước khi khoảng cách giữa các khung hình lớn.
- Giải mã âm thanh riêng để không bỏ tiếng đã sẵn sàng khi hình lên chậm.
- Nhấn **S** để cắt, **X** để xóa đoạn đang chọn và khép khoảng trống trên cùng rãnh. Nhấn **Ctrl+Z** để hoàn tác.
Bản v0.1.0 trên Windows x64 cần FFmpeg và ffprobe trong `PATH`.
