//! Sao lưu / khôi phục cấu hình để chuyển sang máy khác.
//!
//! File `.dhrbak` là một zip gồm `manifest.json`, `settings.json`, `versions.json`
//! và các template được cấu hình tham chiếu dưới `templates/<đường dẫn tương đối>`.
//! Đường dẫn tương đối tính từ thư mục gốc chung của các template (`Manifest.root`);
//! khi khôi phục, template được chép vào thư mục người dùng chọn và cấu hình được sửa
//! đường dẫn theo. Nhật ký hoạt động và tuỳ chọn riêng của máy không được sao lưu.

use crate::config::{Settings, VersionKind};
use crate::storage::VersionSet;
use crate::tr;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf, Prefix};

/// Phiên bản định dạng file sao lưu.
pub const FORMAT: u32 = 1;
pub const EXTENSION: &str = "dhrbak";
const MANIFEST: &str = "manifest.json";
const SETTINGS: &str = "settings.json";
const VERSIONS: &str = "versions.json";
const TEMPLATES: &str = "templates/";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub format: u32,
    pub app_version: String,
    pub created_at: String,
    /// Thư mục gốc chung của các template trên máy cũ ("" nếu không có, vd nhiều ổ đĩa).
    pub root: String,
    pub templates: Vec<TemplateEntry>,
    /// Template có trong cấu hình nhưng không tìm thấy trên máy cũ lúc sao lưu.
    pub missing: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateEntry {
    /// Đường dẫn trong cấu hình cũ.
    pub path: String,
    /// Đường dẫn tương đối (phân cách `/`) dưới `templates/` và dưới thư mục đích.
    pub relative: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VersionData {
    pub sku: VersionSet,
    pub document: VersionSet,
}

impl VersionData {
    pub fn into_list(self) -> Vec<(VersionKind, VersionSet)> {
        vec![
            (VersionKind::Sku, self.sku),
            (VersionKind::Document, self.document),
        ]
    }
}

#[derive(Clone, Debug)]
pub struct Backup {
    pub manifest: Manifest,
    pub settings: Settings,
    pub versions: VersionData,
}

/// Kết quả chép template khi khôi phục.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TemplateResult {
    /// Số file đã ghi.
    pub written: usize,
    /// Số file đã có sẵn với nội dung giống hệt.
    pub unchanged: usize,
    /// File đã có ở thư mục đích nhưng khác nội dung (đã ghi đè hoặc giữ nguyên tuỳ lựa chọn).
    pub conflicts: Vec<String>,
}

fn bad_file(e: impl std::fmt::Display) -> String {
    tr!("File sao lưu không hợp lệ: {e}", "Invalid backup file: {e}")
}

/// Mọi đường dẫn template trong cấu hình (bỏ trống, bỏ trùng).
pub fn collect_templates(settings: &Settings) -> Vec<String> {
    let mut set = BTreeSet::new();
    for sku in &settings.skus {
        for document in &sku.documents {
            for version in &document.versions {
                if !version.template.trim().is_empty() {
                    set.insert(version.template.clone());
                }
            }
        }
    }
    set.into_iter().collect()
}

fn same_component(a: &Component, b: &Component) -> bool {
    a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
}

/// Thư mục cha chung dài nhất của các file (so sánh không phân biệt hoa thường như Windows).
pub fn common_root(files: &[PathBuf]) -> Option<PathBuf> {
    let mut parents = files.iter().filter_map(|p| p.parent());
    let mut common: Vec<Component> = parents.next()?.components().collect();
    for parent in parents {
        let n = common
            .iter()
            .zip(parent.components())
            .take_while(|(a, b)| same_component(a, b))
            .count();
        common.truncate(n);
    }
    if !common.iter().any(|c| matches!(c, Component::Prefix(_))) {
        return None;
    }
    Some(common.iter().collect())
}

/// Các thành phần của `path` sau `root`, nếu `path` nằm dưới `root`.
fn strip_root(path: &Path, root: &Path) -> Option<Vec<String>> {
    let mut parts = path.components();
    for want in root.components() {
        if !same_component(&want, &parts.next()?) {
            return None;
        }
    }
    let rest: Vec<String> = parts
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(rest)
}

/// Tên tương đối của template trong file sao lưu.
pub fn relative_name(path: &Path, root: Option<&Path>) -> String {
    if let Some(rest) = root.and_then(|root| strip_root(path, root))
        && !rest.is_empty()
    {
        return rest.join("/");
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                    parts.push((d as char).to_ascii_uppercase().to_string())
                }
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                    parts.push("unc".into());
                    parts.push(server.to_string_lossy().into_owned());
                    parts.push(share.to_string_lossy().into_owned());
                }
                _ => parts.push("other".into()),
            },
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir => parts.push("_up".into()),
            Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
        }
    }
    parts.join("/")
}

/// Đường dẫn tương đối an toàn để giải nén (chặn `..`, đường dẫn tuyệt đối, ký tự cấm).
pub fn safe_relative(relative: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in relative.split('/') {
        let forbidden = |c: char| c.is_control() || r#"\:<>"|?*"#.contains(c);
        if part.is_empty() || part == "." || part == ".." || part.contains(forbidden) {
            return None;
        }
        path.push(part);
    }
    (!path.as_os_str().is_empty()).then_some(path)
}

/// Ghi file sao lưu vào `dest` (ghi file tạm rồi đổi tên).
pub fn create(
    dest: &Path,
    settings: &Settings,
    versions: &VersionData,
    app_version: &str,
    created_at: &str,
) -> Result<Manifest, String> {
    let all = collect_templates(settings);
    let (existing, missing): (Vec<String>, Vec<String>) =
        all.into_iter().partition(|p| Path::new(p).is_file());
    let files: Vec<PathBuf> = existing.iter().map(PathBuf::from).collect();
    let root = common_root(&files);
    let mut used: HashMap<String, String> = HashMap::new();
    let mut templates = Vec::new();
    let mut sources = Vec::new();
    for (path, file) in existing.iter().zip(&files) {
        let relative = relative_name(file, root.as_deref());
        // Hai cách viết khác hoa/thường của cùng một file dùng chung một mục.
        let key = relative.to_lowercase();
        let relative = match used.get(&key) {
            Some(first) => first.clone(),
            None => {
                used.insert(key, relative.clone());
                sources.push((relative.clone(), file.clone()));
                relative
            }
        };
        templates.push(TemplateEntry {
            path: path.clone(),
            relative,
        });
    }
    let manifest = Manifest {
        format: FORMAT,
        app_version: app_version.into(),
        created_at: created_at.into(),
        root: root
            .map(|r| r.to_string_lossy().into_owned())
            .unwrap_or_default(),
        templates,
        missing,
    };
    let write_error = |e: &dyn std::fmt::Display| {
        tr!(
            "Không ghi được file sao lưu {}: {e}",
            "Could not write the backup file {}: {e}",
            dest.display()
        )
    };
    let temp = dest.with_extension(format!("{EXTENSION}.tmp"));
    let result = (|| -> Result<(), String> {
        let file = std::fs::File::create(&temp).map_err(|e| write_error(&e))?;
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in [
            (MANIFEST, to_json(&manifest)?),
            (SETTINGS, to_json(settings)?),
            (VERSIONS, to_json(versions)?),
        ] {
            zip.start_file(name, options).map_err(|e| write_error(&e))?;
            zip.write_all(&bytes).map_err(|e| write_error(&e))?;
        }
        for (relative, file) in &sources {
            let bytes = std::fs::read(file).map_err(|e| {
                tr!(
                    "Không đọc được template {}: {e}",
                    "Could not read template {}: {e}",
                    file.display()
                )
            })?;
            zip.start_file(format!("{TEMPLATES}{relative}"), options)
                .map_err(|e| write_error(&e))?;
            zip.write_all(&bytes).map_err(|e| write_error(&e))?;
        }
        zip.finish().map_err(|e| write_error(&e))?;
        std::fs::rename(&temp, dest).map_err(|e| write_error(&e))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result.map(|()| manifest)
}

fn to_json(value: &impl Serialize) -> Result<Vec<u8>, String> {
    serde_json::to_vec_pretty(value).map_err(|e| {
        tr!(
            "Không mã hóa được dữ liệu sao lưu: {e}",
            "Could not encode the backup data: {e}"
        )
    })
}

fn open_archive(path: &Path) -> Result<zip::ZipArchive<std::fs::File>, String> {
    let file = std::fs::File::open(path).map_err(|e| {
        tr!(
            "Không mở được file sao lưu {}: {e}",
            "Could not open the backup file {}: {e}",
            path.display()
        )
    })?;
    zip::ZipArchive::new(file).map_err(bad_file)
}

fn read_entry(archive: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Result<Vec<u8>, String> {
    let mut entry = archive
        .by_name(name)
        .map_err(|_| bad_file(tr!("thiếu {name}", "{name} is missing")))?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).map_err(bad_file)?;
    Ok(bytes)
}

/// Đọc và kiểm tra file sao lưu; cấu hình được chuyển sang định dạng hiện tại.
pub fn read(path: &Path) -> Result<Backup, String> {
    let mut archive = open_archive(path)?;
    let manifest: Manifest =
        serde_json::from_slice(&read_entry(&mut archive, MANIFEST)?).map_err(bad_file)?;
    if manifest.format == 0 {
        return Err(bad_file(tr!(
            "thiếu phiên bản định dạng",
            "no format version"
        )));
    }
    if manifest.format > FORMAT {
        return Err(tr!(
            "File sao lưu được tạo bởi phiên bản app mới hơn ({}). Hãy cập nhật app rồi thử lại.",
            "The backup was made by a newer app version ({}). Update the app and try again.",
            manifest.app_version
        ));
    }
    for template in &manifest.templates {
        if safe_relative(&template.relative).is_none() {
            return Err(bad_file(&template.relative));
        }
        archive
            .by_name(&format!("{TEMPLATES}{}", template.relative))
            .map_err(|_| bad_file(tr!("thiếu {}", "{} is missing", template.relative)))?;
    }
    let mut settings: Settings =
        serde_json::from_slice(&read_entry(&mut archive, SETTINGS)?).map_err(bad_file)?;
    settings.migrate();
    settings.validate_draft()?;
    let versions: VersionData =
        serde_json::from_slice(&read_entry(&mut archive, VERSIONS)?).map_err(bad_file)?;
    Ok(Backup {
        manifest,
        settings,
        versions,
    })
}

/// Chép template từ file sao lưu vào `dest`. `overwrite = None` chỉ kiểm tra (không ghi);
/// `Some(false)` giữ file khác nội dung đã có ở đích; `Some(true)` ghi đè.
pub fn restore_templates(
    path: &Path,
    manifest: &Manifest,
    dest: &Path,
    overwrite: Option<bool>,
) -> Result<TemplateResult, String> {
    let mut archive = open_archive(path)?;
    let mut result = TemplateResult::default();
    let relatives: BTreeSet<&str> = manifest
        .templates
        .iter()
        .map(|t| t.relative.as_str())
        .collect();
    for relative in relatives {
        let target = dest.join(safe_relative(relative).ok_or_else(|| bad_file(relative))?);
        let bytes = read_entry(&mut archive, &format!("{TEMPLATES}{relative}"))?;
        if target.exists() {
            let current = std::fs::read(&target).map_err(|e| {
                tr!(
                    "Không đọc được file {}: {e}",
                    "Could not read file {}: {e}",
                    target.display()
                )
            })?;
            if current == bytes {
                result.unchanged += 1;
                continue;
            }
            result.conflicts.push(target.to_string_lossy().into_owned());
            if overwrite != Some(true) {
                continue;
            }
        }
        if overwrite.is_none() {
            continue;
        }
        let write_error = |e: std::io::Error| {
            tr!(
                "Không ghi được template {}: {e}",
                "Could not write template {}: {e}",
                target.display()
            )
        };
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(write_error)?;
        }
        std::fs::write(&target, bytes).map_err(write_error)?;
        result.written += 1;
    }
    Ok(result)
}

/// Sửa đường dẫn template (và thư mục export nếu nằm dưới thư mục gốc cũ) theo `dest`.
pub fn rewrite_paths(settings: &mut Settings, manifest: &Manifest, dest: &Path) {
    let map: HashMap<&str, &str> = manifest
        .templates
        .iter()
        .map(|t| (t.path.as_str(), t.relative.as_str()))
        .collect();
    let to_dest = |relative: &str| {
        let mut path = dest.to_path_buf();
        path.extend(relative.split('/'));
        path.to_string_lossy().into_owned()
    };
    for sku in &mut settings.skus {
        for document in &mut sku.documents {
            for version in &mut document.versions {
                if let Some(relative) = map.get(version.template.as_str()) {
                    version.template = to_dest(relative);
                }
            }
        }
    }
    let folder = &mut settings.automation.export_folder;
    if !manifest.root.is_empty()
        && !folder.trim().is_empty()
        && let Some(rest) = strip_root(Path::new(folder.as_str()), Path::new(&manifest.root))
    {
        *folder = to_dest(&rest.join("/"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Document, DocumentVersion, Sku};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dhr_backup_{name}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn settings_with(templates: &[&str]) -> Settings {
        let versions = templates
            .iter()
            .enumerate()
            .map(|(i, t)| DocumentVersion {
                version: format!("{i}"),
                template: (*t).into(),
                ..Default::default()
            })
            .collect();
        Settings {
            skus: vec![Sku {
                code: "SKU1".into(),
                documents: vec![Document {
                    number: "DOC1".into(),
                    versions,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[cfg(windows)]
    #[test]
    fn finds_common_root() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(
            common_root(&[p(r"D:\DHR\A\v1\a.xlsx"), p(r"d:\dhr\B\b.xlsx")]),
            Some(p(r"D:\DHR"))
        );
        assert_eq!(common_root(&[p(r"D:\DHR\A\a.xlsx")]), Some(p(r"D:\DHR\A")));
        assert_eq!(common_root(&[p(r"D:\A\a.xlsx"), p(r"E:\A\a.xlsx")]), None);
        assert_eq!(common_root(&[]), None);
    }

    #[cfg(windows)]
    #[test]
    fn names_templates_relative_to_root_or_drive() {
        let root = PathBuf::from(r"D:\DHR");
        assert_eq!(
            relative_name(Path::new(r"D:\DHR\A\v1\a.xlsx"), Some(&root)),
            "A/v1/a.xlsx"
        );
        assert_eq!(relative_name(Path::new(r"e:\X\b.xlsx"), None), "E/X/b.xlsx");
        assert_eq!(
            relative_name(Path::new(r"\\server\share\T\c.xlsx"), None),
            "unc/server/share/T/c.xlsx"
        );
    }

    #[test]
    fn blocks_unsafe_names() {
        assert!(safe_relative("A/b.xlsx").is_some());
        for bad in [
            "",
            "../a.xlsx",
            "A/../../b",
            "C:/x.xlsx",
            "/a",
            "a//b",
            "a\\b",
        ] {
            assert!(safe_relative(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn round_trip_moves_templates() {
        let old = temp_dir("old");
        std::fs::create_dir_all(old.join("A")).unwrap();
        std::fs::create_dir_all(old.join("B")).unwrap();
        let a = old.join("A").join("a.xlsx");
        let b = old.join("B").join("b.xlsx");
        std::fs::write(&a, b"template a").unwrap();
        std::fs::write(&b, b"template b").unwrap();
        let missing = old.join("gone.xlsx");
        let mut settings = settings_with(&[
            &a.to_string_lossy(),
            &b.to_string_lossy(),
            &missing.to_string_lossy(),
        ]);
        settings.automation.export_folder = old.join("exports").to_string_lossy().into_owned();
        let versions = VersionData {
            sku: VersionSet {
                rows: vec![],
                fetched_at: Some("2026-12-01".into()),
                source: "s".into(),
            },
            ..Default::default()
        };
        let file = old.join("backup.dhrbak");
        let manifest = create(&file, &settings, &versions, "1.5.0", "2026-12-10").unwrap();
        assert_eq!(manifest.templates.len(), 2);
        assert_eq!(
            manifest.missing,
            vec![missing.to_string_lossy().into_owned()]
        );

        let backup = read(&file).unwrap();
        assert_eq!(
            backup.versions.sku.fetched_at.as_deref(),
            Some("2026-12-01")
        );
        let new = temp_dir("new");
        std::fs::create_dir_all(new.join("A")).unwrap();
        std::fs::write(new.join("A").join("a.xlsx"), b"different").unwrap();

        let check = restore_templates(&file, &backup.manifest, &new, None).unwrap();
        assert_eq!(check.conflicts.len(), 1);
        assert_eq!(check.written, 0);
        assert!(!new.join("B").join("b.xlsx").exists());

        let kept = restore_templates(&file, &backup.manifest, &new, Some(false)).unwrap();
        assert_eq!(kept.written, 1);
        assert_eq!(
            std::fs::read(new.join("A").join("a.xlsx")).unwrap(),
            b"different"
        );

        let again = restore_templates(&file, &backup.manifest, &new, Some(true)).unwrap();
        assert_eq!((again.written, again.unchanged), (1, 1));
        assert_eq!(
            std::fs::read(new.join("A").join("a.xlsx")).unwrap(),
            b"template a"
        );

        let mut restored = backup.settings;
        rewrite_paths(&mut restored, &backup.manifest, &new);
        let paths: Vec<String> = restored.skus[0].documents[0]
            .versions
            .iter()
            .map(|v| v.template.clone())
            .collect();
        assert_eq!(
            paths,
            vec![
                new.join("A").join("a.xlsx").to_string_lossy().into_owned(),
                new.join("B").join("b.xlsx").to_string_lossy().into_owned(),
                missing.to_string_lossy().into_owned(),
            ]
        );
        // Thư mục gốc chung là `old` (cha của A và B) nên thư mục export đi theo.
        assert_eq!(
            restored.automation.export_folder,
            new.join("exports").to_string_lossy()
        );
        let _ = std::fs::remove_dir_all(old);
        let _ = std::fs::remove_dir_all(new);
    }

    #[test]
    fn rejects_non_backup_files() {
        let dir = temp_dir("bad");
        let file = dir.join("x.dhrbak");
        std::fs::write(&file, b"not a zip").unwrap();
        assert!(read(&file).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
