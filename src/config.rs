use crate::tr;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::domain::Family;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Settings {
    pub families: Vec<Family>,
    pub skus: Vec<Sku>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Sku {
    pub code: String,
    pub family: String,
    pub documents: Vec<Document>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Document {
    pub number: String,
    pub name: String,
    pub active_version: String,
    pub versions: Vec<DocumentVersion>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DocumentVersion {
    pub version: String,
    pub template: String,
    pub check_version: bool,
    pub version_sheet: String,
    pub version_cell: String,
    pub max_sublots: Option<usize>,
    pub sheets: Vec<PrintSheet>,
    pub mappings: Vec<Mapping>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PrintSheet {
    pub name: String,
    pub sublot_index: Option<usize>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Mapping {
    pub sheet: String,
    pub cell: String,
    pub kind: String,
    pub argument: String,
    pub sublot_index: Option<usize>,
    #[serde(default)]
    pub default_value: String,
}

/// Nguồn dữ liệu cho một ô trong template.
pub const KINDS: &[&str] = &[
    "text",
    "number",
    "batch",
    "sub_batch",
    "sub_batch_text",
    "mixing_batch",
    "batch_quantity",
    "sub_batch_quantity",
    "issue_date",
    "manufacturing_date",
    "expiry_date",
    "formula",
];

/// Nguồn giá trị cố định: tham số là giá trị ghi nguyên vào ô.
pub fn is_value_kind(kind: &str) -> bool {
    matches!(kind, "text" | "number")
}

/// Nguồn lấy theo từng sub-batch (cần thứ tự sub-batch).
pub fn is_sublot_kind(kind: &str) -> bool {
    matches!(kind, "sub_batch" | "sub_batch_text" | "sub_batch_quantity")
}

impl Mapping {
    /// Chuyển cấu hình đã lưu theo mô hình cũ sang mô hình hiện tại.
    fn migrate(&mut self) {
        let column = self.argument.trim().to_owned();
        let default = std::mem::take(&mut self.default_value);
        let (kind, argument): (&str, String) = match (self.kind.as_str(), column.as_str()) {
            ("input" | "input_number", "Batch Number") => ("batch", String::new()),
            ("input" | "input_number", "Mixing Lot") => ("mixing_batch", String::new()),
            ("input" | "input_number", "Batch quantity") => ("batch_quantity", String::new()),
            ("sublot_input" | "sublot_number", "Sub Batch Number") => ("sub_batch", String::new()),
            ("sublot_input" | "sublot_number", "Sub Batch Quantity") => {
                ("sub_batch_quantity", String::new())
            }
            // Trường nhập tay cũ: giá trị mặc định trở thành giá trị cố định.
            ("input" | "sublot_input" | "manual", _) => ("text", default),
            ("input_number" | "sublot_number" | "manual_number", _) => ("number", default),
            ("text" | "number", _) => {
                let kind = if self.kind == "text" {
                    "text"
                } else {
                    "number"
                };
                if default.is_empty() {
                    (kind, self.argument.clone())
                } else {
                    (kind, default)
                }
            }
            ("constant", _) => ("text", self.argument.clone()),
            ("constant_number", _) => ("number", self.argument.clone()),
            ("sublot_suffix", _) => ("sub_batch_text", String::new()),
            ("sublot_count", _) => ("number", String::new()),
            ("print_date", _) => ("issue_date", String::new()),
            ("expiration_date", _) => ("expiry_date", String::new()),
            _ => return,
        };
        if is_value_kind(kind) {
            self.sublot_index = None;
        }
        self.kind = kind.into();
        self.argument = argument;
    }
}

impl Settings {
    /// Chuyển cấu hình đã lưu theo danh sách nguồn cũ sang danh sách hiện tại.
    pub fn migrate(&mut self) {
        for sku in &mut self.skus {
            for doc in &mut sku.documents {
                for version in &mut doc.versions {
                    for mapping in &mut version.mappings {
                        mapping.migrate();
                    }
                }
            }
        }
    }

    pub fn validate_draft(&self) -> Result<(), String> {
        let mut families = HashSet::new();
        for family in &self.families {
            if family.name.trim().is_empty() || !families.insert(&family.name) {
                return Err(tr!(
                    "Tên family không được trống hoặc trùng",
                    "Family name must not be empty or duplicated"
                ));
            }
            if !matches!(
                family.date_format.as_str(),
                "dd/mm/yyyy" | "mm/dd/yyyy" | "yyyy-mm-dd"
            ) {
                return Err(tr!(
                    "Family {}: định dạng ngày không hợp lệ",
                    "Family {}: invalid date format",
                    family.name
                ));
            }
            if family.days.unsigned_abs() > 36_600 {
                return Err(tr!(
                    "Family {}: số ngày phải trong khoảng -36600 đến 36600",
                    "Family {}: days must be between -36600 and 36600",
                    family.name
                ));
            }
        }
        let mut sku_codes = HashSet::new();
        for sku in &self.skus {
            if sku.code.trim().is_empty() || !sku_codes.insert(&sku.code) {
                return Err(tr!(
                    "SKU không được trống hoặc trùng",
                    "SKU must not be empty or duplicated"
                ));
            }
            if !sku.family.is_empty() && !families.contains(&sku.family) {
                return Err(tr!(
                    "SKU {}: family không tồn tại",
                    "SKU {}: family does not exist",
                    sku.code
                ));
            }
            let mut numbers = HashSet::new();
            for doc in &sku.documents {
                if doc.number.trim().is_empty() || !numbers.insert(&doc.number) {
                    return Err(tr!(
                        "SKU {}: mã tài liệu trống hoặc trùng",
                        "SKU {}: document number is empty or duplicated",
                        sku.code
                    ));
                }
                let mut versions = HashSet::new();
                for version in &doc.versions {
                    if !versions.insert(&version.version) {
                        return Err(tr!(
                            "{}: phiên bản bị trùng",
                            "{}: duplicate version",
                            doc.number
                        ));
                    }
                    if version.max_sublots == Some(0) {
                        return Err(tr!(
                            "{}: số lượng sub-batch phải lớn hơn 0",
                            "{}: number of sub-batches must be greater than 0",
                            doc.number
                        ));
                    }
                    let mut targets = HashSet::new();
                    for mapping in &version.mappings {
                        if mapping.sheet.trim().is_empty() || !valid_cell(&mapping.cell) {
                            return Err(tr!(
                                "{}: worksheet hoặc ô ánh xạ không hợp lệ",
                                "{}: invalid mapping worksheet or cell",
                                doc.number
                            ));
                        }
                        if !targets.insert((&mapping.sheet, mapping.cell.to_ascii_uppercase())) {
                            return Err(tr!(
                                "{}: ô {}!{} bị ánh xạ nhiều lần",
                                "{}: cell {}!{} is mapped more than once",
                                doc.number,
                                mapping.sheet,
                                mapping.cell
                            ));
                        }
                        if !KINDS.contains(&mapping.kind.as_str()) {
                            return Err(tr!(
                                "{}: loại nguồn dữ liệu không hợp lệ",
                                "{}: invalid data source",
                                doc.number
                            ));
                        }
                        if mapping.kind == "formula" && !mapping.argument.starts_with('=') {
                            return Err(tr!(
                                "{}: công thức phải bắt đầu bằng =",
                                "{}: formulas must start with =",
                                doc.number
                            ));
                        }
                        if is_sublot_kind(&mapping.kind) && mapping.sublot_index.is_none() {
                            return Err(tr!(
                                "{}: ô {} cần thứ tự sub-batch",
                                "{}: cell {} needs a sub-batch number",
                                doc.number,
                                mapping.cell
                            ));
                        }
                    }
                    let mut sheets = HashSet::new();
                    for sheet in &version.sheets {
                        if sheet.name.trim().is_empty() || !sheets.insert(&sheet.name) {
                            return Err(tr!(
                                "{}: worksheet in trống hoặc trùng",
                                "{}: print worksheet is empty or duplicated",
                                doc.number
                            ));
                        }
                    }
                    if version.check_version
                        && (version.version_sheet.trim().is_empty()
                            || !valid_cell(&version.version_cell))
                    {
                        return Err(tr!(
                            "{}: ô kiểm tra phiên bản không hợp lệ",
                            "{}: invalid version check cell",
                            doc.number
                        ));
                    }
                }
                if !doc.active_version.is_empty() && !versions.contains(&doc.active_version) {
                    return Err(tr!(
                        "{}: phiên bản hiện hành không tồn tại",
                        "{}: active version does not exist",
                        doc.number
                    ));
                }
            }
        }
        Ok(())
    }
}

pub fn valid_cell(value: &str) -> bool {
    let value = value.trim();
    let letters = value.bytes().take_while(u8::is_ascii_alphabetic).count();
    if letters == 0 || letters > 3 || letters == value.len() {
        return false;
    }
    let (column, row) = value.split_at(letters);
    if !row.bytes().all(|b| b.is_ascii_digit()) || row.starts_with('0') {
        return false;
    }
    let column = column.bytes().fold(0u32, |v, b| {
        v * 26 + u32::from(b.to_ascii_uppercase() - b'A' + 1)
    });
    column <= 16_384 && row.parse::<u32>().is_ok_and(|n| n <= 1_048_576)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapping(
        sheet: &str,
        cell: &str,
        kind: &str,
        argument: &str,
        index: Option<usize>,
    ) -> Mapping {
        Mapping {
            sheet: sheet.into(),
            cell: cell.into(),
            kind: kind.into(),
            argument: argument.into(),
            sublot_index: index,
            default_value: String::new(),
        }
    }

    #[test]
    fn validates_excel_cell_boundaries() {
        for cell in ["A1", "XFD1048576", "e12"] {
            assert!(valid_cell(cell));
        }
        for cell in ["A0", "XFE1", "A1048577", "A1:B2", "$A$1", "ZZZZ1"] {
            assert!(!valid_cell(cell));
        }
    }

    #[test]
    fn rejects_duplicate_targets_and_bad_version() {
        let mut settings = Settings::default();
        let v = DocumentVersion {
            mappings: vec![
                mapping("Sheet", "A1", "text", "A", None),
                mapping("Sheet", "a1", "text", "B", None),
            ],
            ..Default::default()
        };
        settings.skus.push(Sku {
            code: "SKU".into(),
            documents: vec![Document {
                number: "D1".into(),
                versions: vec![v],
                ..Default::default()
            }],
            ..Default::default()
        });
        assert!(settings.validate_draft().is_err());
    }

    #[test]
    fn migrates_legacy_source_kinds() {
        let cases = [
            ("input", "Batch Number", "", None, "batch", ""),
            ("input", "Mixing Lot", "", None, "mixing_batch", ""),
            (
                "input_number",
                "Batch quantity",
                "",
                None,
                "batch_quantity",
                "",
            ),
            (
                "sublot_input",
                "Sub Batch Number",
                "",
                Some(1),
                "sub_batch",
                "",
            ),
            (
                "sublot_number",
                "Sub Batch Quantity",
                "",
                Some(1),
                "sub_batch_quantity",
                "",
            ),
            ("sublot_suffix", "", "", Some(1), "sub_batch_text", ""),
            ("sublot_count", "", "", None, "number", ""),
            ("input", "Line", "", None, "text", ""),
            ("manual_number", "Qty", "100", None, "number", "100"),
            ("manual", "Revision", "", None, "text", ""),
            ("text", "Revision", "A", None, "text", "A"),
            ("number", "42", "", None, "number", "42"),
            ("constant", "ABC", "", None, "text", "ABC"),
            ("print_date", "", "", None, "issue_date", ""),
            ("expiration_date", "", "", None, "expiry_date", ""),
            ("formula", "=B1", "", None, "formula", "=B1"),
        ];
        for (kind, argument, default, index, new_kind, new_argument) in cases {
            let mut m = mapping("S", "A1", kind, argument, index);
            m.default_value = default.into();
            m.migrate();
            assert_eq!(
                (
                    m.kind.as_str(),
                    m.argument.as_str(),
                    m.default_value.as_str()
                ),
                (new_kind, new_argument, ""),
                "{kind} {argument}"
            );
            assert!(KINDS.contains(&m.kind.as_str()));
        }
    }

    #[test]
    fn reports_errors_in_selected_language() {
        let settings = Settings {
            skus: vec![Sku::default()],
            ..Default::default()
        };
        assert_eq!(
            settings.validate_draft().unwrap_err(),
            "SKU không được trống hoặc trùng"
        );
        crate::i18n::TEST_ENGLISH.with(|english| english.set(Some(true)));
        assert_eq!(
            settings.validate_draft().unwrap_err(),
            "SKU must not be empty or duplicated"
        );
        crate::i18n::TEST_ENGLISH.with(|english| english.set(None));
    }
}
