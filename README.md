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
   chứa tên version cần khớp chính xác. Khi các template của một SKU nằm
   chung thư mục và thư mục đó đổi chỗ, dùng **Đổi thư mục template** ở SKU:
   chọn thư mục mới, mọi tài liệu/version có file cùng tên được chuyển sang;
   file không tìm thấy giữ đường dẫn cũ và được liệt kê.
5. **Worksheet cần in:** chọn các sheet sẽ in. Nếu một sheet chỉ dùng cho một
   sub-batch, nhập thứ tự sub-batch (từ 1) và **Số lượng sub-batch** tối đa.
   Nút **Thiết lập** ở cột **Trang in** lưu thiết lập trang trong cấu hình (vùng in, hướng giấy, khổ
   giấy, Fit theo số trang hoặc tỉ lệ %, ngắt trang trước dòng/cột). Thiết lập
   được áp lên bản sao trước khi xem trước, in hoặc xuất PDF, nên in giống nhau
   trên mọi máy mà không phải sửa template. Nếu ngắt trang bị nhảy giữa các máy
   (template để tỉ lệ 100%), chọn **Fit theo số trang** với 1 trang ngang; có
   thể kèm ngắt dòng thủ công. **Đọc thiết lập trang từ file…** lấy thiết lập
   từ template hoặc từ một bản đã chỉnh tay (không đọc khổ giấy).
6. **Ánh xạ:** mỗi dòng là một ô (`A1`) hoặc một vùng ô (`A1:D3`) cần điền,
   gồm worksheet, ô/vùng, nguồn dữ liệu và giá trị (nếu có). Mọi ô trong vùng
   nhận cùng giá trị; công thức được điền như kéo fill trong Excel (tham chiếu
   tương đối tự dịch, tham chiếu có `$` giữ nguyên). Mỗi vùng tối đa 5.000 ô và
   các vùng không được chồng lấn.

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
   | Custom | Giá trị tùy chỉnh (xem bên dưới) |
   | SKU Revision | Revision có hiệu lực của SKU trong dữ liệu Windchill (vd `C.33 (Design)` → `C`); thiếu thì không cho in |

   Các nguồn Sub-Batch (và Custom dùng sub-batch) cần thứ tự sub-batch. Với các worksheet cùng format
   (vd mỗi sheet là một sub-batch), cấu hình ánh xạ cho một sheet rồi dùng
   **Sao chép ánh xạ sang worksheet khác**.
7. **Dùng lại cấu hình:** khi SKU hoặc tài liệu mới có template giống cái đã
   cấu hình, dùng **Nhân bản SKU** (sao chép cả SKU với mã SKU mới, đổi được mã
   từng tài liệu) hoặc **Sao chép tài liệu** (sang SKU hiện tại hay SKU khác với
   mã tài liệu mới). Worksheet, ánh xạ và tùy chọn version được giữ nguyên; mã
   tài liệu cũ trong đường dẫn template được thay bằng mã mới, và có thể tìm/thay
   thêm một chuỗi trong đường dẫn (vd tên thư mục). Nếu tên file template không
   khớp mã tài liệu, ứng dụng hiện cảnh báo để bạn chọn lại template.
8. **Giá trị tùy chỉnh:** tab **Giá trị tùy chỉnh** chứa các giá trị dùng chung
   cho mọi SKU, chọn bằng nguồn **Custom** khi ánh xạ. Biểu thức dùng `{Tên}` để
   lấy giá trị mặc định (`{Batch Quantity}`, `{Expiry Date}`…) hoặc giá trị tùy
   chỉnh khác:
   - Bắt đầu bằng `=` là công thức Excel; giá trị được thay vào rồi Excel tự
     tính, vd `={Batch Quantity}*5%` hoặc `=IF($C$1="A","Y","N")`.
   - Không có `=` là text ghép chuỗi, vd `{Batch}-{Mixing Batch}`.
9. Nhấn **Lưu cấu hình**.

## Windchill: kiểm tra phiên bản tài liệu

App tự thao tác Windchill trong một cửa sổ riêng (không cần Power Automate) để
lấy dữ liệu phiên bản và tải tài liệu mới. Cấu hình ở **Quản trị → Windchill**:

1. **Mở Windchill để đăng nhập:** lần đầu tự đăng nhập SSO trong cửa sổ này;
   app nhớ phiên đăng nhập và **không lưu mật khẩu**.
2. **Script kiểm tra phiên bản:** nhập trang bắt đầu, chọn chạy một lần / mỗi
   SKU / mỗi mã tài liệu, rồi thêm các bước dạng **Nhãn – Element – Loại – Giá
   trị** (vd `SKU – <input …> – Input – {SKU}`, `Search – <button …> – Click`).
   Script phải có bước **Click tải file** để lấy file export (Excel/CSV). File
   được lưu thẳng vào **Thư mục lưu file export** (như Save As, không hỏi, không
   ghi đè) rồi app tự nạp. Nếu trang mở cửa sổ phụ để tải (vd popup tiến trình
   của Windchill), app mở popup đó như trình duyệt; nút trong popup cũng dùng
   được cho các bước Click/Tải file.
3. **Lấy element:** trên trang Windchill, chuột phải ô/nút → Inspect → chuột
   phải dòng HTML → Copy → **Copy element** (hoặc Copy selector / Copy XPath),
   dán vào cột Element. Dòng "App hiểu là" cho biết app sẽ tìm phần tử thế nào
   (bỏ qua id sinh tự động); **Tìm thử** viền đỏ phần tử trên trang đang mở. App
   thao tác theo phần tử nên không phụ thuộc kích thước cửa sổ/màn hình; khi giao
   diện Windchill đổi, chỉ cần dán lại element cho bước bị lỗi.
4. **Cột trong file export:** tên cột mã tài liệu, phiên bản, trạng thái và các
   trạng thái có hiệu lực (mặc định `Number`, `Version`, `State`, `Released`).
5. **Script tải tài liệu mới:** các bước tìm và tải file `.xlsx` của một mã tài
   liệu, dùng biến `{Document Number}`, `{Version}`, `{Revision}`. File được lưu
   thẳng vào thư mục template của tài liệu, tên bắt đầu bằng mã tài liệu (vd
   `<mã>_B.xlsx`), không ghi đè file có sẵn.

Sử dụng: nhấn **Cập nhật dữ liệu phiên bản** (Tổng quan hoặc Danh sách in) mỗi
khi mở app; có thể **Nạp file export…** bằng tay. Khi **Kiểm tra & xem trước**,
nếu Windchill có revision mới hơn version đang cấu hình (vd cấu hình `A`,
Windchill `B.3`), app hỏi *"Tài liệu này đã có phiên bản mới, bạn có muốn cập
nhật?"*:

- **Có:** chạy script tải tài liệu, lưu file vào thư mục template hiện tại
  (không ghi đè), tạo version mới sao chép cấu hình version cũ và mở Quản trị để
  bạn kiểm tra, chọn làm version hiện hành rồi lưu.
- **Không:** app yêu cầu xác nhận *"Bạn chắc chắn muốn sử dụng phiên bản này,
  hãy đảm bảo phiên bản này sẽ không vi phạm quy trình hiện hành."* trước khi in.

Script kiểm tra có thể gồm nhiều bước **Click tải file**, vd hai tìm kiếm đã
lưu trên Windchill: danh sách SKU và danh sách tài liệu (cùng cột `Number`,
`Version`, `State`). App gộp cả hai: dữ liệu tài liệu dùng kiểm tra phiên bản
khi in, dữ liệu SKU dùng cho nguồn ánh xạ **SKU Revision**.

## Nhật ký hoạt động

**Quản trị → Nhật ký** liệt kê các hoạt động trên máy (mở app, lưu cấu hình,
nhập dữ liệu, xem trước, in, xuất PDF, Windchill, quyết định khi có phiên bản
mới) kèm thời gian, người dùng Windows và kết quả. Lọc nhanh 24 giờ / 7 ngày /
30 ngày, hoặc theo một ngày / khoảng ngày, và theo người dùng.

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
