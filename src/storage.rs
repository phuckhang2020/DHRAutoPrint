use crate::tr;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::config::{Settings, VersionKind};
use crate::domain::Batch;
use crate::versions::DocVersion;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SavedSettings {
    pub revision: i64,
    pub settings: Settings,
}

pub fn open(path: &std::path::Path) -> Result<Connection, String> {
    let parent = path
        .parent()
        .ok_or(tr!("Đường dẫn dữ liệu không hợp lệ", "Invalid data path"))?;
    std::fs::create_dir_all(parent).map_err(|e| {
        tr!(
            "Không tạo được thư mục dữ liệu: {e}",
            "Could not create the data folder: {e}"
        )
    })?;
    let db = Connection::open(path).map_err(|e| {
        tr!(
            "Không mở được cơ sở dữ liệu: {e}",
            "Could not open the database: {e}"
        )
    })?;
    init(&db)?;
    Ok(db)
}

fn init(db: &Connection) -> Result<(), String> {
    let error = |e: rusqlite::Error| {
        tr!(
            "Không khởi tạo được cơ sở dữ liệu: {e}",
            "Could not initialise the database: {e}"
        )
    };
    db.execute_batch("CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK(id = 1), revision INTEGER NOT NULL, data TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS doc_versions (number TEXT NOT NULL, version TEXT NOT NULL, revision TEXT NOT NULL, state TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'sku');
        CREATE TABLE IF NOT EXISTS version_sources (kind TEXT PRIMARY KEY, fetched_at TEXT NOT NULL, source TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS activity_log (id INTEGER PRIMARY KEY AUTOINCREMENT, at TEXT NOT NULL, user TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL, ok INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS activity_log_at ON activity_log(at);
        CREATE TABLE IF NOT EXISTS print_runs (id INTEGER PRIMARY KEY AUTOINCREMENT, at TEXT NOT NULL, user TEXT NOT NULL, kind TEXT NOT NULL, printer TEXT NOT NULL, ok INTEGER NOT NULL, reason TEXT NOT NULL, batches TEXT NOT NULL, jobs TEXT NOT NULL);")
        .map_err(error)?;
    // Bản cũ chỉ có một loại dữ liệu phiên bản (dùng cho SKU): thêm cột `kind`
    // (dòng cũ thành 'sku') và chuyển `version_meta` sang `version_sources`.
    let has_kind = db
        .prepare("SELECT 1 FROM pragma_table_info('doc_versions') WHERE name = 'kind'")
        .and_then(|mut s| s.exists([]))
        .map_err(error)?;
    if !has_kind {
        db.execute_batch("ALTER TABLE doc_versions ADD COLUMN kind TEXT NOT NULL DEFAULT 'sku'")
            .map_err(error)?;
    }
    let legacy_meta = db
        .prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'version_meta'")
        .and_then(|mut s| s.exists([]))
        .map_err(error)?;
    if legacy_meta {
        db.execute_batch(
            "INSERT OR IGNORE INTO version_sources (kind, fetched_at, source) SELECT 'sku', fetched_at, source FROM version_meta WHERE id = 1;
             DROP TABLE version_meta;",
        )
        .map_err(error)?;
    }
    Ok(())
}

pub fn load(db: &Connection) -> Result<SavedSettings, String> {
    let row: Option<(i64, String)> = db
        .query_row(
            "SELECT revision, data FROM settings WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| {
            tr!(
                "Không đọc được cấu hình: {e}",
                "Could not read the configuration: {e}"
            )
        })?;
    match row {
        Some((revision, data)) => {
            let mut settings: Settings = serde_json::from_str(&data).map_err(|e| {
                tr!(
                    "Cấu hình đã lưu không hợp lệ: {e}",
                    "The saved configuration is invalid: {e}"
                )
            })?;
            settings.migrate();
            settings.validate_draft()?;
            Ok(SavedSettings { revision, settings })
        }
        None => Ok(SavedSettings::default()),
    }
}

pub fn save(db: &mut Connection, value: &SavedSettings) -> Result<SavedSettings, String> {
    value.settings.validate_draft()?;
    let data = serde_json::to_string(&value.settings).map_err(|e| {
        tr!(
            "Không mã hóa được cấu hình: {e}",
            "Could not encode the configuration: {e}"
        )
    })?;
    let tx = db.transaction().map_err(|e| {
        tr!(
            "Không bắt đầu được lưu cấu hình: {e}",
            "Could not start saving the configuration: {e}"
        )
    })?;
    let current: Option<i64> = tx
        .query_row("SELECT revision FROM settings WHERE id=1", [], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|e| {
            tr!(
                "Không đọc được phiên bản cấu hình: {e}",
                "Could not read the configuration revision: {e}"
            )
        })?;
    if current.unwrap_or(0) != value.revision {
        return Err(tr!(
            "Cấu hình đã thay đổi ở cửa sổ khác. Hãy tải lại trước khi lưu.",
            "The configuration was changed in another window. Reload before saving."
        ));
    }
    let revision = value.revision.checked_add(1).ok_or(tr!(
        "Số phiên bản cấu hình vượt giới hạn",
        "The configuration revision number exceeded its limit"
    ))?;
    tx.execute("INSERT INTO settings (id, revision, data) VALUES (1, ?1, ?2) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision, data=excluded.data", params![revision, data])
        .map_err(|e| tr!("Không lưu được cấu hình: {e}", "Could not save the configuration: {e}"))?;
    tx.commit().map_err(|e| {
        tr!(
            "Không hoàn tất lưu cấu hình: {e}",
            "Could not finish saving the configuration: {e}"
        )
    })?;
    Ok(SavedSettings {
        revision,
        settings: value.settings.clone(),
    })
}

/// Trạng thái dữ liệu phiên bản đã nạp.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct VersionStatus {
    pub fetched_at: Option<String>,
    pub source: String,
    pub count: usize,
}

/// Thay toàn bộ dữ liệu phiên bản của một loại.
pub fn save_versions(
    db: &mut Connection,
    kind: VersionKind,
    rows: &[DocVersion],
    fetched_at: &str,
    source: &str,
) -> Result<(), String> {
    let error = |e: rusqlite::Error| {
        tr!(
            "Không lưu được dữ liệu phiên bản: {e}",
            "Could not save the version data: {e}"
        )
    };
    let kind = kind.as_str();
    let tx = db.transaction().map_err(error)?;
    tx.execute("DELETE FROM doc_versions WHERE kind = ?1", [kind])
        .map_err(error)?;
    {
        let mut insert = tx
            .prepare("INSERT INTO doc_versions (number, version, revision, state, kind) VALUES (?1, ?2, ?3, ?4, ?5)")
            .map_err(error)?;
        for row in rows {
            insert
                .execute(params![
                    row.number,
                    row.version,
                    row.revision,
                    row.state,
                    kind
                ])
                .map_err(error)?;
        }
    }
    tx.execute(
        "INSERT INTO version_sources (kind, fetched_at, source) VALUES (?1, ?2, ?3) ON CONFLICT(kind) DO UPDATE SET fetched_at=excluded.fetched_at, source=excluded.source",
        params![kind, fetched_at, source],
    )
    .map_err(error)?;
    tx.commit().map_err(error)
}

pub fn load_versions(
    db: &Connection,
    kind: VersionKind,
) -> Result<(Vec<DocVersion>, VersionStatus), String> {
    let error = |e: rusqlite::Error| {
        tr!(
            "Không đọc được dữ liệu phiên bản: {e}",
            "Could not read the version data: {e}"
        )
    };
    let kind = kind.as_str();
    let meta: Option<(String, String)> = db
        .query_row(
            "SELECT fetched_at, source FROM version_sources WHERE kind = ?1",
            [kind],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(error)?;
    let mut statement = db
        .prepare("SELECT number, version, revision, state FROM doc_versions WHERE kind = ?1")
        .map_err(error)?;
    let rows = statement
        .query_map([kind], |row| {
            Ok(DocVersion {
                number: row.get(0)?,
                version: row.get(1)?,
                revision: row.get(2)?,
                state: row.get(3)?,
            })
        })
        .map_err(error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(error)?;
    let status = VersionStatus {
        count: rows.len(),
        fetched_at: meta.as_ref().map(|m| m.0.clone()),
        source: meta.map(|m| m.1).unwrap_or_default(),
    };
    Ok((rows, status))
}

/// Dữ liệu phiên bản của một loại, dùng cho sao lưu / khôi phục.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VersionSet {
    pub rows: Vec<DocVersion>,
    pub fetched_at: Option<String>,
    pub source: String,
}

pub fn export_versions(db: &Connection, kind: VersionKind) -> Result<VersionSet, String> {
    let (rows, status) = load_versions(db, kind)?;
    Ok(VersionSet {
        rows,
        fetched_at: status.fetched_at,
        source: status.source,
    })
}

/// Khôi phục từ bản sao lưu: thay toàn bộ cấu hình và dữ liệu phiên bản trong một
/// giao dịch. Revision tăng lên để bản nháp đang mở ở cửa sổ khác không ghi đè được.
pub fn restore(
    db: &mut Connection,
    settings: &Settings,
    versions: &[(VersionKind, VersionSet)],
) -> Result<SavedSettings, String> {
    settings.validate_draft()?;
    let error = |e: rusqlite::Error| {
        tr!(
            "Không khôi phục được cấu hình: {e}",
            "Could not restore the configuration: {e}"
        )
    };
    let data = serde_json::to_string(settings).map_err(|e| {
        tr!(
            "Không mã hóa được cấu hình: {e}",
            "Could not encode the configuration: {e}"
        )
    })?;
    let tx = db.transaction().map_err(error)?;
    let current: Option<i64> = tx
        .query_row("SELECT revision FROM settings WHERE id=1", [], |row| {
            row.get(0)
        })
        .optional()
        .map_err(error)?;
    let revision = current.unwrap_or(0).checked_add(1).ok_or(tr!(
        "Số phiên bản cấu hình vượt giới hạn",
        "The configuration revision number exceeded its limit"
    ))?;
    tx.execute("INSERT INTO settings (id, revision, data) VALUES (1, ?1, ?2) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision, data=excluded.data", params![revision, data])
        .map_err(error)?;
    for (kind, set) in versions {
        let kind = kind.as_str();
        tx.execute("DELETE FROM doc_versions WHERE kind = ?1", [kind])
            .map_err(error)?;
        tx.execute("DELETE FROM version_sources WHERE kind = ?1", [kind])
            .map_err(error)?;
        {
            let mut insert = tx
                .prepare("INSERT INTO doc_versions (number, version, revision, state, kind) VALUES (?1, ?2, ?3, ?4, ?5)")
                .map_err(error)?;
            for row in &set.rows {
                insert
                    .execute(params![
                        row.number,
                        row.version,
                        row.revision,
                        row.state,
                        kind
                    ])
                    .map_err(error)?;
            }
        }
        if let Some(fetched_at) = &set.fetched_at {
            tx.execute(
                "INSERT INTO version_sources (kind, fetched_at, source) VALUES (?1, ?2, ?3)",
                params![kind, fetched_at, set.source],
            )
            .map_err(error)?;
        }
    }
    tx.commit().map_err(error)?;
    Ok(SavedSettings {
        revision,
        settings: settings.clone(),
    })
}

/// Một dòng nhật ký hoạt động.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    /// `YYYY-MM-DD HH:MM:SS` theo giờ máy.
    pub at: String,
    pub user: String,
    pub action: String,
    pub detail: String,
    pub ok: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LogPage {
    pub entries: Vec<LogEntry>,
    /// Tổng số dòng khớp bộ lọc (có thể lớn hơn số dòng trả về).
    pub total: usize,
}

pub fn log_activity(db: &Connection, entry: &LogEntry) -> Result<(), String> {
    db.execute(
        "INSERT INTO activity_log (at, user, action, detail, ok) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![entry.at, entry.user, entry.action, entry.detail, entry.ok],
    )
    .map(|_| ())
    .map_err(|e| {
        tr!(
            "Không ghi được nhật ký: {e}",
            "Could not write the activity log: {e}"
        )
    })
}

/// Nhật ký trong khoảng `[from, to]` (chuỗi `YYYY-MM-DD HH:MM:SS`, rỗng = không giới hạn),
/// người dùng chứa `user` (không phân biệt hoa thường); mới nhất trước, tối đa `limit` dòng.
pub fn query_log(
    db: &Connection,
    from: &str,
    to: &str,
    user: &str,
    limit: usize,
) -> Result<LogPage, String> {
    let error = |e: rusqlite::Error| {
        tr!(
            "Không đọc được nhật ký: {e}",
            "Could not read the activity log: {e}"
        )
    };
    let pattern = format!(
        "%{}%",
        user.trim()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let filter =
        "WHERE (?1 = '' OR at >= ?1) AND (?2 = '' OR at <= ?2) AND user LIKE ?3 ESCAPE '\\'";
    let total: i64 = db
        .query_row(
            &format!("SELECT COUNT(*) FROM activity_log {filter}"),
            params![from, to, pattern],
            |row| row.get(0),
        )
        .map_err(error)?;
    let mut statement = db
        .prepare(&format!(
            "SELECT at, user, action, detail, ok FROM activity_log {filter} ORDER BY at DESC, id DESC LIMIT ?4"
        ))
        .map_err(error)?;
    let entries = statement
        .query_map(params![from, to, pattern, limit as i64], |row| {
            Ok(LogEntry {
                at: row.get(0)?,
                user: row.get(1)?,
                action: row.get(2)?,
                detail: row.get(3)?,
                ok: row.get(4)?,
            })
        })
        .map_err(error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(error)?;
    Ok(LogPage {
        entries,
        total: usize::try_from(total).unwrap_or(0),
    })
}

/// Một tài liệu đã gửi in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintedJob {
    pub batch: String,
    pub sku: String,
    pub document: String,
    pub version: String,
    /// `YYYY-MM-DD`.
    pub issue_date: String,
}

/// Một lần gửi in, kèm dữ liệu batch để in lại không phải nhập lại.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PrintRun {
    pub at: String,
    pub user: String,
    /// `print` | `print_after_pdf`.
    pub kind: String,
    pub printer: String,
    pub ok: bool,
    /// Lý do in lại (rỗng khi in lần đầu).
    pub reason: String,
    pub batches: Vec<Batch>,
    pub jobs: Vec<PrintedJob>,
}

pub fn add_print_run(db: &Connection, run: &PrintRun) -> Result<(), String> {
    let error = |e: String| {
        tr!(
            "Không ghi được lịch sử in: {e}",
            "Could not write the print history: {e}"
        )
    };
    let batches = serde_json::to_string(&run.batches).map_err(|e| error(e.to_string()))?;
    let jobs = serde_json::to_string(&run.jobs).map_err(|e| error(e.to_string()))?;
    db.execute(
        "INSERT INTO print_runs (at, user, kind, printer, ok, reason, batches, jobs) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![run.at, run.user, run.kind, run.printer, run.ok, run.reason, batches, jobs],
    )
    .map(|_| ())
    .map_err(|e| error(e.to_string()))
}

/// Các lần in khớp mọi từ trong `text` (thời gian, người in, batch, SKU, tài liệu, lý do);
/// mới nhất trước.
pub fn print_history(db: &Connection, text: &str, limit: usize) -> Result<Vec<PrintRun>, String> {
    let error = |e: rusqlite::Error| history_error(&e.to_string());
    let words: Vec<String> = text
        .to_lowercase()
        .split_whitespace()
        .map(Into::into)
        .collect();
    let mut statement = db
        .prepare("SELECT at, user, kind, printer, ok, reason, batches, jobs FROM print_runs ORDER BY id DESC")
        .map_err(error)?;
    let mut rows = statement.query([]).map_err(error)?;
    let mut runs = Vec::new();
    while let Some(row) = rows.next().map_err(error)? {
        let get = |i: usize| row.get::<_, String>(i).map_err(error);
        let (at, user, reason, jobs) = (get(0)?, get(1)?, get(5)?, get(7)?);
        let haystack = format!("{at} {user} {reason} {jobs}").to_lowercase();
        if !words.iter().all(|word| haystack.contains(word)) {
            continue;
        }
        runs.push(PrintRun {
            kind: get(2)?,
            printer: get(3)?,
            ok: row.get(4).map_err(error)?,
            batches: serde_json::from_str(&get(6)?).map_err(|e| history_error(&e.to_string()))?,
            jobs: serde_json::from_str(&jobs).map_err(|e| history_error(&e.to_string()))?,
            at,
            user,
            reason,
        });
        if runs.len() == limit {
            break;
        }
    }
    Ok(runs)
}

fn history_error(e: &str) -> String {
    tr!(
        "Không đọc được lịch sử in: {e}",
        "Could not read the print history: {e}"
    )
}

/// Lần in **đầu tiên** của từng tài liệu thuộc các batch (để biết Issue Date gốc).
pub fn first_printed(db: &Connection, batches: &[&str]) -> Result<Vec<PrintedJob>, String> {
    let error = |e: rusqlite::Error| history_error(&e.to_string());
    let mut statement = db
        .prepare("SELECT jobs FROM print_runs ORDER BY id")
        .map_err(error)?;
    let mut rows = statement.query([]).map_err(error)?;
    let mut printed: Vec<PrintedJob> = Vec::new();
    while let Some(row) = rows.next().map_err(error)? {
        let jobs: Vec<PrintedJob> = serde_json::from_str(&row.get::<_, String>(0).map_err(error)?)
            .map_err(|e| history_error(&e.to_string()))?;
        for job in jobs {
            if batches.contains(&job.batch.as_str())
                && !printed
                    .iter()
                    .any(|p| p.batch == job.batch && p.document == job.document)
            {
                printed.push(job);
            }
        }
    }
    Ok(printed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_print_history_and_finds_first_print() {
        let db = Connection::open_in_memory().unwrap();
        init(&db).unwrap();
        let run = |at: &str, reason: &str, documents: &[&str]| PrintRun {
            at: at.into(),
            user: "u".into(),
            kind: "print".into(),
            printer: "P".into(),
            ok: true,
            reason: reason.into(),
            batches: vec![Batch {
                sku: "S".into(),
                number: "B1".into(),
                rows: vec![[("Batch Number".to_string(), "B1".into())].into()],
            }],
            jobs: documents
                .iter()
                .map(|d| PrintedJob {
                    batch: "B1".into(),
                    sku: "S".into(),
                    document: (*d).into(),
                    version: "A".into(),
                    issue_date: at[..10].into(),
                })
                .collect(),
        };
        add_print_run(&db, &run("2026-01-01 08:00:00", "", &["D1"])).unwrap();
        add_print_run(&db, &run("2026-01-05 08:00:00", "rách giấy", &["D1", "D2"])).unwrap();
        let first = first_printed(&db, &["B1"]).unwrap();
        let dates: Vec<_> = first
            .iter()
            .map(|p| (p.document.as_str(), p.issue_date.as_str()))
            .collect();
        assert_eq!(dates, [("D1", "2026-01-01"), ("D2", "2026-01-05")]);
        assert!(first_printed(&db, &["B2"]).unwrap().is_empty());
        let found = print_history(&db, "b1 rách", 10).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].batches[0].rows[0]["Batch Number"].text, "B1");
        assert_eq!(
            print_history(&db, "", 10).unwrap()[0].at,
            "2026-01-05 08:00:00"
        );
        assert!(print_history(&db, "2025", 10).unwrap().is_empty());
    }

    #[test]
    fn saves_and_rejects_stale_updates() {
        let mut db = Connection::open_in_memory().unwrap();
        init(&db).unwrap();
        let first = load(&db).unwrap();
        let saved = save(&mut db, &first).unwrap();
        assert_eq!(saved.revision, 1);
        assert!(save(&mut db, &first).is_err());
        assert_eq!(load(&db).unwrap().revision, 1);
    }

    #[test]
    fn restore_replaces_settings_and_versions() {
        let mut db = Connection::open_in_memory().unwrap();
        init(&db).unwrap();
        let empty = load(&db).unwrap();
        let first = save(&mut db, &empty).unwrap();
        save_versions(&mut db, VersionKind::Document, &[], "2026-01-01", "old").unwrap();
        let mut settings = Settings::default();
        settings.automation.export_folder = r"D:\X".into();
        let sku = VersionSet {
            rows: vec![DocVersion {
                number: "N1".into(),
                version: "A.1".into(),
                revision: "A".into(),
                state: "Released".into(),
            }],
            fetched_at: Some("2026-12-01 08:00".into()),
            source: "file.xlsx".into(),
        };
        let restored = restore(
            &mut db,
            &settings,
            &[
                (VersionKind::Sku, sku.clone()),
                (VersionKind::Document, VersionSet::default()),
            ],
        )
        .unwrap();
        assert_eq!(restored.revision, first.revision + 1);
        assert_eq!(
            load(&db).unwrap().settings.automation.export_folder,
            r"D:\X"
        );
        // Bản nháp cũ không ghi đè được cấu hình vừa khôi phục.
        assert!(save(&mut db, &first).is_err());
        assert_eq!(export_versions(&db, VersionKind::Sku).unwrap(), sku);
        assert_eq!(
            export_versions(&db, VersionKind::Document).unwrap(),
            VersionSet::default()
        );
    }

    #[test]
    fn filters_activity_log() {
        let db = Connection::open_in_memory().unwrap();
        init(&db).unwrap();
        let entry = |at: &str, user: &str| LogEntry {
            at: at.into(),
            user: user.into(),
            action: "print".into(),
            detail: String::new(),
            ok: true,
        };
        for (at, user) in [
            ("2026-11-01 08:00:00", "an@PC1"),
            ("2026-11-20 08:00:00", "binh@PC2"),
            ("2026-11-20 17:30:00", "An@PC1"),
            ("2026-11-21 09:00:00", "a_b@PC3"),
        ] {
            log_activity(&db, &entry(at, user)).unwrap();
        }
        let all = query_log(&db, "", "", "", 10).unwrap();
        assert_eq!(all.total, 4);
        assert_eq!(all.entries[0].at, "2026-11-21 09:00:00");
        let day = query_log(&db, "2026-11-20 00:00:00", "2026-11-20 23:59:59", "", 10).unwrap();
        assert_eq!(day.total, 2);
        let user = query_log(&db, "", "", "an", 10).unwrap();
        assert_eq!(user.total, 2);
        // "_" là ký tự thường, không phải ký tự đại diện của LIKE.
        assert_eq!(query_log(&db, "", "", "a_", 10).unwrap().total, 1);
        let limited = query_log(&db, "", "", "", 1).unwrap();
        assert_eq!((limited.total, limited.entries.len()), (4, 1));
    }

    #[test]
    fn replaces_version_data() {
        use VersionKind::{Document, Sku};
        let mut db = Connection::open_in_memory().unwrap();
        init(&db).unwrap();
        assert!(load_versions(&db, Sku).unwrap().1.fetched_at.is_none());
        let row = |n: &str| DocVersion {
            number: n.into(),
            version: "B.1".into(),
            revision: "B".into(),
            state: "Released".into(),
        };
        save_versions(
            &mut db,
            Sku,
            &[row("S1"), row("S2")],
            "2026-11-20 08:00",
            "auto",
        )
        .unwrap();
        save_versions(&mut db, Document, &[row("D1")], "2026-11-20 08:30", "auto").unwrap();
        save_versions(&mut db, Sku, &[row("S3")], "2026-11-20 09:00", "file").unwrap();
        let (rows, status) = load_versions(&db, Sku).unwrap();
        assert_eq!(rows, vec![row("S3")]);
        assert_eq!((status.count, status.source.as_str()), (1, "file"));
        assert_eq!(status.fetched_at.as_deref(), Some("2026-11-20 09:00"));
        let (rows, status) = load_versions(&db, Document).unwrap();
        assert_eq!(rows, vec![row("D1")]);
        assert_eq!(status.fetched_at.as_deref(), Some("2026-11-20 08:30"));
    }

    #[test]
    fn migrates_single_version_table() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE doc_versions (number TEXT NOT NULL, version TEXT NOT NULL, revision TEXT NOT NULL, state TEXT NOT NULL);
             CREATE TABLE version_meta (id INTEGER PRIMARY KEY CHECK(id = 1), fetched_at TEXT NOT NULL, source TEXT NOT NULL);
             INSERT INTO doc_versions VALUES ('S1', 'A.2', 'A', 'Released');
             INSERT INTO version_meta VALUES (1, '2026-11-19 07:00', 'auto');",
        )
        .unwrap();
        init(&db).unwrap();
        init(&db).unwrap();
        let (rows, status) = load_versions(&db, VersionKind::Sku).unwrap();
        assert_eq!((rows.len(), rows[0].number.as_str()), (1, "S1"));
        assert_eq!(status.fetched_at.as_deref(), Some("2026-11-19 07:00"));
        let (rows, status) = load_versions(&db, VersionKind::Document).unwrap();
        assert!(rows.is_empty() && status.fetched_at.is_none());
        save_versions(
            &mut db,
            VersionKind::Document,
            &[],
            "2026-11-20 08:00",
            "file",
        )
        .unwrap();
        assert_eq!(load_versions(&db, VersionKind::Sku).unwrap().0.len(), 1);
    }
}
