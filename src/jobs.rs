use crate::tr;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{DocumentVersion, PageSetup, Part, Settings, parse_expression, token_source};
use crate::date_format;
use crate::domain::{
    Batch, BatchScope, Family, INPUT_FORMATS, Row, expiration_date, group_rows, in_scope,
};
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
    /// Số trang khai báo của từng sheet trong `sheets`; trống khi chưa khai báo đủ.
    #[serde(default)]
    pub page_counts: Vec<u32>,
    /// Issue Date ghi trong tài liệu (`YYYY-MM-DD`).
    #[serde(default)]
    pub issue_date: String,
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
    let Some((name, format)) = INPUT_FORMATS
        .iter()
        .find(|(name, _)| *name == family.input_format())
    else {
        return Err(tr!(
            "Family {} có định dạng đọc Planned Date không hợp lệ",
            "Family {} has an invalid Planned Date input format",
            family.name
        ));
    };
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(value, format))
        .map_err(|_| {
            tr!(
                "Planned Date '{value}' không đúng định dạng ISO hoặc {name}",
                "Planned Date '{value}' is not in ISO format or {name}"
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
    /// Issue Date của tài liệu (hôm nay, hoặc ngày gốc khi in lại).
    issue_date: NaiveDate,
    sku_revision: Option<&'a str>,
    /// Để trống Mixing Lot để ghi tay sau.
    blank_mixing: bool,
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
            issue_date,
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
        "mixing_batch" if self.blank_mixing => Resolved::Text(String::new()),
        "mixing_batch" => Resolved::Text(input_value(first, "Mixing Lot", false)?.to_string()),
        "batch_quantity" => Resolved::Number(number(input_value(first, "Batch quantity", true)?)?),
        "sub_batch_count" => Resolved::Number(batch.rows.len().to_string()),
        "min_sub_batch_quantity" | "max_sub_batch_quantity" => {
            let mut quantities = Vec::with_capacity(batch.rows.len());
            for row in &batch.rows {
                let text = number(input_value(row, "Sub Batch Quantity", true)?)?;
                quantities.push(text.parse::<f64>().map_err(|_| {
                    tr!("Sub Batch Quantity không hợp lệ", "Invalid Sub Batch Quantity")
                })?);
            }
            let pick = if kind == "min_sub_batch_quantity" { f64::min } else { f64::max };
            let value = quantities.into_iter().reduce(pick).ok_or_else(|| {
                tr!("Batch không có sub-batch", "The batch has no sub-batches")
            })?;
            Resolved::Number(format_number(value))
        }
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
        "issue_date" => Resolved::Date(issue_date),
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
fn text_literal(value: Resolved, date_format: &str) -> Result<String, String> {
    match value {
        Resolved::Text(text) | Resolved::Number(text) => Ok(text),
        Resolved::Date(d) => date_format::render(d, date_format),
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
                            text_literal(value, self.family.output_format(kind))?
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

/// Lập kế hoạch in; `scope` = tài liệu được chọn của từng batch (`None` = tất cả). Tài liệu
/// ngoài phạm vi không bị đụng tới nên không cần cấu hình đầy đủ.
pub fn prepare(
    settings: &Settings,
    revision: i64,
    batches: &[Batch],
    today: NaiveDate,
    versions: &[DocVersion],
    scope: Option<&[BatchScope]>,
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
        let batch_scope = scope.and_then(|s| s.iter().find(|s| s.batch == batch.number));
        // SKU chưa cấu hình không có tài liệu để chọn: vẫn báo lỗi thay vì bỏ qua batch.
        if scope.is_some()
            && batch_scope.is_none_or(|s| s.documents.is_empty())
            && settings.skus.iter().any(|s| s.code == batch.sku)
        {
            continue;
        }
        let blank_mixing = batch_scope.is_some_and(|s| s.blank_mixing);
        let (sku, family) = active(settings, batch)?;
        // Revision có hiệu lực của SKU (danh sách SKU tải từ Windchill), dùng cho nguồn SKU Revision.
        let sku_revision =
            crate::versions::latest(versions, &batch.sku, &sku_states).map(|v| v.revision.as_str());
        for doc in &sku.documents {
            let Some(doc_scope) = in_scope(scope, &batch.number, &doc.number) else {
                continue;
            };
            let issue_date = doc_scope.issue_date.unwrap_or(today);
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
                        "dữ liệu có {} sub-batch nhưng cấu hình chỉ cho tối đa {max}. Vào cấu hình version của tài liệu, tăng Number of sub-batches rồi thêm worksheet và ánh xạ cho các sub-batch còn thiếu",
                        "the data has {} sub-batches but at most {max} are configured. In the document version settings, raise Number of sub-batches, then add the worksheets and mappings for the missing sub-batches",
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
                let sublots = sheet.sublots();
                if sublots
                    .as_ref()
                    .is_some_and(|s| v.max_sublots.is_some_and(|max| *s.end() >= max))
                {
                    return Err(context(tr!(
                        "Worksheet {} vượt số lượng sub-batch đã cấu hình",
                        "Worksheet {} exceeds the configured number of sub-batches",
                        sheet.name
                    )));
                }
                if let Some(sublots) = &sublots
                    && let Some(m) = v.mappings.iter().find(|m| {
                        m.sheet == sheet.name
                            && settings.needs_sublot(m)
                            && m.sublot_index.is_none_or(|i| !sublots.contains(&i))
                    })
                {
                    return Err(context(tr!(
                        "Worksheet {}: ô {} ánh xạ sub-batch nằm ngoài các sub-batch đã khai báo cho sheet",
                        "Worksheet {}: cell {} is mapped to a sub-batch outside those declared for the sheet",
                        sheet.name,
                        m.cell
                    )));
                }
                let sheet_indices: BTreeSet<_> = v
                    .sheets
                    .iter()
                    .filter_map(|s| s.sublots())
                    .flatten()
                    .collect();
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
            let page_counts: Vec<u32> = printed
                .iter()
                .map(|s| s.page_count)
                .collect::<Option<_>>()
                .unwrap_or_default();
            if printed.len() > 1 && page_counts.is_empty() {
                warnings.insert(tr!(
                    "{} {}: chưa khai báo đủ số trang của các sheet nên tổng số trang có thể sai. Vào cấu hình tài liệu, bấm Đọc số trang.",
                    "{} {}: the page counts of its sheets are not all declared, so the total may be wrong. Open the document settings and click Read page counts.",
                    doc.number,
                    v.version
                ));
            }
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
                    issue_date,
                    sku_revision,
                    blank_mixing,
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
                    (source, _) => (
                        date_format::to_excel(family.output_format(source)).map_err(&context)?,
                        source == "issue_date",
                    ),
                };
                // Giá trị rỗng (Mixing Lot để trống): xóa nội dung ô.
                let kind = if kind == "text" && value.is_empty() {
                    "clear"
                } else {
                    kind
                };
                if blank_mixing
                    && (m.kind == "mixing_batch"
                        || m.kind == "custom"
                            && settings.custom_uses(&m.argument, |k| k == "mixing_batch"))
                {
                    warnings.insert(tr!(
                        "Batch {}: Mixing Lot để trống trong {}; cần ghi tay sau khi in.",
                        "Batch {}: Mixing Lot is left blank in {}; fill it in by hand after printing.",
                        batch.number,
                        doc.number
                    ));
                }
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
                page_counts,
                issue_date: issue_date.to_string(),
            });
        }
    }
    if jobs.is_empty() {
        return Err(tr!(
            "Chưa chọn tài liệu nào để kiểm tra",
            "No documents selected to check"
        ));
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
    scope: Option<&[BatchScope]>,
) -> Result<Plan, String> {
    prepare(
        settings,
        revision,
        batches,
        Local::now().date_naive(),
        versions,
        scope,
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
                            sublot_last: None,
                            page: Some(PageSetup {
                                fit: "pages".into(),
                                fit_wide: Some(1),
                                ..Default::default()
                            }),
                            page_count: None,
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
                            map("A9", "min_sub_batch_quantity", "", None),
                            map("A10", "max_sub_batch_quantity", "", None),
                            map("A11", "custom", "Spread", None),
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
                (
                    "Spread",
                    "={Max Sub-Batch Quantity}-{Min Sub-Batch Quantity}",
                ),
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
        let error = prepare(&config, 1, &batches, today, &versions, None).unwrap_err();
        assert!(error.contains("Sheet1!A6 chưa có giá trị"), "{error}");
        let mut config = config;
        let mappings = &mut config.skus[0].documents[0].versions[0].mappings;
        mappings
            .iter_mut()
            .find(|m| m.cell == "A6")
            .unwrap()
            .argument = "abc".into();
        assert!(
            prepare(&config, 1, &batches, today, &versions, None)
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
        let plan = prepare(&config, 1, &batches, today, &versions, None).unwrap();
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
        let own = prepare(&own, 1, &batches, today, &versions, None).unwrap();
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
        assert_eq!(value("A9"), pair("number", "80"));
        assert_eq!(value("A10"), pair("number", "120"));
        assert_eq!(value("A11"), pair("formula", "=120-80"));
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
            None,
        )
        .unwrap_err();
        assert!(missing.contains("SKU SKU"), "{missing}");
        assert_eq!(plan.jobs[0].pages.len(), 1);
        assert_eq!(plan.jobs[0].pages[0].sheet, "Sheet1");
        assert_eq!(plan.jobs[0].pages[0].setup.fit_wide, Some(1));

        // Phạm vi in: tài liệu không chọn (chưa cấu hình) được bỏ qua; Mixing Lot để trống.
        use crate::domain::DocumentScope;
        config.skus[0].documents.push(Document {
            number: "D2".into(),
            ..Default::default()
        });
        let mut batches = batches;
        for row in &mut batches[0].rows {
            row.remove("Mixing Lot");
        }
        assert!(prepare(&config, 1, &batches, today, &versions, None).is_err());
        let mut scope = vec![BatchScope {
            batch: "B".into(),
            documents: vec![DocumentScope {
                number: "D1".into(),
                issue_date: NaiveDate::from_ymd_opt(2025, 12, 30),
            }],
            blank_mixing: false,
        }];
        let error = prepare(&config, 1, &batches, today, &versions, Some(&scope)).unwrap_err();
        assert!(error.contains("Mixing Lot"), "{error}");
        scope[0].blank_mixing = true;
        let plan = prepare(&config, 1, &batches, today, &versions, Some(&scope)).unwrap();
        assert_eq!(plan.jobs.len(), 1);
        assert_eq!(
            (plan.created_on.as_str(), plan.jobs[0].issue_date.as_str()),
            ("2026-01-01", "2025-12-30")
        );
        assert!(plan.warnings.iter().any(|w| w.contains("Mixing Lot")));
        let value = |cell: &str| {
            let w = plan.jobs[0].writes.iter().find(|w| w.cell == cell).unwrap();
            (w.kind.clone(), w.value.clone())
        };
        assert_eq!(value("A2"), pair("clear", ""));
        assert_eq!(value("A4"), pair("date", "2025-12-30"));
        assert_eq!(value("E2"), pair("text", "B/BB \"\""));
        assert_eq!(
            value("E4"),
            pair("formula", "=IF($C$1=\"A\",(200*5%),\"B/BA \"\"\"\"\")")
        );
        scope[0].documents.clear();
        assert!(prepare(&config, 1, &batches, today, &versions, Some(&scope)).is_err());
        config.skus[0].code = "OTHER".into();
        let error = prepare(&config, 1, &batches, today, &versions, Some(&scope)).unwrap_err();
        assert!(error.contains("SKU SKU"), "{error}");
    }

    #[test]
    fn page_total_follows_printed_sub_batches_and_dates_use_own_formats() {
        use crate::config::{CustomValue, Document, DocumentVersion, PrintSheet, Sku};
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
            sheet: "S1".into(),
            cell: cell.into(),
            kind: kind.into(),
            argument: argument.into(),
            ..Default::default()
        };
        let mut config = Settings {
            families: vec![Family {
                name: "F".into(),
                months: Some(12),
                input_format: "dd/mm/yyyy".into(),
                date_format: "dd-mmm-yyyy".into(),
                expiry_format: "mm.yyyy".into(),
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
                        max_sublots: Some(8),
                        sheets: (0..8)
                            .map(|i| PrintSheet {
                                name: format!("S{}", i + 1),
                                sublot_index: Some(i),
                                page_count: Some(4),
                                ..Default::default()
                            })
                            .collect(),
                        mappings: vec![
                            map("A1", "manufacturing_date", ""),
                            map("A2", "expiry_date", ""),
                            map("A3", "custom", "Both"),
                        ],
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            custom_values: vec![CustomValue {
                name: "Both".into(),
                expression: "{Manufacturing Date} | {Expiry Date}".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let batches = |subs: usize| {
            let rows = (0..subs)
                .map(|i| {
                    [
                        ("Finished Goods Catalog", "SKU".to_string()),
                        ("Batch Number", "B".to_string()),
                        ("Sub Batch Number", format!("B-{i}")),
                        ("Planned Date", "05/03/2026".to_string()),
                    ]
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v.as_str().into()))
                    .collect::<Row>()
                })
                .collect();
            group_rows(rows).unwrap()
        };
        let today = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        for (subs, total) in [(8, 32), (6, 24)] {
            let plan = prepare(&config, 1, &batches(subs), today, &[], None).unwrap();
            assert_eq!(plan.jobs[0].sheets.len(), subs);
            assert_eq!(plan.jobs[0].page_counts.iter().sum::<u32>(), total);
            assert!(plan.warnings.is_empty());
        }
        let plan = prepare(&config, 1, &batches(6), today, &[], None).unwrap();
        let writes = &plan.jobs[0].writes;
        assert_eq!(
            (writes[0].value.as_str(), writes[0].format.as_str()),
            ("2026-03-05", "[$-409]dd-mmm-yyyy")
        );
        assert_eq!(
            (writes[1].value.as_str(), writes[1].format.as_str()),
            ("2027-03-05", "mm\\.yyyy")
        );
        assert_eq!(writes[2].value, "05-Mar-2026 | 03.2027");
        // Thiếu khai báo của một sheet được in → quay về cách đếm cũ kèm cảnh báo.
        config.skus[0].documents[0].versions[0].sheets[5].page_count = None;
        let plan = prepare(&config, 1, &batches(6), today, &[], None).unwrap();
        assert!(plan.jobs[0].page_counts.is_empty() && plan.warnings.len() == 1);
    }

    #[test]
    fn prints_grouped_sub_batch_sheets_by_input_count() {
        use crate::config::{Document, DocumentVersion, Mapping, PrintSheet, Sku};
        use std::io::Write;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("D1.xlsx");
        let mut archive = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        archive
            .start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        archive.write_all(b"<Types/>").unwrap();
        archive.finish().unwrap();
        // `max` sub-batch, mỗi sheet `size` sub, mỗi sheet 2 trang.
        let config = |max: usize, size: usize| Settings {
            families: vec![Family {
                name: "F".into(),
                months: Some(12),
                input_format: "yyyy/mm/dd".into(),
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
                        max_sublots: Some(max),
                        sheets: (0..max.div_ceil(size))
                            .map(|i| PrintSheet {
                                name: format!("S{i}"),
                                sublot_index: Some(i * size),
                                sublot_last: (size > 1).then_some(i * size + size - 1),
                                page_count: Some(2),
                                ..Default::default()
                            })
                            .collect(),
                        mappings: (0..max)
                            .map(|i| Mapping {
                                sheet: format!("S{}", i / size),
                                cell: format!("A{}", i % size + 1),
                                kind: "sub_batch".into(),
                                sublot_index: Some(i),
                                ..Default::default()
                            })
                            .collect(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let run = |config: &Settings, subs: usize| {
            let rows = (0..subs)
                .map(|i| {
                    [
                        ("Finished Goods Catalog", "SKU".to_string()),
                        ("Batch Number", "B".to_string()),
                        ("Sub Batch Number", format!("B-{}", i + 1)),
                    ]
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v.as_str().into()))
                    .collect::<Row>()
                })
                .collect();
            let today = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
            prepare(config, 1, &group_rows(rows).unwrap(), today, &[], None)
        };
        // (tối đa, sub/sheet, sub trong Input) → (số sheet in, số ô N/A)
        for (max, size, subs, sheets, blank) in [
            (8, 1, 6, 6, 0),
            (8, 2, 5, 3, 1),
            (8, 2, 6, 3, 0),
            (8, 2, 8, 4, 0),
            (8, 4, 5, 2, 3),
            (8, 4, 6, 2, 2),
            (8, 4, 4, 1, 0),
            (3, 3, 2, 1, 1),
            (12, 4, 9, 3, 3),
        ] {
            let plan = run(&config(max, size), subs).unwrap();
            let job = &plan.jobs[0];
            let context = format!("{max}/{size}/{subs}");
            assert_eq!(job.sheets.len(), sheets, "{context}");
            assert_eq!(job.page_counts, vec![2; sheets], "{context}");
            let missing = job.writes.iter().filter(|w| w.value == "N/A").count();
            assert_eq!(
                (job.writes.len(), missing),
                (subs + blank, blank),
                "{context}"
            );
        }
        assert!(run(&config(8, 4), 9).unwrap_err().contains('9'));
        let mut wrong = config(8, 4);
        wrong.skus[0].documents[0].versions[0].mappings[0].sublot_index = Some(4);
        assert!(run(&wrong, 6).unwrap_err().contains("A1"));
        // Sub cuối của sheet vượt số sub-batch tối đa.
        let mut wrong = config(8, 4);
        wrong.skus[0].documents[0].versions[0].max_sublots = Some(7);
        assert!(run(&wrong, 6).is_err());
        // Khoảng ngược hoặc thiếu sub đầu.
        for first in [Some(5), None] {
            let mut wrong = config(8, 4);
            wrong.skus[0].documents[0].versions[0].sheets[0].sublot_index = first;
            assert!(wrong.validate_draft().is_err());
        }
    }

    #[test]
    fn warns_when_sub_batch_sheets_have_different_page_counts() {
        use crate::config::{Document, DocumentVersion, PrintSheet, Sku};
        let sheet = |name: &str, index: Option<usize>| PrintSheet {
            name: name.into(),
            sublot_index: index,
            ..Default::default()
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
                page_counts: Vec::new(),
                issue_date: String::new(),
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
        let plan = prepare(&config, 1, &batches("261125A151"), today, &[], None).unwrap();
        let value = |cell: &str| {
            let w = plan.jobs[0].writes.iter().find(|w| w.cell == cell).unwrap();
            (w.kind.as_str(), w.value.as_str())
        };
        assert_eq!(value("A1"), ("text", "BB1"));
        assert_eq!(value("A2"), ("number", "1000"));
        assert_eq!(value("A3"), ("number", "974"));
        assert_eq!(value("A4"), ("text", "BB1: 1000 + 974"));
        // Chuyền BB2 không có lượng giảm → lỗi nêu rõ ô.
        let error = prepare(&config, 1, &batches("261125B151"), today, &[], None).unwrap_err();
        assert!(
            error.contains("Sheet1!A2") && error.contains("BB2"),
            "{error}"
        );
        // Dung dịch chưa khai báo → cấu hình không hợp lệ.
        config.skus[0].documents[0].versions[0].mappings[1].argument = "SOL9".into();
        assert!(prepare(&config, 1, &batches("261125A151"), today, &[], None).is_err());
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
        let error = prepare(&config, 1, &batches("261125A151"), today, &[], None).unwrap_err();
        assert!(error.contains("51XY456E01"), "{error}");
        config.skus[0].packing = crate::config::Packing {
            kits_per_bag: Some(8),
            bags_per_carton: Some(2),
            alu_buffer: Some(0.99),
            carton_buffer: Some(0.99),
        };
        let plan = prepare(&config, 1, &batches("261125A151"), today, &[], None).unwrap();
        let value = |cell: &str| {
            let w = plan.jobs[0].writes.iter().find(|w| w.cell == cell).unwrap();
            (w.kind.clone(), w.value.clone())
        };
        assert_eq!(value("B1"), ("number".into(), "1300".into()));
        assert_eq!(value("B2"), ("number".into(), "1300".into()));
        assert_eq!(value("B3"), ("text".into(), "1300/1300".into()));
    }
}
