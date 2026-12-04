use crate::tr;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{DocumentVersion, PageSetup, Part, Settings, parse_expression, token_source};
use crate::domain::{Batch, Family, Row, expiration_date, group_rows};
use crate::solution::format_number;
use crate::versions::DocVersion;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CellWrite {
    pub sheet: String,
    pub cell: String,
    pub kind: String,
    pub value: String,
    pub format: String,
    /// Ngày: giữ định dạng số đã có của ô trong template (chỉ dùng `format` khi ô là
    /// General/Text, tránh hiện số serial).
    #[serde(default)]
    pub keep_format: bool,
    /// Định dạng ô lưu trong cấu hình (áp sau khi ghi giá trị).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<crate::config::CellFormat>,
}

/// Mã định dạng ngày cho Excel: `/` được escape để Excel không đổi theo dấu
/// phân cách ngày của Windows.
pub fn excel_date_format(format: &str) -> String {
    format.replace('/', "\\/")
}

/// Thiết lập trang cần áp cho một worksheet được in.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SheetPage {
    pub sheet: String,
    pub setup: PageSetup,
}

/// Số trang Excel tính được cho một worksheet của bản sao (-1 = không đếm được).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetPages {
    pub batch: String,
    pub document: String,
    pub sheet: String,
    pub count: i64,
}

/// Giữ lại các tài liệu người dùng chọn in (chỉ số trong `plan.jobs`), theo thứ tự gốc.
pub fn select_jobs(plan: &Plan, selected: &[usize]) -> Result<Plan, String> {
    if selected.is_empty() {
        return Err(tr!(
            "Chưa chọn tài liệu nào để in",
            "No documents selected to print"
        ));
    }
    if selected.iter().any(|&i| i >= plan.jobs.len()) {
        return Err(tr!(
            "Lựa chọn tài liệu không hợp lệ; hãy xem trước lại",
            "Invalid document selection; preview again"
        ));
    }
    let wanted: BTreeSet<_> = selected.iter().copied().collect();
    let mut result = plan.clone();
    result.jobs = plan
        .jobs
        .iter()
        .enumerate()
        .filter(|(i, _)| wanted.contains(i))
        .map(|(_, job)| job.clone())
        .collect();
    Ok(result)
}

/// Cảnh báo khi các worksheet gán sub-batch của cùng một tài liệu có số trang khác nhau
/// (thường do thiết lập trang hoặc định dạng ô không đồng nhất giữa các sheet).
pub fn page_count_warnings(settings: &Settings, plan: &Plan, pages: &[SheetPages]) -> Vec<String> {
    let mut warnings = Vec::new();
    for job in &plan.jobs {
        let Some(version) = settings
            .skus
            .iter()
            .filter(|sku| sku.code == job.sku)
            .flat_map(|sku| &sku.documents)
            .filter(|doc| doc.number == job.document)
            .flat_map(|doc| &doc.versions)
            .find(|v| v.version == job.version)
        else {
            continue;
        };
        let counts: Vec<_> = pages
            .iter()
            .filter(|p| p.batch == job.batch && p.document == job.document && p.count > 0)
            .filter(|p| {
                version
                    .sheets
                    .iter()
                    .any(|s| s.name == p.sheet && s.sublot_index.is_some())
            })
            .collect();
        if counts.iter().any(|p| p.count != counts[0].count) {
            let detail = counts
                .iter()
                .map(|p| format!("{} = {}", p.sheet, p.count))
                .collect::<Vec<_>>()
                .join(", ");
            warnings.push(tr!(
                "{} / {}: các sheet sub-batch có số trang khác nhau ({detail}). Kiểm tra thiết lập trang và định dạng ô.",
                "{} / {}: the sub-batch sheets have different page counts ({detail}). Check the page setup and cell formats.",
                job.batch,
                job.document
            ));
        }
    }
    warnings
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PrintJob {
    pub sku: String,
    pub batch: String,
    pub document: String,
    pub name: String,
    pub version: String,
    pub template: String,
    pub template_hash: String,
    pub check_version: bool,
    pub version_sheet: String,
    pub version_cell: String,
    pub sheets: Vec<String>,
    pub pages: Vec<SheetPage>,
    pub writes: Vec<CellWrite>,
    #[serde(default)]
    pub duplex: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    pub revision: i64,
    pub created_on: String,
    pub jobs: Vec<PrintJob>,
    pub warnings: Vec<String>,
}

fn active<'a>(
    settings: &'a Settings,
    batch: &Batch,
) -> Result<(&'a crate::config::Sku, &'a Family), String> {
    let sku = settings
        .skus
        .iter()
        .find(|s| s.code == batch.sku)
        .ok_or_else(|| {
            tr!(
                "SKU {} chưa được cấu hình",
                "SKU {} is not configured",
                batch.sku
            )
        })?;
    let family = settings
        .families
        .iter()
        .find(|f| f.name == sku.family)
        .ok_or_else(|| {
            tr!(
                "SKU {} chưa có family hợp lệ",
                "SKU {} has no valid family",
                sku.code
            )
        })?;
    if sku.documents.is_empty() {
        return Err(tr!(
            "SKU {} chưa có tài liệu",
            "SKU {} has no documents",
            sku.code
        ));
    }
    Ok((sku, family))
}

fn version(doc: &crate::config::Document) -> Result<&DocumentVersion, String> {
    if doc.active_version.trim().is_empty() {
        return Err(tr!(
            "{} chưa chọn version hiện hành",
            "{} has no active version",
            doc.number
        ));
    }
    doc.versions
        .iter()
        .find(|v| v.version == doc.active_version)
        .ok_or_else(|| {
            tr!(
                "{}: không tìm thấy cấu hình version {}",
                "{}: version {} configuration not found",
                doc.number,
                doc.active_version
            )
        })
}

fn input_value<'a>(row: &'a Row, column: &str, allow_numeric: bool) -> Result<&'a str, String> {
    row.get(column)
        .filter(|s| !s.text.trim().is_empty())
        .ok_or_else(|| tr!("Thiếu dữ liệu cột {column}", "Missing data in column {column}"))
        .and_then(|cell| {
            if cell.numeric && !allow_numeric {
                Err(tr!("Cột {column} là số trong Excel nhưng được cấu hình là text; hãy lưu cột dạng text hoặc chọn nguồn số", "Column {column} is numeric in Excel but mapped as text; store the column as text or use a numeric source"))
            } else {
                Ok(cell.text.as_str())
            }
        })
}

fn date_value(row: &Row, family: &Family) -> Result<NaiveDate, String> {
    let value = input_value(row, "Planned Date", false)?;
    let format = match family.date_format.as_str() {
        "dd/mm/yyyy" => "%d/%m/%Y",
        "mm/dd/yyyy" => "%m/%d/%Y",
        "yyyy/mm/dd" => "%Y/%m/%d",
        _ => {
            return Err(tr!(
                "Family {} có định dạng ngày không hợp lệ",
                "Family {} has an invalid date format",
                family.name
            ));
        }
    };
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(value, format))
        .map_err(|_| {
            tr!(
                "Planned Date '{value}' không đúng định dạng ISO hoặc {}",
                "Planned Date '{value}' is not in ISO format or {}",
                family.date_format
            )
        })
}

fn number(value: &str) -> Result<String, String> {
    let n: f64 = value.trim().parse().map_err(|_| {
        tr!(
            "'{value}' không phải số hợp lệ",
            "'{value}' is not a valid number"
        )
    })?;
    if !n.is_finite() {
        return Err(tr!(
            "'{value}' không phải số hữu hạn",
            "'{value}' is not a finite number"
        ));
    }
    if value.chars().filter(char::is_ascii_digit).count() > 15 {
        return Err(tr!(
            "'{value}' vượt quá 15 chữ số; hãy dùng kiểu text để tránh mất độ chính xác trong Excel",
            "'{value}' has more than 15 digits; use text to avoid losing precision in Excel"
        ));
    }
    Ok(value.trim().to_owned())
}

/// Giá trị của một nguồn mặc định.
enum Resolved {
    Text(String),
    Number(String),
    Date(NaiveDate),
}

/// Dữ liệu dùng để lấy giá trị nguồn cho một batch / sub-batch.
struct SourceContext<'a> {
    settings: &'a Settings,
    batch: &'a Batch,
    index: usize,
    family: &'a Family,
    today: NaiveDate,
    sku_revision: Option<&'a str>,
}

impl SourceContext<'_> {
    /// Lượng dung dịch của batch (T = Batch quantity, chuyền lấy từ số lot).
    fn batch_quantity(&self) -> Result<f64, String> {
        number(input_value(&self.batch.rows[0], "Batch quantity", true)?)?
            .parse()
            .map_err(|_| tr!("Batch quantity không hợp lệ", "Invalid Batch quantity"))
    }

    /// Số nhãn túi nhôm / carton theo thông số đóng gói của SKU.
    fn labels(&self, kind: &str) -> Result<f64, String> {
        let code = &self.batch.sku;
        let sku = self
            .settings
            .skus
            .iter()
            .find(|s| &s.code == code)
            .ok_or_else(|| {
                tr!(
                    "SKU {code} chưa được cấu hình",
                    "SKU {code} is not configured"
                )
            })?;
        let quantity = self.batch_quantity()?;
        if kind == "alu_label" {
            sku.packing.alu_labels(code, quantity)
        } else {
            sku.packing.carton_labels(code, quantity)
        }
    }

    fn solution_amount(&self, solution: &str) -> Result<(String, f64), String> {
        let batch = self.batch;
        let quantity = self.batch_quantity()?;
        let c = self
            .settings
            .solutions
            .calculate(&batch.sku, &batch.number, quantity, solution)?;
        Ok((c.line, c.amount))
    }

    fn source_value(&self, kind: &str, argument: &str) -> Result<Resolved, String> {
        let SourceContext {
            batch,
            index,
            family,
            today,
            sku_revision,
            ..
        } = *self;
        let first = &batch.rows[0];
        Ok(match kind {
        "batch" => Resolved::Text(batch.number.clone()),
        "line" => Resolved::Text(self.settings.solutions.line_of_lot(&batch.number)?),
        "solution_quantity" => Resolved::Number(format_number(self.solution_amount(argument)?.1)),
        "alu_label" | "carton_label" => Resolved::Number(format_number(self.labels(kind)?)),
        "water_quantity" => {
            let (line, amount) = self.solution_amount(argument)?;
            Resolved::Number(format_number(
                self.settings.solutions.water(&line, argument, amount)?,
            ))
        }
        "sku_revision" => Resolved::Text(
            sku_revision
                .ok_or_else(|| {
                    tr!(
                        "SKU {} không có phiên bản Released trong dữ liệu Windchill; hãy Cập nhật dữ liệu phiên bản",
                        "SKU {} has no Released version in the Windchill data; update the version data",
                        batch.sku
                    )
                })?
                .to_string(),
        ),
        "mixing_batch" => Resolved::Text(input_value(first, "Mixing Lot", false)?.to_string()),
        "batch_quantity" => Resolved::Number(number(input_value(first, "Batch quantity", true)?)?),
        "sub_batch_count" => Resolved::Number(batch.rows.len().to_string()),
        "sub_batch" | "sub_batch_text" | "sub_batch_quantity" => {
            let Some(row) = batch.rows.get(index) else {
                // Sub-batch không có trong input: mọi nguồn Sub-Batch ghi N/A.
                return Ok(Resolved::Text(NOT_AVAILABLE.into()));
            };
            match kind {
                "sub_batch" => {
                    Resolved::Text(input_value(row, "Sub Batch Number", false)?.to_string())
                }
                "sub_batch_quantity" => {
                    Resolved::Number(number(input_value(row, "Sub Batch Quantity", true)?)?)
                }
                _ => {
                    let raw = input_value(row, "Sub Batch Number", false)?;
                    let prefix = format!("{}-", batch.number);
                    let suffix = raw
                        .strip_prefix(&prefix)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            tr!(
                                "Sub Batch Number {raw} không có dạng {}-...",
                                "Sub Batch Number {raw} is not in the form {}-...",
                                batch.number
                            )
                        })?;
                    Resolved::Text(suffix.to_string())
                }
            }
        }
        "manufacturing_date" => Resolved::Date(date_value(first, family)?),
        "expiry_date" => Resolved::Date(expiration_date(date_value(first, family)?, family)?),
        "issue_date" => Resolved::Date(today),
        _ => {
            return Err(tr!(
                "Loại ánh xạ {} không hợp lệ",
                "Invalid mapping type {}",
                kind
            ));
        }
    })
    }
}

/// Giá trị ghi cho các nguồn Sub-Batch khi sub-batch không tồn tại.
const NOT_AVAILABLE: &str = "N/A";

fn excel_string(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// Dạng literal trong công thức Excel.
fn formula_literal(value: Resolved) -> String {
    match value {
        Resolved::Text(text) => excel_string(&text),
        Resolved::Number(n) if n.starts_with('-') => format!("({n})"),
        Resolved::Number(n) => n,
        Resolved::Date(d) => format!("DATE({})", d.format("%Y,%-m,%-d")),
    }
}

/// Dạng chữ khi ghép vào giá trị tùy chỉnh dạng text.
fn text_literal(value: Resolved, family: &Family) -> String {
    match value {
        Resolved::Text(text) | Resolved::Number(text) => text,
        Resolved::Date(d) => {
            let format = match family.date_format.as_str() {
                "dd/mm/yyyy" => "%d/%m/%Y",
                "mm/dd/yyyy" => "%m/%d/%Y",
                _ => "%Y/%m/%d",
            };
            d.format(format).to_string()
        }
    }
}

impl SourceContext<'_> {
    /// Thay token `{Tên}` trong biểu thức (đã bỏ dấu `=` nếu là công thức).
    fn expand(&self, expression: &str, formula: bool, depth: usize) -> Result<String, String> {
        if depth > 32 {
            return Err(tr!(
                "Giá trị tùy chỉnh lồng nhau quá sâu hoặc tham chiếu vòng lặp",
                "Custom values are nested too deeply or circular"
            ));
        }
        let mut out = String::new();
        for part in parse_expression(expression) {
            match part {
                Part::Literal(text) => out.push_str(text),
                Part::Token(token) => {
                    if let Some((kind, argument)) = token_source(token) {
                        let value = self.source_value(kind, &argument)?;
                        out.push_str(&if formula {
                            formula_literal(value)
                        } else {
                            text_literal(value, self.family)
                        });
                        continue;
                    }
                    let custom = self.settings.custom(token).ok_or_else(|| {
                        tr!(
                            "Không có giá trị tùy chỉnh {token}",
                            "Custom value {token} does not exist"
                        )
                    })?;
                    let inner = custom.expression.trim();
                    match (formula, inner.strip_prefix('=')) {
                        (true, Some(body)) => {
                            out.push('(');
                            out.push_str(&self.expand(body, true, depth + 1)?);
                            out.push(')');
                        }
                        (true, None) => {
                            out.push_str(&excel_string(&self.expand(inner, false, depth + 1)?))
                        }
                        (false, Some(_)) => {
                            return Err(tr!(
                                "Giá trị tùy chỉnh dạng text không dùng được công thức {token}",
                                "A text custom value cannot use formula {token}"
                            ));
                        }
                        (false, None) => out.push_str(&self.expand(inner, false, depth + 1)?),
                    }
                }
            }
        }
        Ok(out)
    }

    /// Trả (kiểu ghi, giá trị) cho ánh xạ `custom`.
    fn resolve(&self, name: &str) -> Result<(&'static str, String), String> {
        let custom = self.settings.custom(name).ok_or_else(|| {
            tr!(
                "Không có giá trị tùy chỉnh {name}",
                "Custom value {name} does not exist"
            )
        })?;
        let expression = custom.expression.trim();
        Ok(match expression.strip_prefix('=') {
            Some(body) => ("formula", format!("={}", self.expand(body, true, 0)?)),
            None => ("text", self.expand(expression, false, 0)?),
        })
    }
}

pub fn file_hash(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| {
        tr!(
            "Không mở được template {}: {e}",
            "Could not open template {}: {e}",
            path.display()
        )
    })?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let n = file.read(&mut buffer).map_err(|e| {
            tr!(
                "Không đọc được template {}: {e}",
                "Could not read template {}: {e}",
                path.display()
            )
        })?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub(crate) fn check_workbook(path: &Path) -> Result<bool, String> {
    let file = std::fs::File::open(path).map_err(|e| {
        tr!(
            "Không mở được template: {e}",
            "Could not open the template: {e}"
        )
    })?;
    let archive = zip::ZipArchive::new(file).map_err(|e| {
        tr!(
            "Template không phải file .xlsx hợp lệ: {e}",
            "The template is not a valid .xlsx file: {e}"
        )
    })?;
    let mut external_links = false;
    for name in archive.file_names() {
        let name = name
            .map_err(|e| {
                tr!(
                    "Không đọc được cấu trúc template: {e}",
                    "Could not read the template structure: {e}"
                )
            })?
            .to_ascii_lowercase();
        if name == "xl/connections.xml" || name.starts_with("xl/querytables/") {
            return Err(tr!(
                "Template có kết nối dữ liệu tự động; không thể mở an toàn để in",
                "The template has automatic data connections; it cannot be opened safely for printing"
            ));
        }
        if name.starts_with("xl/externallinks/") {
            external_links = true;
        }
    }
    Ok(external_links)
}

pub fn prepare(
    settings: &Settings,
    revision: i64,
    batches: &[Batch],
    today: NaiveDate,
    versions: &[DocVersion],
) -> Result<Plan, String> {
    settings.validate_draft()?;
    if batches.is_empty() {
        return Err(tr!("Chưa có batch để in", "No batches to print"));
    }
    let checked = group_rows(batches.iter().flat_map(|b| b.rows.clone()).collect())?;
    if checked.len() != batches.len()
        || checked
            .iter()
            .zip(batches)
            .any(|(a, b)| a.sku != b.sku || a.number != b.number)
    {
        return Err(tr!(
            "Danh sách batch không hợp lệ; hãy nhập lại dữ liệu",
            "Invalid batch list; import the data again"
        ));
    }
    let mut jobs = Vec::new();
    let mut warnings = BTreeSet::new();
    let sku_states = settings.automation.sku_check.export_columns().states;
    for batch in &checked {
        let (sku, family) = active(settings, batch)?;
        // Revision có hiệu lực của SKU (danh sách SKU tải từ Windchill), dùng cho nguồn SKU Revision.
        let sku_revision =
            crate::versions::latest(versions, &batch.sku, &sku_states).map(|v| v.revision.as_str());
        for doc in &sku.documents {
            let v = version(doc)?;
            let context =
                |error: String| format!("Batch {} · {}: {error}", batch.number, doc.number);
            if v.sheets.is_empty() {
                return Err(context(tr!(
                    "Chưa chọn worksheet in",
                    "No print worksheets selected"
                )));
            }
            if v.mappings.is_empty() {
                return Err(context(tr!(
                    "Chưa cấu hình các ô cần điền",
                    "No cells to fill are configured"
                )));
            }
            if v.template.trim().is_empty() {
                return Err(context(tr!("Chưa chọn template", "No template selected")));
            }
            let stem = Path::new(&v.template)
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or_else(|| {
                    context(tr!(
                        "Tên file template không hợp lệ",
                        "Invalid template file name"
                    ))
                })?;
            if stem != doc.number && !stem.starts_with(&format!("{}_", doc.number)) {
                return Err(context(tr!(
                    "Tên template phải bắt đầu bằng {} hoặc {}_",
                    "The template name must start with {} or {}_",
                    doc.number,
                    doc.number
                )));
            }
            if Path::new(&v.template)
                .extension()
                .and_then(|s| s.to_str())
                .is_none_or(|s| !s.eq_ignore_ascii_case("xlsx"))
            {
                return Err(context(tr!(
                    "Template phải là file .xlsx",
                    "The template must be an .xlsx file"
                )));
            }
            let template_path = Path::new(&v.template);
            let template_hash = file_hash(template_path).map_err(&context)?;
            if check_workbook(template_path).map_err(&context)? {
                warnings.insert(tr!("{} có liên kết ngoài. Excel không cập nhật liên kết; hãy kiểm tra giá trị đã lưu trong template.", "{} has external links. Excel does not update links; check the values saved in the template.", doc.number));
            }
            if file_hash(template_path).map_err(&context)? != template_hash {
                return Err(context(tr!(
                    "Template thay đổi trong khi kiểm tra; hãy thử lại",
                    "The template changed during the check; try again"
                )));
            }
            if let Some(max) = v.max_sublots {
                if batch.rows.len() > max {
                    return Err(context(tr!(
                        "{} sub-batch vượt số lượng sub-batch đã cấu hình ({max})",
                        "{} sub-batches exceed the configured number of sub-batches ({max})",
                        batch.rows.len()
                    )));
                }
            } else if v.mappings.iter().any(|m| settings.needs_sublot(m))
                || v.sheets.iter().any(|s| s.sublot_index.is_some())
            {
                return Err(context(tr!(
                    "Chưa cấu hình số lượng sub-batch",
                    "Number of sub-batches is not configured"
                )));
            }
            for sheet in &v.sheets {
                if sheet
                    .sublot_index
                    .is_some_and(|i| v.max_sublots.is_some_and(|max| i >= max))
                {
                    return Err(context(tr!(
                        "Worksheet {} vượt số lượng sub-batch đã cấu hình",
                        "Worksheet {} exceeds the configured number of sub-batches",
                        sheet.name
                    )));
                }
                if let Some(index) = sheet.sublot_index
                    && v.mappings.iter().any(|m| {
                        m.sheet == sheet.name
                            && settings.needs_sublot(m)
                            && m.sublot_index != Some(index)
                    })
                {
                    return Err(context(tr!(
                        "Worksheet {} có ánh xạ sub-batch không khớp thứ tự sheet",
                        "Worksheet {} has sub-batch mappings that do not match the sheet's sub-batch",
                        sheet.name
                    )));
                }
                let sheet_indices: BTreeSet<_> =
                    v.sheets.iter().filter_map(|s| s.sublot_index).collect();
                if !sheet_indices.is_empty() {
                    for index in 0..batch.rows.len() {
                        if !sheet_indices.contains(&index) {
                            return Err(context(tr!(
                                "Chưa chọn worksheet in cho sub-batch {}",
                                "No print worksheet selected for sub-batch {}",
                                index + 1
                            )));
                        }
                    }
                }
            }
            let printed: Vec<_> = v
                .sheets
                .iter()
                .filter(|s| s.sublot_index.is_none_or(|i| i < batch.rows.len()))
                .collect();
            let sheets: Vec<_> = printed.iter().map(|s| s.name.clone()).collect();
            let pages: Vec<_> = printed
                .iter()
                .filter_map(|s| {
                    s.page.as_ref().map(|setup| SheetPage {
                        sheet: s.name.clone(),
                        setup: setup.clone(),
                    })
                })
                .collect();
            if sheets.is_empty() {
                return Err(context(tr!(
                    "Không có worksheet phù hợp để in",
                    "No suitable worksheets to print"
                )));
            }
            let mut coverage: BTreeMap<(&str, String), BTreeSet<usize>> = BTreeMap::new();
            for m in &v.mappings {
                if settings.needs_sublot(m) {
                    let index = m.sublot_index.ok_or_else(|| {
                        context(tr!(
                            "Ô {} thiếu thứ tự sub-batch",
                            "Cell {} is missing a sub-batch number",
                            m.cell
                        ))
                    })?;
                    if v.max_sublots.is_some_and(|max| index >= max) {
                        return Err(context(tr!(
                            "Ô {} vượt số lượng sub-batch đã cấu hình",
                            "Cell {} exceeds the configured number of sub-batches",
                            m.cell
                        )));
                    }
                    let key = if m.kind == "custom" {
                        m.argument.trim().to_lowercase()
                    } else {
                        m.argument.clone()
                    };
                    let indices = coverage.entry((&m.kind, key)).or_default();
                    if v.sheets.iter().any(|sheet| sheet.name == m.sheet) {
                        indices.insert(index);
                    }
                }
            }
            for ((kind, arg), indices) in coverage {
                for i in 0..batch.rows.len() {
                    if !indices.contains(&i) {
                        return Err(context(tr!(
                            "Thiếu ánh xạ {kind} {arg} cho sub-batch {}",
                            "Missing {kind} {arg} mapping for sub-batch {}",
                            i + 1
                        )));
                    }
                }
            }
            let mut writes = Vec::new();
            for m in &v.mappings {
                if v.sheets
                    .iter()
                    .find(|s| s.name == m.sheet)
                    .is_some_and(|s| s.sublot_index.is_some_and(|i| i >= batch.rows.len()))
                {
                    continue;
                }
                let index = m.sublot_index.unwrap_or(0);
                let source = SourceContext {
                    settings,
                    batch,
                    index,
                    family,
                    today,
                    sku_revision,
                };
                let (kind, value) = match m.kind.as_str() {
                    "custom" => source
                        .resolve(&m.argument)
                        .map_err(|error| context(format!("{}!{}: {error}", m.sheet, m.cell)))?,
                    "text" | "number" => {
                        if m.argument.trim().is_empty() {
                            return Err(context(tr!(
                                "Ô {}!{} chưa có giá trị (cấu hình Text/Number)",
                                "Cell {}!{} has no value (Text/Number setting)",
                                m.sheet,
                                m.cell
                            )));
                        }
                        if m.kind == "number" {
                            ("number", number(&m.argument).map_err(&context)?)
                        } else {
                            ("text", m.argument.clone())
                        }
                    }
                    "formula" => ("formula", m.argument.clone()),
                    other => {
                        match source
                            .source_value(other, &m.argument)
                            .map_err(|error| context(format!("{}!{}: {error}", m.sheet, m.cell)))?
                        {
                            Resolved::Text(text) => ("text", text),
                            Resolved::Number(n) => ("number", n),
                            Resolved::Date(d) => ("date", d.to_string()),
                        }
                    }
                };
                // Issue Date theo định dạng của ô trong template, trừ khi ánh xạ đặt
                // Number format riêng; các ngày khác theo định dạng của Family.
                let own_format = m
                    .format
                    .as_ref()
                    .map(|f| f.number_format.trim())
                    .filter(|f| !f.is_empty());
                let (format, keep_format) = match (m.kind.as_str(), own_format) {
                    ("issue_date", Some(own)) => (own.to_string(), false),
                    ("issue_date", None) => (excel_date_format(&family.date_format), true),
                    _ => (excel_date_format(&family.date_format), false),
                };
                writes.push(CellWrite {
                    sheet: m.sheet.clone(),
                    cell: m.cell.clone(),
                    kind: kind.into(),
                    value,
                    format,
                    keep_format,
                    style: m.format.clone(),
                });
            }
            jobs.push(PrintJob {
                sku: batch.sku.clone(),
                batch: batch.number.clone(),
                document: doc.number.clone(),
                name: doc.name.clone(),
                version: v.version.clone(),
                template: v.template.clone(),
                template_hash,
                check_version: v.check_version,
                version_sheet: v.version_sheet.clone(),
                version_cell: v.version_cell.clone(),
                sheets,
                pages,
                writes,
                duplex: v.duplex.clone(),
            });
        }
    }
    Ok(Plan {
        revision,
        created_on: today.to_string(),
        jobs,
        warnings: warnings.into_iter().collect(),
    })
}

pub fn prepare_today(
    settings: &Settings,
    revision: i64,
    batches: &[Batch],
    versions: &[DocVersion],
) -> Result<Plan, String> {
    prepare(
        settings,
        revision,
        batches,
        Local::now().date_naive(),
        versions,
    )
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::config::Mapping;

    #[test]
    fn numeric_cell_requires_numeric_mapping() {
        let mut row = Row::new();
        row.insert(
            "Mã".into(),
            crate::domain::InputValue {
                text: "123".into(),
                numeric: true,
            },
        );
        assert!(input_value(&row, "Mã", false).is_err());
        assert_eq!(input_value(&row, "Mã", true).unwrap(), "123");
        assert!(number("1234567890123456").is_err());
    }

    #[test]
    fn resolves_batch_and_sub_batch_sources() {
        use crate::config::{Document, DocumentVersion, PrintSheet, Sku};
        use crate::domain::InputValue;
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("D1.xlsx");
        let mut archive = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        archive
            .start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        archive.write_all(b"<Types/>").unwrap();
        archive.finish().unwrap();
        let map = |cell: &str, kind: &str, argument: &str, index: Option<usize>| Mapping {
            sheet: "Sheet1".into(),
            cell: cell.into(),
            kind: kind.into(),
            argument: argument.into(),
            sublot_index: index,
            ..Default::default()
        };
        let config = Settings {
            families: vec![Family {
                name: "F".into(),
                date_format: "yyyy/mm/dd".into(),
                ..Default::default()
            }],
            skus: vec![Sku {
                code: "SKU".into(),
                family: "F".into(),
                documents: vec![Document {
                    number: "D1".into(),
                    active_version: "A".into(),
                    versions: vec![DocumentVersion {
                        version: "A".into(),
                        template: path.to_str().unwrap().into(),
                        max_sublots: Some(3),
                        sheets: vec![PrintSheet {
                            name: "Sheet1".into(),
                            sublot_index: None,
                            page: Some(PageSetup {
                                fit: "pages".into(),
                                fit_wide: Some(1),
                                ..Default::default()
                            }),
                        }],
                        mappings: vec![
                            map("A1", "batch", "", None),
                            map("A2", "mixing_batch", "", None),
                            map("A3", "batch_quantity", "", None),
                            map("A4", "issue_date", "", None),
                            map("A5", "text", "OK", None),
                            map("A6", "number", "", None),
                            map("A7", "sub_batch_count", "", None),
                            map("A8", "custom", "Count", None),
                            map("B1", "sub_batch", "", Some(0)),
                            map("B2", "sub_batch", "", Some(1)),
                            map("B3", "sub_batch", "", Some(2)),
                            map("C1", "sub_batch_text", "", Some(0)),
                            map("C2", "sub_batch_text", "", Some(1)),
                            map("C3", "sub_batch_text", "", Some(2)),
                            map("D1", "sub_batch_quantity", "", Some(0)),
                            map("D2", "sub_batch_quantity", "", Some(1)),
                            map("D3", "sub_batch_quantity", "", Some(2)),
                            map("E1", "custom", "Buffer", None),
                            map("E2", "custom", "label", Some(1)),
                            map("E3", "custom", "Label", Some(2)),
                            map("E4", "custom", "Nested", Some(0)),
                            map("E6", "custom", "Label", Some(0)),
                            map("E7", "custom", "Nested", Some(1)),
                            map("E5", "custom", "Dates", None),
                            map("F1:G3", "formula", "=B1", None),
                            map("H1", "sku_revision", "", None),
                            map("H2", "custom", "Rev", None),
                        ],
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            custom_values: [
                ("Buffer", "={Batch Quantity}*5%"),
                ("Label", "{Batch}/{Sub-Batch (text)} \"{Mixing Batch}\""),
                ("Nested", "=IF($C$1=\"A\",{Buffer},{Label})"),
                ("Dates", "={Issue Date}+1"),
                ("Rev", "Rev {SKU Revision}"),
                ("Count", "={Sub-Batch Count}*10"),
            ]
            .into_iter()
            .map(|(name, expression)| crate::config::CustomValue {
                name: name.into(),
                expression: expression.into(),
                ..Default::default()
            })
            .collect(),
            ..Default::default()
        };
        let row = |sub: &str, quantity: &str| -> Row {
            [
                ("Finished Goods Catalog", "SKU"),
                ("Batch Number", "B"),
                ("Sub Batch Number", sub),
                ("Mixing Lot", "M01"),
                ("Batch quantity", "200"),
                ("Sub Batch Quantity", quantity),
            ]
            .into_iter()
            .map(|(key, value)| (key.into(), InputValue::from(value)))
            .collect()
        };
        let batches = group_rows(vec![row("B-BA", "120"), row("B-BB", "80")]).unwrap();
        let version = |number: &str, version: &str, state: &str| DocVersion {
            number: number.into(),
            version: version.into(),
            revision: crate::versions::revision(version),
            state: state.into(),
        };
        let versions = vec![
            version("SKU", "C.33 (Design)", "Released"),
            version("SKU", "D.1 (Design)", "In Work"),
            version("OTHER", "Z.1", "Released"),
        ];
        let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let error = prepare(&config, 1, &batches, today, &versions).unwrap_err();
        assert!(error.contains("Sheet1!A6 chưa có giá trị"), "{error}");
        let mut config = config;
        let mappings = &mut config.skus[0].documents[0].versions[0].mappings;
        mappings
            .iter_mut()
            .find(|m| m.cell == "A6")
            .unwrap()
            .argument = "abc".into();
        assert!(
            prepare(&config, 1, &batches, today, &versions)
                .unwrap_err()
                .contains("không phải số")
        );
        let mappings = &mut config.skus[0].documents[0].versions[0].mappings;
        let a6 = mappings.iter_mut().find(|m| m.cell == "A6").unwrap();
        a6.argument = "12.5".into();
        a6.format = Some(crate::config::CellFormat {
            font_size: Some(14.0),
            h_align: "center".into(),
            ..Default::default()
        });
        let plan = prepare(&config, 1, &batches, today, &versions).unwrap();
        let a6 = plan.jobs[0].writes.iter().find(|w| w.cell == "A6").unwrap();
        assert_eq!(a6.style.as_ref().and_then(|s| s.font_size), Some(14.0));
        let a4 = plan.jobs[0].writes.iter().find(|w| w.cell == "A4").unwrap();
        assert_eq!(
            (a4.format.as_str(), a4.style.is_none(), a4.keep_format),
            ("yyyy\\/mm\\/dd", true, true)
        );
        let a1 = plan.jobs[0].writes.iter().find(|w| w.cell == "A1").unwrap();
        assert!(!a1.keep_format);
        let mut own = config.clone();
        own.skus[0].documents[0].versions[0]
            .mappings
            .iter_mut()
            .find(|m| m.cell == "A4")
            .unwrap()
            .format = Some(crate::config::CellFormat {
            number_format: "d-mmm-yy".into(),
            ..Default::default()
        });
        let own = prepare(&own, 1, &batches, today, &versions).unwrap();
        let a4 = own.jobs[0].writes.iter().find(|w| w.cell == "A4").unwrap();
        assert_eq!((a4.format.as_str(), a4.keep_format), ("d-mmm-yy", false));
        let value = |cell: &str| {
            let w = plan.jobs[0].writes.iter().find(|w| w.cell == cell).unwrap();
            (w.kind.clone(), w.value.clone())
        };
        let pair = |kind: &str, value: &str| (kind.to_string(), value.to_string());
        assert_eq!(value("A1"), pair("text", "B"));
        assert_eq!(value("A2"), pair("text", "M01"));
        assert_eq!(value("A3"), pair("number", "200"));
        assert_eq!(value("A4"), pair("date", "2026-01-01"));
        assert_eq!(value("A5"), pair("text", "OK"));
        assert_eq!(value("A6"), pair("number", "12.5"));
        assert_eq!(value("B2"), pair("text", "B-BB"));
        assert_eq!(value("C1"), pair("text", "BA"));
        assert_eq!(value("D2"), pair("number", "80"));
        assert_eq!(value("B3"), pair("text", "N/A"));
        assert_eq!(value("C3"), pair("text", "N/A"));
        assert_eq!(value("D3"), pair("text", "N/A"));
        assert_eq!(value("E1"), pair("formula", "=200*5%"));
        assert_eq!(value("E2"), pair("text", "B/BB \"M01\""));
        assert_eq!(value("E3"), pair("text", "B/N/A \"M01\""));
        assert_eq!(value("A7"), pair("number", "2"));
        assert_eq!(value("A8"), pair("formula", "=2*10"));
        assert_eq!(
            value("E4"),
            pair("formula", "=IF($C$1=\"A\",(200*5%),\"B/BA \"\"M01\"\"\")")
        );
        assert_eq!(value("E5"), pair("formula", "=DATE(2026,1,1)+1"));
        assert_eq!(value("E6"), pair("text", "B/BA \"M01\""));
        assert_eq!(value("F1:G3"), pair("formula", "=B1"));
        assert_eq!(value("H1"), pair("text", "C"));
        assert_eq!(value("H2"), pair("text", "Rev C"));
        // SKU chưa có bản Released → không cho in.
        let missing = prepare(
            &config,
            1,
            &batches,
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            &versions[1..],
        )
        .unwrap_err();
        assert!(missing.contains("SKU SKU"), "{missing}");
        assert_eq!(plan.jobs[0].pages.len(), 1);
        assert_eq!(plan.jobs[0].pages[0].sheet, "Sheet1");
        assert_eq!(plan.jobs[0].pages[0].setup.fit_wide, Some(1));
    }

    #[test]
    fn warns_when_sub_batch_sheets_have_different_page_counts() {
        use crate::config::{Document, DocumentVersion, PrintSheet, Sku};
        let sheet = |name: &str, index: Option<usize>| PrintSheet {
            name: name.into(),
            sublot_index: index,
            page: None,
        };
        let settings = Settings {
            skus: vec![Sku {
                code: "SKU".into(),
                documents: vec![Document {
                    number: "D1".into(),
                    versions: vec![DocumentVersion {
                        version: "A".into(),
                        sheets: vec![
                            sheet("Cover", None),
                            sheet("S1", Some(0)),
                            sheet("S2", Some(1)),
                        ],
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let plan = Plan {
            revision: 1,
            created_on: String::new(),
            jobs: vec![PrintJob {
                sku: "SKU".into(),
                batch: "B1".into(),
                document: "D1".into(),
                name: String::new(),
                version: "A".into(),
                template: String::new(),
                template_hash: String::new(),
                check_version: false,
                version_sheet: String::new(),
                version_cell: String::new(),
                sheets: vec!["Cover".into(), "S1".into(), "S2".into()],
                pages: Vec::new(),
                writes: Vec::new(),
                duplex: String::new(),
            }],
            warnings: Vec::new(),
        };
        let pages = |counts: [i64; 3]| -> Vec<SheetPages> {
            ["Cover", "S1", "S2"]
                .iter()
                .zip(counts)
                .map(|(sheet, count)| SheetPages {
                    batch: "B1".into(),
                    document: "D1".into(),
                    sheet: (*sheet).into(),
                    count,
                })
                .collect()
        };
        // Sheet không gán sub-batch được phép khác số trang.
        assert!(page_count_warnings(&settings, &plan, &pages([1, 4, 4])).is_empty());
        let warnings = page_count_warnings(&settings, &plan, &pages([1, 4, 5]));
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("S2 = 5"));
        // Không đếm được (-1) thì bỏ qua.
        assert!(page_count_warnings(&settings, &plan, &pages([1, 4, -1])).is_empty());

        let mut plan = plan;
        for document in ["D2", "D3"] {
            let mut job = plan.jobs[0].clone();
            job.document = document.into();
            plan.jobs.push(job);
        }
        let documents = |p: &Plan| {
            p.jobs
                .iter()
                .map(|j| j.document.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            documents(&select_jobs(&plan, &[2, 0, 2]).unwrap()),
            ["D1", "D3"]
        );
        assert!(select_jobs(&plan, &[]).is_err());
        assert!(select_jobs(&plan, &[3]).is_err());
    }

    #[test]
    fn resolves_solution_sources_from_lot_and_batch_quantity() {
        use crate::config::{CustomValue, Document, DocumentVersion, PrintSheet, Sku};
        use crate::domain::InputValue;
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("D1.xlsx");
        let mut archive = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        archive
            .start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        archive.write_all(b"<Types/>").unwrap();
        archive.finish().unwrap();
        let map = |cell: &str, kind: &str, argument: &str| Mapping {
            sheet: "Sheet1".into(),
            cell: cell.into(),
            kind: kind.into(),
            argument: argument.into(),
            ..Default::default()
        };
        let mut config = Settings {
            families: vec![Family {
                name: "F".into(),
                date_format: "yyyy/mm/dd".into(),
                ..Default::default()
            }],
            skus: vec![Sku {
                code: "51XY456E01".into(),
                family: "F".into(),
                documents: vec![Document {
                    number: "D1".into(),
                    active_version: "A".into(),
                    versions: vec![DocumentVersion {
                        version: "A".into(),
                        template: path.to_str().unwrap().into(),
                        sheets: vec![PrintSheet {
                            name: "Sheet1".into(),
                            ..Default::default()
                        }],
                        mappings: vec![
                            map("A1", "line", ""),
                            map("A2", "solution_quantity", "SOL1"),
                            map("A3", "water_quantity", "sol1"),
                            map("A4", "custom", "Mix"),
                        ],
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            custom_values: vec![CustomValue {
                name: "Mix".into(),
                expression: "{Line}: {Solution SOL1} + {water sol1}".into(),
                ..Default::default()
            }],
            solutions: crate::solution::tests::sample(),
            ..Default::default()
        };
        let batches = |lot: &str| {
            let row: Row = [
                ("Finished Goods Catalog", "51XY456E01"),
                ("Batch Number", lot),
                ("Sub Batch Number", "S1"),
                ("Batch quantity", "10500"),
            ]
            .into_iter()
            .map(|(key, value)| (key.into(), InputValue::from(value)))
            .collect();
            group_rows(vec![row]).unwrap()
        };
        let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let plan = prepare(&config, 1, &batches("261125A151"), today, &[]).unwrap();
        let value = |cell: &str| {
            let w = plan.jobs[0].writes.iter().find(|w| w.cell == cell).unwrap();
            (w.kind.as_str(), w.value.as_str())
        };
        assert_eq!(value("A1"), ("text", "BB1"));
        assert_eq!(value("A2"), ("number", "1000"));
        assert_eq!(value("A3"), ("number", "974"));
        assert_eq!(value("A4"), ("text", "BB1: 1000 + 974"));
        // Chuyền BB2 không có lượng giảm → lỗi nêu rõ ô.
        let error = prepare(&config, 1, &batches("261125B151"), today, &[]).unwrap_err();
        assert!(
            error.contains("Sheet1!A2") && error.contains("BB2"),
            "{error}"
        );
        // Dung dịch chưa khai báo → cấu hình không hợp lệ.
        config.skus[0].documents[0].versions[0].mappings[1].argument = "SOL9".into();
        assert!(prepare(&config, 1, &batches("261125A151"), today, &[]).is_err());
        config.skus[0].documents[0].versions[0].mappings[1].argument = "SOL1".into();
        config.custom_values[0].expression = "{Solution SOL9}".into();
        assert!(config.validate_draft().is_err());

        // Nhãn túi nhôm / carton theo thông số đóng gói của SKU (Batch quantity 10500).
        config.custom_values[0].expression = "{Alu Label}/{Carton Label}".into();
        config.skus[0].documents[0].versions[0].mappings = vec![
            map("B1", "alu_label", ""),
            map("B2", "carton_label", ""),
            map("B3", "custom", "Mix"),
        ];
        let error = prepare(&config, 1, &batches("261125A151"), today, &[]).unwrap_err();
        assert!(error.contains("51XY456E01"), "{error}");
        config.skus[0].packing = crate::config::Packing {
            kits_per_bag: Some(8),
            bags_per_carton: Some(2),
            alu_buffer: Some(0.99),
            carton_buffer: Some(0.99),
        };
        let plan = prepare(&config, 1, &batches("261125A151"), today, &[]).unwrap();
        let value = |cell: &str| {
            let w = plan.jobs[0].writes.iter().find(|w| w.cell == cell).unwrap();
            (w.kind.clone(), w.value.clone())
        };
        assert_eq!(value("B1"), ("number".into(), "1300".into()));
        assert_eq!(value("B2"), ("number".into(), "1300".into()));
        assert_eq!(value("B3"), ("text".into(), "1300/1300".into()));
    }
}
