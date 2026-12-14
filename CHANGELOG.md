# Video Editor Rush

## v0.1.0 — English

- Pause and resume without restarting the decoder when the playhead has not moved.
- Seek directly to nearby keyframes for supported video clips. Keep the preceding frame across sparse variable-frame-rate gaps.
- Decode audio separately from video. Slow video startup no longer causes the player to discard ready audio.
- Press **S** to split a selected clip, then **X** to remove the selected segment and close the gap on its track. **Ctrl+Z** undoes the edit.

Windows x64 requires FFmpeg and ffprobe on `PATH`.

## v0.1.0 — Tiếng Việt

- Tạm dừng và phát tiếp tại chỗ mà không khởi động lại bộ giải mã.
- Tua nhanh hơn trên clip được hỗ trợ và giữ đúng hình khi video có khoảng cách lớn giữa các khung hình.
- Giải mã âm thanh riêng. Không ngắt tiếng đã sẵn sàng chỉ vì hình lên chậm.
- Nhấn **S** để cắt, **X** để xoá đoạn đang chọn và khép khoảng trống trên cùng track. **Ctrl+Z** để hoàn tác.

Windows x64 cần FFmpeg và ffprobe trong `PATH`.
