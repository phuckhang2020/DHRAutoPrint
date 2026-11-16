# DHR Auto Print — ghi nhớ dự án

Ứng dụng desktop Windows (Rust + Tauri 2 + Excel COM) điền dữ liệu sản xuất vào
template DHR `.xlsx` rồi in hoặc xuất PDF. Người dùng là kỹ sư sản xuất, giao
tiếp bằng tiếng Việt. Phiên bản hiện tại: xem `CHANGELOG.md` (bản đầu tiên
v0.1.0, phát hành 2026-11-17).

## Lệnh

```powershell
cargo fmt; cargo clippy --all-targets; cargo test   # trước mỗi commit
cargo build --release                               # target\release\dhr_auto_print.exe
node --check web/app.js; node --check web/i18n.js  # kiểm tra cú pháp JS
```

- Frontend `web/` được **nhúng vào exe lúc build**: sửa JS/HTML/CSS xong phải
  build lại exe (và đóng app đang chạy) thì người dùng mới thấy.
- Chưa có cách tự động bấm thử UI; sau khi đổi giao diện, nói rõ là chưa thử
  bằng tay và nhờ người dùng kiểm tra.

## Kiến trúc

| File | Vai trò |
|---|---|
| `src/main.rs` | Tauri commands: import, settings, `pick_template`/`template_sheets`, `list_printers`, `preview_plan(batches, target)`, `print_preview(pdf_folder)`, `set_language`. Cache bản xem trước một lần dùng. |
| `src/input.rs` | Đọc `.xlsx` (đúng 1 worksheet) / TSV → `Row`; `workbook_sheets()` liệt kê worksheet (bỏ chart sheet). |
| `src/domain.rs` | Nhóm dòng theo batch (giữ thứ tự sub-batch), tính hạn dùng theo `Family`. |
| `src/config.rs` | `Settings → Sku → Document → DocumentVersion { template, sheets, mappings, max_sublots, check_version… }`; `validate_draft`; `Mapping::migrate` chuyển cấu hình cũ khi load. |
| `src/jobs.rs` | `prepare()` tạo `Plan` (danh sách `PrintJob` + `CellWrite`), kiểm tra coverage sub-batch, hash template. |
| `src/excel.rs` + `src/excel.ps1` | Sao chép template sang thư mục tạm, gửi JSON cho PowerShell 5.1 điều khiển Excel. `Target = Printer{name} \| Pdf`; `Mode = Validate \| Print \| Pdf`. Script ghi kèm BOM UTF-8. |
| `src/storage.rs` | SQLite: cấu hình JSON + revision chống ghi đè. |
| `src/i18n.rs` | `tr!("VI", "EN", args)` cho mọi thông báo backend; `set_english`. |
| `web/app.js`, `web/i18n.js`, `web/index.html` | UI thuần JS (render bằng template string, luôn `e()`/`escapeHtml`), chuỗi giao diện qua `t(key)`; từ điển `[vi, en]` trong `i18n.js`. |

## Mô hình dữ liệu ánh xạ (12 nguồn)

`text`, `number` (giá trị cố định ở `argument`), `batch`, `sub_batch` (Sub
Batch Number đầy đủ), `sub_batch_text` (hậu tố sau `<batch>-`), `mixing_batch`
(Mixing Lot), `batch_quantity`, `sub_batch_quantity`, `issue_date`,
`manufacturing_date` (Planned Date), `expiry_date`, `formula` (bắt đầu `=`).
Ba nguồn `sub_batch*` cần `sublot_index` (lưu từ 0, UI hiển thị từ 1); sub-batch
không tồn tại → ô bị xóa trống. `default_value` chỉ còn để đọc cấu hình cũ.

## Quy ước bắt buộc

- Mọi chuỗi hiển thị mới phải có cả VI và EN: frontend thêm khoá vào
  `web/i18n.js`, backend dùng `tr!`, PowerShell dùng `T 'vi' 'en'`.
- Không sửa template gốc; không gửi lệnh in thử khi chưa được người dùng đồng ý
  (dùng Xuất PDF để kiểm thử).
- Đổi tên trường/kiểu dữ liệu phải đồng bộ giữa JS, struct Rust và JSON gửi
  PowerShell; đổi định dạng cấu hình phải thêm migration trong `Mapping::migrate`.

## File nội bộ — KHÔNG commit

Template DHR thật của công ty, file dữ liệu và file đặc tả nằm ở thư mục gốc
nhưng không được commit: mọi `*.xlsx` (`.gitignore`), thư mục template cụ thể
(`.git/info/exclude`, chỉ có trên máy phát triển), `graphify-out/` (chứa nội
dung template đã chuyển Markdown) và `.mcp.json`.
Không đưa tên, mã tài liệu hay nội dung của chúng vào README, CHANGELOG, test
hoặc commit message. Có thể dùng chúng trên máy để kiểm thử thủ công.

## Phát hành

1. Cập nhật version trong `Cargo.toml` + `tauri.conf.json`, thêm mục mới trong
   `CHANGELOG.md`.
2. `cargo test`, `cargo build --release`, commit, `git tag vX.Y.Z`, push cả tag.
3. Zip `target\release\dhr_auto_print.exe` + `README.md` thành
   `DHRAutoPrint-vX.Y.Z-windows-x64.zip`, rồi
   `gh release create vX.Y.Z <zip> --title "DHR Auto Print vX.Y.Z" --notes-file <ghi chú>`.
   `gh` cài qua winget tại `C:\Program Files\GitHub CLI\gh.exe`.

## Việc còn mở

- Chưa kiểm chứng in trên máy in vật lý (máy phát triển chỉ có máy in ảo).
- Cần người dùng thử tay toàn bộ giao diện song ngữ, tính năng sao chép ánh xạ và
  Nhân bản SKU / Sao chép tài liệu (`cloneDocument` trong `web/app.js`).
