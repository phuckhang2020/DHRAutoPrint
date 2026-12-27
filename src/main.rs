#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dhr_auto_print::automation::runner::{self, Vars};
use dhr_auto_print::config::{ExportColumns, Script, VersionKind};
use dhr_auto_print::tr;
use dhr_auto_print::{
    backup, date_format, domain, excel, i18n, input, jobs, solution, storage, versions,
};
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
    /// Lần mở này ngay sau khi tự cập nhật (còn `.old.exe`): hiện "Có gì mới" một lần.
    just_updated: AtomicBool,
}

struct CachedPreview {
    plan: jobs::Plan,
    target: excel::Target,
    printer: String,
    printer_supported: bool,
    /// Đã xuất PDF thành công từ bản xem trước này: cho phép in ngay ra máy in thật.
    pdf_exported: bool,
    batches: Vec<domain::Batch>,
    /// Lý do in lại (rỗng khi không có tài liệu nào từng được in).
    reason: String,
    /// Tài liệu bị chặn vì lệch số trang (chỉ số trong `plan.jobs`).
    blocked: Vec<excel::BlockedJob>,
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

fn database_file(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let path = app.path().app_data_dir().map_err(|e| {
        tr!(
            "Không xác định được thư mục dữ liệu: {e}",
            "Cannot determine the data folder: {e}"
        )
    })?;
    Ok(path.join("dhr.sqlite3"))
}

fn database(app: &tauri::AppHandle) -> Result<rusqlite::Connection, String> {
    storage::open(&database_file(app)?)
}

#[derive(Serialize)]
struct BackupInfo {
    path: String,
    app_version: String,
    created_at: String,
    root: String,
    sku_count: usize,
    template_count: usize,
    missing: Vec<String>,
}

fn backup_info(path: &std::path::Path, manifest: &backup::Manifest, skus: usize) -> BackupInfo {
    let files: std::collections::BTreeSet<&str> = manifest
        .templates
        .iter()
        .map(|t| t.relative.as_str())
        .collect();
    BackupInfo {
        path: path.to_string_lossy().into_owned(),
        app_version: manifest.app_version.clone(),
        created_at: manifest.created_at.clone(),
        root: manifest.root.clone(),
        sku_count: skus,
        template_count: files.len(),
        missing: manifest.missing.clone(),
    }
}

fn export_backup_run(
    app: &tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<Option<BackupInfo>, String> {
    let _operation = operation(&state)?;
    let name = format!(
        "DHRAutoPrint-backup-{}.{}",
        chrono::Local::now().format("%Y%m%d"),
        backup::EXTENSION
    );
    let Some(path) = rfd::FileDialog::new()
        .add_filter("DHR Auto Print backup", &[backup::EXTENSION])
        .set_file_name(name)
        .save_file()
    else {
        return Ok(None);
    };
    let (settings, versions) = {
        let db = database(app)?;
        let saved = storage::load(&db)?;
        let versions = backup::VersionData {
            sku: storage::export_versions(&db, VersionKind::Sku)?,
            document: storage::export_versions(&db, VersionKind::Document)?,
        };
        (saved.settings, versions)
    };
    let created_at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let manifest = backup::create(
        &path,
        &settings,
        &versions,
        env!("CARGO_PKG_VERSION"),
        &created_at,
    )?;
    Ok(Some(backup_info(&path, &manifest, settings.skus.len())))
}

#[tauri::command(async)]
fn export_backup(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<Option<BackupInfo>, String> {
    let result = export_backup_run(&app, state);
    log_result(&app, "export_backup", &result, |info| {
        info.as_ref().map(|info| {
            format!(
                "{} · {} SKU · {} template",
                info.path, info.sku_count, info.template_count
            )
        })
    });
    result
}

#[tauri::command(async)]
fn inspect_backup() -> Result<Option<BackupInfo>, String> {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("DHR Auto Print backup", &[backup::EXTENSION])
        .pick_file()
    else {
        return Ok(None);
    };
    let backup = backup::read(&path)?;
    Ok(Some(backup_info(
        &path,
        &backup.manifest,
        backup.settings.skus.len(),
    )))
}

fn restore_dest(dest: &str) -> Result<std::path::PathBuf, String> {
    let dest = std::path::PathBuf::from(dest.trim());
    if !dest.is_absolute() {
        return Err(tr!(
            "Hãy chọn thư mục đặt template",
            "Choose the folder for the templates"
        ));
    }
    Ok(dest)
}

/// Kiểm tra trước khi khôi phục: các template đã có ở thư mục đích nhưng khác nội dung.
#[tauri::command(async)]
fn backup_conflicts(path: String, dest: String) -> Result<Vec<String>, String> {
    let path = std::path::Path::new(&path);
    let backup = backup::read(path)?;
    Ok(backup::restore_templates(path, &backup.manifest, &restore_dest(&dest)?, None)?.conflicts)
}

#[derive(Serialize)]
struct RestoreResult {
    saved: storage::SavedSettings,
    templates: backup::TemplateResult,
    missing: Vec<String>,
    db_copy: String,
}

fn restore_backup_run(
    app: &tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    path: String,
    dest: String,
    overwrite: bool,
) -> Result<RestoreResult, String> {
    let _operation = operation(&state)?;
    let path = std::path::Path::new(&path);
    let dest = restore_dest(&dest)?;
    let backup::Backup {
        manifest,
        mut settings,
        versions,
    } = backup::read(path)?;
    // Giữ lại cơ sở dữ liệu hiện tại để có thể quay lại nếu cần.
    let file = database_file(app)?;
    let db_copy = file.with_file_name(format!(
        "dhr.sqlite3.before-restore-{}",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ));
    if file.is_file() {
        std::fs::copy(&file, &db_copy).map_err(|e| {
            tr!(
                "Không sao lưu được dữ liệu hiện tại: {e}",
                "Could not back up the current data: {e}"
            )
        })?;
    }
    let templates = backup::restore_templates(path, &manifest, &dest, Some(overwrite))?;
    backup::rewrite_paths(&mut settings, &manifest, &dest);
    let saved = storage::restore(&mut database(app)?, &settings, &versions.into_list())?;
    invalidate(&state)?;
    Ok(RestoreResult {
        saved,
        templates,
        missing: manifest.missing,
        db_copy: if file.is_file() {
            db_copy.to_string_lossy().into_owned()
        } else {
            String::new()
        },
    })
}

#[tauri::command(async)]
fn restore_backup(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    path: String,
    dest: String,
    overwrite: bool,
) -> Result<RestoreResult, String> {
    let source = path.clone();
    let result = restore_backup_run(&app, state, path, dest, overwrite);
    log_result(&app, "restore_backup", &result, |r| {
        Some(format!(
            "{source} · revision {} · {} template",
            r.saved.revision, r.templates.written
        ))
    });
    result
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

/// Đếm số trang từng worksheet của template (đã áp thiết lập trang trong cấu hình).
#[tauri::command(async)]
fn count_template_pages(
    state: tauri::State<'_, AppState>,
    path: String,
    sheets: Vec<String>,
    pages: Vec<jobs::SheetPage>,
) -> Result<Vec<excel::SheetPageCount>, String> {
    let _operation = operation(&state)?;
    excel::count_template_pages(std::path::Path::new(&path), &sheets, &pages)
}

/// Ngày hôm nay theo một định dạng tự do (xem trước trong cấu hình Family).
#[tauri::command]
fn preview_date_format(format: String) -> Result<String, String> {
    date_format::render(chrono::Local::now().date_naive(), &format)
}

/// Các lần in đã ghi, dùng để in lại.
#[tauri::command(async)]
fn print_history(app: tauri::AppHandle, text: String) -> Result<Vec<storage::PrintRun>, String> {
    storage::print_history(&database(&app)?, &text, 50)
}

/// Tài liệu trong phạm vi đã từng được in, kèm version và Issue Date của lần đầu.
fn reprinted(
    db: &rusqlite::Connection,
    scope: &[domain::BatchScope],
) -> Result<Vec<storage::PrintedJob>, String> {
    let batches: Vec<&str> = scope.iter().map(|s| s.batch.as_str()).collect();
    Ok(storage::first_printed(db, &batches)?
        .into_iter()
        .filter(|p| domain::in_scope(Some(scope), &p.batch, &p.document).is_some())
        .collect())
}

#[tauri::command(async)]
fn reprint_check(
    app: tauri::AppHandle,
    scope: Vec<domain::BatchScope>,
) -> Result<Vec<storage::PrintedJob>, String> {
    reprinted(&database(&app)?, &scope)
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
    /// Tài liệu không được in vì số trang thực tế khác số đã khai báo.
    blocked: Vec<excel::BlockedJob>,
}

fn preview_plan_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    batches: Vec<domain::Batch>,
    target: excel::Target,
    scope: Vec<domain::BatchScope>,
    reason: String,
) -> Result<Preview, String> {
    let _operation = operation(&state)?;
    invalidate(&state)?;
    let db = database(&app)?;
    let saved = storage::load(&db)?;
    let (versions, _) = storage::load_versions(&db, VersionKind::Sku)?;
    let reason = reason.trim().to_string();
    let printed = reprinted(&db, &scope)?;
    if !printed.is_empty() && reason.is_empty() {
        return Err(tr!(
            "Có tài liệu đã từng được in; hãy nhập lý do in lại",
            "Some documents were printed before; enter a reason for reprinting"
        ));
    }
    let mut plan = jobs::prepare_today(
        &saved.settings,
        saved.revision,
        &batches,
        &versions,
        Some(&scope),
    )?;
    for job in &plan.jobs {
        if let Some(first) = printed.iter().find(|p| {
            p.batch == job.batch && p.document == job.document && p.version != job.version
        }) {
            plan.warnings.push(tr!(
                "{} / {}: lần in đầu dùng version {}, lần này dùng version {}.",
                "{} / {}: first printed with version {}, now using version {}.",
                job.batch,
                job.document,
                first.version,
                job.version
            ));
        }
    }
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
    let blocked = result.blocked;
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
        pdf_exported: false,
        batches,
        reason,
        blocked: blocked.clone(),
    });
    Ok(Preview {
        plan,
        target,
        printer,
        printer_supported,
        printer_warning,
        pages,
        page_warnings,
        blocked,
    })
}

/// Đích của lệnh `print_preview`.
enum Output {
    /// In ra máy in của bản xem trước.
    Print,
    /// Xuất PDF vào thư mục (có thể gộp theo batch).
    Pdf { folder: String, merge: bool },
    /// In ra máy in thật sau khi đã xuất PDF thành công từ cùng bản xem trước.
    PrintAfterPdf { printer: String },
}

fn print_preview_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    output: &Output,
    selected: &[usize],
) -> Result<excel::ExcelResult, String> {
    let _operation = operation(&state)?;
    let mut cache = state
        .preview
        .lock()
        .map_err(|_| tr!("Không đọc được bản xem trước", "Could not read the preview"))?;
    let missing = || {
        tr!(
            "Chưa có bản xem trước hợp lệ; hãy kiểm tra lại trước khi in",
            "No valid preview; check again before printing"
        )
    };
    let preview = cache.as_ref().ok_or_else(missing)?;
    match (&preview.target, output) {
        (excel::Target::Pdf, Output::Pdf { folder, .. }) if folder.trim().is_empty() => {
            return Err(tr!(
                "Chưa chọn thư mục xuất PDF",
                "No PDF export folder selected"
            ));
        }
        (excel::Target::Pdf, Output::Pdf { .. }) => {}
        (excel::Target::Pdf, Output::PrintAfterPdf { .. }) if !preview.pdf_exported => {
            return Err(tr!(
                "Hãy xuất PDF thành công trước khi in ra máy in.",
                "Export the PDF successfully before printing."
            ));
        }
        (excel::Target::Pdf, Output::PrintAfterPdf { .. }) => {}
        (excel::Target::Printer { .. }, Output::Print) => {
            if !preview.printer_supported {
                return Err(tr!(
                    "Máy in ảo cần hộp thoại không được hỗ trợ; chọn máy in vật lý hoặc Xuất PDF (kiểm thử) rồi kiểm tra lại.",
                    "Virtual printers that need a dialog are not supported; choose a physical printer or Export PDF (test), then check again."
                ));
            }
        }
        _ => {
            return Err(tr!(
                "Đích in không khớp với bản xem trước",
                "The print destination does not match the preview"
            ));
        }
    }
    if let Some(blocked) = preview.blocked.iter().find(|b| selected.contains(&b.job)) {
        return Err(blocked.reason.clone());
    }
    // Bản xem trước PDF được giữ lại để xuất lại hoặc in ngay; lệnh in dùng một lần.
    let preview = if matches!(output, Output::Pdf { .. }) {
        let p = cache.as_ref().ok_or_else(missing)?;
        CachedPreview {
            plan: p.plan.clone(),
            target: p.target.clone(),
            printer: p.printer.clone(),
            printer_supported: p.printer_supported,
            pdf_exported: p.pdf_exported,
            batches: p.batches.clone(),
            reason: p.reason.clone(),
            blocked: p.blocked.clone(),
        }
    } else {
        cache.take().ok_or_else(missing)?
    };
    drop(cache);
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
    let result = match output {
        Output::Print => excel::execute(
            &plan,
            &preview.target,
            excel::Mode::Print {
                expected_printer: Some(&preview.printer),
            },
        ),
        Output::Pdf { folder, merge } => {
            let result = excel::execute(
                &plan,
                &preview.target,
                excel::Mode::Pdf {
                    folder,
                    merge: *merge,
                },
            )?;
            if result.ok
                && let Ok(mut cache) = state.preview.lock()
                && let Some(cached) = cache.as_mut()
                && cached.plan.revision == preview.plan.revision
                && cached.plan.created_on == preview.plan.created_on
            {
                cached.pdf_exported = true;
            }
            Ok(result)
        }
        Output::PrintAfterPdf { printer } => excel::execute(
            &plan,
            &excel::Target::Printer {
                name: printer.clone(),
            },
            excel::Mode::Print {
                expected_printer: None,
            },
        ),
    };
    let mut result = result?;
    if let Err(error) = record_print(&app, output, &preview, &plan, &result) {
        // Lệnh in đã gửi: chỉ cảnh báo, không báo lỗi in.
        result.warnings.push(error);
    }
    Ok(result)
}

/// Ghi lịch sử của lệnh in thật; chỉ gồm các tài liệu đã gửi (kể cả khi lỗi giữa chừng).
fn record_print(
    app: &tauri::AppHandle,
    output: &Output,
    preview: &CachedPreview,
    plan: &jobs::Plan,
    result: &excel::ExcelResult,
) -> Result<(), String> {
    let kind = match output {
        Output::Pdf { .. } => return Ok(()),
        Output::Print => "print",
        Output::PrintAfterPdf { .. } => "print_after_pdf",
    };
    let sent: Vec<storage::PrintedJob> = plan
        .jobs
        .iter()
        .take(result.sent.len())
        .map(|job| storage::PrintedJob {
            batch: job.batch.clone(),
            sku: job.sku.clone(),
            document: job.document.clone(),
            version: job.version.clone(),
            issue_date: job.issue_date.clone(),
        })
        .collect();
    if sent.is_empty() {
        return Ok(());
    }
    storage::add_print_run(
        &database(app)?,
        &storage::PrintRun {
            at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            user: current_user(),
            kind: kind.into(),
            printer: result.printer.clone(),
            ok: result.ok,
            reason: preview.reason.clone(),
            batches: preview
                .batches
                .iter()
                .filter(|b| sent.iter().any(|j| j.batch == b.number))
                .cloned()
                .collect(),
            jobs: sent,
        },
    )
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
                            ("Số Tài liệu", &doc.number),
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
    )?
    .concat();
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
    )?
    .concat();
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
    scope: Vec<domain::BatchScope>,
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
        Some(&scope),
    ))
}

/// Thư mục lưu tài liệu của một SKU: thư mục template của version hiện hành.
fn document_folder(doc: &dhr_auto_print::config::Document) -> Option<std::path::PathBuf> {
    doc.versions
        .iter()
        .find(|v| v.version == doc.active_version)
        .and_then(|v| {
            std::path::Path::new(&v.template)
                .parent()
                .map(|p| p.to_path_buf())
        })
        .filter(|p| p.is_dir())
}

#[derive(Serialize)]
struct DownloadTargetInfo {
    sku: String,
    folder: String,
    /// Đã có file `<mã>_<revision>.xlsx` trong thư mục.
    exists: bool,
}

#[derive(Serialize)]
struct DownloadPlan {
    document: String,
    file_name: String,
    version: String,
    revision: String,
    targets: Vec<DownloadTargetInfo>,
    error: Option<String>,
}

/// Bản mới nhất, tên file và thư mục của mọi SKU dùng tài liệu (để cảnh báo file trùng).
fn download_plans(
    settings: &dhr_auto_print::config::Settings,
    rows: &[versions::DocVersion],
    documents: &[String],
) -> Vec<DownloadPlan> {
    let states = settings.automation.doc_check.export_columns().states;
    documents
        .iter()
        .map(|document| {
            let mut plan = DownloadPlan {
                document: document.clone(),
                file_name: String::new(),
                version: String::new(),
                revision: String::new(),
                targets: Vec::new(),
                error: None,
            };
            let Some(latest) = versions::latest(rows, document, &states) else {
                plan.error = Some(tr!(
                    "{document}: không có trong dữ liệu phiên bản",
                    "{document}: not in the version data"
                ));
                return plan;
            };
            plan.file_name = versions::download_name(document, &latest.revision);
            plan.version = latest.version.clone();
            plan.revision = latest.revision.clone();
            let mut missing = Vec::new();
            for sku in &settings.skus {
                for doc in sku.documents.iter().filter(|d| d.number == *document) {
                    match document_folder(doc) {
                        Some(folder) => plan.targets.push(DownloadTargetInfo {
                            sku: sku.code.clone(),
                            exists: folder.join(&plan.file_name).exists(),
                            folder: folder.to_string_lossy().into_owned(),
                        }),
                        None => missing.push(sku.code.clone()),
                    }
                }
            }
            if !missing.is_empty() {
                plan.error = Some(tr!(
                    "{document}: không xác định được thư mục template của version hiện hành (SKU {})",
                    "{document}: cannot determine the template folder of the active version (SKU {})",
                    missing.join(", ")
                ));
            }
            plan
        })
        .collect()
}

/// Nhận ngôn ngữ của tên Loại và dịch sang ngôn ngữ còn lại (dịch vụ online).
#[tauri::command(async)]
fn translate_text(text: String) -> Result<dhr_auto_print::translate::Translation, String> {
    dhr_auto_print::translate::translate(&text)
}

#[tauri::command(async)]
fn plan_downloads(
    app: tauri::AppHandle,
    documents: Vec<String>,
) -> Result<Vec<DownloadPlan>, String> {
    let db = database(&app)?;
    let settings = storage::load(&db)?.settings;
    let (rows, _) = storage::load_versions(&db, VersionKind::Document)?;
    Ok(download_plans(&settings, &rows, &documents))
}

#[derive(Serialize)]
struct PlacedDocument {
    sku: String,
    path: String,
    skipped: bool,
    sheets: Vec<String>,
}

#[derive(Serialize)]
struct DownloadedDocument {
    document: String,
    version: String,
    revision: String,
    files: Vec<PlacedDocument>,
    error: Option<String>,
}

/// Tải bản mới nhất của các tài liệu bằng script tải (một lượt cho mỗi tài liệu) rồi chép
/// vào thư mục của mọi SKU dùng tài liệu; file đã có chỉ bị ghi đè khi `overwrite`.
fn download_documents_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    documents: Vec<String>,
    overwrite: bool,
) -> Result<Vec<DownloadedDocument>, String> {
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
    let (rows, _) = storage::load_versions(&db, VersionKind::Document)?;
    let plans = download_plans(&settings, &rows, &documents);
    let mut results: Vec<DownloadedDocument> = plans
        .iter()
        .map(|p| DownloadedDocument {
            document: p.document.clone(),
            version: p.version.clone(),
            revision: p.revision.clone(),
            files: Vec::new(),
            error: p.error.clone(),
        })
        .collect();
    let ready: Vec<usize> = (0..plans.len())
        .filter(|&i| plans[i].error.is_none())
        .collect();
    if ready.is_empty() {
        return Ok(results);
    }
    let today = today_text();
    let rounds: Vec<Vars> = ready
        .iter()
        .map(|&i| {
            let p = &plans[i];
            let sku = p
                .targets
                .first()
                .map(|t| t.sku.as_str())
                .unwrap_or_default();
            vars(&[
                ("SKU", sku),
                ("Document Number", &p.document),
                ("Số Tài liệu", &p.document),
                ("Version", &p.version),
                ("Revision", &p.revision),
                ("Today", &today),
            ])
        })
        .collect();
    let temp = temp_dir("dhr-download-")?;
    let _run = state.automation.start("download");
    let files = runner::run(
        &app,
        script,
        &rounds,
        runner::DownloadTarget::folder(temp.path()),
        &state.automation,
    )?;
    for (&i, files) in ready.iter().zip(files) {
        let plan = &plans[i];
        let result = &mut results[i];
        let Some(source) = files.into_iter().find(|f| {
            f.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
        }) else {
            result.error = Some(tr!(
                "{}: script không tải về file .xlsx nào",
                "{}: the script did not download any .xlsx file",
                plan.document
            ));
            continue;
        };
        let placed = input::workbook_sheets(&source).and_then(|sheets| {
            let targets: Vec<(String, std::path::PathBuf)> = plan
                .targets
                .iter()
                .map(|t| (t.sku.clone(), std::path::PathBuf::from(&t.folder)))
                .collect();
            versions::place_copies(&source, &plan.file_name, &targets, overwrite).map(|placed| {
                placed
                    .into_iter()
                    .map(|p| PlacedDocument {
                        sku: p.sku,
                        path: p.path,
                        skipped: p.skipped,
                        sheets: sheets.clone(),
                    })
                    .collect()
            })
        });
        match placed {
            Ok(files) => result.files = files,
            Err(error) => result.error = Some(format!("{}: {error}", plan.document)),
        }
    }
    Ok(results)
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
        .map(|j| {
            format!(
                "{} · {} {} (Issue Date {})",
                j.batch, j.document, j.version, j.issue_date
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[tauri::command(async)]
fn preview_plan(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    batches: Vec<domain::Batch>,
    target: excel::Target,
    scope: Vec<domain::BatchScope>,
    reason: String,
) -> Result<Preview, String> {
    let note = if reason.trim().is_empty() {
        String::new()
    } else {
        tr!(
            " · Lý do in lại: {}",
            " · Reprint reason: {}",
            reason.trim()
        )
    };
    let result = preview_plan_run(app.clone(), state, batches, target, scope, reason);
    log_result(&app, "preview", &result, |preview| {
        Some(format!(
            "{} → {}{note}",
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
    merge: Option<bool>,
    printer: Option<String>,
) -> Result<excel::ExcelResult, String> {
    let output = match (pdf_folder, printer) {
        (Some(folder), _) => Output::Pdf {
            folder,
            merge: merge.unwrap_or(false),
        },
        (None, Some(printer)) => Output::PrintAfterPdf { printer },
        (None, None) => Output::Print,
    };
    let action = match &output {
        Output::Print => "print",
        Output::Pdf { merge: false, .. } => "export_pdf",
        Output::Pdf { merge: true, .. } => "export_pdf_merged",
        Output::PrintAfterPdf { .. } => "print_after_pdf",
    };
    let result = print_preview_run(app.clone(), state, &output, &jobs);
    match &result {
        Ok(r) => {
            let mut detail = match &output {
                Output::Pdf { folder, .. } => format!("{folder} · {}", r.sent.join("; ")),
                _ => format!("{} · {}", r.printer, r.sent.join("; ")),
            };
            if !r.warnings.is_empty() {
                detail = format!("{detail} · {}", r.warnings.join("; "));
            }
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
fn download_documents(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    documents: Vec<String>,
    overwrite: bool,
) -> Result<Vec<DownloadedDocument>, String> {
    let label = documents.join(", ");
    let result = download_documents_run(app.clone(), state, documents, overwrite);
    log_result(&app, "download_document", &result, |docs| {
        let parts: Vec<String> = docs
            .iter()
            .map(|d| match &d.error {
                Some(error) => error.clone(),
                None => format!(
                    "{} {} → {}{}",
                    d.document,
                    d.version,
                    d.files
                        .iter()
                        .filter(|f| !f.skipped)
                        .map(|f| f.path.as_str())
                        .collect::<Vec<_>>()
                        .join("; "),
                    if overwrite { " (overwrite)" } else { "" }
                ),
            })
            .collect();
        Some(format!("{label} · {}", parts.join(" | ")))
    });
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

#[tauri::command]
fn app_version() -> &'static str {
    dhr_auto_print::update::current_version()
}

#[derive(Serialize)]
struct WhatsNew {
    version: &'static str,
    notes: String,
    /// Vừa tự cập nhật xong (chỉ `true` ở lần gọi đầu tiên).
    updated: bool,
}

/// Mục CHANGELOG của phiên bản đang chạy cho hộp thoại "Có gì mới", theo ngôn ngữ
/// giao diện (`lang`; thiếu thì theo ngôn ngữ backend).
#[tauri::command]
fn whats_new(state: tauri::State<'_, AppState>, lang: Option<String>) -> WhatsNew {
    use dhr_auto_print::update;
    let version = update::current_version();
    let english = lang.map_or_else(i18n::is_english, |lang| lang == "en");
    WhatsNew {
        version,
        notes: update::release_notes(update::CHANGELOG, version, english).unwrap_or_default(),
        updated: state.just_updated.swap(false, Ordering::AcqRel),
    }
}

#[tauri::command(async)]
fn check_update() -> Result<dhr_auto_print::update::UpdateInfo, String> {
    dhr_auto_print::update::check()
}

/// Tải và cài bản mới rồi mở lại app (không chạy khi đang in/xuất hoặc chạy Windchill).
#[tauri::command(async)]
fn install_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    url: String,
) -> Result<(), String> {
    let exe = {
        let _operation = operation(&state)?;
        let result = dhr_auto_print::update::install(&url);
        log_result(&app, "install_update", &result, |_| Some(url.clone()));
        result?
    };
    std::process::Command::new(&exe).spawn().map_err(|e| {
        tr!(
            "Đã cài bản mới nhưng không mở lại được app ({e}); hãy mở lại bằng tay",
            "The new version is installed but the app could not restart ({e}); open it again manually"
        )
    })?;
    app.exit(0);
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .manage(AppState::default())
        .setup(|app| {
            if dhr_auto_print::update::cleanup() {
                app.state::<AppState>()
                    .just_updated
                    .store(true, Ordering::Release);
            }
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
            count_template_pages,
            preview_date_format,
            print_history,
            reprint_check,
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
            plan_downloads,
            translate_text,
            download_documents,
            log_event,
            query_log,
            import_solution_tables,
            solution_preview,
            app_version,
            check_update,
            install_update,
            whats_new,
            export_backup,
            inspect_backup,
            backup_conflicts,
            restore_backup
        ])
        .run(tauri::generate_context!())
        .expect("Không thể khởi động DHR Auto Print");
}
