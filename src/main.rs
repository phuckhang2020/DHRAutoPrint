#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dhr_auto_print::automation::runner::{self, Vars};
use dhr_auto_print::config::{ExportColumns, Script, VersionKind};
use dhr_auto_print::tr;
use dhr_auto_print::{domain, excel, i18n, input, jobs, solution, storage, versions};
use serde::Serialize;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use tauri::Manager;

#[derive(Default)]
struct AppState {
    busy: AtomicBool,
    preview: Mutex<Option<CachedPreview>>,
    automation: runner::Control,
}

struct CachedPreview {
    plan: jobs::Plan,
    target: excel::Target,
    printer: String,
    printer_supported: bool,
}

struct Operation<'a>(&'a AtomicBool);

impl Drop for Operation<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn operation(state: &AppState) -> Result<Operation<'_>, String> {
    state
        .busy
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .map_err(|_| {
            tr!(
                "Ứng dụng đang xử lý một tác vụ khác",
                "The app is busy with another task"
            )
            .to_string()
        })?;
    Ok(Operation(&state.busy))
}

fn invalidate(state: &AppState) -> Result<(), String> {
    *state.preview.lock().map_err(|_| {
        tr!(
            "Không truy cập được bản xem trước",
            "Cannot access the preview"
        )
    })? = None;
    Ok(())
}

fn import_excel_run(
    state: tauri::State<'_, AppState>,
) -> Result<Option<Vec<domain::Batch>>, String> {
    let path = rfd::FileDialog::new()
        .add_filter("Excel", &["xlsx"])
        .pick_file();
    if path.is_some() {
        invalidate(&state)?;
    }
    path.map(|path| input::from_excel(&path).and_then(domain::group_rows))
        .transpose()
}

fn import_paste_run(
    state: tauri::State<'_, AppState>,
    text: String,
) -> Result<Vec<domain::Batch>, String> {
    invalidate(&state)?;
    input::from_tsv(&text).and_then(domain::group_rows)
}

fn database(app: &tauri::AppHandle) -> Result<rusqlite::Connection, String> {
    let path = app.path().app_data_dir().map_err(|e| {
        tr!(
            "Không xác định được thư mục dữ liệu: {e}",
            "Cannot determine the data folder: {e}"
        )
    })?;
    storage::open(&path.join("dhr.sqlite3"))
}

#[tauri::command]
fn set_language(lang: String) {
    i18n::set_english(lang == "en");
}

#[tauri::command]
fn load_settings(app: tauri::AppHandle) -> Result<storage::SavedSettings, String> {
    storage::load(&database(&app)?)
}

fn save_settings_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    value: storage::SavedSettings,
) -> Result<storage::SavedSettings, String> {
    let _operation = operation(&state)?;
    let saved = storage::save(&mut database(&app)?, &value)?;
    invalidate(&state)?;
    Ok(saved)
}

#[derive(Serialize)]
struct PickedTemplate {
    path: String,
    sheets: Vec<String>,
}

#[tauri::command(async)]
fn pick_template() -> Result<Option<PickedTemplate>, String> {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Excel", &["xlsx"])
        .pick_file()
    else {
        return Ok(None);
    };
    let sheets = input::workbook_sheets(&path)?;
    Ok(Some(PickedTemplate {
        path: path.to_string_lossy().into_owned(),
        sheets,
    }))
}

#[derive(Serialize)]
struct PickedFolder {
    path: String,
    files: Vec<String>,
}

/// Chọn thư mục template mới; trả danh sách file .xlsx (không đệ quy, bỏ file tạm `~$`).
#[tauri::command(async)]
fn pick_template_folder() -> Result<Option<PickedFolder>, String> {
    let Some(path) = rfd::FileDialog::new().pick_folder() else {
        return Ok(None);
    };
    let entries = std::fs::read_dir(&path).map_err(|e| {
        tr!(
            "Không đọc được thư mục {}: {e}",
            "Could not read folder {}: {e}",
            path.display()
        )
    })?;
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_xlsx = std::path::Path::new(&name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("xlsx"));
        if is_xlsx && !name.starts_with("~$") && entry.path().is_file() {
            files.push(name);
        }
    }
    Ok(Some(PickedFolder {
        path: path.to_string_lossy().into_owned(),
        files,
    }))
}

#[tauri::command(async)]
fn template_sheets(path: String) -> Result<Vec<String>, String> {
    input::workbook_sheets(std::path::Path::new(&path))
}

/// Đọc thiết lập trang từ template (path) hoặc từ file người dùng chọn (path = None).
#[tauri::command(async)]
fn read_page_setup(
    state: tauri::State<'_, AppState>,
    path: Option<String>,
    sheets: Vec<String>,
    cells: Option<Vec<excel::CellRef>>,
) -> Result<Option<excel::PageSetupResult>, String> {
    let path = match path.filter(|p| !p.trim().is_empty()) {
        Some(path) => std::path::PathBuf::from(path),
        None => match rfd::FileDialog::new()
            .add_filter("Excel", &["xlsx"])
            .pick_file()
        {
            Some(path) => path,
            None => return Ok(None),
        },
    };
    let _operation = operation(&state)?;
    excel::read_page_setup(&path, &sheets, &cells.unwrap_or_default()).map(Some)
}

#[tauri::command(async)]
fn list_printers() -> Result<Vec<excel::Printer>, String> {
    excel::list_printers()
}

#[tauri::command(async)]
fn pick_pdf_folder() -> Option<String> {
    rfd::FileDialog::new()
        .pick_folder()
        .map(|p| p.to_string_lossy().into_owned())
}

#[derive(Serialize)]
struct Preview {
    plan: jobs::Plan,
    target: excel::Target,
    printer: String,
    printer_supported: bool,
    printer_warning: String,
    /// Số trang từng worksheet (Excel đếm với máy in của lần xem trước).
    pages: Vec<jobs::SheetPages>,
    /// Cảnh báo về số trang (không đếm được, sheet sub-batch lệch số trang).
    page_warnings: Vec<String>,
}

fn preview_plan_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    batches: Vec<domain::Batch>,
    target: excel::Target,
) -> Result<Preview, String> {
    let _operation = operation(&state)?;
    invalidate(&state)?;
    let saved = storage::load(&database(&app)?)?;
    let (versions, _) = storage::load_versions(&database(&app)?, VersionKind::Sku)?;
    let plan = jobs::prepare_today(&saved.settings, saved.revision, &batches, &versions)?;
    let result = excel::execute(&plan, &target, excel::Mode::Validate)?;
    if !result.ok {
        return Err(format!("{}: {}", result.current, result.error));
    }
    let printer = result.printer;
    let printer_supported = result.printer_supported;
    let printer_warning = result.printer_warning;
    let mut page_warnings = result.warnings;
    page_warnings.extend(jobs::page_count_warnings(
        &saved.settings,
        &plan,
        &result.pages,
    ));
    let pages = result.pages;
    *state.preview.lock().map_err(|_| {
        tr!(
            "Không lưu được bản xem trước",
            "Could not store the preview"
        )
    })? = Some(CachedPreview {
        plan: plan.clone(),
        target: target.clone(),
        printer: printer.clone(),
        printer_supported,
    });
    Ok(Preview {
        plan,
        target,
        printer,
        printer_supported,
        printer_warning,
        pages,
        page_warnings,
    })
}

fn print_preview_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    pdf_folder: Option<String>,
    selected: &[usize],
) -> Result<excel::ExcelResult, String> {
    let _operation = operation(&state)?;
    let preview = state
        .preview
        .lock()
        .map_err(|_| tr!("Không đọc được bản xem trước", "Could not read the preview"))?
        .take()
        .ok_or(tr!(
            "Chưa có bản xem trước hợp lệ; hãy kiểm tra lại trước khi in",
            "No valid preview; check again before printing"
        ))?;
    let mode = match (&preview.target, pdf_folder.as_deref()) {
        (excel::Target::Pdf, Some(folder)) if !folder.trim().is_empty() => {
            excel::Mode::Pdf { folder }
        }
        (excel::Target::Pdf, _) => {
            return Err(tr!(
                "Chưa chọn thư mục xuất PDF",
                "No PDF export folder selected"
            ));
        }
        (excel::Target::Printer { .. }, _) => {
            if !preview.printer_supported {
                return Err(tr!(
                    "Máy in ảo cần hộp thoại không được hỗ trợ; chọn máy in vật lý hoặc Xuất PDF (kiểm thử) rồi kiểm tra lại.",
                    "Virtual printers that need a dialog are not supported; choose a physical printer or Export PDF (test), then check again."
                ));
            }
            excel::Mode::Print {
                expected_printer: &preview.printer,
            }
        }
    };
    if storage::load(&database(&app)?)?.revision != preview.plan.revision {
        return Err(tr!(
            "Cấu hình đã thay đổi. Hãy xem trước lại.",
            "The configuration changed. Preview again."
        ));
    }
    if chrono::Local::now().date_naive().to_string() != preview.plan.created_on {
        return Err(tr!(
            "Ngày in đã thay đổi. Hãy xem trước lại.",
            "The print date changed. Preview again."
        ));
    }
    let plan = jobs::select_jobs(&preview.plan, selected)?;
    excel::execute(&plan, &preview.target, mode)
}

// ---------------------------------------------------------------- Windchill

fn now_text() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

fn today_text() -> String {
    chrono::Local::now().date_naive().to_string()
}

fn temp_dir(prefix: &str) -> Result<tempfile::TempDir, String> {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .map_err(|e| {
            tr!(
                "Không tạo được thư mục tạm: {e}",
                "Could not create a temporary folder: {e}"
            )
        })
}

fn vars(pairs: &[(&str, &str)]) -> Vars {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

/// Các lượt chạy của script kiểm tra theo kiểu lặp.
fn check_rounds(script: &Script, settings: &dhr_auto_print::config::Settings) -> Vec<Vars> {
    let today = today_text();
    match script.repeat.as_str() {
        "sku" => settings
            .skus
            .iter()
            .map(|sku| vars(&[("SKU", &sku.code), ("Today", &today)]))
            .collect(),
        "document" => {
            let mut seen = std::collections::BTreeSet::new();
            let mut rounds = Vec::new();
            for sku in &settings.skus {
                for doc in &sku.documents {
                    if seen.insert(doc.number.clone()) {
                        rounds.push(vars(&[
                            ("SKU", &sku.code),
                            ("Document Number", &doc.number),
                            ("Version", &doc.active_version),
                            ("Today", &today),
                        ]));
                    }
                }
            }
            rounds
        }
        _ => vec![vars(&[("Today", &today)])],
    }
}

/// Đọc các file export, gộp dòng (bỏ trùng).
fn parse_exports(
    files: &[std::path::PathBuf],
    columns: &ExportColumns,
) -> Result<Vec<versions::DocVersion>, String> {
    if files.is_empty() {
        return Err(tr!(
            "Script không tải về file nào",
            "The script did not download any file"
        ));
    }
    let mut rows = Vec::new();
    for file in files {
        for row in versions::read_export(file, columns)? {
            if !rows.contains(&row) {
                rows.push(row);
            }
        }
    }
    if rows.is_empty() {
        return Err(tr!(
            "File export không có dòng dữ liệu nào",
            "The export file has no data rows"
        ));
    }
    Ok(rows)
}

#[derive(Serialize)]
struct UpdateResult {
    kind: VersionKind,
    status: storage::VersionStatus,
    /// File export đã tải (giữ lại trong thư mục lưu).
    files: Vec<String>,
    folder: String,
}

/// Thư mục lưu file export: theo cấu hình, mặc định `exports` trong dữ liệu app.
fn export_folder(
    app: &tauri::AppHandle,
    settings: &dhr_auto_print::config::Settings,
) -> Result<std::path::PathBuf, String> {
    let configured = settings.automation.export_folder.trim();
    if !configured.is_empty() {
        return Ok(std::path::PathBuf::from(configured));
    }
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("exports"))
        .map_err(|e| {
            tr!(
                "Không xác định được thư mục dữ liệu: {e}",
                "Cannot determine the data folder: {e}"
            )
        })
}

#[tauri::command]
fn compile_locator(
    element: String,
) -> Result<dhr_auto_print::automation::locator::Locator, String> {
    dhr_auto_print::automation::locator::compile(&element)
}

#[tauri::command(async)]
fn automation_open(app: tauri::AppHandle, url: String) -> Result<(), String> {
    let window = runner::ensure_window(&app, Some(&url))?;
    let _ = window.set_focus();
    Ok(())
}

#[tauri::command]
fn automation_progress(state: tauri::State<'_, AppState>) -> runner::Progress {
    state
        .automation
        .progress
        .lock()
        .map(|p| p.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn automation_stop(state: tauri::State<'_, AppState>) {
    state.automation.cancel.store(true, Ordering::Relaxed);
}

#[tauri::command(async)]
fn automation_highlight(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    url: String,
    element: String,
) -> Result<u64, String> {
    let _operation = operation(&state)?;
    let _run = state.automation.start("highlight");
    runner::highlight(&app, &url, &element, &state.automation)
}

#[derive(Serialize)]
struct TestResult {
    files: Vec<String>,
    rows: usize,
}

/// Chạy thử script đang soạn (chưa lưu) với biến mẫu; file tải về bị xóa sau đó.
fn automation_test_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    kind: String,
    script: Script,
    columns: ExportColumns,
    sample: Vars,
) -> Result<TestResult, String> {
    let _operation = operation(&state)?;
    let _run = state.automation.start(&kind);
    let dir = temp_dir("dhr-test-")?;
    let mut sample = sample;
    sample.entry("Today".into()).or_insert_with(today_text);
    let files = runner::run(
        &app,
        &script,
        &[sample],
        runner::DownloadTarget::folder(dir.path()),
        &state.automation,
    )?;
    let rows = if kind.ends_with("_check") {
        parse_exports(&files, &columns)?.len()
    } else {
        0
    };
    Ok(TestResult {
        files: files
            .iter()
            .map(|f| {
                f.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect(),
        rows,
    })
}

fn update_versions_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    kind: VersionKind,
) -> Result<UpdateResult, String> {
    let _operation = operation(&state)?;
    let settings = storage::load(&database(&app)?)?.settings;
    let script = settings.automation.check_script(kind);
    if !script.is_configured() {
        return Err(tr!(
            "Chưa cấu hình script kiểm tra {} (Quản trị → Windchill)",
            "The {} check script is not configured (Settings → Windchill)",
            kind.label()
        ));
    }
    let _run = state.automation.start(&format!("check_{}", kind.as_str()));
    let folder = export_folder(&app, &settings)?;
    let files = runner::run(
        &app,
        script,
        &check_rounds(script, &settings),
        runner::DownloadTarget::folder(&folder),
        &state.automation,
    )?;
    let rows = parse_exports(&files, &script.export_columns())?;
    storage::save_versions(&mut database(&app)?, kind, &rows, &now_text(), "auto")?;
    Ok(UpdateResult {
        kind,
        status: storage::load_versions(&database(&app)?, kind)?.1,
        files: files
            .iter()
            .map(|f| f.to_string_lossy().into_owned())
            .collect(),
        folder: folder.to_string_lossy().into_owned(),
    })
}

fn import_versions_file_run(
    app: tauri::AppHandle,
    kind: VersionKind,
) -> Result<Option<storage::VersionStatus>, String> {
    let Some(path) = rfd::FileDialog::new()
        .set_title(tr!(
            "Chọn file export {}",
            "Choose the {} export file",
            kind.label()
        ))
        .add_filter("Excel / CSV", &["xlsx", "xls", "xlsm", "csv", "txt"])
        .pick_file()
    else {
        return Ok(None);
    };
    let settings = storage::load(&database(&app)?)?.settings;
    let columns = settings.automation.check_script(kind).export_columns();
    let rows = parse_exports(&[path], &columns)?;
    storage::save_versions(&mut database(&app)?, kind, &rows, &now_text(), "file")?;
    Ok(Some(storage::load_versions(&database(&app)?, kind)?.1))
}

#[derive(Serialize)]
struct VersionStatuses {
    sku: storage::VersionStatus,
    document: storage::VersionStatus,
}

#[tauri::command(async)]
fn version_status(app: tauri::AppHandle) -> Result<VersionStatuses, String> {
    let db = database(&app)?;
    Ok(VersionStatuses {
        sku: storage::load_versions(&db, VersionKind::Sku)?.1,
        document: storage::load_versions(&db, VersionKind::Document)?.1,
    })
}

/// Bảng phiên bản cho tab SKU Version / Document Version.
#[tauri::command(async)]
fn version_table(
    app: tauri::AppHandle,
    kind: VersionKind,
) -> Result<Vec<versions::VersionRow>, String> {
    let db = database(&app)?;
    let settings = storage::load(&db)?.settings;
    let (rows, _) = storage::load_versions(&db, kind)?;
    Ok(versions::overview(&settings, kind, &rows))
}

#[tauri::command(async)]
fn check_versions(
    app: tauri::AppHandle,
    batches: Vec<domain::Batch>,
) -> Result<versions::VersionCheck, String> {
    let db = database(&app)?;
    let settings = storage::load(&db)?.settings;
    let (rows, status) = storage::load_versions(&db, VersionKind::Document)?;
    Ok(versions::check(
        &settings,
        &batches,
        &rows,
        status.fetched_at.as_deref(),
        &today_text(),
    ))
}

#[derive(Serialize)]
struct DownloadedDocument {
    path: String,
    sheets: Vec<String>,
    revision: String,
    version: String,
}

/// Tải tài liệu mới bằng script tải và lưu vào thư mục template của version hiện hành
/// (không ghi đè file có sẵn).
fn download_document_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    sku: String,
    document: String,
) -> Result<DownloadedDocument, String> {
    let _operation = operation(&state)?;
    let db = database(&app)?;
    let settings = storage::load(&db)?.settings;
    let script = &settings.automation.download;
    if !script.is_configured() {
        return Err(tr!(
            "Chưa cấu hình script tải tài liệu (Quản trị → Windchill)",
            "The document download script is not configured (Settings → Windchill)"
        ));
    }
    let doc = settings
        .skus
        .iter()
        .find(|s| s.code == sku)
        .and_then(|s| s.documents.iter().find(|d| d.number == document))
        .ok_or_else(|| {
            tr!(
                "Không tìm thấy tài liệu {document}",
                "Document {document} not found"
            )
        })?;
    let folder = doc
        .versions
        .iter()
        .find(|v| v.version == doc.active_version)
        .and_then(|v| {
            std::path::Path::new(&v.template)
                .parent()
                .map(|p| p.to_path_buf())
        })
        .filter(|p| p.is_dir())
        .ok_or_else(|| {
            tr!(
                "{document}: không xác định được thư mục template của version hiện hành",
                "{document}: cannot determine the template folder of the active version"
            )
        })?;
    let (rows, _) = storage::load_versions(&db, VersionKind::Document)?;
    let states = settings.automation.doc_check.export_columns().states;
    let latest = versions::latest(&rows, &document, &states)
        .cloned()
        .ok_or_else(|| {
            tr!(
                "{document}: không có trong dữ liệu phiên bản",
                "{document}: not in the version data"
            )
        })?;
    let _run = state.automation.start("download");
    // Lưu thẳng vào thư mục template của tài liệu (như Save As), đặt tên theo mã tài liệu,
    // không ghi đè file có sẵn.
    let (number, revision) = (document.clone(), latest.revision.clone());
    let target = runner::DownloadTarget {
        dir: folder.clone(),
        place: Some(Box::new(move |dir, name| {
            let wanted = dir.join(versions::document_file_name(name, &number, &revision));
            if !wanted.exists() {
                return wanted;
            }
            let stem = wanted
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let ext = wanted
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default();
            runner::unique_path(dir.join(format!("{stem}_{revision}{ext}")))
        })),
    };
    let round = vars(&[
        ("SKU", &sku),
        ("Document Number", &document),
        ("Version", &latest.version),
        ("Revision", &latest.revision),
        ("Today", &today_text()),
    ]);
    let files = runner::run(&app, script, &[round], target, &state.automation)?;
    let destination = files.first().cloned().ok_or_else(|| {
        tr!(
            "Script không tải về file nào",
            "The script did not download any file"
        )
    })?;
    if !destination
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
    {
        let _ = std::fs::remove_file(&destination);
        return Err(tr!(
            "File tải về {} không phải .xlsx nên đã bị xóa; hãy kiểm tra script tải tài liệu",
            "The downloaded file {} is not .xlsx and was deleted; check the download script",
            destination
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
        ));
    }
    let sheets = input::workbook_sheets(&destination)?;
    Ok(DownloadedDocument {
        path: destination.to_string_lossy().into_owned(),
        sheets,
        revision: latest.revision,
        version: latest.version,
    })
}

// ---------------------------------------------------------------- Nhật ký hoạt động

/// Người dùng Windows hiện tại để ghi nhật ký.
fn current_user() -> String {
    std::env::var("USERNAME")
        .ok()
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| "?".into())
}

/// Ghi một dòng nhật ký; lỗi ghi nhật ký không làm hỏng thao tác chính.
fn log(app: &tauri::AppHandle, action: &str, detail: impl Into<String>, ok: bool) {
    let entry = storage::LogEntry {
        at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        user: current_user(),
        action: action.into(),
        detail: detail.into(),
        ok,
    };
    if let Err(error) = database(app).and_then(|db| storage::log_activity(&db, &entry)) {
        eprintln!("{error}");
    }
}

/// Ghi kết quả của một lệnh: thành công thì ghi `detail`, lỗi thì ghi thông báo lỗi.
fn log_result<T>(
    app: &tauri::AppHandle,
    action: &str,
    result: &Result<T, String>,
    detail: impl FnOnce(&T) -> Option<String>,
) {
    match result {
        Ok(value) => {
            if let Some(detail) = detail(value) {
                log(app, action, detail, true);
            }
        }
        Err(error) => log(app, action, error.clone(), false),
    }
}

#[tauri::command]
fn import_excel(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<Option<Vec<domain::Batch>>, String> {
    let result = import_excel_run(state);
    log_result(&app, "import_file", &result, |batches| {
        batches.as_ref().map(|b| batch_summary(b))
    });
    result
}

#[tauri::command]
fn import_paste(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    text: String,
) -> Result<Vec<domain::Batch>, String> {
    let result = import_paste_run(state, text);
    log_result(&app, "import_paste", &result, |b| Some(batch_summary(b)));
    result
}

fn batch_summary(batches: &[domain::Batch]) -> String {
    let names: Vec<_> = batches
        .iter()
        .map(|b| format!("{} ({})", b.number, b.sku))
        .collect();
    format!("{} batch: {}", batches.len(), names.join(", "))
}

#[tauri::command]
fn save_settings(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    value: storage::SavedSettings,
) -> Result<storage::SavedSettings, String> {
    let result = save_settings_run(app.clone(), state, value);
    log_result(&app, "save_settings", &result, |saved| {
        Some(format!("revision {}", saved.revision))
    });
    result
}

fn jobs_summary(plan: &jobs::Plan) -> String {
    plan.jobs
        .iter()
        .map(|j| format!("{} · {} {}", j.batch, j.document, j.version))
        .collect::<Vec<_>>()
        .join("; ")
}

#[tauri::command(async)]
fn preview_plan(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    batches: Vec<domain::Batch>,
    target: excel::Target,
) -> Result<Preview, String> {
    let result = preview_plan_run(app.clone(), state, batches, target);
    log_result(&app, "preview", &result, |preview| {
        Some(format!(
            "{} → {}",
            jobs_summary(&preview.plan),
            preview.printer
        ))
    });
    result
}

#[tauri::command(async)]
fn print_preview(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    pdf_folder: Option<String>,
    jobs: Vec<usize>,
) -> Result<excel::ExcelResult, String> {
    let action = if pdf_folder.is_some() {
        "export_pdf"
    } else {
        "print"
    };
    let folder = pdf_folder.clone().unwrap_or_default();
    let result = print_preview_run(app.clone(), state, pdf_folder, &jobs);
    match &result {
        Ok(r) => {
            let mut detail = if action == "print" {
                format!("{} · {}", r.printer, r.sent.join("; "))
            } else {
                format!("{folder} · {}", r.sent.join("; "))
            };
            if !r.ok {
                detail = format!("{detail} · {} {}", r.current, r.error);
            }
            log(&app, action, detail, r.ok);
        }
        Err(error) => log(&app, action, error.clone(), false),
    }
    result
}

#[tauri::command(async)]
fn automation_test(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    kind: String,
    script: Script,
    columns: ExportColumns,
    sample: Vars,
) -> Result<TestResult, String> {
    let label = kind.clone();
    let result = automation_test_run(app.clone(), state, kind, script, columns, sample);
    log_result(&app, "automation_test", &result, |r| {
        Some(format!(
            "{label} · {} · {} rows",
            r.files.join(", "),
            r.rows
        ))
    });
    result
}

#[tauri::command(async)]
fn update_versions(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    kind: VersionKind,
) -> Result<UpdateResult, String> {
    let result = update_versions_run(app.clone(), state, kind);
    let result = result.map_err(|e| format!("{}: {e}", kind.as_str().to_uppercase()));
    log_result(&app, "update_versions", &result, |r| {
        Some(format!(
            "{} · {} rows · {} · {}",
            r.kind.as_str().to_uppercase(),
            r.status.count,
            r.folder,
            r.files.join(", ")
        ))
    });
    result
}

#[tauri::command(async)]
fn import_versions_file(
    app: tauri::AppHandle,
    kind: VersionKind,
) -> Result<Option<storage::VersionStatus>, String> {
    let label = kind.as_str().to_uppercase();
    let result = import_versions_file_run(app.clone(), kind).map_err(|e| format!("{label}: {e}"));
    log_result(&app, "import_versions", &result, |status| {
        status
            .as_ref()
            .map(|s| format!("{label} · {} rows", s.count))
    });
    result
}

#[tauri::command(async)]
fn download_document(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    sku: String,
    document: String,
) -> Result<DownloadedDocument, String> {
    let label = format!("{sku} · {document}");
    let result = download_document_run(app.clone(), state, sku, document);
    match &result {
        Ok(d) => log(
            &app,
            "download_document",
            format!("{label} · {} · {}", d.version, d.path),
            true,
        ),
        Err(error) => log(
            &app,
            "download_document",
            format!("{label} · {error}"),
            false,
        ),
    }
    result
}

/// Chọn file Excel rồi đọc các bảng dung dịch (chưa lưu: giao diện thay vào cấu hình nháp).
#[tauri::command(async)]
fn import_solution_tables(
    app: tauri::AppHandle,
) -> Result<Option<solution::ImportedTables>, String> {
    let Some(path) = rfd::FileDialog::new()
        .set_title(tr!(
            "Chọn file Excel chứa bảng dung dịch",
            "Choose the Excel file with the solution tables"
        ))
        .add_filter("Excel", &["xlsx", "xlsm"])
        .pick_file()
    else {
        return Ok(None);
    };
    let result = solution::import_file(&path);
    log_result(&app, "import_solutions", &result, |t| {
        let count = |n: Option<usize>| n.map_or("—".to_string(), |n| n.to_string());
        Some(format!(
            "{} · reduction {} · S/Kits {} · buffer {} · water {}",
            path.file_name().unwrap_or_default().to_string_lossy(),
            count(t.reductions.as_ref().map(Vec::len)),
            count(t.kit_rates.as_ref().map(Vec::len)),
            count(t.buffers.as_ref().map(Vec::len)),
            count(t.waters.as_ref().map(Vec::len)),
        ))
    });
    result.map(Some)
}

/// Kết quả Tính thử cho một dung dịch.
#[derive(Serialize)]
struct SolutionTrial {
    solution: String,
    calculation: Option<solution::Calculation>,
    water: Option<f64>,
    error: String,
}

/// Tính thử lượng dung dịch / lượng nước của mọi dung dịch với dữ liệu nháp.
#[tauri::command]
fn solution_preview(
    data: solution::SolutionData,
    sku: String,
    lot: String,
    quantity: f64,
) -> Result<Vec<SolutionTrial>, String> {
    data.validate()?;
    if !quantity.is_finite() || quantity < 0.0 {
        return Err(tr!("Số lượng không hợp lệ", "Invalid quantity"));
    }
    Ok(data
        .buffers
        .iter()
        .map(|b| {
            let result = data
                .calculate(&sku, &lot, quantity, &b.solution)
                .map(|c| (data.water(&c.line, &b.solution, c.amount), c));
            match result {
                Ok((water, c)) => SolutionTrial {
                    solution: b.solution.clone(),
                    water: water.as_ref().ok().copied(),
                    error: water.err().unwrap_or_default(),
                    calculation: Some(c),
                },
                Err(error) => SolutionTrial {
                    solution: b.solution.clone(),
                    calculation: None,
                    water: None,
                    error,
                },
            }
        })
        .collect())
}

/// Hoạt động giao diện được phép ghi (quyết định khi kiểm tra phiên bản trước khi in).
const UI_EVENTS: &[&str] = &[
    "version_update_chosen",
    "version_old_confirmed",
    "version_cancelled",
    "version_stale_continue",
    "version_missing_continue",
];

#[tauri::command(async)]
fn log_event(app: tauri::AppHandle, action: String, detail: String) -> Result<(), String> {
    if !UI_EVENTS.contains(&action.as_str()) {
        return Err(tr!(
            "Hoạt động nhật ký không hợp lệ: {action}",
            "Invalid log activity: {action}"
        ));
    }
    log(&app, &action, detail, true);
    Ok(())
}

#[tauri::command(async)]
fn query_log(
    app: tauri::AppHandle,
    from: String,
    to: String,
    user: String,
) -> Result<storage::LogPage, String> {
    storage::query_log(&database(&app)?, &from, &to, &user, 1000)
}

fn main() {
    tauri::Builder::default()
        .manage(AppState::default())
        .setup(|app| {
            log(
                app.handle(),
                "app_start",
                format!("v{}", env!("CARGO_PKG_VERSION")),
                true,
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_language,
            import_excel,
            import_paste,
            load_settings,
            save_settings,
            pick_template,
            pick_template_folder,
            template_sheets,
            read_page_setup,
            list_printers,
            pick_pdf_folder,
            preview_plan,
            print_preview,
            compile_locator,
            automation_open,
            automation_progress,
            automation_stop,
            automation_highlight,
            automation_test,
            update_versions,
            import_versions_file,
            version_status,
            version_table,
            check_versions,
            download_document,
            log_event,
            query_log,
            import_solution_tables,
            solution_preview
        ])
        .run(tauri::generate_context!())
        .expect("Không thể khởi động DHR Auto Print");
}
