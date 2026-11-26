//! Tính lượng dung dịch và lượng nước cho một lot (giống sheet lập kế hoạch pha
//! dung dịch): lượng = làm tròn(SL × định mức × (1 + hao hụt) + buffer) − lượng giảm.
use crate::tr;
use std::collections::HashSet;
use std::path::Path;

use calamine::{Data, Reader, open_workbook_auto};
use serde::{Deserialize, Serialize};

/// Dữ liệu dung dịch lưu trong cấu hình (`Settings.solutions`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SolutionData {
    /// Vị trí ký tự mã chuyền trong số lot (đếm từ 1), vd `261125B151` → 7 → `B`.
    pub lot_line_position: usize,
    /// Mã chuyền trong số lot → tên chuyền (vd `A` → `BB1`).
    pub lines: Vec<LineCode>,
    /// Hao hụt (%) cộng vào lượng theo định mức.
    #[serde(deserialize_with = "nullable")]
    pub loss_percent: f64,
    pub buffers: Vec<SolutionBuffer>,
    pub kit_rates: Vec<KitRate>,
    pub reductions: Vec<Reduction>,
    pub waters: Vec<WaterRow>,
}

impl Default for SolutionData {
    fn default() -> Self {
        Self {
            lot_line_position: 7,
            lines: [("A", "BB1"), ("B", "BB2"), ("C", "BB3")]
                .into_iter()
                .map(|(code, line)| LineCode {
                    code: code.into(),
                    line: line.into(),
                })
                .collect(),
            loss_percent: 3.0,
            buffers: Vec::new(),
            kit_rates: Vec::new(),
            reductions: Vec::new(),
            waters: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LineCode {
    pub code: String,
    pub line: String,
}

/// Lượng dư cố định của một dung dịch.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SolutionBuffer {
    pub solution: String,
    #[serde(deserialize_with = "nullable")]
    pub buffer: f64,
}

/// Định mức dung dịch cho mỗi kit theo cỡ túi.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KitRate {
    pub solution: String,
    pub bag_size: String,
    #[serde(deserialize_with = "nullable")]
    pub per_kit: f64,
}

/// Lượng giảm theo chuyền, họ sản phẩm và dung dịch.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reduction {
    pub line: String,
    pub family: String,
    pub solution: String,
    #[serde(deserialize_with = "nullable")]
    pub amount: f64,
}

/// Lượng nước theo chuyền, dung dịch và lượng dung dịch.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WaterRow {
    pub line: String,
    pub solution: String,
    #[serde(deserialize_with = "nullable")]
    pub size: f64,
    pub water: Option<f64>,
}

/// Các bước tính lượng dung dịch (hiển thị ở Tính thử).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Calculation {
    pub solution: String,
    pub line: String,
    pub family: String,
    pub bag_size: String,
    pub reduction: f64,
    pub per_kit: f64,
    pub buffer: f64,
    /// Lượng trước khi làm tròn.
    pub raw: f64,
    pub rounded: f64,
    /// Lượng dung dịch = làm tròn − lượng giảm.
    pub amount: f64,
}

/// Ô số để trống trên giao diện gửi `null`: đọc thành NaN để `validate` báo lỗi rõ ràng.
fn nullable<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(deserializer)?.unwrap_or(f64::NAN))
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// `len` ký tự bắt đầu từ vị trí `start` (đếm từ 1).
fn chars(text: &str, start: usize, len: usize) -> Option<String> {
    let text: Vec<char> = text.trim().chars().collect();
    let begin = start.checked_sub(1)?;
    text.get(begin..begin + len).map(|c| c.iter().collect())
}

/// Làm tròn theo phần lẻ của 100: ≥ 55 lên trăm kế tiếp, từ 5 đến dưới 55 thành
/// …50, dưới 5 xuống trăm.
pub fn round_batch(value: f64) -> f64 {
    let base = (value / 100.0).floor() * 100.0;
    // Bỏ sai số dấu phẩy động trước khi so ngưỡng.
    let rest = ((value - base) * 1e6).round() / 1e6;
    if rest >= 55.0 {
        base + 100.0
    } else if rest >= 5.0 {
        base + 50.0
    } else {
        base
    }
}

/// Số ghi vào ô Excel (bỏ `.0` của số nguyên).
pub fn format_number(value: f64) -> String {
    let rounded = (value * 1e9).round() / 1e9;
    if rounded == 0.0 {
        "0".into()
    } else {
        rounded.to_string()
    }
}

/// Family (ký tự 2–6) và cỡ túi (ký tự 5–7) của mã SKU, vd `51XY456E01` → `1XY45`, `456`.
pub fn sku_parts(sku: &str) -> Result<(String, String), String> {
    match (chars(sku, 2, 5), chars(sku, 5, 3)) {
        (Some(family), Some(bag)) => Ok((family, bag)),
        _ => Err(tr!(
            "Mã SKU {sku} quá ngắn để lấy family và cỡ túi",
            "SKU {sku} is too short to read the family and bag size"
        )),
    }
}

impl SolutionData {
    /// Dung dịch đã khai báo (theo bảng Buffer).
    pub fn has_solution(&self, name: &str) -> bool {
        self.buffers.iter().any(|b| same(&b.solution, name))
    }

    /// Tên chuyền lấy từ số lot.
    pub fn line_of_lot(&self, lot: &str) -> Result<String, String> {
        let position = self.lot_line_position;
        let code = chars(lot, position, 1).ok_or_else(|| {
            tr!(
                "Số lot {lot} không có ký tự thứ {position} để lấy mã chuyền",
                "Lot {lot} has no character {position} for the line code"
            )
        })?;
        self.lines
            .iter()
            .find(|l| same(&l.code, &code))
            .map(|l| l.line.trim().to_string())
            .ok_or_else(|| {
                tr!(
                    "Số lot {lot}: mã chuyền '{code}' chưa được khai báo",
                    "Lot {lot}: line code '{code}' is not configured"
                )
            })
    }

    /// Lượng dung dịch cho một lot.
    pub fn calculate(
        &self,
        sku: &str,
        lot: &str,
        quantity: f64,
        solution: &str,
    ) -> Result<Calculation, String> {
        let line = self.line_of_lot(lot)?;
        let (family, bag_size) = sku_parts(sku)?;
        let buffer = self
            .buffers
            .iter()
            .find(|b| same(&b.solution, solution))
            .map(|b| b.buffer)
            .ok_or_else(|| {
                tr!(
                    "Dung dịch {solution} chưa có Buffer",
                    "Solution {solution} has no buffer"
                )
            })?;
        let reduction = self
            .reductions
            .iter()
            .find(|r| {
                same(&r.line, &line) && same(&r.family, &family) && same(&r.solution, solution)
            })
            .map(|r| r.amount)
            .ok_or_else(|| {
                tr!(
                    "Không có Lượng giảm cho chuyền {line}, family {family}, dung dịch {solution}",
                    "No reduction for line {line}, family {family}, solution {solution}"
                )
            })?;
        let per_kit = self
            .kit_rates
            .iter()
            .find(|k| same(&k.solution, solution) && same(&k.bag_size, &bag_size))
            .map(|k| k.per_kit)
            .ok_or_else(|| {
                tr!(
                    "Không có định mức S/Kits cho dung dịch {solution}, cỡ túi {bag_size}",
                    "No S/Kits rate for solution {solution}, bag size {bag_size}"
                )
            })?;
        let raw = quantity * per_kit * (1.0 + self.loss_percent / 100.0) + buffer;
        let rounded = round_batch(raw);
        Ok(Calculation {
            solution: solution.trim().to_string(),
            line,
            family,
            bag_size,
            reduction,
            per_kit,
            buffer,
            raw,
            rounded,
            amount: rounded - reduction,
        })
    }

    /// Lượng nước ứng với lượng dung dịch đã tính.
    pub fn water(&self, line: &str, solution: &str, amount: f64) -> Result<f64, String> {
        let size = format_number(amount);
        self.waters
            .iter()
            .find(|w| {
                same(&w.line, line) && same(&w.solution, solution) && (w.size - amount).abs() < 1e-6
            })
            .and_then(|w| w.water)
            .ok_or_else(|| {
                tr!(
                    "Không có lượng nước cho chuyền {line}, dung dịch {solution}, lượng {size}",
                    "No water amount for line {line}, solution {solution}, size {size}"
                )
            })
    }

    pub fn validate(&self) -> Result<(), String> {
        let invalid = |what: String| {
            Err(tr!(
                "Dữ liệu dung dịch không hợp lệ: {what}",
                "Invalid solution data: {what}"
            ))
        };
        if self.lot_line_position == 0 || self.lot_line_position > 100 {
            return invalid(tr!(
                "vị trí mã chuyền trong số lot phải từ 1 đến 100",
                "the line code position in the lot must be 1 to 100"
            ));
        }
        if !self.loss_percent.is_finite() || !(0.0..=100.0).contains(&self.loss_percent) {
            return invalid(tr!(
                "hao hụt phải từ 0 đến 100%",
                "the loss must be 0 to 100%"
            ));
        }
        let mut keys = HashSet::new();
        for l in &self.lines {
            if l.code.trim().chars().count() != 1
                || l.line.trim().is_empty()
                || !keys.insert(l.code.trim().to_uppercase())
            {
                return invalid(tr!(
                    "mã chuyền '{}' phải là một ký tự, không trùng và có tên chuyền",
                    "line code '{}' must be one character, unique and have a line name",
                    l.code
                ));
            }
        }
        let key = |parts: &[&str]| -> String {
            parts
                .iter()
                .map(|p| p.trim().to_uppercase())
                .collect::<Vec<_>>()
                .join("\u{1}")
        };
        let number = |value: f64| value.is_finite() && value >= 0.0;
        let mut keys = HashSet::new();
        for b in &self.buffers {
            if b.solution.trim().is_empty()
                || b.solution.contains(['{', '}'])
                || !number(b.buffer)
                || !keys.insert(key(&[&b.solution]))
            {
                return invalid(tr!(
                    "Buffer của '{}' trống, trùng, âm hoặc tên chứa {{ }}",
                    "buffer of '{}' is empty, duplicated, negative or the name contains {{ }}",
                    b.solution
                ));
            }
        }
        let mut keys = HashSet::new();
        for k in &self.kit_rates {
            if k.solution.trim().is_empty()
                || k.bag_size.trim().is_empty()
                || !number(k.per_kit)
                || !keys.insert(key(&[&k.solution, &k.bag_size]))
            {
                return invalid(tr!(
                    "định mức {} / {} trống, trùng hoặc âm",
                    "rate {} / {} is empty, duplicated or negative",
                    k.solution,
                    k.bag_size
                ));
            }
        }
        let mut keys = HashSet::new();
        for r in &self.reductions {
            if r.line.trim().is_empty()
                || r.family.trim().is_empty()
                || r.solution.trim().is_empty()
                || !r.amount.is_finite()
                || !keys.insert(key(&[&r.line, &r.family, &r.solution]))
            {
                return invalid(tr!(
                    "lượng giảm {} / {} / {} trống hoặc trùng",
                    "reduction {} / {} / {} is empty or duplicated",
                    r.line,
                    r.family,
                    r.solution
                ));
            }
        }
        let mut keys = HashSet::new();
        for w in &self.waters {
            if w.line.trim().is_empty()
                || w.solution.trim().is_empty()
                || !number(w.size)
                || w.water.is_some_and(|v| !number(v))
                || !keys.insert(key(&[&w.line, &w.solution, &format_number(w.size)]))
            {
                return invalid(tr!(
                    "lượng nước {} / {} / {} trống, trùng hoặc âm",
                    "water {} / {} / {} is empty, duplicated or negative",
                    w.line,
                    w.solution,
                    format_number(w.size)
                ));
            }
        }
        Ok(())
    }
}

/// Các bảng đọc từ file Excel; bảng không tìm thấy là `None`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportedTables {
    pub buffers: Option<Vec<SolutionBuffer>>,
    pub kit_rates: Option<Vec<KitRate>>,
    pub reductions: Option<Vec<Reduction>>,
    pub waters: Option<Vec<WaterRow>>,
}

/// Dòng đầu của tiêu đề (tiêu đề song ngữ nhiều dòng), chữ thường.
fn header(text: &str) -> String {
    text.lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase()
}

/// Một bảng tìm thấy: sheet, dòng tiêu đề và vị trí từng cột cần đọc.
struct Located<'a> {
    sheet: &'a str,
    rows: &'a [Vec<String>],
    header_row: usize,
    columns: Vec<usize>,
}

/// Tìm bảng có cột đặc trưng `key`; các cột khác lấy ở cùng dòng tiêu đề, gần cột
/// đặc trưng nhất (hai bảng có thể nằm cạnh nhau trên một sheet).
fn locate<'a>(
    sheets: &'a [(String, Vec<Vec<String>>)],
    key: &str,
    others: &[&str],
) -> Option<Located<'a>> {
    for (sheet, rows) in sheets {
        for (r, row) in rows.iter().enumerate() {
            let Some(k) = row.iter().position(|cell| header(cell).starts_with(key)) else {
                continue;
            };
            let mut columns = Vec::new();
            for other in others {
                let found = row
                    .iter()
                    .enumerate()
                    .filter(|(i, cell)| *i != k && header(cell).starts_with(other))
                    // Cách đều hai bên: ưu tiên cột bên trái.
                    .min_by_key(|(i, _)| (i.abs_diff(k), *i > k))
                    .map(|(i, _)| i);
                match found {
                    Some(i) => columns.push(i),
                    None => break,
                }
            }
            if columns.len() == others.len() {
                columns.push(k);
                return Some(Located {
                    sheet,
                    rows,
                    header_row: r,
                    columns,
                });
            }
        }
    }
    None
}

impl Located<'_> {
    /// Các dòng dữ liệu dưới tiêu đề (giá trị theo thứ tự `columns`), dừng ở dòng trống.
    fn records(&self) -> Vec<(usize, Vec<&str>)> {
        let mut out = Vec::new();
        for (r, row) in self.rows.iter().enumerate().skip(self.header_row + 1) {
            let values: Vec<&str> = self
                .columns
                .iter()
                .map(|&c| row.get(c).map_or("", |s| s.trim()))
                .collect();
            if values.iter().all(|v| v.is_empty()) {
                break;
            }
            out.push((r + 1, values));
        }
        out
    }

    fn number(&self, row: usize, value: &str) -> Result<f64, String> {
        value
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| {
                tr!(
                    "{}!dòng {row}: '{value}' không phải số",
                    "{}!row {row}: '{value}' is not a number",
                    self.sheet
                )
            })
    }
}

/// Đọc 4 bảng (Lượng giảm, định mức S/Kits, Buffer, lượng nước) theo tên cột.
pub fn parse_tables(sheets: &[(String, Vec<Vec<String>>)]) -> Result<ImportedTables, String> {
    let mut tables = ImportedTables::default();
    if let Some(t) = locate(sheets, "reduction amount", &["line", "family", "solution"]) {
        let mut list = Vec::new();
        for (row, v) in t.records() {
            list.push(Reduction {
                line: v[0].into(),
                family: v[1].into(),
                solution: v[2].into(),
                amount: t.number(row, v[3])?,
            });
        }
        tables.reductions = Some(list);
    }
    if let Some(t) = locate(sheets, "s/kits", &["solution", "bag size"]) {
        let mut list = Vec::new();
        for (row, v) in t.records() {
            list.push(KitRate {
                solution: v[0].into(),
                bag_size: v[1].into(),
                per_kit: t.number(row, v[2])?,
            });
        }
        tables.kit_rates = Some(list);
    }
    if let Some(t) = locate(sheets, "buffer", &["solution"]) {
        let mut list = Vec::new();
        for (row, v) in t.records() {
            list.push(SolutionBuffer {
                solution: v[0].into(),
                buffer: t.number(row, v[1])?,
            });
        }
        tables.buffers = Some(list);
    }
    if let Some(t) = locate(sheets, "water", &["line", "solution", "size"]) {
        let mut list = Vec::new();
        for (row, v) in t.records() {
            list.push(WaterRow {
                line: v[0].into(),
                solution: v[1].into(),
                size: t.number(row, v[2])?,
                water: if v[3].is_empty() {
                    None
                } else {
                    Some(t.number(row, v[3])?)
                },
            });
        }
        tables.waters = Some(list);
    }
    if tables == ImportedTables::default() {
        return Err(tr!(
            "Không tìm thấy bảng dung dịch nào (cần cột Reduction amount, S/Kits, Buffer hoặc Water)",
            "No solution tables found (need a Reduction amount, S/Kits, Buffer or Water column)"
        ));
    }
    Ok(tables)
}

/// Đọc mọi worksheet của file Excel (.xlsx/.xlsm) rồi tìm 4 bảng dung dịch.
pub fn import_file(path: &Path) -> Result<ImportedTables, String> {
    let mut workbook = open_workbook_auto(path).map_err(|e| {
        tr!(
            "Không mở được Excel: {e}",
            "Could not open the Excel file: {e}"
        )
    })?;
    let mut sheets = Vec::new();
    for name in workbook.sheet_names().to_owned() {
        let Ok(range) = workbook.worksheet_range(&name) else {
            continue;
        };
        // Bảng có thể không bắt đầu ở A1: giữ đúng vị trí cột/dòng.
        let (top, left) = range.start().unwrap_or((0, 0));
        let mut rows = vec![Vec::new(); top as usize];
        for row in range.rows() {
            let mut cells = vec![String::new(); left as usize];
            cells.extend(row.iter().map(|cell| match cell {
                Data::Empty | Data::Error(_) => String::new(),
                Data::String(s) => s.clone(),
                Data::Float(f) => format_number(*f),
                other => other.to_string(),
            }));
            rows.push(cells);
        }
        sheets.push((name, rows));
    }
    parse_tables(&sheets)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample() -> SolutionData {
        SolutionData {
            buffers: vec![
                SolutionBuffer {
                    solution: "SOL1".into(),
                    buffer: 500.0,
                },
                SolutionBuffer {
                    solution: "SOL2".into(),
                    buffer: 250.0,
                },
            ],
            kit_rates: vec![KitRate {
                solution: "SOL1".into(),
                bag_size: "456".into(),
                per_kit: 0.063,
            }],
            reductions: vec![Reduction {
                line: "BB1".into(),
                family: "1XY45".into(),
                solution: "SOL1".into(),
                amount: 200.0,
            }],
            waters: vec![
                WaterRow {
                    line: "BB1".into(),
                    solution: "SOL1".into(),
                    size: 1000.0,
                    water: Some(974.0),
                },
                WaterRow {
                    line: "BB1".into(),
                    solution: "SOL1".into(),
                    size: 250.0,
                    water: None,
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn rounds_by_remainder_of_hundred() {
        for (value, expected) in [
            (1181.3, 1200.0),
            (1155.0, 1200.0),
            (1154.99, 1150.0),
            (1123.0, 1150.0),
            (1105.0, 1150.0),
            (1103.0, 1100.0),
            (1100.0, 1100.0),
        ] {
            assert_eq!(round_batch(value), expected, "{value}");
        }
    }

    #[test]
    fn reads_line_from_lot_and_parts_from_sku() {
        let data = SolutionData::default();
        assert_eq!(data.line_of_lot("261125B151").unwrap(), "BB2");
        assert_eq!(data.line_of_lot("261125a151").unwrap(), "BB1");
        assert!(data.line_of_lot("261125Z151").is_err());
        assert!(data.line_of_lot("2611").is_err());
        assert_eq!(
            sku_parts("51XY456E01").unwrap(),
            ("1XY45".to_string(), "456".to_string())
        );
        assert!(sku_parts("51XY4").is_err());
    }

    #[test]
    fn calculates_solution_and_water() {
        let data = sample();
        let c = data
            .calculate("51XY456E01", "261125A151", 10500.0, "sol1")
            .unwrap();
        assert_eq!(
            (c.line.as_str(), c.rounded, c.amount),
            ("BB1", 1200.0, 1000.0)
        );
        assert!((c.raw - 1181.345).abs() < 1e-9);
        assert_eq!(data.water(&c.line, "SOL1", c.amount).unwrap(), 974.0);
        // Ô nước trống, không có dòng nước, không có lượng giảm → lỗi.
        assert!(data.water("BB1", "SOL1", 250.0).is_err());
        assert!(data.water("BB2", "SOL1", 1000.0).is_err());
        assert!(
            data.calculate("51XY456E01", "261125B151", 10500.0, "SOL1")
                .is_err()
        );
        assert!(
            data.calculate("51XY456E01", "261125A151", 10500.0, "SOL2")
                .is_err()
        );
        assert_eq!(format_number(974.0), "974");
        assert_eq!(format_number(0.1 + 0.2), "0.3");
    }

    #[test]
    fn validates_tables() {
        let mut data = sample();
        assert!(data.validate().is_ok());
        data.waters.push(data.waters[0].clone());
        assert!(data.validate().is_err());
        let mut data = sample();
        data.lines.push(LineCode {
            code: "a".into(),
            line: "BB9".into(),
        });
        assert!(data.validate().is_err());
        let mut data = sample();
        data.buffers[0].solution = "S{1}".into();
        assert!(data.validate().is_err());
        let blank: SolutionData =
            serde_json::from_str(r#"{"buffers":[{"solution":"S","buffer":null}]}"#).unwrap();
        assert!(blank.validate().unwrap_err().contains("S"));
    }

    #[test]
    fn parses_tables_side_by_side_with_two_line_headers() {
        let row = |cells: &[&str]| cells.iter().map(|c| c.to_string()).collect::<Vec<_>>();
        let sheets = vec![
            (
                "Rates".to_string(),
                vec![
                    row(&["Solution", "Bag size", "S/Kits", "", "Solution", "Buffer"]),
                    row(&["SOL1", "456", "0.063", "", "SOL1", "500"]),
                    row(&["SOL2", "256", "0.035", "", "", ""]),
                ],
            ),
            (
                "Other".to_string(),
                vec![
                    row(&[
                        "No.\nStt",
                        "Line\nChuyền",
                        "Solution\nDung dịch",
                        "Family/SKU\nHọ",
                        "Reduction amount (kg)\nLượng giảm",
                    ]),
                    row(&["1", "BB1", "SOL1", "1XY45", "200"]),
                    row(&[]),
                    row(&["9", "BB9", "SOL9", "9", "9"]),
                ],
            ),
        ];
        let t = parse_tables(&sheets).unwrap();
        assert_eq!(t.kit_rates.as_ref().unwrap().len(), 2);
        assert_eq!(
            t.buffers.unwrap(),
            vec![SolutionBuffer {
                solution: "SOL1".into(),
                buffer: 500.0
            }]
        );
        assert_eq!(t.reductions.unwrap(), sample().reductions);
        assert!(t.waters.is_none());
        assert!(parse_tables(&[("X".into(), vec![row(&["A", "B"])])]).is_err());
    }
}
