use crate::tr;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::config::Settings;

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
    db.execute_batch("CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK(id = 1), revision INTEGER NOT NULL, data TEXT NOT NULL);")
        .map_err(|e| tr!("Không khởi tạo được cơ sở dữ liệu: {e}", "Could not initialise the database: {e}"))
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
