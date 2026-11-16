use crate::tr;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{DocumentVersion, Settings, is_sublot_kind};
use crate::domain::{Batch, Family, Row, expiration_date, group_rows};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CellWrite {
    pub sheet: String,
    pub cell: String,
    pub kind: String,
    pub value: String,
    pub format: String,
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
    pub writes: Vec<CellWrite>,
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
        "yyyy-mm-dd" => "%Y-%m-%d",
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
    for batch in &checked {
        let (sku, family) = active(settings, batch)?;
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
            } else if v.mappings.iter().any(|m| is_sublot_kind(&m.kind))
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
                            && is_sublot_kind(&m.kind)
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
            let sheets: Vec<_> = v
                .sheets
                .iter()
                .filter(|s| s.sublot_index.is_none_or(|i| i < batch.rows.len()))
                .map(|s| s.name.clone())
                .collect();
            if sheets.is_empty() {
                return Err(context(tr!(
                    "Không có worksheet phù hợp để in",
                    "No suitable worksheets to print"
                )));
            }
            let mut coverage: BTreeMap<(&str, &str), BTreeSet<usize>> = BTreeMap::new();
            for m in &v.mappings {
                if is_sublot_kind(&m.kind) {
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
                    let indices = coverage.entry((&m.kind, &m.argument)).or_default();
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
                let sub = batch.rows.get(index);
                let (kind, value) = match m.kind.as_str() {
                    "batch" => ("text", batch.number.clone()),
                    "mixing_batch" => (
                        "text",
                        input_value(&batch.rows[0], "Mixing Lot", false)
                            .map_err(&context)?
                            .to_string(),
                    ),
                    "batch_quantity" => (
                        "number",
                        number(
                            input_value(&batch.rows[0], "Batch quantity", true)
                                .map_err(&context)?,
                        )
                        .map_err(&context)?,
                    ),
                    "sub_batch" | "sub_batch_text" | "sub_batch_quantity" => match sub {
                        Some(row) => match m.kind.as_str() {
                            "sub_batch" => (
                                "text",
                                input_value(row, "Sub Batch Number", false)
                                    .map_err(&context)?
                                    .to_string(),
                            ),
                            "sub_batch_quantity" => (
                                "number",
                                number(
                                    input_value(row, "Sub Batch Quantity", true)
                                        .map_err(&context)?,
                                )
                                .map_err(&context)?,
                            ),
                            _ => {
                                let raw = input_value(row, "Sub Batch Number", false)
                                    .map_err(&context)?;
                                let prefix = format!("{}-", batch.number);
                                let suffix = raw
                                    .strip_prefix(&prefix)
                                    .filter(|s| !s.is_empty())
                                    .ok_or_else(|| {
                                        context(tr!(
                                            "Sub Batch Number {raw} không có dạng {}-...",
                                            "Sub Batch Number {raw} is not in the form {}-...",
                                            batch.number
                                        ))
                                    })?;
                                ("text", suffix.to_string())
                            }
                        },
                        None => ("clear", String::new()),
                    },
                    "manufacturing_date" => (
                        "date",
                        date_value(&batch.rows[0], family)
                            .map_err(&context)?
                            .to_string(),
                    ),
                    "expiry_date" => {
                        let date = date_value(&batch.rows[0], family).map_err(&context)?;
                        (
                            "date",
                            expiration_date(date, family).map_err(&context)?.to_string(),
                        )
                    }
                    "issue_date" => ("date", today.to_string()),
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
                    _ => {
                        return Err(context(tr!(
                            "Loại ánh xạ {} không hợp lệ",
                            "Invalid mapping type {}",
                            m.kind
                        )));
                    }
                };
                writes.push(CellWrite {
                    sheet: m.sheet.clone(),
                    cell: m.cell.clone(),
                    kind: kind.into(),
                    value,
                    format: family.date_format.clone(),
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
                writes,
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
) -> Result<Plan, String> {
    prepare(settings, revision, batches, Local::now().date_naive())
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
                date_format: "yyyy-mm-dd".into(),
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
                        }],
                        mappings: vec![
                            map("A1", "batch", "", None),
                            map("A2", "mixing_batch", "", None),
                            map("A3", "batch_quantity", "", None),
                            map("A4", "issue_date", "", None),
                            map("A5", "text", "OK", None),
                            map("A6", "number", "", None),
                            map("B1", "sub_batch", "", Some(0)),
                            map("B2", "sub_batch", "", Some(1)),
                            map("B3", "sub_batch", "", Some(2)),
                            map("C1", "sub_batch_text", "", Some(0)),
                            map("C2", "sub_batch_text", "", Some(1)),
                            map("C3", "sub_batch_text", "", Some(2)),
                            map("D1", "sub_batch_quantity", "", Some(0)),
                            map("D2", "sub_batch_quantity", "", Some(1)),
                            map("D3", "sub_batch_quantity", "", Some(2)),
                        ],
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
            }],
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
        let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        assert!(
            prepare(&config, 1, &batches, today)
                .unwrap_err()
                .contains("Sheet1!A6 chưa có giá trị")
        );
        let mut config = config;
        let mappings = &mut config.skus[0].documents[0].versions[0].mappings;
        mappings
            .iter_mut()
            .find(|m| m.cell == "A6")
            .unwrap()
            .argument = "abc".into();
        assert!(
            prepare(&config, 1, &batches, today)
                .unwrap_err()
                .contains("không phải số")
        );
        let mappings = &mut config.skus[0].documents[0].versions[0].mappings;
        mappings
            .iter_mut()
            .find(|m| m.cell == "A6")
            .unwrap()
            .argument = "12.5".into();
        let plan = prepare(&config, 1, &batches, today).unwrap();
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
        assert_eq!(value("B3"), pair("clear", ""));
        assert_eq!(value("C3"), pair("clear", ""));
        assert_eq!(value("D3"), pair("clear", ""));
    }
}
