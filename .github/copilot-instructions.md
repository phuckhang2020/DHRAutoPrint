# DHR Auto Print

Xem `CLAUDE.md` ở thư mục gốc để có mô tả đầy đủ về kiến trúc, mô hình dữ liệu
và quy ước. Tóm tắt:

## Chạy và kiểm thử

- Ứng dụng Windows cần WebView2 Runtime và Microsoft Excel; build từ mã nguồn cần Rust/Cargo.
- `cargo run`: chạy ứng dụng; `cargo build --release`: tạo `target\release\dhr_auto_print.exe`.
  Frontend `web/` được nhúng vào exe khi build, nên sửa giao diện xong phải build lại.
- `cargo fmt -- --check`, `cargo clippy --all-targets`, `cargo test`.

## Kiến trúc

- Tauri 2 phục vụ frontend HTML/CSS/JS thuần từ `web/`; `web/app.js` quản lý state, render và gọi lệnh Tauri trong `src/main.rs`.
- `input.rs` đọc Excel/TSV; `domain.rs` nhóm batch và tính hạn dùng; `config.rs` định nghĩa SKU → tài liệu → version, worksheet và ánh xạ ô (12 nguồn dữ liệu).
- `storage.rs` lưu cấu hình JSON trong SQLite với revision chống ghi đè.
- `jobs.rs` tạo kế hoạch in; `excel.rs` tạo bản sao tạm và gửi JSON cho `excel.ps1` (Excel COM, PowerShell 5.1). Đích in là máy in đã chọn hoặc Xuất PDF.

## Quy tắc quan trọng

- Bản xem trước chỉ dùng một lần; trước khi in kiểm tra lại revision, ngày, hash template và máy in. Không tự động gửi lại khi lỗi.
- Không sửa template gốc; Excel mở bản sao với macro/event tắt. Giữ cách gán `Value2` qua `InvokeMember` và BOM UTF-8 cho script PowerShell 5.1.
- Mã trong Excel input phải là text; số giới hạn 15 chữ số. `sublot_index` lưu từ 0, giao diện hiển thị từ 1.
- Song ngữ: chuỗi giao diện qua `t()` trong `web/i18n.js`, thông báo backend qua `tr!("vi", "en")`, PowerShell qua `T 'vi' 'en'`. Dữ liệu đưa vào HTML phải qua `escapeHtml`/`e`.
- Không gửi lệnh in thử khi chưa có đồng ý; dùng Xuất PDF để kiểm thử.
