# Video Editor Rush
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
