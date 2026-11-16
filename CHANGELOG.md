# Changelog

Định dạng theo [Keep a Changelog](https://keepachangelog.com/vi/1.1.0/), phiên
bản theo [Semantic Versioning](https://semver.org/lang/vi/).

## [Unreleased]

## [0.2.0] - 2026-11-17

### Tính năng

- **Nhân bản SKU** và **Sao chép tài liệu**: dùng lại template, worksheet và
  ánh xạ cho SKU/mã tài liệu khác; tự thay mã tài liệu (và chuỗi tùy chọn)
  trong đường dẫn template.
- Cảnh báo khi tên file template không khớp mã tài liệu.

## [0.1.0] - 2026-11-17

Phiên bản phát hành đầu tiên.

### Tính năng
- Nhập dữ liệu sản xuất từ file Excel `.xlsx` (một worksheet) hoặc dán bảng
  từ Excel; tự nhóm theo batch, giữ thứ tự sub-batch, giữ số 0 ở các cột mã.
- Quản trị cấu hình SKU → tài liệu → version, mỗi version có template, worksheet
  cần in và ánh xạ ô riêng; lưu cục bộ trong SQLite với kiểm soát xung đột.
- Đọc danh sách worksheet từ template để chọn từ danh sách; tùy chọn bỏ qua
  sheet "Revision History"; nút thêm tất cả worksheet.
- 12 nguồn dữ liệu cho ô: Text, Number, Batch, Sub-Batch, Sub-Batch (text),
  Mixing Batch, Batch Quantity, Sub-Batch Quantity, Issue Date,
  Manufacturing Date, Expiry Date, Formulas.
- Sao chép ánh xạ sang các worksheet cùng format, tự gán thứ tự sub-batch.
- Family và quy tắc hạn dùng: cộng tháng, cộng/trừ ngày, bỏ qua ngày loại trừ.
- Kiểm tra & xem trước bằng Excel trên bản sao template (version, worksheet,
  ô gộp) trước khi in; bản xem trước chỉ dùng một lần.
- Chọn máy in (mặc định của Windows hoặc máy in cụ thể).
- Xuất PDF (kiểm thử): mỗi tài liệu thành một file PDF, không ghi đè file cũ.
- Giao diện song ngữ Tiếng Việt / English (cả thông báo lỗi), chế độ sáng/tối.

### Đã biết
- Chưa kiểm chứng in trên máy in vật lý.

[Unreleased]: https://github.com/phuckhang2020/DHRAutoPrint/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/phuckhang2020/DHRAutoPrint/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/phuckhang2020/DHRAutoPrint/releases/tag/v0.1.0
