use crate::tr;
use std::collections::BTreeSet;
use std::path::Path;

use calamine::{Data, DataType, Reader, SheetType, open_workbook_auto};

use crate::domain::{InputValue, Row};

fn rows_from_table(table: Vec<Vec<InputValue>>) -> Result<Vec<Row>, String> {
    let mut rows = table.into_iter();
    let headers = rows
        .next()
        .ok_or(tr!("Dữ liệu đầu vào trống", "The input data is empty"))?;
    let headers: Vec<_> = headers
        .into_iter()
        .map(|h| h.text.trim().to_owned())
        .collect();
    let mut unique = BTreeSet::new();
    for header in &headers {
        if header.is_empty() || !unique.insert(header.clone()) {
            return Err(tr!(
                "Tên cột trống hoặc bị trùng",
                "A column name is empty or duplicated"
            ));
        }
    }
    for required in ["Finished Goods Catalog", "Batch Number", "Sub Batch Number"] {
        if !unique.contains(required) {
            return Err(tr!("Thiếu cột {required}", "Missing column {required}"));
        }
    }
    let mut result = Vec::new();
    for (index, row) in rows.enumerate() {
        if row.iter().all(|cell| cell.text.trim().is_empty()) {
            continue;
        }
        if row.len() > headers.len()
            && row[headers.len()..]
                .iter()
                .any(|s| !s.text.trim().is_empty())
        {
            return Err(tr!(
                "Dòng {} có dữ liệu ngoài các cột tiêu đề",
                "Row {} has data outside the header columns",
                index + 2
            ));
        }
        let mut record = Row::new();
        for (i, header) in headers.iter().enumerate() {
            record.insert(header.clone(), row.get(i).cloned().unwrap_or_default());
        }
        result.push(record);
    }
    if result.is_empty() {
        return Err(tr!("Không có dòng dữ liệu", "No data rows"));
    }
    Ok(result)
}

pub fn from_tsv(text: &str) -> Result<Vec<Row>, String> {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b'\t')
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let mut table = Vec::new();
    for row in reader.records() {
        let row = row.map_err(|e| {
            tr!(
                "Không đọc được bảng đã dán: {e}",
                "Could not read the pasted table: {e}"
            )
        })?;
        table.push(row.iter().map(InputValue::from).collect());
    }
    rows_from_table(table)
}

/// Danh sách worksheet (bỏ chart sheet) theo thứ tự trong file.
pub fn workbook_sheets(path: &Path) -> Result<Vec<String>, String> {
    let workbook = open_workbook_auto(path).map_err(|e| {
        tr!(
            "Không mở được template: {e}",
            "Could not open the template: {e}"
        )
    })?;
    let sheets: Vec<String> = workbook
        .sheets_metadata()
        .iter()
        .filter(|sheet| sheet.typ == SheetType::WorkSheet)
        .map(|sheet| sheet.name.clone())
        .collect();
    if sheets.is_empty() {
        return Err(tr!(
            "Template không có worksheet nào",
            "The template has no worksheets"
        ));
    }
    Ok(sheets)
}

pub fn from_excel(path: &Path) -> Result<Vec<Row>, String> {
    let mut workbook = open_workbook_auto(path).map_err(|e| {
        tr!(
            "Không mở được Excel: {e}",
            "Could not open the Excel file: {e}"
        )
    })?;
    let sheets = workbook.sheet_names().to_owned();
    if sheets.len() != 1 {
        return Err(tr!(
            "File input phải có đúng một worksheet",
            "The input file must have exactly one worksheet"
        ));
    }
    let sheet = workbook.worksheet_range(&sheets[0]).map_err(|e| {
        tr!(
            "Không đọc được worksheet: {e}",
            "Could not read the worksheet: {e}"
        )
    })?;
    let mut table = Vec::new();
    let identifier_columns: Vec<usize> = sheet
        .rows()
        .next()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .filter_map(|(i, value)| match value {
            Data::String(header)
                if matches!(
                    header.trim(),
                    "Finished Goods Catalog" | "Batch Number" | "Sub Batch Number" | "Mixing Lot"
                ) =>
            {
                Some(i)
            }
            _ => None,
        })
        .collect();
    for (row_index, row) in sheet.rows().enumerate() {
        let mut output = Vec::new();
        for (column_index, cell) in row.iter().enumerate() {
            if row_index > 0
                && identifier_columns.contains(&column_index)
                && matches!(cell, Data::Int(_) | Data::Float(_))
            {
                return Err(tr!(
                    "Dòng {}: mã phải được lưu dạng text trong Excel để tránh mất số 0",
                    "Row {}: codes must be stored as text in Excel to keep leading zeros",
                    row_index + 1
                ));
            }
            let value = match cell {
                Data::Empty => String::new(),
                Data::String(value) => value.clone(),
                Data::DateTime(_) | Data::DateTimeIso(_) => cell
                    .as_date()
                    .ok_or(tr!(
                        "Ngày trong file input không hợp lệ",
                        "Invalid date in the input file"
                    ))?
                    .format("%Y-%m-%d")
                    .to_string(),
                Data::Error(error) => {
                    return Err(tr!(
                        "Ô input có lỗi Excel: {error}",
                        "An input cell has an Excel error: {error}"
                    ));
                }
                other => other.to_string(),
            };
            output.push(InputValue {
                text: value,
                numeric: matches!(cell, Data::Int(_) | Data::Float(_)),
            });
        }
        table.push(output);
    }
    rows_from_table(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_duplicate_headers_and_missing_sku() {
        assert!(from_tsv("Batch Number\tBatch Number\nB\tB").is_err());
        assert!(from_tsv("Batch Number\tSub Batch Number\nB\tBA").is_err());
    }

    #[test]
    fn preserves_text_and_rejects_unlabelled_data() {
        let header = "Finished Goods Catalog\tBatch Number\tSub Batch Number";
        let rows = from_tsv(&format!("{header}\n001\tB\tBA")).unwrap();
        assert_eq!(rows[0]["Finished Goods Catalog"].text, "001");
        assert!(from_tsv(&format!("{header}\n001\tB\tBA\textra")).is_err());
    }

    #[test]
    fn handles_excel_quoted_multiline_cells() {
        let text = "Finished Goods Catalog\tBatch Number\tSub Batch Number\tGhi chú\r\nSKU\tB\tBA\t\"dòng 1\ncột\t2\"\r\n";
        let rows = from_tsv(text).unwrap();
        assert_eq!(rows[0]["Ghi chú"].text, "dòng 1\ncột\t2");
    }

    /// Tạo file .xlsx tối thiểu với các worksheet và một chart sheet.
    fn write_workbook(path: &Path, sheets: &[&str], chart: &str) {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        let mut file = |name: &str, body: String| {
            zip.start_file(name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        };
        let ns = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let mut overrides = String::new();
        let mut entries = String::new();
        let mut rels = String::new();
        for (i, name) in sheets.iter().enumerate() {
            let n = i + 1;
            overrides += &format!(
                r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
            );
            entries += &format!(r#"<sheet name="{name}" sheetId="{n}" r:id="rId{n}"/>"#);
            rels += &format!(
                r#"<Relationship Id="rId{n}" Type="{ns}/worksheet" Target="worksheets/sheet{n}.xml"/>"#
            );
        }
        let c = sheets.len() + 1;
        overrides += r#"<Override PartName="/xl/chartsheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml"/>"#;
        entries += &format!(r#"<sheet name="{chart}" sheetId="{c}" r:id="rId{c}"/>"#);
        rels += &format!(
            r#"<Relationship Id="rId{c}" Type="{ns}/chartsheet" Target="chartsheets/sheet1.xml"/>"#
        );
        file(
            "[Content_Types].xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>{overrides}</Types>"#
            ),
        );
        file(
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{ns}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        );
        file(
            "xl/workbook.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{ns}"><sheets>{entries}</sheets></workbook>"#
            ),
        );
        file(
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#
            ),
        );
        for n in 1..=sheets.len() {
            file(&format!("xl/worksheets/sheet{n}.xml"), r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#.into());
        }
        file("xl/chartsheets/sheet1.xml", r#"<?xml version="1.0" encoding="UTF-8"?><chartsheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#.into());
        zip.finish().unwrap();
    }

    #[test]
    fn lists_template_worksheets() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("D1_template.xlsx");
        write_workbook(&path, &["Label", "Label (2)", "Revision History"], "Chart");
        assert_eq!(
            workbook_sheets(&path).unwrap(),
            ["Label", "Label (2)", "Revision History"]
        );
        assert!(workbook_sheets(&temp.path().join("missing.xlsx")).is_err());
    }
}
