use crate::tr;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::jobs::{Plan, PrintJob, SheetPage, SheetPages, check_workbook, file_hash};

#[derive(Debug, Serialize, Deserialize)]
pub struct ExcelResult {
    pub ok: bool,
    pub phase: String,
    pub printer: String,
    pub printer_supported: bool,
    pub printer_warning: String,
    pub sent: Vec<String>,
    /// Số trang của từng worksheet được in (đếm sau khi ghi dữ liệu và thiết lập trang).
    #[serde(default)]
    pub pages: Vec<SheetPages>,
    #[serde(default)]
    pub warnings: Vec<String>,
    pub current: String,
    pub error: String,
}

#[derive(Serialize)]
struct ExcelJob<'a> {
    #[serde(flatten)]
    job: &'a PrintJob,
    copy: String,
}

/// Nơi nhận bản in: một máy in cụ thể (tên rỗng = máy in mặc định) hoặc xuất PDF để kiểm thử.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    Printer { name: String },
    Pdf,
}

pub enum Mode<'a> {
    /// Ghi dữ liệu vào bản sao và kiểm tra, không in.
    Validate,
    /// Gửi lệnh in; máy in phải trùng với lúc xem trước (`None`: in sau khi đã xuất PDF,
    /// máy in mới được chọn và vẫn phải là máy in vật lý).
    Print { expected_printer: Option<&'a str> },
    /// Xuất mỗi tài liệu thành một file PDF trong thư mục; `merge` gộp mỗi batch thành
    /// một file `<batch>_<SKU>.pdf`.
    Pdf { folder: &'a str, merge: bool },
}

#[derive(Serialize)]
struct ExcelRequest<'a> {
    lang: &'a str,
    mode: &'a str,
    target: &'a str,
    printer_name: &'a str,
    expected_printer: &'a str,
    pdf_folder: &'a str,
    pdf_merge: bool,
    jobs: Vec<ExcelJob<'a>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Printer {
    pub name: String,
    pub default: bool,
    #[serde(rename = "virtual")]
    pub is_virtual: bool,
}

pub(crate) fn powershell() -> Result<Command, String> {
    let root = std::env::var_os("SystemRoot")
        .ok_or(tr!("Không tìm thấy SystemRoot", "SystemRoot not found"))?;
    let executable = Path::new(&root)
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    let mut command = Command::new(executable);
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
        ])
        .creation_flags(0x08000000);
    Ok(command)
}

pub fn list_printers() -> Result<Vec<Printer>, String> {
    const SCRIPT: &str = "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); \
        ConvertTo-Json -Compress -InputObject @(Get-CimInstance Win32_Printer | Sort-Object Name | ForEach-Object { \
        [pscustomobject]@{ name = [string]$_.Name; default = [bool]$_.Default; \
        virtual = ([string]$_.PortName -eq 'PORTPROMPT:' -or [string]$_.PortName -like 'SHRFAX*' -or [string]$_.Name -match 'OneNote') } })";
    let output = powershell()?
        .args(["-Command", SCRIPT])
        .output()
        .map_err(|e| {
            tr!(
                "Không đọc được danh sách máy in: {e}",
                "Could not read the printer list: {e}"
            )
        })?;
    if !output.status.success() {
        return Err(tr!(
            "Không đọc được danh sách máy in: {}",
            "Could not read the printer list: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| {
        tr!(
            "Danh sách máy in không hợp lệ: {e}",
            "Invalid printer list: {e}"
        )
    })
}

pub fn execute(plan: &Plan, target: &Target, mode: Mode) -> Result<ExcelResult, String> {
    let temp = tempfile::Builder::new()
        .prefix("dhr-print-")
        .tempdir()
        .map_err(|e| {
            tr!(
                "Không tạo được thư mục tạm: {e}",
                "Could not create a temporary folder: {e}"
            )
        })?;
    let path = temp.path().display().to_string();
    let result = execute_in_dir(plan, target, mode, temp.path());
    match (result, temp.close()) {
        (result, Ok(())) => result,
        (Ok(mut result), Err(error)) => {
            result.ok = false;
            result.error = tr!(
                "{} Không xóa được bản sao tạm {path}: {error}",
                "{} Could not delete temporary copies in {path}: {error}",
                result.error
            )
            .trim()
            .to_string();
            Ok(result)
        }
        (Err(error), Err(cleanup)) => Err(tr!(
            "{error}. Không xóa được bản sao tạm {path}: {cleanup}",
            "{error}. Could not delete temporary copies in {path}: {cleanup}"
        )),
    }
}

/// Ghi script PowerShell (kèm BOM) vào thư mục, gửi yêu cầu JSON qua stdin và chờ kết quả.
fn run_script(
    directory: &Path,
    name: &str,
    source: &[u8],
    request: &impl Serialize,
) -> Result<std::process::Output, String> {
    let script_path = directory.join(name);
    // PowerShell 5.1 requires a BOM to read non-ASCII script text as UTF-8.
    let mut script = std::fs::File::create(&script_path).map_err(|e| {
        tr!(
            "Không tạo được script Excel: {e}",
            "Could not create the Excel script: {e}"
        )
    })?;
    script
        .write_all(b"\xef\xbb\xbf")
        .and_then(|_| script.write_all(source))
        .map_err(|e| {
            tr!(
                "Không ghi được script Excel: {e}",
                "Could not write the Excel script: {e}"
            )
        })?;
    drop(script);
    let mut child = powershell()?
        .arg("-File")
        .arg(&script_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            tr!(
                "Không khởi động được Excel automation: {e}",
                "Could not start Excel automation: {e}"
            )
        })?;
    let bytes = serde_json::to_vec(request).map_err(|e| {
        tr!(
            "Không tạo được yêu cầu Excel: {e}",
            "Could not build the Excel request: {e}"
        )
    })?;
    let mut stdin = child.stdin.take().ok_or(tr!(
        "Không mở được kênh Excel",
        "Could not open the Excel channel"
    ))?;
    stdin.write_all(&bytes).map_err(|e| {
        tr!(
            "Không gửi được yêu cầu Excel: {e}",
            "Could not send the Excel request: {e}"
        )
    })?;
    drop(stdin);
    child.wait_with_output().map_err(|e| {
        tr!(
            "Không nhận được kết quả Excel: {e}",
            "Did not receive the Excel result: {e}"
        )
    })
}

#[derive(Debug, Deserialize, Serialize)]
pub struct PageSetupResult {
    pub ok: bool,
    pub sheets: Vec<SheetPage>,
    pub missing: Vec<String>,
    pub warnings: Vec<String>,
    pub error: String,
    /// Định dạng các ô được yêu cầu.
    #[serde(default)]
    pub formats: Vec<CellFormatRead>,
}

/// Một ô cần đọc định dạng.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CellRef {
    pub sheet: String,
    pub cell: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CellFormatRead {
    pub sheet: String,
    pub cell: String,
    pub format: crate::config::CellFormat,
}

#[derive(Serialize)]
struct PageSetupRequest<'a> {
    lang: &'a str,
    path: String,
    sheets: &'a [String],
    cells: &'a [CellRef],
}

/// Đọc thiết lập trang của các worksheet từ một bản sao tạm của workbook.
pub fn read_page_setup(
    path: &Path,
    sheets: &[String],
    cells: &[CellRef],
) -> Result<PageSetupResult, String> {
    check_workbook(path)?;
    let temp = tempfile::Builder::new()
        .prefix("dhr-page-")
        .tempdir()
        .map_err(|e| {
            tr!(
                "Không tạo được thư mục tạm: {e}",
                "Could not create a temporary folder: {e}"
            )
        })?;
    let copy = temp.path().join("source.xlsx");
    std::fs::copy(path, &copy).map_err(|e| {
        tr!(
            "Không sao chép được file {}: {e}",
            "Could not copy file {}: {e}",
            path.display()
        )
    })?;
    let request = PageSetupRequest {
        lang: crate::i18n::code(),
        path: copy
            .to_str()
            .ok_or(tr!("Đường dẫn tạm không hợp lệ", "Invalid temporary path"))?
            .into(),
        sheets,
        cells,
    };
    let output = run_script(
        temp.path(),
        "page_setup.ps1",
        include_bytes!("page_setup.ps1"),
        &request,
    )?;
    if !output.status.success() {
        return Err(tr!(
            "Excel automation lỗi: {}",
            "Excel automation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let result: PageSetupResult = serde_json::from_slice(&output.stdout).map_err(|e| {
        tr!(
            "Kết quả Excel không hợp lệ: {e}. Chi tiết: {}",
            "Invalid Excel result: {e}. Details: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })?;
    if !result.ok {
        return Err(result.error);
    }
    Ok(result)
}

pub(crate) fn execute_in_dir(
    plan: &Plan,
    target: &Target,
    mode: Mode,
    directory: &Path,
) -> Result<ExcelResult, String> {
    let (mode, expected_printer, pdf_folder, pdf_merge) = match mode {
        Mode::Validate => ("validate", "", "", false),
        Mode::Print { expected_printer } => ("print", expected_printer.unwrap_or(""), "", false),
        Mode::Pdf { folder, merge } => ("pdf", "", folder, merge),
    };
    let (target, printer_name) = match target {
        Target::Printer { name } => ("printer", name.as_str()),
        Target::Pdf => ("pdf", ""),
    };
    if mode != "validate" && (mode == "pdf") != (target == "pdf") {
        return Err(tr!(
            "Đích in không khớp với bản xem trước",
            "The print destination does not match the preview"
        ));
    }
    let merged = if pdf_merge {
        merged_targets(plan, pdf_folder)?
    } else {
        Vec::new()
    };
    let mut jobs = Vec::new();
    for (index, job) in plan.jobs.iter().enumerate() {
        let destination = directory.join(format!("{index}.xlsx"));
        std::fs::copy(&job.template, &destination).map_err(|e| {
            tr!(
                "{}: không sao chép được template: {e}",
                "{}: could not copy the template: {e}",
                job.document
            )
        })?;
        if file_hash(&destination)? != job.template_hash {
            return Err(tr!(
                "{}: template đã thay đổi sau khi xem trước; hãy xem trước lại",
                "{}: the template changed after the preview; preview again",
                job.document
            ));
        }
        check_workbook(&destination).map_err(|e| format!("{}: {e}", job.document))?;
        if !job.duplex.is_empty() {
            strip_printer_settings(&destination).map_err(|e| format!("{}: {e}", job.document))?;
        }
        jobs.push(ExcelJob {
            job,
            copy: destination
                .to_str()
                .ok_or(tr!("Đường dẫn tạm không hợp lệ", "Invalid temporary path"))?
                .into(),
        });
    }
    let request = ExcelRequest {
        lang: crate::i18n::code(),
        mode,
        target,
        printer_name,
        expected_printer,
        pdf_folder,
        pdf_merge,
        jobs,
    };
    let output = run_script(
        directory,
        "excel.ps1",
        include_bytes!("excel.ps1"),
        &request,
    )?;
    if !output.status.success() {
        return Err(tr!(
            "Excel automation lỗi: {}. Nếu đã gửi lệnh in, kiểm tra hàng đợi trước khi in lại.",
            "Excel automation failed: {}. If printing had started, check the queue before printing again.",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let mut result: ExcelResult = serde_json::from_slice(&output.stdout).map_err(|e| tr!("Kết quả Excel không hợp lệ: {e}. Nếu đã gửi lệnh in, kiểm tra hàng đợi trước khi in lại. Chi tiết: {}", "Invalid Excel result: {e}. If printing had started, check the queue before printing again. Details: {}", String::from_utf8_lossy(&output.stderr)))?;
    if pdf_merge && result.ok {
        result.sent.clear();
        for file in &merged {
            let inputs: Vec<_> = file
                .jobs
                .iter()
                .map(|index| directory.join(format!("{index}.pdf")))
                .collect();
            if let Err(error) = crate::pdf::merge(&inputs, &file.path) {
                result.ok = false;
                result.current = file.path.display().to_string();
                result.error = error;
                break;
            }
            result.sent.push(file.path.display().to_string());
        }
    }
    Ok(result)
}

/// Tên các file PDF gộp; báo lỗi nếu thư mục không tồn tại hoặc file đã có (không ghi đè).
fn merged_targets(plan: &Plan, folder: &str) -> Result<Vec<crate::pdf::MergedFile>, String> {
    let folder = Path::new(folder);
    if folder.as_os_str().is_empty() || !folder.is_dir() {
        return Err(tr!(
            "Thư mục xuất PDF không tồn tại: {}",
            "The PDF export folder does not exist: {}",
            folder.display()
        ));
    }
    let files = crate::pdf::merged_files(&plan.jobs, folder);
    if let Some(file) = files.iter().find(|f| f.path.exists()) {
        return Err(tr!(
            "File {} đã tồn tại. Hãy chọn thư mục khác hoặc xóa file cũ; ứng dụng không ghi đè.",
            "File {} already exists. Choose another folder or delete the old file; the app does not overwrite files.",
            file.path.display()
        ));
    }
    Ok(files)
}

/// Bỏ thiết lập máy in (DEVMODE) Excel lưu trong workbook để Excel dùng DEVMODE của máy in
/// đang chọn — nếu không, lựa chọn 1/2 mặt lưu trong template ghi đè cấu hình.
fn strip_printer_settings(path: &Path) -> Result<(), String> {
    use std::io::Read;
    let bad = |e: String| {
        tr!(
            "không xoá được thiết lập máy in trong bản sao: {e}",
            "could not remove the printer settings from the copy: {e}"
        )
    };
    let file = std::fs::File::open(path).map_err(|e| bad(e.to_string()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| bad(e.to_string()))?;
    if !archive
        .file_names()
        .any(|name| name.is_ok_and(|name| is_printer_settings(&name)))
    {
        return Ok(());
    }
    let temp = path.with_extension("strip");
    let mut writer =
        zip::ZipWriter::new(std::fs::File::create(&temp).map_err(|e| bad(e.to_string()))?);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| bad(e.to_string()))?;
        let name = entry.name().map_err(|e| bad(e.to_string()))?.to_string();
        if is_printer_settings(&name) {
            continue;
        }
        let mut body = Vec::new();
        entry
            .read_to_end(&mut body)
            .map_err(|e| bad(e.to_string()))?;
        if name.starts_with("xl/worksheets/_rels/") && name.ends_with(".rels") {
            body = drop_printer_relationships(&String::from_utf8_lossy(&body)).into_bytes();
        } else if name.starts_with("xl/worksheets/") && name.ends_with(".xml") {
            body = drop_page_setup_rid(&String::from_utf8_lossy(&body)).into_bytes();
        }
        writer
            .start_file(name, options)
            .map_err(|e| bad(e.to_string()))?;
        writer.write_all(&body).map_err(|e| bad(e.to_string()))?;
    }
    writer.finish().map_err(|e| bad(e.to_string()))?;
    drop(archive);
    std::fs::rename(&temp, path).map_err(|e| bad(e.to_string()))
}

fn is_printer_settings(name: &str) -> bool {
    name.starts_with("xl/printerSettings/")
}

fn drop_printer_relationships(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<Relationship ") {
        out.push_str(&rest[..start]);
        let Some(len) = rest[start..].find('>') else {
            break;
        };
        let element = &rest[start..start + len + 1];
        if !element.contains("/printerSettings\"") {
            out.push_str(element);
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    out
}

fn drop_page_setup_rid(xml: &str) -> String {
    let Some(start) = xml.find("<pageSetup") else {
        return xml.to_string();
    };
    let Some(len) = xml[start..].find('>') else {
        return xml.to_string();
    };
    let element = &xml[start..start + len];
    let Some(id) = element.find(" r:id=\"") else {
        return xml.to_string();
    };
    let Some(close) = element[id + 7..].find('"') else {
        return xml.to_string();
    };
    let cut = start + id;
    format!("{}{}", &xml[..cut], &xml[cut + 7 + close + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_printer_settings_from_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.xlsx");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        let files = [
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><sheetData/><pageSetup paperSize="9" r:id="rId2" orientation="portrait"/></worksheet>"#,
            ),
            (
                "xl/worksheets/_rels/sheet1.xml.rels",
                r#"<Relationships><Relationship Id="rId1" Type="http://x/drawing" Target="../drawings/drawing1.xml"/><Relationship Id="rId2" Type="http://x/printerSettings" Target="../printerSettings/printerSettings1.bin"/></Relationships>"#,
            ),
            ("xl/printerSettings/printerSettings1.bin", "DEVMODE"),
        ];
        for (name, body) in files {
            zip.start_file(name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        strip_printer_settings(&path).unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        assert!(
            !archive
                .file_names()
                .any(|name| is_printer_settings(&name.unwrap()))
        );
        let read = |archive: &mut zip::ZipArchive<std::fs::File>, name: &str| {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut archive.by_name(name).unwrap(), &mut text).unwrap();
            text
        };
        assert_eq!(
            read(&mut archive, "xl/worksheets/sheet1.xml"),
            r#"<worksheet><sheetData/><pageSetup paperSize="9" orientation="portrait"/></worksheet>"#
        );
        assert_eq!(
            read(&mut archive, "xl/worksheets/_rels/sheet1.xml.rels"),
            r#"<Relationships><Relationship Id="rId1" Type="http://x/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#
        );
        // Không có printerSettings thì giữ nguyên file.
        strip_printer_settings(&path).unwrap();
    }
}
