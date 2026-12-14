# Kiểm chứng bản Shotcut Rust cơ bản
Ngày đối chiếu: **07-12-2026**. Đây là **bản developer Windows có giới hạn**, không phải toàn bộ Shotcut, bộ cài/release hay chứng nhận tương thích `.mlt`/YouTube.

## Bản và cách chạy
- Worktree: `D:\Project\rust\Shotcut\.worktrees\rust-mvp`; nhánh `rewrite/rust-mvp`; HEAD quan sát `562de6b` chỉ là nguồn gốc checkout, không phải commit bàn giao mới.
- Chạy `start-shotcut.cmd`; ứng dụng debug: `target\debug\shotcut.exe`. Cần FFmpeg/ffprobe bên ngoài với H.264 (`libx264`) và AAC; launcher không tự build/cài công cụ. HEAD cơ sở vẫn là `562de6b`, chỉ là provenance checkout, không phải delivery commit. Parent đã chạy lại sáu gate cuối từ **20:13:36 đến 20:15:09 UTC ngày 07-12-2026**; docs agent không chạy lại. Native được đóng với trạng thái chưa hoàn tất, không có source fix.
- [Hướng dẫn thao tác](quickstart-vi.md). Save As/Ctrl+S và export chỉ tạo đường dẫn mới; giữ media gốc. Hướng dẫn được đối chiếu nguồn, không phải mọi thao tác đã được thử trên desktop.

## Lệnh và kết quả đã ghi nhận
Đối chiếu các log có sẵn; parent đã chạy lại sáu gate cuối từ **20:13:36 đến 20:15:09 UTC ngày 07-12-2026**. **Docs agent không chạy Cargo trong đợt sửa tài liệu này**. `final-gate-exits.json` ghi cả 6 `actual_exit` bằng 0; final test giữ nguyên 52 targets, 642 passed, 0 failed, 5 ignored:
| Lệnh | Kết quả ghi nhận |
| --- | --- |
| `cargo fmt --all -- --check` | actual exit 0; log rỗng, không suy diễn output |
| `cargo check --all-targets --all-features` | actual exit 0 |
| `cargo test --all-targets --all-features -- --nocapture` | actual exit 0; 52 targets, 642 passed, 0 failed, 5 ignored |
| `cargo test --doc --all-features` | actual exit 0; 0 doctests |
| `cargo clippy --all-targets --all-features -- -D warnings` | actual exit 0 |
| `cargo build --all-targets --all-features` | actual exit 0 |

Năm ignores là child fixtures cố ý, được parent tests gọi riêng. Có **0 thông báo runtime SKIP** trong log gates/focused đã kiểm tra; không đồng nghĩa mọi nhánh điều kiện đều chạy. Nhánh symlink trả về im lặng khi `PermissionDenied` chưa được xác lập riêng. Không cộng các lần chạy chồng lặp.

Connected test thực thi:
```text
cargo test --test basic_workflow_tests --no-run
cargo test --test basic_workflow_tests basic_two_clip_edit_save_reopen_and_decoded_h264_aac_export -- --exact --nocapture
```
Compile log ghi tạo executable. Focused log ghi **1 passed, 0 failed**, không SKIP; hai log này không in numeric exit riêng. Cùng test có `ok` trong all-targets gate có numeric exit 0.

## Workflow media thật tự động đã chứng minh
- FFmpeg tạo hai nguồn AV, import/append, split/trim và bốn Moves hợp lệ để reorder; kiểm tra timeline cuối chính xác 54 frames.
- Gain -12 dB/grayscale; Undo/Redo so sánh toàn bộ project. Save New JSON rồi Open chờ đúng canonical path và `Project opened`, khôi phục project chính xác, sạch và không missing media.
- Save trùng JSON và export trùng sentinel bị từ chối, bytes không đổi; JSON và hai nguồn gốc được kiểm tra không đổi sau export.
- MP4 thật: **54 frames, khoảng 1,8 giây, 160 × 90, 30 fps, H.264/yuv420p; AAC stereo 48 kHz**. Probe container/streams và decode toàn bộ RGBA/PCM.
- Mẫu hình gray/blue đúng vị trí; PCM hữu hạn, mức gốc RMS >0,01, tỷ lệ quiet/normal 0,18..0,33. Đây là file xuất tự động, **không phải file xuất từ GUI native**.
- Test khác có media Unicode/dấu cách, WAV/PNG riêng, canonical Studio import/preview, lỗi encoder/spawn và bảo vệ nguồn/đích. Không biến chúng thành kết luận đã thao tác desktop.

## Launcher và giới hạn native
- **Sáu ca launcher âm tính** đều actual exit **1**: exe sản phẩm thiếu/là thư mục; FFMPEG_PATH thiếu/là thư mục; FFPROBE_PATH thiếu/là thư mục. Chạy từ cwd khác có dấu cách và bản launcher sao chép trong đường dẫn có dấu cách, dừng trước khi gọi sản phẩm.
- Chưa chứng minh chạy sản phẩm thành công từ checkout có dấu cách, checkout-root runtime hay truyền exit của child sau lần chạy thành công. Kiểm tra tồn tại file không chứng minh codec; sentinel dùng ở ca FFPROBE không được chạy như FFmpeg.
- Native PID **2656** đã mở được app, chọn workspace và profile **320 × 180/30 fps**, nhập một nguồn AV đỏ; timeline vẫn trống tại quan sát này.
- Gõ đường dẫn blue chưa tới ô đích do môi trường desktop/input/focus; phản hồi queued/input thành công không chứng minh UI nhận. Không quy lỗi môi trường thành lỗi sản phẩm và không đánh dấu checklist đã làm.
- **Chưa hoàn tất nghiệm thu native**: nguồn audio/ảnh riêng, edit/preview/seek/play-pause/history/filter, JSON Save As/Open và MP4 export chưa có chuỗi quan sát đầy đủ. Không có native project/export được xác nhận; verifier chuẩn bị/synthetic không phải kiểm chứng native MP4.
- Playback tự động ghi 54 frame updates, `negotiated=true`; chưa nghe loa, đo sync hay quan sát nhánh không có thiết bị. Không tuyên bố fallback phần cứng đã xảy ra.
- Native fresh-start thiếu/hỏng công cụ, outside-base/input/output errors và đích bị Windows ACL từ chối quyền ghi chưa được xác nhận. Lỗi missing-parent/directory/encoder không thay cho đúng ca permission-denied.

## Kết luận bàn giao
Hoàn tất thực thi trong phạm vi **developer build dựa trên workflow media thật tự động**, kèm các giới hạn trên; native acceptance được đóng ở trạng thái **chưa hoàn tất**, không phải blanket native pass. Các ô native chưa đạt được giữ unchecked như disposition của đợt này, không mở rộng thành yêu cầu sản phẩm mới. Parent sở hữu staging/commit thực tế; đợt tài liệu này không có source fix và không đổi dependency/schema, GUI/media hoặc Git.

Nguồn đối chiếu local-only: [audit chi tiết](../.agentteam/basic-shotcut/basic-evidence-audit.md), [final gate exits](../.agentteam/basic-shotcut/final-gate-exits.json), [quan sát native](../.agentteam/basic-shotcut/parent-native-observations.md). Các đường dẫn `.agentteam` là artifact untracked chỉ có ở checkout local, **không nằm trong commit bảy file public**; các log cũ được giữ nguyên và không dùng lịch sử full-conversion làm chứng nhận mới.
