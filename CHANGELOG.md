# Changelog

Định dạng theo [Keep a Changelog](https://keepachangelog.com/vi/1.1.0/), phiên
bản theo [Semantic Versioning](https://semver.org/lang/vi/).

## [1.5.0] - 2026-12-27

### Tính năng mới

- **Phạm vi in**: trước khi kiểm tra, chọn đúng tài liệu cần in cho từng batch.
  Tài liệu không chọn được bỏ qua hoàn toàn nên kiểm tra nhanh hơn.
- **Mixing Lot Require**: bỏ tick khi batch chưa có Mixing Lot (vd DHR dự án);
  ô Mixing Lot được để trống để ghi tay sau.
- **Preset**: lưu các tài liệu cần in và lựa chọn Mixing Lot Require của một SKU
  để dùng lại. Trang mới **Preset đã lưu** để xem, thêm, sửa, xóa.
- **Nhiều sub-batch trên một worksheet**: cột Sub-batch thứ nhận khoảng liền mạch
  như `1-2`, `1-4`. App chỉ in các sheet có sub-batch trong dữ liệu; vị trí thừa
  ghi `N/A`. Sao chép ánh xạ giữ đúng vị trí từng sub-batch.
- **In lại từ lịch sử** (trang Nhập dữ liệu): tìm lần in cũ, nạp lại dữ liệu rồi
  chỉ chọn tài liệu cần in lại. In lại bắt buộc nhập lý do và chọn Issue Date là
  ngày gốc hay hôm nay. Lịch sử bắt đầu ghi từ phiên bản này.
- **Định dạng ngày tùy ý** cho Family, có định dạng riêng cho hạn dùng, vd
  `dd-mmm-yyyy`, `mm/yyyy`.
- **Nguồn Min / Max Sub-Batch Quantity**: số lượng của sub-batch nhỏ nhất / lớn
  nhất trong batch, dùng làm nguồn ánh xạ hoặc token trong giá trị tùy chỉnh.

### Sửa lỗi

- Tổng số trang vẫn đôi khi sai. Nay số trang của mỗi worksheet được đọc trước
  từ template (Quản trị → **Đọc số trang**), tổng = cộng số trang các sheet được
  in. Bước kiểm tra đối chiếu với PDF của tài liệu đã điền; lệch thì tài liệu đó
  bị chặn in.
- Nội dung rộng hơn khổ giấy làm Excel tách thêm trang theo chiều ngang: khi đọc
  số trang, app báo các sheet bị tràn và đề nghị đặt vừa 1 trang ngang.

### Cần làm sau khi cập nhật

- Với mỗi tài liệu in nhiều worksheet: bấm **Đọc số trang** rồi lưu cấu hình.
  Tài liệu chưa khai báo vẫn in được theo cách đếm cũ, kèm cảnh báo.

<!-- en -->

### Added

- **Print scope**: choose the documents to print for each batch before checking.
  Documents left out are skipped entirely, so checking is faster.
- **Mixing Lot Require**: untick it when a batch has no Mixing Lot yet (e.g.
  project DHRs); the Mixing Lot cells are left blank to fill in by hand.
- **Presets**: store the documents to print and the Mixing Lot Require choice of a
  SKU for reuse. The new **Saved Preset** page lists, adds, edits and deletes them.
- **Several sub-batches on one worksheet**: the Sub-batch no. column accepts a
  continuous range such as `1-2` or `1-4`. Only sheets with a sub-batch in the data
  are printed; unused positions show `N/A`. Copying mappings keeps each sub-batch
  in its position.
- **Reprint from history** (Import data page): find an earlier print, reload its
  data and choose only the documents to reprint. A reprint requires a reason and
  a choice of Issue Date: original or today. History starts with this version.
- **Custom date formats** for Families, with a separate format for the expiry
  date, e.g. `dd-mmm-yyyy`, `mm/yyyy`.
- **Min / Max Sub-Batch Quantity sources**: the quantity of the smallest /
  largest sub-batch in the batch, as a mapping source or a custom-value token.

### Fixed

- The total page count could still be wrong. The page count of each worksheet is
  now read from the template in advance (Settings → **Read page counts**) and the
  total is the sum over the printed sheets. The check compares it with a PDF of
  the filled document; a document that differs is blocked from printing.
- Content wider than the paper made Excel split pages sideways: when reading page
  counts, the app lists the affected sheets and offers to fit them to 1 page wide.

### After updating

- For each document that prints several worksheets, click **Read page counts**
  and save the settings. Documents without declared counts still print using the
  old counting method, with a warning.

## [1.4.6] - 2026-12-11

### Sửa lỗi

- Số nhãn **Alu Label** và **Carton Label** bị tính đổi chỗ cho nhau. Nay
  Alu = ROUNDUP(BQ / Kit/túi × Buffer túi nhôm, 0) và
  Carton = ROUNDUP(BQ / (Kit/túi × Túi/thùng) × Buffer carton, 0) × 2
  (2 nhãn/thùng).
- In 2 mặt báo lỗi `Exception setting "ActivePrinter": 0x800A03EC` dù máy in có
  hỗ trợ.
- Tổng số trang (`&N`) đôi khi lớn hơn số trang thật (vd "32 of 34"): app đếm
  lại số trang cho đến khi ổn định, và đếm lại một lần nữa ngay trước khi
  in/xuất PDF. Nếu khác, app đánh số lại và hiện cảnh báo.

### Thay đổi

- Cấu hình version tài liệu: "Bắt buộc kiểm tra version trong template" đổi
  thành **Kiểm tra Version**, "In 2 mặt" đổi thành **Tuỳ chọn in**. Worksheet
  kiểm tra, Ô kiểm tra và Tuỳ chọn in nằm gọn trên cùng một hàng.

<!-- en -->

### Fixed

- The **Alu Label** and **Carton Label** counts were swapped. Now
  Alu = ROUNDUP(BQ / Kits per bag × Alu buffer, 0) and
  Carton = ROUNDUP(BQ / (Kits per bag × Bags per carton) × Carton buffer, 0) × 2
  (2 labels per carton).
- Duplex printing failed with `Exception setting "ActivePrinter": 0x800A03EC`
  even on printers that support it.
- The total page count (`&N`) was sometimes larger than the real number of pages
  (e.g. "32 of 34"). The app now recounts until the count is stable, then counts
  once more right before printing or exporting the PDF. If the count differs,
  it renumbers the pages and shows a warning.

### Changed

- Document version settings: "Require version check in the template" is now
  **Check version**, and "Duplex printing" is now **Print options**. The check
  worksheet, check cell and print options fit on one row.

## [1.4.5] - 2026-12-10

### Thêm

- Mục **Sao Lưu & Khôi Phục** trên thanh bên trái để chuyển cấu hình sang máy mới:
  một file `.dhrbak` gồm toàn bộ cấu hình, dữ liệu phiên bản và các file
  template đang dùng. Khi khôi phục, chọn thư mục đặt template trên máy mới; app
  chép template, giữ cấu trúc thư mục con và tự sửa đường dẫn trong cấu hình.
  File template trùng tên nhưng khác nội dung: chọn ghi đè hoặc giữ file hiện
  có. Dữ liệu cũ được tự sao một bản trước khi khôi phục.

<!-- en -->

### Added

- **Backup & Restore** page in the sidebar to move the configuration to a new
  computer: one `.dhrbak` file with all settings, the version data and the
  template files in use. When restoring, choose the template folder on the new
  computer; the app copies the templates, keeps the sub-folder structure and
  updates the paths in the settings. If a template with the same name but
  different content already exists, choose to overwrite it or keep it. The
  current data is copied before restoring.

## [1.4.4] - 2026-12-05

### Thêm

- Thông số **Đóng gói** trong cấu hình SKU: số kit/túi nhôm, số túi nhôm/thùng,
  buffer nhãn túi nhôm và buffer nhãn carton (để trống buffer = 1).
- Hai nguồn ánh xạ mới **Alu Label** và **Carton Label** (cũng dùng được làm
  token `{Alu Label}` / `{Carton Label}` trong Giá trị tùy chỉnh), tự tính số
  nhãn theo Batch Quantity và thông số đóng gói của SKU; không cần tạo giá trị
  tùy chỉnh riêng cho từng nhóm SKU. Nhân bản SKU chép cả thông số đóng gói.

### Thay đổi

- Bảng bước script Windchill: cột xếp lại thành Nhãn, Loại, Element, Giá trị;
  chỉ hiện ô Element/Giá trị khi loại thao tác cần (Đóng cửa sổ không có ô
  nào); bỏ cột Chờ (giây) — app tự chờ phần tử tối đa 30 giây (Click tải file
  120 giây), cần chờ thêm thì chèn bước Chờ (giây). Dòng tiêu đề giữ cố định
  khi cuộn.
- Hộp thoại **Có gì mới** hiển thị theo ngôn ngữ đang chọn trong app.

<!-- en -->

### Added

- **Packing** settings per SKU: kits per aluminium bag, aluminium bags per
  carton, aluminium label buffer and carton label buffer (blank buffer = 1).
- Two new mapping sources, **Alu Label** and **Carton Label** (also available
  as `{Alu Label}` / `{Carton Label}` tokens in Custom values), which compute
  the label counts from Batch Quantity and the SKU's packing settings; no more
  separate custom values per SKU group. Cloning a SKU copies its packing
  settings.

### Changed

- Windchill script steps table: columns reordered to Label, Action, Element,
  Value; Element/Value inputs only appear when the action uses them (Close
  window has none); the Wait (s) column is removed — the app waits up to
  30 seconds for each element (120 seconds for Click to download); insert a
  Pause (s) step to wait longer. The header row stays visible while scrolling.
- The **What's new** dialog follows the language selected in the app.

## [1.4.3] - 2026-11-29

### Thêm

- Thiết lập **In 2 mặt** cho từng version tài liệu (1 mặt, 2 mặt lật cạnh dài,
  2 mặt lật cạnh ngắn), áp lên mọi máy in mà không phụ thuộc thiết lập máy in
  lưu trong template; thiết lập máy in của Windows được khôi phục sau khi in.
  Máy in không hỗ trợ 2 mặt được báo ở bước Xem trước.
- Hộp thoại **Có gì mới** hiện một lần khi mở phiên bản mới (sau khi cập nhật),
  tóm tắt các thay đổi; bấm vào dòng tên app và phiên bản ở chân thanh bên trái
  để xem lại.

## [1.4.2] - 2026-11-29

### Thêm

- Xuất PDF thành công thì có thể **In ra máy in thật** ngay từ cùng bản xem
  trước (chọn máy in vật lý), không cần Kiểm tra & xem trước lại.
- Tuỳ chọn **Gộp 1 file** khi xuất PDF: mỗi batch thành một file
  `<Batch>_<SKU>.pdf` chứa các tài liệu được chọn theo thứ tự trong bảng.

## [1.4.1] - 2026-11-29

### Thay đổi

- Sub-batch không có trong dữ liệu: **Sub-Batch** và **Sub-Batch Quantity**
  (kể cả qua Giá trị tùy chỉnh) giờ cũng ghi `N/A` như Sub-Batch (text), thay
  vì xóa trống ô.

### Giao diện

- Quản trị: đổi thiết lập khi đã cuộn xuống không còn làm danh sách/cột nhảy
  về đầu; vị trí cuộn được giữ nguyên.

## [1.4.0] - 2026-11-29

### Tính năng

- Chân thanh bên trái hiện **phiên bản app** và tự kiểm tra bản mới trên GitHub
  Releases khi mở app (bấm vào dòng trạng thái để kiểm tra lại). Có bản mới thì
  hiện nút **Cập nhật**: app tải bản phát hành, thay file chương trình, tự đóng
  và mở lại; cấu hình và dữ liệu giữ nguyên. Không cập nhật khi đang in/xuất
  hoặc chạy Windchill.

### Giao diện

- Danh sách SKU, tài liệu và Giá trị tùy chỉnh luôn xếp sát từ trên xuống
  (trước đây khi lọc còn ít mục, các mục bị dàn cách xa nhau).
- Nhật ký: bảng có thanh cuộn riêng, giữ dòng tiêu đề khi cuộn.

## [1.3.0] - 2026-11-28

### Tính năng

- Nguồn ánh xạ mới **Sub-Batch Count**: số sub-batch của batch (dùng được làm
  token `{Sub-Batch Count}`).
- **Sub-Batch (text)** ghi `N/A` khi sub-batch không có trong dữ liệu (cả ô ánh
  xạ trực tiếp lẫn giá trị tùy chỉnh dùng token này); các nguồn sub-batch khác
  vẫn xóa trống ô.
- **Tải tài liệu** (Quản trị → Windchill): khi kiểm tra trước khi in, mọi tài
  liệu lệch phiên bản được liệt kê và tick sẵn; script tải chạy một lần cho tất
  cả, lưu `<mã>_<revision>.xlsx` vào thư mục của mọi SKU dùng tài liệu. Tùy chọn
  *Tự động* (tạo version mới làm hiện hành, lưu cấu hình, in tiếp) hoặc *Thủ công*
  (chỉ lưu file); cảnh báo khi file đã có (Tiếp tục ghi đè / Hủy không tải).
- Biến script `{Số Tài liệu}`.
- **Issue Date** giữ định dạng ngày đã đặt trong ô của template (ô General/Text
  vẫn dùng định dạng của family).
- Giá trị tùy chỉnh có **Loại** do người dùng tạo để nhóm và lọc; đặt tên bằng
  tiếng Việt hoặc Anh, nút **Dịch** tự nhận ngôn ngữ và điền ngôn ngữ còn lại
  (Google Translate, sửa được); tên hiển thị theo ngôn ngữ giao diện.

### Giao diện

- SKU & tài liệu: danh sách SKU có ô tìm kiếm và thanh cuộn;
  danh sách tài liệu chuyển sang cột trái ngay dưới SKU (nút ⚙ để cấu hình, ✓
  khi đang chọn); cấu hình tài liệu gọn hơn (Document number · Tên công đoạn ·
  Chọn file trên một hàng; Đang chỉnh sửa · Version hiện hành · Tên version ·
  Số lượng sub-batch trên một hàng).
- Giá trị tùy chỉnh: ô tìm kiếm + bộ lọc loại (công thức, text ghép, đang dùng,
  chưa dùng), thanh cuộn khi tràn; biểu thức xem qua icon info kèm nút sao chép.
- Dung dịch và Windchill dùng bố cục danh sách mục bên trái, chi tiết bên phải.
- Hướng dẫn sử dụng trong app được ẩn sau icon info, bấm để xem.
- Cột danh sách và cột chi tiết ở Quản trị cuộn riêng, vừa khít cửa sổ; danh
  sách SKU và tài liệu tự chia chiều cao theo màn hình.
- Giá trị tùy chỉnh: danh sách tự hiện số mục vừa màn hình; bỏ nhãn loại tự động
  (Công thức Excel / Text ghép) trong chi tiết vì đã có Loại do người dùng tạo.
- Quản lý phiên bản: bảng SKU / tài liệu có thanh cuộn riêng, giữ dòng tiêu đề.
- Windchill: mục Kết nối gọn lại (nút **Kết nối**); đổi tên script thành Cập
  nhật phiên bản SKU / Cập nhật phiên bản tài liệu / Tải tài liệu.

## [1.2.0] - 2026-11-27

### Tính năng

- Tab Quản trị **Dung dịch**: lưu bảng Lượng giảm, định mức S/Kits, Buffer và
  lượng nước; nhập từ file Excel (tự tìm bảng theo tên cột, đọc được `.xlsm`)
  hoặc sửa từng dòng; ô **Tính thử** hiện từng bước tính cho một SKU / lot.
- Nguồn ánh xạ mới **Solution Quantity**, **Water Quantity** (chọn dung dịch) và
  **Line**: lượng dung dịch = làm tròn(Batch quantity × S/Kits × (1 + hao hụt) +
  Buffer) − Lượng giảm, chuyền lấy từ ký tự trong số lot; lượng nước tra theo
  chuyền, dung dịch và lượng dung dịch. Thiếu dữ liệu thì không cho in.
- Giá trị tùy chỉnh dùng được token `{Line}`, `{Solution <dung dịch>}`,
  `{Water <dung dịch>}`.

## [1.1.0] - 2026-11-27

### Sửa lỗi

- In thật nay gửi **mọi worksheet của một tài liệu trong một lệnh in**, giống
  Xuất PDF. Trước đây mỗi sheet là một lệnh riêng nên header `Page &P of &N`
  ra `Page 1 of 1` trên mọi trang.
- **Đánh số trang liên tục** cho cả tài liệu: bản sao được gán số trang bắt đầu
  của từng sheet và tổng số trang cố định, nên số trang không bị đếm lại khi
  Excel hoặc máy in tách các sheet (có thiết lập máy in khác nhau) thành nhiều
  lệnh in.
- Đếm trang đúng cả với sheet chưa được kích hoạt: khi Excel trả 0 trang (máy
  in mạng chưa phân trang), app buộc Excel phân trang rồi đếm lại; nếu vẫn
  không đếm được thì giữ số trang theo template thay vì ghi số sai.

### Tính năng

- Màn xem trước hiện **số trang của từng worksheet** và tổng số trang của tài
  liệu; cảnh báo khi các sheet sub-batch của cùng tài liệu có số trang khác
  nhau.
- **Chọn tài liệu cần in / xuất PDF** bằng ô tick sau khi kiểm tra (mặc định
  chọn tất cả; có nút Chọn tất cả / Bỏ chọn tất cả).
- **Đổi thứ tự** tài liệu trong SKU (cũng là thứ tự in) và các ô ánh xạ bằng
  nút ↑/↓.

## [1.0.0] - 2026-11-23

Phiên bản ổn định đầu tiên; gồm cả các thay đổi của 0.5.0.

### Tính năng

- Tách **hai script kiểm tra phiên bản**: SKU (nguồn SKU Revision) và tài liệu
  (kiểm tra trước khi in, tải tài liệu mới); dữ liệu và tên cột file export
  riêng cho từng loại. Cấu hình và dữ liệu cũ được chuyển thành loại SKU.
- Nút **Xem các bước / Thu gọn** cho từng script Windchill.
- Mục **Quản lý phiên bản** (ngay dưới Quản trị) với tab **SKU Version** và
  **Document Version**: SKU/tài liệu đã cấu hình với Version, State mới nhất;
  Document Version có cột Status (Available / Yêu cầu cập nhật / Không có dữ
  liệu); tìm kiếm và lọc.
- Chế độ **cập nhật dữ liệu phiên bản**: thủ công một nút, thủ công từng loại,
  tự động khi mở app, tự động hẹn giờ mỗi ngày; nút Nạp file export luôn có.
- Bước script Windchill mới **Đóng cửa sổ** (bước cuối): đóng cửa sổ Windchill
  khi script chạy xong.
- **Định dạng ô ánh xạ** (font, cỡ chữ, đậm/nghiêng/gạch chân, màu chữ, number
  format, căn lề, xuống dòng): đọc từ template cùng thiết lập trang, sửa được
  trong app và áp lên bản sao khi in.
- Định dạng ngày **YYYY/MM/DD** thay cho YYYY-MM-DD (family cũ tự chuyển); định
  dạng ngày ghi vào Excel không còn phụ thuộc dấu phân cách ngày của Windows.

### Thay đổi

- Nhật ký chỉ ghi/hiện tên người dùng, không kèm tên máy.
- Danh sách in không còn thẻ dữ liệu phiên bản (kiểm tra vẫn chạy khi xem trước).

### Sửa lỗi

- Hộp thoại lựa chọn hiện thừa nút Hủy/Xác nhận mặc định.

## [0.5.0] - 2026-11-20

Không phát hành riêng; các thay đổi được phát hành cùng 1.0.0.

### Tính năng

- **Tự động hóa Windchill** trong cửa sổ riêng của app (thay Power Automate):
  đăng nhập SSO một lần, app không lưu mật khẩu.
- Cấu hình script dạng bảng Nhãn – Element – Loại – Giá trị; dán element từ
  DevTools (Copy element / selector / XPath), app tự chuyển thành bộ chọn ổn
  định, bỏ qua id sinh tự động; nút Tìm thử và Chạy thử.
- **Cập nhật dữ liệu phiên bản** bằng script kiểm tra (tải file export
  Excel/CSV) hoặc nạp file thủ công.
- Trước khi in: cảnh báo tài liệu có phiên bản mới; chọn Có để tải tài liệu
  mới và tạo version mới, chọn Không phải xác nhận lần hai.
- File tải về được lưu thẳng vào đích chỉ định (như Save As, không hỏi, không
  ghi đè): file export vào **Thư mục lưu file export** rồi tự nạp; tài liệu mới
  vào thư mục template của tài liệu, tên bắt đầu bằng mã tài liệu.
- Hỗ trợ trang tải qua cửa sổ phụ (popup giữ liên kết với trang gốc, thao tác
  được nút trong popup) và link mở thẳng file ở tên miền khác (MP3, PDF…).
- Script kiểm tra có thể tải nhiều file export (vd tìm kiếm đã lưu cho danh sách
  SKU và danh sách tài liệu); app gộp tất cả. Chạy thử chỉ hỏi biến script dùng.
- Nguồn ánh xạ mới **SKU Revision**: revision có hiệu lực của SKU từ dữ liệu
  Windchill (vd `C.33 (Design)` → `C`); SKU không có bản có hiệu lực thì không
  cho in. Dùng được trong Giá trị tùy chỉnh qua `{SKU Revision}`.
- Tab **Nhật ký** trong Quản trị: ghi mở app, lưu cấu hình, nhập dữ liệu, xem
  trước, in, xuất PDF, hoạt động Windchill và quyết định khi có phiên bản mới
  (kèm người dùng Windows); lọc 24 giờ / 7 ngày / 30 ngày, theo ngày hoặc
  khoảng ngày, theo người dùng.

## [0.4.0] - 2026-11-20

### Tính năng

- **Thiết lập trang in trong cấu hình** cho từng worksheet cần in: vùng in,
  hướng giấy, khổ giấy, Fit theo số trang hoặc tỉ lệ %, ngắt trang thủ công
  trước dòng/cột; có thể áp dụng giống cho các worksheet khác. Thiết lập được
  áp lên bản sao trước khi xem trước/in/xuất PDF, giúp ngắt trang không bị
  nhảy giữa các máy.
- **Đọc thiết lập trang từ file** (template hoặc bản đã chỉnh tay).

## [0.3.0] - 2026-11-20

Không phát hành riêng; các thay đổi được phát hành cùng 0.4.0.

### Tính năng

- **Đổi thư mục template** cho cả SKU: chọn thư mục mới, mọi tài liệu/version
  có file cùng tên được chuyển sang; file không tìm thấy được liệt kê.
- **Ánh xạ theo vùng ô** (vd `A1:D3`): mọi ô trong vùng nhận cùng giá trị;
  công thức điền như kéo fill trong Excel; ô gộp trong vùng chỉ ghi một lần;
  báo lỗi khi các vùng chồng lấn.
- **Giá trị tùy chỉnh** dùng chung (nguồn **Custom**): tạo từ giá trị mặc định
  bằng token `{Tên}` hoặc công thức Excel bất kỳ; có thể lồng nhau.

### Thay đổi

- Đã kiểm chứng in trên máy in vật lý.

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

[1.0.0]: https://github.com/phuckhang2020/DHRAutoPrint/compare/v0.4.0...v1.0.0
[0.5.0]: https://github.com/phuckhang2020/DHRAutoPrint/compare/v0.4.0...v1.0.0
[0.4.0]: https://github.com/phuckhang2020/DHRAutoPrint/compare/v0.2.0...v0.4.0
[0.3.0]: https://github.com/phuckhang2020/DHRAutoPrint/compare/v0.2.0...v0.4.0
[0.2.0]: https://github.com/phuckhang2020/DHRAutoPrint/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/phuckhang2020/DHRAutoPrint/releases/tag/v0.1.0
