# Video Editor Rush

[English](#english) · [Tiếng Việt](#tiếng-việt) · [Releases](https://github.com/toolbyautoit-arch/Video-Editor-Rush/releases)

## English

A Rust desktop video editor inspired by [Shotcut](https://github.com/mltframework/shotcut). This is an independent project, not a full port. The window title is **Shotcut Rust — Video Editor**.

### Windows x64

1. Install **FFmpeg and ffprobe** and put both on `PATH` (for example, `winget install Gyan.FFmpeg`). They are not bundled.
2. From Releases, choose the Windows x64 ZIP when available. Extract it and run `shotcut.exe`. Rust is only needed to build from source.
3. Import a video with sound, add it to a video track and select the clip. In **Properties**, try **Speed x → Apply speed** or **Detach audio**. Detaching creates a separate audio track.
4. Save as **JSON** to keep editing. Keep the original media in place. To render a video, use **Export → MP4 (H.264)**.

**File → Export Shotcut XML** writes basic 1× cuts only. Use a new `.mlt` filename beside the JSON file. MLT import, effects, transitions, subtitles and detached audio are not supported by this interchange format in this editor. Use JSON v3 for detached audio.

## Tiếng Việt

Trình dựng video trên máy tính viết bằng Rust, lấy cảm hứng từ [Shotcut](https://github.com/mltframework/shotcut). Đây là dự án độc lập, chưa có đầy đủ tính năng của bản gốc. Tiêu đề cửa sổ là **Shotcut Rust — Video Editor**.

### Cài đặt và sử dụng trên Windows x64

1. Cài **FFmpeg và ffprobe** rồi thêm cả hai vào `PATH` (ví dụ: `winget install Gyan.FFmpeg`). Gói ứng dụng không kèm hai công cụ này.
2. Khi có bản ZIP Windows x64 trong Releases, tải về, giải nén và chạy `shotcut.exe`. Chỉ cần Rust khi tự biên dịch.
3. Nhập video có tiếng, đưa lên track video và chọn clip. Trong **Properties**, thử **Speed x → Apply speed** để đổi tốc độ hoặc **Detach audio** để tách tiếng ra track riêng.
4. Lưu dự án dưới dạng **JSON** để chỉnh sửa tiếp. Giữ nguyên vị trí tệp nguồn. Để xuất video, chọn **Export → MP4 (H.264)**.

**File → Export Shotcut XML** chỉ xuất các đoạn cắt cơ bản ở tốc độ 1×. Chọn tên `.mlt` mới cùng thư mục với JSON. Bản này chưa mở được `.mlt` và không xuất hiệu ứng, chuyển cảnh, phụ đề hay clip đã tách tiếng sang MLT. Dùng JSON v3 cho dự án có tách tiếng.

## Build & test / Biên dịch và kiểm thử

```sh
cargo build --locked --release --bins
cargo run --locked --release --bin shotcut
cargo test --locked
```

### CLI: JSON → MLT

```sh
cargo run --locked --release --bin shotcut-mlt -- project.json timeline.mlt
```
