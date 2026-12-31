Tải **Video-Editor-Rush-v0.2.8-windows-x64-portable.zip**, giải nén toàn bộ và chạy **Video Editor Rush.exe**. Gói đã có FFmpeg và ffprobe.

- Tăng tốc preview sau khi chỉnh tốc độ clip và dùng lại hình qua các điểm cắt.
- Thêm **Filters → Zoom**, kéo clip video xuống rãnh âm thanh để lấy tiếng, xóa khép khoảng trống và kéo cả nhóm clip.
- Kiểm tra encoder trong nền, lưu kết quả trong phiên và mở rộng CUDA/NVENC cho các cảnh tương thích. Lần kiểm tra GPU đầu tiên vẫn có thể mất vài giây.
- Trong ba cặp thử trên RTX 2060 SUPER với nguồn 1438 × 2160, 30 fps, xuất x2 bằng H.264 NVENC High giảm trung vị từ 55,811 xuống 11,356 giây. Xuất 1x gần như giữ nguyên ở 22,3 giây.
- Xuất ở kích thước nguồn và **Source lossless** để giữ điểm ảnh của các khung hình được chọn trên video tương thích. Đã xác minh toàn bộ 1.800 khung hình x2 và 1.810 khung hình của bài thử nhiều đoạn cắt. High dùng QP 18 và có hao hụt. Zoom thay đổi hình. Âm thanh đã chỉnh được mã hóa lại thành AAC.

Xem [hướng dẫn](https://github.com/toolbyautoit-arch/Video-Editor-Rush/blob/v0.2.8/docs/quickstart-vi.md), [thay đổi](https://github.com/toolbyautoit-arch/Video-Editor-Rush/blob/v0.2.8/CHANGELOG.md) và [báo cáo benchmark](https://github.com/toolbyautoit-arch/Video-Editor-Rush/blob/v0.2.8/docs/benchmarks/2026-12-31-speed.md). Báo cáo ghi rõ độ phân giải preview, giới hạn phép đo và lần mở Export portable còn chậm.

Release build, Clippy và kiểm tra định dạng trên máy phát triển đã thành công. Bộ kiểm thử ghi nhận 1.058 đạt, 5 lỗi do thiếu quyền tạo symlink trên Windows và 11 bỏ qua.

Extract the entire Windows x64 portable ZIP and run **Video Editor Rush.exe**. FFmpeg and ffprobe are included. This release includes speed-edit preview and NVENC improvements, Zoom controls, audio track drops, ripple deletion and group dragging. Source lossless preserves selected source pictures for compatible projects. Edited audio is encoded to AAC. High is lossy QP 18. The benchmark report documents timing scopes and remaining limitations.

FFmpeg is the Gyan 9.0.1 full build under GPLv3. License and source notices are included in **tools/ffmpeg/**. Use the accompanying **.sha256** file to verify the archive.
