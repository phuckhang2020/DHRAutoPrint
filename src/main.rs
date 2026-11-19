#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dhr_auto_print::tr;
use dhr_auto_print::{domain, excel, i18n, input, jobs, storage};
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

#[tauri::command]
fn import_excel(state: tauri::State<'_, AppState>) -> Result<Option<Vec<domain::Batch>>, String> {
    let path = rfd::FileDialog::new()
        .add_filter("Excel", &["xlsx"])
        .pick_file();
    if path.is_some() {
        invalidate(&state)?;
    }
    path.map(|path| input::from_excel(&path).and_then(domain::group_rows))
        .transpose()
}

#[tauri::command]
fn import_paste(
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

#[tauri::command]
fn save_settings(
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
    excel::read_page_setup(&path, &sheets).map(Some)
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
}

#[tauri::command(async)]
fn preview_plan(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    batches: Vec<domain::Batch>,
    target: excel::Target,
) -> Result<Preview, String> {
    let _operation = operation(&state)?;
    invalidate(&state)?;
    let saved = storage::load(&database(&app)?)?;
    let plan = jobs::prepare_today(&saved.settings, saved.revision, &batches)?;
    let result = excel::execute(&plan, &target, excel::Mode::Validate)?;
    if !result.ok {
        return Err(format!("{}: {}", result.current, result.error));
    }
    let printer = result.printer;
    let printer_supported = result.printer_supported;
    let printer_warning = result.printer_warning;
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
    })
}

#[tauri::command(async)]
fn print_preview(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    pdf_folder: Option<String>,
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
    excel::execute(&preview.plan, &preview.target, mode)
}

fn main() {
    tauri::Builder::default()
        .manage(AppState::default())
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
            print_preview
        ])
        .run(tauri::generate_context!())
        .expect("Không thể khởi động DHR Auto Print");
}
