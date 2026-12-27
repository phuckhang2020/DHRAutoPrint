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
| `src/main.rs` | Tauri commands: import, settings, `pick_template`/`pick_template_folder`/`template_sheets`, `read_page_setup`, `list_printers`, `preview_plan(batches, target)`, `print_preview(pdf_folder, jobs, merge, printer)` (chỉ số job được tick, lọc bằng `jobs::select_jobs`; `Output = Print | Pdf{folder, merge} | PrintAfterPdf{printer}` — xuất PDF không tiêu bản xem trước, thành công thì đặt `CachedPreview.pdf_exported` để in ngay ra máy in khác bằng `Mode::Print{expected_printer: None}`), `set_language`. Cache bản xem trước một lần dùng. |
| `src/input.rs` | Đọc `.xlsx` (đúng 1 worksheet) / TSV → `Row`; `workbook_sheets()` liệt kê worksheet (bỏ chart sheet). |
| `src/domain.rs` | Nhóm dòng theo batch (giữ thứ tự sub-batch), tính hạn dùng theo `Family`. |
| `src/config.rs` | `Settings → Sku → Document → DocumentVersion { template, sheets, mappings, max_sublots, check_version… }`; `validate_draft`; `Mapping::migrate` chuyển cấu hình cũ khi load. |
| `src/jobs.rs` | `prepare()` tạo `Plan` (danh sách `PrintJob` + `CellWrite`), kiểm tra coverage sub-batch, hash template. |
| `src/excel.rs` + `src/excel.ps1` (+ `src/page_setup.ps1` đọc thiết lập trang) | Sao chép template sang thư mục tạm, gửi JSON cho PowerShell 5.1 điều khiển Excel. `Target = Printer{name} \| Pdf`; `Mode = Validate \| Print \| Pdf{folder, merge}`. Script ghi kèm BOM UTF-8. Gộp PDF: `excel.ps1` xuất `<n>.pdf` vào thư mục tạm, `pdf::merged_files` nhóm theo batch+SKU → `pdf::merge` (lopdf, giữ thứ tự trang) ghi `<batch>_<SKU>.pdf`. |
| `src/automation/` | `locator.rs` biên dịch element dán từ DevTools → CSS/XPath (bỏ id động); `runner.rs` điều khiển cửa sổ WebView2 `windchill` + popup thật `windchill-popup-N` (`NewWindowResponse::Create` + `window_features`, giữ `window.opener`); `with_webview` → `ExecuteScript` + CDP `Input.*`; bước tìm phần tử chạy trên popup mới nhất trước; `DownloadTarget { dir, place }` đặt đích lưu trong `on_download` (đường dẫn phải dùng `\`, WebView2 từ chối đường dẫn lẫn `/`); trang hiển thị thẳng file (không phải HTML) được tải lại bằng `saveSelf()`; chờ đăng nhập SSO tối đa 5 phút; `runtime.js` tìm phần tử trong iframe/shadow DOM. |
| `src/solution.rs` | `SolutionData` (bảng Lượng giảm, S/Kits, Buffer, nước, mã chuyền trong lot, % hao hụt) trong `Settings.solutions`; `calculate`/`water`/`round_batch`; `parse_tables` tìm bảng theo tên cột, `import_file` đọc `.xlsx/.xlsm`. Lệnh `import_solution_tables`, `solution_preview`. |
| `src/versions.rs` | Đọc file export Windchill (xlsx/csv, tự tìm dòng tiêu đề, đoán dấu phân cách), `revision("B.3")="B"`, so sánh revision, `check()` trước khi in. |
| `src/translate.rs` | `detect` (có dấu tiếng Việt → vi), `translate` gọi Google Translate (`translate_a/single?client=gtx`) qua `net::get_text`; lệnh `translate_text`. Chỉ dùng cho tên Loại giá trị tùy chỉnh. |
| `src/net.rs` | `download(url, path, timeout)` / `get_text` qua PowerShell `Invoke-WebRequest` (proxy/credential mặc định Windows, URL qua biến môi trường); dùng cho dịch và cập nhật. |
| `src/update.rs` | Tự cập nhật từ GitHub Releases (`releases/latest`, asset **bắt buộc** tên `DHRAutoPrint-vX.Y.Z-windows-x64.zip` chứa `dhr_auto_print.exe`): `compare_versions`, `parse_release`, `extract_exe`, `replace_exe` (đổi exe đang chạy thành `.old.exe`, chép exe mới), `cleanup` khi khởi động (trả `true` nếu còn `.old.exe` = vừa cập nhật → `AppState.just_updated`). Lệnh `app_version`, `check_update`, `install_update` (mở lại exe rồi `app.exit`), `whats_new(lang)` (`{version, notes, updated}`; `notes` = `release_notes(CHANGELOG, version, english)`, CHANGELOG nhúng bằng `include_str!` nên phải viết mục `## [x.y.z]` trước khi build; mỗi mục viết phần tiếng Việt, dòng `<!-- en -->`, rồi phần tiếng Anh — thiếu phần EN thì hiện VI). JS: `renderVersionBadge`/`checkUpdate`/`installUpdate` ở `#version-badge` chân sidebar; `whatsNewOnStart` hiện `showWhatsNew` khi `updated` hoặc khác `localStorage["dhr.lastVersion"]`; bấm dòng tên app (`whats-new`) để xem lại; `notesHtml` render Markdown tối giản. |
| `src/storage.rs` | SQLite: cấu hình JSON + revision chống ghi đè. `restore` thay cấu hình + dữ liệu phiên bản (revision+1). |
| `src/backup.rs` | File `.dhrbak` (zip: `manifest.json`, `settings.json`, `versions.json`, `templates/<tương đối so với Manifest.root>`); `create`/`read` (migrate + validate)/`restore_templates` (`None` = chỉ kiểm tra trùng)/`rewrite_paths` (template + `export_folder`). Lệnh `export_backup`, `inspect_backup`, `backup_conflicts`, `restore_backup` (tự chép `dhr.sqlite3.before-restore-*`); trang nav `backup` "Sao Lưu & Khôi Phục" ngay dưới Quản lý phiên bản (`backupPage`). Không gồm nhật ký, localStorage. |
| `src/i18n.rs` | `tr!("VI", "EN", args)` cho mọi thông báo backend; `set_english`. |
| `web/app.js`, `web/i18n.js`, `web/index.html` | UI thuần JS (render bằng template string, luôn `e()`/`escapeHtml`), chuỗi giao diện qua `t(key)`; từ điển `[vi, en]` trong `i18n.js`. Hướng dẫn chỉ hiện qua `infoButton(keys)`/`infoText(text, copy)` (popover `#info-pop`), không viết đoạn `help` tĩnh; danh sách cuộn `.scroll-list[data-rows=N]` + `fitLists()`; tab Dung dịch/Windchill dùng `sectionLayout` (`state.solSection`/`windchillSection`). |

## Mô hình dữ liệu ánh xạ (22 nguồn)

`text`, `number` (giá trị cố định ở `argument`), `batch`, `sub_batch` (Sub
Batch Number đầy đủ), `sub_batch_text` (hậu tố sau `<batch>-`), `mixing_batch`
(Mixing Lot), `batch_quantity`, `sub_batch_quantity`, `sub_batch_count` (số dòng
sub-batch của batch), `min_sub_batch_quantity`/`max_sub_batch_quantity` (Sub Batch Quantity
nhỏ nhất/lớn nhất trong batch, cấp batch, không cần `sublot_index`), `issue_date`,
`manufacturing_date` (Planned Date), `expiry_date`, `formula` (bắt đầu `=`),
`custom` (`argument` = tên trong `Settings.custom_values`), `sku_revision`
(revision Released của SKU từ dữ liệu phiên bản; `prepare(..., versions)`, thiếu → lỗi),
`line` (chuyền từ ký tự trong số lot), `solution_quantity`, `water_quantity`
(`argument` = tên dung dịch trong bảng Buffer; T = Batch quantity; thiếu dữ liệu → lỗi),
`alu_label`/`carton_label` (token `{Alu Label}`/`{Carton Label}`; `Sku.packing: Packing
{ kits_per_bag K, bags_per_carton P, alu_buffer, carton_buffer }`, buffer trống = 1:
Alu = ROUNDUP(BQ/K×buffer), Carton = ROUNDUP(BQ/(K×P)×buffer)×2 (`CARTON_LABELS_PER_CARTON`); thiếu K (cả hai)/P (Carton) → lỗi; JS `packingField`).
Token dung dịch `{Solution X}`/`{Water X}`: `config::token_source` ↔ `tokenSource` trong `app.js`.
`jobs::SourceContext` gom ngữ cảnh cho `source_value` và giá trị tùy chỉnh.
`Mapping.cell` nhận ô `A1` hoặc vùng `A1:D3` (`parse_target`, tối đa
`MAX_RANGE_CELLS`, không chồng lấn); `excel.ps1` ghi từng ô của vùng, công thức
fill qua `FormulaR1C1` của ô đầu. Giá trị tùy chỉnh: token `{Tên}`
(`TOKEN_SOURCES` trong `config.rs` ↔ `tokenSources` trong `app.js`); bắt đầu
`=` → `jobs.rs` thay token bằng literal Excel (`DATE(y,m,d)`, chuỗi `"..."`),
ngược lại là text ghép. Custom dùng sub-batch cần `sublot_index`
(`Settings::needs_sublot` ↔ `needsSublot`).

Thiết lập trang: `PrintSheet.page: Option<PageSetup>` (`config.rs`, `serde(default)`)
→ `PrintJob.pages` → `Set-PageSetup` trong `excel.ps1` áp lên bản sao sau khi
ghi ô (Fit 1 trang ngang + ngắt dòng thủ công đã kiểm chứng Excel giữ ngắt).
Sau đó `Set-PageNumbers` đếm trang từng sheet bằng `Get-PageCount`
(`Pages.Count` đọc lặp tới khi 2 lần liên tiếp bằng nhau — Excel phân trang bất đồng bộ, từng đếm dư "32 of 34";
không ổn định/≤ 0 thì Activate + `GET.DOCUMENT(50)`; vẫn ≤ 0 → không đổi header), gán `FirstPageNumber` cộng dồn và thay `&N` bằng tổng số trang
(chỉ trên bản sao; text gốc lưu ở `$script:pageNumbers`, `Confirm-PageNumbers` đếm lại ngay trước in/PDF, khác thì đánh số lại + cảnh báo) → số trang liên tục cả tài liệu dù Excel/máy in tách lệnh;
kết quả `pages` → `Preview.pages` + `page_warnings` (`jobs::page_count_warnings`:
sheet sub-batch lệch số trang). In và PDF đều chọn nhóm sheet (`Select-JobSheets`)
rồi in/xuất một lần cho mỗi tài liệu.
In 2 mặt: `DocumentVersion.duplex` (`"" | simplex | long | short`, `DUPLEX_MODES`) →
`PrintJob.duplex`. Có giá trị thì `excel::strip_printer_settings` bỏ `xl/printerSettings/*`
(DEVMODE riêng của driver mà template lưu) khỏi bản sao; khi đích là máy in, `excel.ps1`
(`DhrDuplex` qua `Add-Type`, winspool) kiểm tra `DC_DUPLEX` (không hỗ trợ → lỗi ở cả
Validate), `Set-JobDuplex` đặt DEVMODE theo người dùng (`PRINTER_INFO_9`) trước khi mở
bản sao ở cả bước chuẩn bị lẫn in, chọn lại `ActivePrinter` qua `Set-ExcelPrinter` (mở workbook trắng tạm nếu chưa có workbook — không thì 0x800A03EC), `Restore-Duplex` khôi phục
trong `finally`. Chưa thử trên máy in 2 mặt thật.
`page_setup.ps1` chỉ lấy ngắt thủ công (`xlPageBreakManual`) và không đọc khổ
giấy (Excel trả khổ mặc định của máy in). JS: `parsePageSetup`/`pageSummary`.
**Số trang khai báo (v1.5.0):** `PrintSheet.page_count` (đọc bằng `count_template_pages`:
`page_setup.ps1` nhận `count_pages`, áp thiết lập trang rồi xuất PDF từng sheet, `pdf::page_count` đếm;
`overflow` = có ngắt cột tự động, UI đề nghị Fit 1 trang ngang) → `PrintJob.page_counts`. Tài liệu nhiều
sheet đã khai báo đủ: đánh số theo số khai báo, KHÔNG dùng `Pages.Count`; bước Validate xuất PDF cả nhóm
(`Export-PageCheck`, xuất từng sheet khi tổng lệch) và `excel.rs::page_check` → `ExcelResult.blocked`
(`print_preview_run` từ chối). Một sheet: `&N` để Excel tự điền. Chưa khai báo: cách đếm cũ ở trên + cảnh báo.
Đổi template/thiết lập trang phải xóa `page_count` (`clearPageCounts`). `src/page_apply.ps1` (`Set-PageSetup`)
được `run_script` ghép vào đầu cả hai script.

Phạm vi in: `domain::BatchScope { batch, documents: [{ number, issue_date }], blank_mixing }` truyền vào
`check_versions`/`preview_plan`/`reprint_check`; `prepare` bỏ qua tài liệu ngoài phạm vi trước khi đọc template.
Preset: `Sku.print_sets: [PrintSet { name, documents, require_mixing }]`, trang nav `presets` (`presetsPage`, `presetDialog`);
UI "Mixing Lot Require" = nghịch đảo `blank_mixing`. Lịch sử in: bảng `print_runs` (`storage::add_print_run/print_history/first_printed`),
chỉ ghi lệnh in thật; tài liệu đã từng in → bắt buộc `reason`.

Nhiều sub/sheet: `PrintSheet.sublot_index` (đầu) + `sublot_last` (cuối, `None` = 1 sub), `sublots()` ↔ `sublotRange`/`parseSublots`
trong `app.js`; sheet in khi sub đầu < số sub Input (số sub luôn theo Input, liền mạch từ 1, không có chọn từng sub).
Khoảng sub do người dùng nhập tay, không thêm tự nhận diện trừ khi được yêu cầu.

Định dạng ô: `Mapping.format: Option<CellFormat>` → `CellWrite.style` →
`Set-CellStyle` trong `excel.ps1` (áp theo từng MergeArea; vùng cắt ngang ô gộp
làm Excel đặt font sai; bỏ `number_format` với ô `date`). `page_setup.ps1` nhận
`cells` và trả `formats` (`Get-CellFormat`). JS: `formatFields`/`parseFormat`/
`formatSummary`. Định dạng ngày Family: `input_format` (đọc Planned Date: `dd/mm/yyyy | mm/dd/yyyy | yyyy/mm/dd`),
`date_format` (ghi ra, tự do), `expiry_format` (trống = `date_format`); `src/date_format.rs`: `validate`/`render`/`to_excel` (tên tháng/thứ luôn tiếng Anh). `issue_date` đặt `CellWrite.keep_format` → `excel.ps1` giữ NumberFormat của ô template (trừ General/`@`); `number_format` của ánh xạ issue_date được ưu tiên.
Ba nguồn `sub_batch`/`sub_batch_text`/`sub_batch_quantity` cần `sublot_index` (lưu từ 0, UI hiển thị từ 1); sub-batch
không tồn tại → cả ba nguồn (kể cả qua custom) ghi `N/A`. `default_value` chỉ còn để đọc cấu hình cũ.

Windchill: `Settings.automation { sku_check (alias cũ `check`), doc_check, download: Script { url, repeat, steps: Step { label, element, action, value, timeout }, columns: Option<ExportColumns> }, update: UpdatePolicy { mode, times }, export_folder, download_mode ("" | auto | manual) }`; `automation.columns` cũ chỉ đọc, `Settings::migrate` chép vào hai script kiểm tra. `VersionKind = sku | document`: dữ liệu ở bảng SQLite `doc_versions(kind)` + `version_sources(kind)` (bản cũ `version_meta` được chuyển thành `sku` trong `storage::init`). SKU data → nguồn `sku_revision`; document data → `versions::check`, tải tài liệu, `versions::overview` (tab Document Version, status available/update/missing). Lệnh: `update_versions(kind)`, `import_versions_file(kind)`, `version_status` (`{sku, document}`), `version_table(kind)`, `check_versions`, `plan_downloads(documents)` (tên `versions::download_name` = `<mã>_<revision>.xlsx`, thư mục mọi SKU dùng tài liệu = thư mục template version hiện hành, cờ `exists`), `download_documents(documents, overwrite)` (một `runner::run`, mỗi tài liệu một lượt, `runner::run` trả file theo lượt; `versions::place_copies` chép vào từng thư mục SKU), `automation_*`, `compile_locator`. Trang `versions` (nav "Quản lý phiên bản", `versionsPage()`, `state.versionTab`) chứa 2 bảng. Bước `close` chỉ được là bước cuối; `runner::run` đóng mọi cửa sổ automation sau khi tất cả lượt thành công. Chế độ cập nhật `manual_all | manual_each | auto_startup | auto_schedule` chạy phía JS (`autoUpdateTick` mỗi 30 giây, theo cấu hình đã lưu). Biến script: `config::SCRIPT_VARIABLES` (có `{Số Tài liệu}` = mã tài liệu). Frontend: `versionGate(staleOk, accepted)` chạy trước `preview_plan`: một hộp thoại tick sẵn các tài liệu lệch → `downloadDocuments()` (cảnh báo file trùng; Tự động = `applyDownloaded` tạo version mới làm hiện hành + `saveSettings()` rồi kiểm tra lại) — ghi quyết định qua `log_event`; `choice(title, text, options, withCancel, checks)` là hộp thoại nút tùy chỉnh (có `checks` thì trả `{action, checked}`). Cột `.admin-layout` cuộn riêng, `fitLayout()` đặt `--layout-top/--layout-extra` và chiều cao `.table-scroll` (bảng Quản lý phiên bản, `th` sticky); danh sách SKU/tài liệu `.scroll-list[data-fit]` chia đều cột trái, `fitLists()` cắt ở mục trọn vẹn cuối cùng. Giá trị tùy chỉnh: `Settings.custom_categories: [{ id, vi, en }]`, `CustomValue.category` (id; `validate_custom_values` kiểm tra tồn tại); JS `categories()`, `categoryName()`, `categoryDialog()`, bộ lọc `cat:<id>`. Nhật ký: bảng `activity_log`; các lệnh có tác dụng phụ là wrapper `X` gọi `X_run` rồi `log_result`; `query_log(from, to, user)`. Đã thử end-to-end trên trang giả lập cục bộ (iframe, id ExtJS, Enter, tải CSV, đổi kích thước cửa sổ); chưa thử trên Windchill thật.

## Quy ước bắt buộc

- Mọi chuỗi hiển thị mới phải có cả VI và EN: frontend thêm khoá vào
  `web/i18n.js`, backend dùng `tr!`, PowerShell dùng `T 'vi' 'en'`.
- URL Windchill và tên/màn hình nội bộ chỉ nằm trong cấu hình người dùng; không đưa vào README, test, commit.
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
   Tên zip phải đúng mẫu trên: tính năng tự cập nhật trong app tìm asset theo tên này.

## Việc còn mở

- v1.0.0 (2026-11-23) đã được người dùng thử OK trên máy công ty, gồm Windchill
  thật (hai script kiểm tra SKU/tài liệu, Quản lý phiên bản, định dạng ô).
- v1.5.0 (phát hành 2026-12-27, người dùng đã thử giao diện OK): số trang khai báo đã kiểm chứng bằng
  Xuất PDF lặp lại; chưa thử in giấy. `PrintOut` vẫn phân trang lại lúc in; nếu còn lệch trên giấy
  thì cân nhắc in từ PDF.
- Còn ít được thử: chế độ cập nhật tự động hẹn giờ và tự động khi mở app.
