# Video Editor Rush 0.2.0
[English](#english) · [Tiếng Việt](#tiếng-việt) · [Releases](https://github.com/toolbyautoit-arch/Video-Editor-Rush/releases)
## English
An independent Rust video editor inspired by [Shotcut](https://github.com/mltframework/shotcut).
**Windows x64 portable:** Download the ZIP from Releases, extract the entire archive, then double-click `Video Editor Rush.exe`. Keep `tools/ffmpeg/bin/` beside the app in its original folder structure. It contains `ffmpeg.exe` and `ffprobe.exe`. No installer, Rust or `PATH` changes required.
Version 0.2.0 adds a graphite interface, automatic timeline scrolling during playback and clip dragging, faster seeking and more accurate audio status.
1. Import a video, add it to a video track and select it. In **Properties**, use **Apply speed** or **Detach audio**.
2. Save as **JSON** to keep editing. Keep the original media in place. For a finished video, choose **Export → MP4 (H.264)**.
**File → Export Shotcut XML** supports basic 1× cuts only. Save a new `.mlt` beside the JSON. MLT import, effects, transitions, subtitles and detached audio are not supported in this interchange format. Use JSON v3 for detached audio.
## Tiếng Việt
Trình dựng video độc lập viết bằng Rust, lấy cảm hứng từ [Shotcut](https://github.com/mltframework/shotcut).
**Bản Windows x64 chạy ngay:** Tải tệp ZIP từ Releases, giải nén toàn bộ rồi nhấp đúp vào `Video Editor Rush.exe`. Giữ nguyên cấu trúc thư mục `tools/ffmpeg/bin/` chứa `ffmpeg.exe` và `ffprobe.exe`. Không cần cài đặt ứng dụng, cài Rust hay chỉnh `PATH`.
Bản 0.2.0 có giao diện màu than chì, dòng thời gian tự cuộn khi phát hoặc kéo clip, tốc độ tua nhanh hơn và trạng thái âm thanh chính xác hơn.
1. Nhập video, đưa lên rãnh video rồi chọn clip. Trong **Properties**, chọn **Apply speed** để đổi tốc độ hoặc **Detach audio** để tách tiếng.
2. Lưu dự án dưới dạng **JSON** để chỉnh sửa tiếp. Giữ nguyên vị trí tệp nguồn. Để xuất video, chọn **Export → MP4 (H.264)**.
**File → Export Shotcut XML** chỉ xuất các đoạn cắt cơ bản ở tốc độ 1×. Lưu tệp `.mlt` mới cạnh tệp JSON. Ứng dụng chưa hỗ trợ nhập MLT hoặc xuất hiệu ứng, chuyển cảnh, phụ đề và âm thanh đã tách sang MLT. Dùng JSON v3 nếu đã tách tiếng.
## Build from source / Biên dịch từ mã nguồn
Install stable Rust (Windows x64 MSVC) and Visual Studio C++ Build Tools. Run PowerShell in the repository root. For packaging, set `-FFmpegRoot` to the folder containing `bin/ffmpeg.exe` and `bin/ffprobe.exe`.
Cài Rust ổn định (Windows x64 MSVC) và Visual Studio C++ Build Tools. Mở PowerShell tại thư mục gốc dự án. Khi đóng gói, đặt `-FFmpegRoot` trỏ đến thư mục chứa `bin/ffmpeg.exe` và `bin/ffprobe.exe`.
cargo build --locked --release --bins
cargo test --locked
.\scripts\package-portable.ps1 -FFmpegRoot 'C:\ffmpeg'
### CLI: JSON → MLT
cargo run --locked --release --bin shotcut-mlt -- project.json timeline.mlt
