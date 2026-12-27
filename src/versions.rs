//! Dữ liệu phiên bản tài liệu lấy từ file export của Windchill và kiểm tra
//! phiên bản đã cấu hình trước khi in.

use crate::tr;
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::path::Path;

use calamine::{Reader, open_workbook_auto};
use serde::{Deserialize, Serialize};

use crate::config::{ExportColumns, Settings, VersionKind};
use crate::domain::{Batch, BatchScope, in_scope};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocVersion {
    pub number: String,
    pub version: String,
    pub revision: String,
    pub state: String,
}

/// Phần revision của version Windchill: `B.3` → `B`.
pub fn revision(version: &str) -> String {
    version
        .trim()
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// So sánh revision: số theo giá trị; chữ theo độ dài rồi thứ tự (Z < AA).
pub fn compare_revisions(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.trim().to_uppercase(), b.trim().to_uppercase());
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(x), Ok(y)) => x.cmp(&y),
        _ => a.len().cmp(&b.len()).then_with(|| a.cmp(&b)),
    }
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn excel_table(path: &Path) -> Result<Vec<Vec<Vec<String>>>, String> {
    let mut workbook = open_workbook_auto(path).map_err(|e| {
        tr!(
            "Không mở được file export: {e}. Nếu Windchill xuất dạng .xls, hãy chọn xuất CSV hoặc XLSX.",
            "Could not open the export file: {e}. If Windchill exported .xls, export as CSV or XLSX instead."
        )
    })?;
    let mut tables = Vec::new();
    for name in workbook.sheet_names().to_owned() {
        if let Ok(range) = workbook.worksheet_range(&name) {
            tables.push(
                range
                    .rows()
                    .map(|row| row.iter().map(|cell| cell.to_string()).collect())
                    .collect(),
            );
        }
    }
    Ok(tables)
}

fn csv_table(path: &Path) -> Result<Vec<Vec<String>>, String> {
    let bytes = std::fs::read(path).map_err(|e| {
        tr!(
            "Không đọc được file export: {e}",
            "Could not read the export file: {e}"
        )
    })?;
    let text =
        String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).into_owned();
    // Đoán dấu phân cách theo các dòng đầu (dòng tiêu đề có thể nằm sau vài dòng mô tả).
    let head: Vec<&str> = text.lines().take(30).collect();
    let delimiter = b",;\t"
        .iter()
        .copied()
        .rev()
        .max_by_key(|d| {
            head.iter()
                .map(|l| l.bytes().filter(|b| b == d).count())
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(b',');
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for record in reader.records() {
        let record =
            record.map_err(|e| tr!("File CSV không hợp lệ: {e}", "Invalid CSV file: {e}"))?;
        rows.push(record.iter().map(str::to_string).collect());
    }
    Ok(rows)
}

fn rows_from_table(table: &[Vec<String>], columns: &ExportColumns) -> Option<Vec<DocVersion>> {
    let position = |header: &[String], name: &str| header.iter().position(|h| same(h, name));
    for (index, header) in table.iter().enumerate().take(50) {
        let (Some(number), Some(version), Some(state)) = (
            position(header, &columns.number),
            position(header, &columns.version),
            position(header, &columns.state),
        ) else {
            continue;
        };
        let cell = |row: &Vec<String>, i: usize| {
            row.get(i).map(|s| s.trim().to_string()).unwrap_or_default()
        };
        return Some(
            table[index + 1..]
                .iter()
                .filter(|row| !cell(row, number).is_empty())
                .map(|row| {
                    let version = cell(row, version);
                    DocVersion {
                        number: cell(row, number),
                        revision: revision(&version),
                        version,
                        state: cell(row, state),
                    }
                })
                .collect(),
        );
    }
    None
}

/// Đọc file export (.xlsx/.xls/.xlsm/.csv/.txt) theo tên cột đã cấu hình.
pub fn read_export(path: &Path, columns: &ExportColumns) -> Result<Vec<DocVersion>, String> {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let tables = if matches!(extension.as_str(), "csv" | "txt") {
        vec![csv_table(path)?]
    } else {
        excel_table(path)?
    };
    tables
        .iter()
        .find_map(|table| rows_from_table(table, columns))
        .ok_or_else(|| {
            tr!(
                "File {} không có dòng tiêu đề chứa các cột {}, {}, {}",
                "File {} has no header row with the columns {}, {}, {}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                columns.number,
                columns.version,
                columns.state
            )
        })
}

/// Tên lưu tài liệu mới tải về: `<mã>_<revision>.xlsx` (đúng quy tắc tên template,
/// dùng để phát hiện file trùng trước khi tải).
pub fn download_name(document: &str, revision: &str) -> String {
    let name: String = format!("{document}_{revision}")
        .chars()
        .map(|c| {
            if r#"<>:"/\\|?*"#.contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!("{name}.xlsx")
}

/// Kết quả chép một file tải về vào thư mục của một SKU.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlacedFile {
    pub sku: String,
    pub path: String,
    /// Đã có file và không được ghi đè.
    pub skipped: bool,
}

/// Chép `source` vào từng thư mục `(sku, folder)` với tên `name`; file đã có chỉ bị ghi đè
/// khi `overwrite`. Nhiều SKU dùng chung thư mục thì chỉ chép một lần.
pub fn place_copies(
    source: &Path,
    name: &str,
    targets: &[(String, std::path::PathBuf)],
    overwrite: bool,
) -> Result<Vec<PlacedFile>, String> {
    let mut done = std::collections::BTreeMap::new();
    let mut placed = Vec::new();
    for (sku, folder) in targets {
        let path = folder.join(name);
        let skipped = match done.get(&path) {
            Some(&skipped) => skipped,
            None => {
                let skipped = path.exists() && !overwrite;
                if !skipped {
                    std::fs::copy(source, &path).map_err(|e| {
                        tr!(
                            "Không chép được file vào {}: {e}",
                            "Could not copy the file to {}: {e}",
                            path.display()
                        )
                    })?;
                }
                done.insert(path.clone(), skipped);
                skipped
            }
        };
        placed.push(PlacedFile {
            sku: sku.clone(),
            path: path.to_string_lossy().into_owned(),
            skipped,
        });
    }
    Ok(placed)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionIssue {
    pub sku: String,
    pub document: String,
    pub name: String,
    pub configured: String,
    /// Version đầy đủ mới nhất có hiệu lực (vd `B.3`).
    pub latest_version: String,
    /// Revision mới nhất (vd `B`).
    pub latest: String,
    pub state: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct VersionCheck {
    /// Có cấu hình script kiểm tra hoặc đã có dữ liệu phiên bản.
    pub enabled: bool,
    pub fetched_at: Option<String>,
    /// Dữ liệu không được cập nhật trong hôm nay.
    pub stale: bool,
    pub newer: Vec<VersionIssue>,
    /// Mã tài liệu không có trong dữ liệu (hoặc không có bản có hiệu lực).
    pub missing: Vec<String>,
}

/// Bản có hiệu lực mới nhất của một mã tài liệu.
pub fn latest<'a>(
    data: &'a [DocVersion],
    number: &str,
    states: &[String],
) -> Option<&'a DocVersion> {
    data.iter()
        .filter(|d| same(&d.number, number))
        .filter(|d| states.is_empty() || states.iter().any(|s| same(s, &d.state)))
        .max_by(|a, b| compare_revisions(&a.revision, &b.revision))
}

pub fn check(
    settings: &Settings,
    batches: &[Batch],
    data: &[DocVersion],
    fetched_at: Option<&str>,
    today: &str,
    scope: Option<&[BatchScope]>,
) -> VersionCheck {
    let script = &settings.automation.doc_check;
    let enabled = script.is_configured() || fetched_at.is_some();
    let mut result = VersionCheck {
        enabled,
        fetched_at: fetched_at.map(str::to_string),
        stale: fetched_at.is_none_or(|at| !at.starts_with(today)),
        ..Default::default()
    };
    if fetched_at.is_none() {
        return result;
    }
    let states = &script.export_columns().states;
    let mut seen = BTreeSet::new();
    for batch in batches {
        let Some(sku) = settings.skus.iter().find(|s| s.code == batch.sku) else {
            continue;
        };
        for doc in &sku.documents {
            if in_scope(scope, &batch.number, &doc.number).is_none()
                || !seen.insert((sku.code.clone(), doc.number.clone()))
            {
                continue;
            }
            match latest(data, &doc.number, states) {
                None => {
                    if !result.missing.contains(&doc.number) {
                        result.missing.push(doc.number.clone());
                    }
                }
                Some(found) => {
                    if compare_revisions(&found.revision, &revision(&doc.active_version))
                        == Ordering::Greater
                    {
                        result.newer.push(VersionIssue {
                            sku: sku.code.clone(),
                            document: doc.number.clone(),
                            name: doc.name.clone(),
                            configured: doc.active_version.clone(),
                            latest_version: found.version.clone(),
                            latest: found.revision.clone(),
                            state: found.state.clone(),
                        });
                    }
                }
            }
        }
    }
    result
}

/// Một dòng của bảng xem dữ liệu phiên bản (tab SKU Version / Document Version).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionRow {
    /// Mã SKU hoặc mã tài liệu.
    pub number: String,
    /// Tên tài liệu (rỗng với SKU).
    pub name: String,
    /// Các SKU dùng tài liệu này (rỗng với SKU).
    pub skus: Vec<String>,
    /// Version đang dùng trong app (rỗng với SKU).
    pub configured: String,
    /// Version có hiệu lực mới nhất trong dữ liệu Windchill (rỗng nếu không có).
    pub version: String,
    pub state: String,
    /// `available` | `update` (có revision mới hơn bản đang dùng) | `missing` (không có trong dữ liệu).
    pub status: String,
}

/// Bảng phiên bản của các SKU / tài liệu đã cấu hình trong app, mỗi mã một dòng
/// với bản có hiệu lực mới nhất.
pub fn overview(settings: &Settings, kind: VersionKind, data: &[DocVersion]) -> Vec<VersionRow> {
    let states = &settings
        .automation
        .check_script(kind)
        .export_columns()
        .states;
    let row = |number: &str, name: &str, skus: Vec<String>, configured: &str| {
        let found = latest(data, number, states);
        let status = match found {
            None => "missing",
            Some(found)
                if kind == VersionKind::Document
                    && compare_revisions(&found.revision, &revision(configured))
                        == Ordering::Greater =>
            {
                "update"
            }
            Some(_) => "available",
        };
        VersionRow {
            number: number.to_string(),
            name: name.to_string(),
            skus,
            configured: configured.to_string(),
            version: found.map(|f| f.version.clone()).unwrap_or_default(),
            state: found.map(|f| f.state.clone()).unwrap_or_default(),
            status: status.into(),
        }
    };
    match kind {
        VersionKind::Sku => settings
            .skus
            .iter()
            .map(|sku| row(&sku.code, "", Vec::new(), ""))
            .collect(),
        VersionKind::Document => {
            let mut rows: Vec<VersionRow> = Vec::new();
            for sku in &settings.skus {
                for doc in &sku.documents {
                    if let Some(existing) = rows.iter_mut().find(|r| r.number == doc.number) {
                        if !existing.skus.contains(&sku.code) {
                            existing.skus.push(sku.code.clone());
                        }
                        continue;
                    }
                    rows.push(row(
                        &doc.number,
                        &doc.name,
                        vec![sku.code.clone()],
                        &doc.active_version,
                    ));
                }
            }
            rows
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Document, Sku};
    use std::io::Write;

    #[test]
    fn compares_revisions() {
        assert_eq!(revision(" B.3 "), "B");
        assert_eq!(revision("C.33 (Design)"), "C");
        assert_eq!(revision("A"), "A");
        assert_eq!(compare_revisions("B", "a"), Ordering::Greater);
        assert_eq!(compare_revisions("AA", "Z"), Ordering::Greater);
        assert_eq!(compare_revisions("10", "9"), Ordering::Greater);
        assert_eq!(compare_revisions("b", "B"), Ordering::Equal);
    }

    fn columns() -> ExportColumns {
        ExportColumns::default()
    }

    #[test]
    fn reads_csv_exports_with_preamble() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.csv");
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(b"\xef\xbb\xbfSearch results;;\nNumber;Name;Version;State\nD1;Doc;B.3;Released\n;;;\nD2;Doc 2;A.1;In Work\n").unwrap();
        drop(file);
        let rows = read_export(&path, &columns()).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].revision, "B");
        assert_eq!(rows[1].state, "In Work");
        let plain = dir.path().join("plain.csv");
        std::fs::write(
            &plain,
            "Search results\nNumber,Name,Version,State\nD1,\"Doc, one\",B.3,Released\n",
        )
        .unwrap();
        let rows = read_export(&plain, &columns()).unwrap();
        assert_eq!((rows.len(), rows[0].version.as_str()), (1, "B.3"));
        let bad = ExportColumns {
            number: "Doc No".into(),
            ..columns()
        };
        assert!(read_export(&path, &bad).is_err());
    }

    #[test]
    fn names_downloaded_documents() {
        assert_eq!(download_name("D1", "B"), "D1_B.xlsx");
        assert_eq!(download_name("D/1", "B"), "D_1_B.xlsx");
    }

    #[test]
    fn copies_download_into_every_sku_folder() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("dl.xlsx");
        std::fs::write(&source, "new").unwrap();
        let (a, b) = (temp.path().join("a"), temp.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join("D1_B.xlsx"), "old").unwrap();
        let targets = vec![
            ("S1".to_string(), a.clone()),
            ("S2".to_string(), b.clone()),
            ("S3".to_string(), a.clone()),
        ];
        let placed = place_copies(&source, "D1_B.xlsx", &targets, false).unwrap();
        assert_eq!(
            placed.iter().map(|p| p.skipped).collect::<Vec<_>>(),
            [false, true, false]
        );
        assert_eq!(std::fs::read_to_string(a.join("D1_B.xlsx")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(b.join("D1_B.xlsx")).unwrap(), "old");
        place_copies(&source, "D1_B.xlsx", &targets, true).unwrap();
        assert_eq!(std::fs::read_to_string(b.join("D1_B.xlsx")).unwrap(), "new");
    }

    #[test]
    fn checks_configured_versions() {
        let data = vec![
            DocVersion {
                number: "D1".into(),
                version: "A.2".into(),
                revision: "A".into(),
                state: "Released".into(),
            },
            DocVersion {
                number: "D1".into(),
                version: "B.3".into(),
                revision: "B".into(),
                state: "released".into(),
            },
            DocVersion {
                number: "D1".into(),
                version: "C.1".into(),
                revision: "C".into(),
                state: "In Work".into(),
            },
            DocVersion {
                number: "D2".into(),
                version: "A.1".into(),
                revision: "A".into(),
                state: "Released".into(),
            },
        ];
        let doc = |number: &str, active: &str| Document {
            number: number.into(),
            active_version: active.into(),
            ..Default::default()
        };
        let settings = Settings {
            skus: vec![Sku {
                code: "S".into(),
                documents: vec![doc("D1", "A"), doc("D2", "A"), doc("D3", "A")],
                ..Default::default()
            }],
            ..Default::default()
        };
        let batch = |n: &str| Batch {
            sku: "S".into(),
            number: n.into(),
            rows: vec![],
        };
        let result = check(
            &settings,
            &[batch("B1"), batch("B2")],
            &data,
            Some("2026-11-20 08:00"),
            "2026-11-20",
            None,
        );
        assert!(result.enabled && !result.stale);
        assert_eq!(result.newer.len(), 1);
        assert_eq!(
            (
                result.newer[0].latest.as_str(),
                result.newer[0].latest_version.as_str()
            ),
            ("B", "B.3")
        );
        assert_eq!(result.missing, vec!["D3".to_string()]);
        let stale = check(
            &settings,
            &[batch("B1")],
            &data,
            Some("2026-11-19 08:00"),
            "2026-11-20",
            None,
        );
        assert!(stale.stale);
        let none = check(&settings, &[batch("B1")], &[], None, "2026-11-20", None);
        // Chỉ kiểm tra tài liệu trong phạm vi in.
        let scope = [BatchScope {
            batch: "B1".into(),
            documents: vec![crate::domain::DocumentScope {
                number: "D2".into(),
                issue_date: None,
            }],
            blank_mixing: false,
        }];
        let scoped = check(
            &settings,
            &[batch("B1")],
            &data,
            Some("2026-11-20 08:00"),
            "2026-11-20",
            Some(&scope),
        );
        assert!(scoped.newer.is_empty() && scoped.missing.is_empty());
        assert!(!none.enabled && none.newer.is_empty());

        let docs = overview(&settings, VersionKind::Document, &data);
        let status: Vec<(&str, &str, &str)> = docs
            .iter()
            .map(|r| (r.number.as_str(), r.version.as_str(), r.status.as_str()))
            .collect();
        assert_eq!(
            status,
            vec![
                ("D1", "B.3", "update"),
                ("D2", "A.1", "available"),
                ("D3", "", "missing")
            ]
        );
        assert_eq!(docs[0].skus, vec!["S".to_string()]);
        let skus = overview(&settings, VersionKind::Sku, &data);
        assert_eq!((skus.len(), skus[0].status.as_str()), (1, "missing"));
    }
}
