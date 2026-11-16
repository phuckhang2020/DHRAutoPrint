# DHR Auto Print

Ứng dụng desktop Windows giúp điền và in hồ sơ DHR (Device History Record) từ
các template Excel `.xlsx`. Người dùng nhập dữ liệu sản xuất, ứng dụng nhóm theo
batch/sub-batch, điền giá trị vào đúng ô của từng template theo cấu hình, kiểm
tra bằng Excel trên bản sao rồi gửi in hoặc xuất PDF.

Xây dựng bằng Rust, Tauri 2 và Microsoft Excel (COM qua PowerShell). Cấu hình
lưu trong SQLite trên máy hiện tại; ứng dụng không có đăng nhập hay phân quyền.

> **Lưu ý:** chưa kiểm chứng in trên máy in vật lý. Hãy dùng **Xuất PDF (kiểm
> thử)** để kiểm tra quy trình và kết quả trước khi in cho sản xuất.

## Yêu cầu

- Windows 10/11, Microsoft Excel (desktop) và WebView2 Runtime.
- Để build từ mã nguồn: Rust/Cargo.

## Cài đặt

Tải file zip ở trang [Releases](../../releases), giải nén và chạy
`dhr_auto_print.exe`.

Hoặc build từ mã nguồn:

```powershell
cargo build --release      # tạo target\release\dhr_auto_print.exe
cargo run                  # chạy bản debug
```

Giao diện (thư mục `web/`) được nhúng vào file exe khi build, nên sau khi sửa
mã nguồn cần đóng ứng dụng và build lại.

Ứng dụng có chế độ sáng/tối và hai ngôn ngữ Tiếng Việt / English (nút
**EN/VI** trên thanh trên cùng). Giao diện và thông báo lỗi đổi theo ngôn ngữ
đã chọn.

## Thiết lập (Quản trị)

1. **Family & hạn dùng:** tạo family, nhập số tháng, số ngày cộng/trừ, định
   dạng ngày và các ngày loại trừ. Hạn dùng = ngày sản xuất + số tháng, sau đó
   cộng/trừ số ngày (bỏ qua ngày loại trừ). Nếu tháng đích không có cùng ngày,
   ứng dụng báo lỗi thay vì tự điều chỉnh.
2. **SKU & tài liệu:** tạo SKU, chọn family, rồi thêm các tài liệu (document
   number) theo công đoạn.
3. **Phiên bản:** mỗi tài liệu có nhiều version, mỗi version có template và
   cấu hình riêng. Chọn **Version hiện hành** để dùng khi in. Tên version bị
   khóa sau khi lưu; tạo version mới để giữ lịch sử.
4. **Template:** chọn file `.xlsx`. Tên file phải là document number hoặc bắt
   đầu bằng document number và dấu `_` (vd `D0000000001_Assembly.xlsx`).
   Ứng dụng đọc danh sách worksheet để chọn từ danh sách; có thể bỏ qua các
   sheet "Revision History". Tùy chọn kiểm tra version: chỉ định worksheet/ô
   chứa tên version cần khớp chính xác.
5. **Worksheet cần in:** chọn các sheet sẽ in. Nếu một sheet chỉ dùng cho một
   sub-batch, nhập thứ tự sub-batch (từ 1) và **Số lượng sub-batch** tối đa.
6. **Ánh xạ:** mỗi dòng là một ô cần điền, gồm worksheet, ô, nguồn dữ liệu và
   giá trị (nếu có):

   | Nguồn | Giá trị ghi vào ô |
   |---|---|
   | Text / Number | Giá trị cố định nhập ở cột **Giá trị / công thức** |
   | Batch | Cột `Batch Number` |
   | Sub-Batch | `Sub Batch Number` đầy đủ của sub-batch tương ứng |
   | Sub-Batch (text) | Phần hậu tố của `Sub Batch Number` (vd `BA` từ `B123-BA`) |
   | Mixing Batch | Cột `Mixing Lot` |
   | Batch Quantity | Cột `Batch quantity` (số) |
   | Sub-Batch Quantity | Cột `Sub Batch Quantity` của sub-batch tương ứng (số) |
   | Issue Date | Ngày in |
   | Manufacturing Date / Expiry Date | Ngày sản xuất (`Planned Date`) / hạn dùng theo family |
   | Formulas | Công thức Excel, bắt đầu bằng `=` |

   Các nguồn Sub-Batch cần thứ tự sub-batch. Với các worksheet cùng format
   (vd mỗi sheet là một sub-batch), cấu hình ánh xạ cho một sheet rồi dùng
   **Sao chép ánh xạ sang worksheet khác**.
7. **Dùng lại cấu hình:** khi SKU hoặc tài liệu mới có template giống cái đã
   cấu hình, dùng **Nhân bản SKU** (sao chép cả SKU với mã SKU mới, đổi được mã
   từng tài liệu) hoặc **Sao chép tài liệu** (sang SKU hiện tại hay SKU khác với
   mã tài liệu mới). Worksheet, ánh xạ và tùy chọn version được giữ nguyên; mã
   tài liệu cũ trong đường dẫn template được thay bằng mã mới, và có thể tìm/thay
   thêm một chuỗi trong đường dẫn (vd tên thư mục). Nếu tên file template không
   khớp mã tài liệu, ứng dụng hiện cảnh báo để bạn chọn lại template.
8. Nhấn **Lưu cấu hình**.

## Nhập dữ liệu và in

1. **Nhập dữ liệu:** chọn file `.xlsx` có một worksheet, hoặc dán bảng từ
   Excel (kèm dòng tiêu đề). Cột bắt buộc: `Finished Goods Catalog` (mã SKU),
   `Batch Number`, `Sub Batch Number`. Các cột khác được dùng tùy ánh xạ:
   `Planned Date`, `Batch quantity`, `Mixing Lot`, `Sub Batch Quantity`.
   Các cột mã phải lưu dạng text trong Excel để không mất số 0. Mỗi dòng là
   một sub-batch; thứ tự sub-batch theo thứ tự dòng.
2. **Danh sách in → Đích in:** chọn máy in mặc định của Windows, một máy in cụ
   thể, hoặc **Xuất PDF (kiểm thử)**.
3. **Kiểm tra & xem trước:** Excel điền dữ liệu vào bản sao template, kiểm tra
   version, worksheet và ô gộp. Xem lại danh sách tài liệu và giá trị từng ô.
4. **Xác nhận gửi lệnh in** hoặc **Xuất PDF…** (mỗi tài liệu thành một file
   `<Batch>_<Document>_<Version>.pdf`; không ghi đè file đã có).

Nguyên tắc an toàn:
- Template gốc không bao giờ bị sửa; Excel chỉ làm việc trên bản sao tạm, tắt
  macro/event và không cập nhật liên kết ngoài. Template có kết nối dữ liệu
  tự động bị từ chối.
- Bản xem trước chỉ dùng một lần. Đổi dữ liệu, cấu hình, máy in, template hoặc
  ngày in đều cần xem trước lại.
- Máy in ảo cần hộp thoại lưu file (Microsoft Print to PDF, XPS, OneNote…)
  không in tự động được; dùng Xuất PDF thay thế.
- "Đã gửi" chỉ xác nhận lệnh đã gửi tới hàng đợi, không xác nhận giấy đã in.
  Khi có lỗi, kiểm tra hàng đợi máy in trước khi thử lại; ứng dụng không tự
  in lại.

## Phát triển

```powershell
cargo fmt -- --check
cargo clippy --all-targets
cargo test
```

Xem [CHANGELOG.md](CHANGELOG.md) để biết lịch sử thay đổi.
