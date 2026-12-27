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
   dạng ngày (`DD/MM/YYYY`, `MM/DD/YYYY` hoặc `YYYY/MM/DD`) và các ngày loại trừ. Hạn dùng = ngày sản xuất + số tháng, sau đó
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
   từ template hoặc từ một bản đã chỉnh tay (không đọc khổ giấy); có thể đọc
   luôn định dạng của các ô ánh xạ (font, cỡ chữ, đậm/nghiêng/gạch chân, màu
   chữ, number format, căn lề, xuống dòng).
   **Tuỳ chọn in** (in 2 mặt, theo version tài liệu): *Theo template / máy in*, *1 mặt*,
   *2 mặt – lật cạnh dài* hoặc *2 mặt – lật cạnh ngắn*. Khác với việc chọn in
   2 mặt rồi lưu trong template (chỉ đúng với máy in đã chọn lúc lưu), thiết
   lập này áp lên mọi máy in: khi in, ứng dụng đặt tạm thiết lập máy in của
   người dùng Windows và khôi phục sau khi in. Máy in không hỗ trợ 2 mặt bị báo
   lỗi ở bước Xem trước. Không ảnh hưởng Xuất PDF.
6. **Ánh xạ:** mỗi dòng là một ô (`A1`) hoặc một vùng ô (`A1:D3`) cần điền,
   gồm worksheet, ô/vùng, nguồn dữ liệu và giá trị (nếu có). Mọi ô trong vùng
   nhận cùng giá trị; công thức được điền như kéo fill trong Excel (tham chiếu
   tương đối tự dịch, tham chiếu có `$` giữ nguyên). Mỗi vùng tối đa 5.000 ô và
   các vùng không được chồng lấn. Cột **Định dạng** (mặc định *Theo template*)
   lưu định dạng ô trong cấu hình và áp lên bản sao sau khi ghi dữ liệu, nên
   bản in giống nhau trên mọi máy; ô ngày luôn dùng định dạng ngày của Family.

   | Nguồn | Giá trị ghi vào ô |
   |---|---|
   | Text / Number | Giá trị cố định nhập ở cột **Giá trị / công thức** |
   | Batch | Cột `Batch Number` |
   | Sub-Batch | `Sub Batch Number` đầy đủ của sub-batch tương ứng |
   | Sub-Batch (text) | Phần hậu tố của `Sub Batch Number` (vd `BA` từ `B123-BA`); sub-batch không có trong dữ liệu → `N/A` |
   | Mixing Batch | Cột `Mixing Lot` |
   | Batch Quantity | Cột `Batch quantity` (số) |
   | Sub-Batch Quantity | Cột `Sub Batch Quantity` của sub-batch tương ứng (số) |
   | Sub-Batch Count | Số sub-batch của batch (số) |
   | Min / Max Sub-Batch Quantity | `Sub Batch Quantity` nhỏ nhất / lớn nhất trong các sub-batch của batch (số) |
   | Issue Date | Ngày in; giữ định dạng ngày có sẵn của ô trong template (ô General/Text dùng định dạng của family; Number format trong Định dạng ô của ánh xạ được ưu tiên) |
   | Manufacturing Date / Expiry Date | Ngày sản xuất (`Planned Date`) / hạn dùng theo family |
   | Formulas | Công thức Excel, bắt đầu bằng `=` |
   | Custom | Giá trị tùy chỉnh (xem bên dưới) |
   | SKU Revision | Revision có hiệu lực của SKU trong dữ liệu Windchill (vd `C.33 (Design)` → `C`); thiếu thì không cho in |
   | Line | Chuyền lấy từ số lot (xem *Dung dịch & lượng nước*) |
   | Solution Quantity / Water Quantity | Lượng dung dịch / lượng nước của dung dịch được chọn ở cột giá trị |
   | Alu Label / Carton Label | Số nhãn túi nhôm / nhãn carton tính từ `Batch quantity` và thông số **Đóng gói** của SKU (kit/túi nhôm K, túi nhôm/thùng P, buffer; trống = 1): Alu = ROUNDUP(BQ/K×buffer), Carton = ROUNDUP(BQ/(K×P)×buffer)×2 (2 nhãn/thùng) |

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

   Lượng dung dịch / lượng nước dùng token `{Solution <dung dịch>}`,
   `{Water <dung dịch>}`; chuyền dùng `{Line}`.

   Mỗi giá trị có thể gán một **Loại** (nhóm) để lọc. Tạo Loại bằng **+ Loại**:
   nhập tên bằng tiếng Việt hoặc tiếng Anh, bấm **Dịch** để app nhận ngôn ngữ và
   điền tên còn lại (dùng Google Translate, cần Internet, chỉ gửi tên Loại; sửa
   lại được). Tên Loại hiển thị theo ngôn ngữ giao diện.
9. Nhấn **Lưu cấu hình**.

## Dung dịch & lượng nước

Tab **Quản trị → Dung dịch** chứa dữ liệu để tính lượng dung dịch và lượng nước
cho từng lot, dùng qua nguồn ánh xạ **Solution Quantity**, **Water Quantity** và
**Line**.

- **Chuyền** lấy từ một ký tự của số lot: mặc định ký tự thứ 7, `A` → `BB1`,
  `B` → `BB2`, `C` → `BB3` (vd `261125B151` → `BB2`); vị trí và bảng mã sửa được.
- **Family** = ký tự 2–6 của mã SKU, **cỡ túi** = ký tự 5–7.
- **Lượng thô** = `Batch quantity` × định mức S/Kits (theo dung dịch + cỡ túi) ×
  (1 + hao hụt, mặc định 3%) + Buffer (theo dung dịch).
- **Làm tròn** theo phần lẻ của 100: từ 55 trở lên làm tròn lên trăm kế tiếp; từ
  5 đến dưới 55 thành …50; dưới 5 làm tròn xuống trăm.
- **Lượng dung dịch** = số đã làm tròn − Lượng giảm (theo chuyền + family +
  dung dịch).
- **Lượng nước** = cột lượng nước ở dòng cùng chuyền, dung dịch và lượng dung
  dịch.

Thiếu dữ liệu (không có dòng Lượng giảm, định mức, Buffer, hoặc lượng nước để
trống) thì không cho in, thông báo nêu rõ dòng còn thiếu. Danh sách dung dịch
chọn khi ánh xạ là các dung dịch trong bảng Buffer.

**Nhập từ file Excel…** đọc mọi worksheet của file `.xlsx`/`.xlsm`, tìm bảng
theo tên cột (`Reduction amount`, `S/Kits`, `Buffer`, `Water`; chỉ xét dòng đầu
của tiêu đề nhiều dòng) và thay toàn bộ các bảng tìm thấy. Có thể thêm, sửa, xóa
từng dòng. Ô **Tính thử** nhập mã SKU, số lot và Batch quantity để xem từng bước
tính của mọi dung dịch với dữ liệu đang sửa. Thay đổi có hiệu lực sau khi lưu.

## Windchill: kiểm tra phiên bản tài liệu

App tự thao tác Windchill trong một cửa sổ riêng (không cần Power Automate) để
lấy dữ liệu phiên bản và tải tài liệu mới. Cấu hình ở **Quản trị → Windchill**:

1. **Kết nối:** lần đầu tự đăng nhập SSO trong cửa sổ này;
   app nhớ phiên đăng nhập và **không lưu mật khẩu**.
2. **Cập nhật phiên bản SKU / Cập nhật phiên bản tài liệu:** **SKU** (tải danh
   sách SKU, dùng cho nguồn ánh xạ SKU Revision) và **tài liệu** (tải danh sách
   tài liệu, dùng kiểm tra phiên bản khi in). Mỗi script: nhập trang bắt đầu, chọn chạy một lần / mỗi
   SKU / mỗi mã tài liệu, rồi thêm các bước dạng **Nhãn – Element – Loại – Giá
   trị** (vd `SKU – <input …> – Input – {SKU}`, `Search – <button …> – Click`).
   Bước
   cuối **Đóng cửa sổ** (tùy chọn) đóng cửa sổ Windchill khi script chạy xong
   mọi lượt; lỗi giữa chừng thì cửa sổ được giữ để xem. Phiên đăng nhập vẫn được nhớ.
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
4. **Cột trong file export** (riêng cho từng script kiểm tra): tên cột mã, phiên
   bản, trạng thái và các trạng thái có hiệu lực (mặc định `Number`, `Version`,
   `State`, `Released`).
5. **Tải tài liệu:** các bước tìm và tải file `.xlsx` của một mã tài liệu, dùng
   biến `{Số Tài liệu}` (cùng giá trị với `{Document Number}`), `{Version}`,
   `{Revision}`. File được lưu thành `<mã>_<revision>.xlsx` vào thư mục template
   (version hiện hành) của **mọi SKU** dùng tài liệu đó. Tùy chọn **Sau khi tải**:
   *Tự động* tạo version mới (tên = revision, sao chép worksheet/ánh xạ của version
   đang dùng), đặt làm hiện hành và lưu cấu hình; *Thủ công* chỉ lưu file, bạn tự
   chọn file trong cấu hình SKU.

**Cập nhật dữ liệu phiên bản** (Quản trị → Windchill) chọn cách thẻ dữ liệu
phiên bản ở Tổng quan / Danh sách in hoạt động:

- **Thủ công – một nút:** nút **Cập nhật tất cả** chạy script SKU rồi script tài liệu.
- **Thủ công – từng loại:** hai nút cập nhật riêng cho SKU và tài liệu.
- **Tự động khi mở app:** loại dữ liệu nào chưa cập nhật hôm nay được cập nhật
  ngay khi mở app; không hiện nút cập nhật.
- **Tự động hẹn giờ:** nhập một hoặc nhiều giờ `HH:MM` (vd `07:30, 13:00`); app
  tự cập nhật đúng giờ khi đang mở, mở app muộn hơn giờ hẹn thì chạy bù ngay.

Ở mọi chế độ vẫn có nút **Nạp file export…** cho từng loại (thẻ ở trang Tổng
quan). Mục **Quản lý phiên bản** (ngay dưới Quản trị) có tab **SKU Version** và
**Document Version** liệt kê mỗi SKU / tài liệu đã cấu hình kèm
bản có hiệu lực mới nhất (Version, State), có ô tìm kiếm; tab Document Version
có thêm cột **Status**: *Available*, *Yêu cầu cập nhật* (Windchill có revision
mới hơn version đang dùng) hoặc *Không có dữ liệu*, và bộ lọc theo Status.

Khi **Kiểm tra & xem trước**, nếu Windchill có revision mới hơn version đang
cấu hình (vd cấu hình `A`, Windchill `B.3`), app liệt kê mọi tài liệu lệch phiên
bản (đã tick sẵn):

- **Tải về:** chạy script Tải tài liệu một lần cho mọi tài liệu được tick. Nếu
  thư mục đã có `<mã>_<revision>.xlsx`, app hỏi **Tiếp tục (ghi đè)** hoặc **Hủy
  (không tải)** (chế độ Tự động khi đó dùng luôn file đã có). Chế độ Tự động cập
  nhật cấu hình, lưu và tiếp tục xem trước; chế độ Thủ công dừng để bạn chọn file.
- Tài liệu **bỏ tick** (hoặc nút **In bằng bản đang cấu hình**): app yêu cầu xác
  nhận *"Bạn chắc chắn muốn sử dụng phiên bản này, hãy đảm bảo phiên bản này sẽ
  không vi phạm quy trình hiện hành."* trước khi in.

Mỗi script kiểm tra có thể gồm nhiều bước **Click tải file**; app gộp các file
export của script đó. Cấu hình cũ chỉ có một script kiểm tra được chuyển thành
script **SKU** (cùng dữ liệu đã nạp); hãy cấu hình thêm script tài liệu.

## Cập nhật phiên bản

Chân thanh bên trái hiện phiên bản đang dùng. Khi mở app, app kiểm tra bản mới
trên GitHub Releases (cần Internet; bấm vào dòng trạng thái để kiểm tra lại). Có
bản mới thì bấm **Cập nhật**: app tải bản phát hành, thay file chương trình, tự
đóng rồi mở lại; cấu hình và dữ liệu giữ nguyên. Hãy lưu cấu hình trước khi cập
nhật. App cần nằm trong thư mục có quyền ghi (vd Desktop, Documents — không phải
Program Files).

Lần đầu mở bản mới, app hiện hộp thoại **Có gì mới** tóm tắt thay đổi của phiên
bản đó. Muốn xem lại thì bấm vào dòng `DHR Auto Print vX.Y.Z` ở chân thanh bên trái.

## Nhật ký hoạt động

**Quản trị → Nhật ký** liệt kê các hoạt động trên máy (mở app, lưu cấu hình,
nhập dữ liệu, xem trước, in, xuất PDF, Windchill, quyết định khi có phiên bản
mới) kèm thời gian, tên người dùng Windows và kết quả. Lọc nhanh 24 giờ / 7 ngày /
30 ngày, hoặc theo một ngày / khoảng ngày, và theo người dùng.

## Sao lưu và chuyển sang máy mới

Mục **Sao Lưu & Khôi Phục** (EN: Backup & Restore) trên thanh bên trái:

1. Ở máy cũ: lưu cấu hình, bấm **Tạo file sao lưu…** và chọn nơi lưu file
   `.dhrbak`. File gồm toàn bộ cấu hình, dữ liệu phiên bản và mọi file template
   đang được cấu hình. Nhật ký hoạt động và tuỳ chọn riêng của máy (máy in đã
   chọn, ngôn ngữ, giao diện) không được sao lưu.
2. Chép file `.dhrbak` và `dhr_auto_print.exe` sang máy mới.
3. Ở máy mới: **Chọn file sao lưu…**, chọn thư mục đặt template, bấm
   **Khôi phục**. Template được chép vào thư mục đó, giữ nguyên cấu trúc thư mục
   con, và đường dẫn trong cấu hình được sửa theo. Nếu file template đã có nhưng
   khác nội dung, app hỏi ghi đè hay giữ file hiện có.

Khôi phục thay toàn bộ cấu hình trên máy đang dùng. Trước khi khôi phục, app tự
sao dữ liệu hiện tại thành `dhr.sqlite3.before-restore-<thời điểm>` trong thư mục
dữ liệu của app (`%APPDATA%\com.dhrautoprint.desktop`).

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
   `<Batch>_<Document>_<Version>.pdf`; không ghi đè file đã có). Tick
   **Gộp 1 file** để mỗi batch ra một file `<Batch>_<SKU>.pdf` gồm các tài
   liệu được chọn theo thứ tự trong bảng.
5. Nếu PDF đã đúng: ở mục **In ra máy in thật** chọn máy in rồi **In ra máy
   in…** để in ngay các tài liệu đang được chọn, không cần kiểm tra lại.

Nguyên tắc an toàn:
- Template gốc không bao giờ bị sửa; Excel chỉ làm việc trên bản sao tạm, tắt
  macro/event và không cập nhật liên kết ngoài. Template có kết nối dữ liệu
  tự động bị từ chối.
- Bản xem trước chỉ dùng một lần để in (bản xem trước PDF được giữ lại để
  xuất lại hoặc in ngay sau khi xuất PDF thành công). Đổi dữ liệu, cấu hình,
  đích in, template hoặc ngày in đều cần xem trước lại.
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
