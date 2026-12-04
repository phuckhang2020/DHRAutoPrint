//! Kiểm tra và cài bản mới từ GitHub Releases: tải zip phát hành, thay exe đang chạy
//! (đổi tên exe cũ thành `.old.exe`) rồi mở lại app.

use crate::tr;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const RELEASES_URL: &str =
    "https://api.github.com/repos/phuckhang2020/DHRAutoPrint/releases/latest";
/// Tên file exe trong zip phát hành.
pub const EXE_NAME: &str = "dhr_auto_print.exe";

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub newer: bool,
    pub notes: String,
    /// Đường dẫn tải zip phát hành (rỗng nếu bản phát hành không có zip Windows).
    pub url: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

fn parts(version: &str) -> Vec<u64> {
    version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['.', '-', '+'])
        .map_while(|p| p.parse().ok())
        .collect()
}

/// So sánh hai phiên bản dạng `1.3.0` / `v1.4.0` theo từng số.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (a, b) = (parts(a), parts(b));
    let len = a.len().max(b.len());
    (0..len)
        .map(|i| a.get(i).unwrap_or(&0).cmp(b.get(i).unwrap_or(&0)))
        .find(|o| o.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// Đọc phản hồi `releases/latest` của GitHub.
pub fn parse_release(body: &str, current: &str) -> Result<UpdateInfo, String> {
    let release: Release = serde_json::from_str(body).map_err(|e| {
        tr!(
            "Thông tin phiên bản không hợp lệ: {e}",
            "Invalid release information: {e}"
        )
    })?;
    let latest = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let url = release
        .assets
        .iter()
        .find(|a| {
            let name = a.name.to_lowercase();
            name.starts_with("dhrautoprint-") && name.ends_with("-windows-x64.zip")
        })
        .map(|a| a.browser_download_url.clone())
        .unwrap_or_default();
    Ok(UpdateInfo {
        current: current.to_string(),
        newer: compare_versions(&latest, current) == Ordering::Greater && !url.is_empty(),
        latest,
        notes: release.body,
        url,
    })
}

/// Lấy `dhr_auto_print.exe` trong zip phát hành ra `dest`.
pub fn extract_exe(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let bad = |e: String| {
        tr!(
            "File cập nhật không hợp lệ: {e}",
            "Invalid update file: {e}"
        )
    };
    let file = std::fs::File::open(zip_path).map_err(|e| bad(e.to_string()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| bad(e.to_string()))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| bad(e.to_string()))?;
        let name = entry
            .name()
            .map_err(|e| bad(e.to_string()))?
            .replace('\\', "/");
        if name
            .rsplit('/')
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case(EXE_NAME))
        {
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|e| bad(e.to_string()))?;
            if bytes.len() < 1024 || !bytes.starts_with(b"MZ") {
                return Err(bad(EXE_NAME.into()));
            }
            return std::fs::write(dest, bytes).map_err(|e| bad(e.to_string()));
        }
    }
    Err(bad(tr!("không có {}", "{} is missing", EXE_NAME)))
}

/// Đường dẫn exe cũ được giữ lại sau khi thay.
pub fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("old.exe")
}

/// Thay `exe` bằng `new_exe`: đổi tên exe cũ thành `.old.exe` (Windows cho đổi tên file
/// đang chạy nhưng không cho ghi đè); lỗi thì khôi phục tên cũ.
pub fn replace_exe(exe: &Path, new_exe: &Path) -> Result<(), String> {
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| {
        tr!(
            "Không thay được file chương trình ({e}). Hãy đặt app trong thư mục có quyền ghi (không phải Program Files) hoặc cập nhật bằng tay.",
            "Could not replace the program file ({e}). Keep the app in a writable folder (not Program Files) or update manually."
        )
    })?;
    if let Err(e) = std::fs::copy(new_exe, exe) {
        let _ = std::fs::remove_file(exe);
        let _ = std::fs::rename(&old, exe);
        return Err(tr!(
            "Không ghi được bản mới: {e}",
            "Could not write the new version: {e}"
        ));
    }
    Ok(())
}

/// Xóa exe cũ còn sót lại từ lần cập nhật trước. Trả `true` nếu có (= vừa cập nhật).
pub fn cleanup() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let old = old_path(&exe);
    let existed = old.exists();
    let _ = std::fs::remove_file(old);
    existed
}

/// CHANGELOG được nhúng vào exe để hiện "Có gì mới" không cần mạng.
pub const CHANGELOG: &str = include_str!("../CHANGELOG.md");

/// Dòng ngăn phần tiếng Việt (trước) và tiếng Anh (sau) trong một mục CHANGELOG.
pub const ENGLISH_MARKER: &str = "<!-- en -->";

/// Nội dung mục `## [version]` trong CHANGELOG (không gồm dòng tiêu đề) theo ngôn ngữ;
/// mục chưa có phần tiếng Anh thì dùng phần tiếng Việt.
pub fn release_notes(changelog: &str, version: &str, english: bool) -> Option<String> {
    let heading = format!("## [{}]", version.trim().trim_start_matches(['v', 'V']));
    let mut lines = changelog.lines();
    lines.find(|line| line.trim_start().starts_with(&heading))?;
    let body: Vec<&str> = lines
        .take_while(|line| !line.trim_start().starts_with("## ["))
        .collect();
    let split = body.iter().position(|line| line.trim() == ENGLISH_MARKER);
    let (vi, en) = match split {
        Some(at) => (&body[..at], &body[at + 1..]),
        None => (&body[..], &body[body.len()..]),
    };
    let text = |part: &[&str]| part.join("\n").trim().to_string();
    let notes = match (english, text(en)) {
        (true, en) if !en.is_empty() => en,
        _ => text(vi),
    };
    (!notes.is_empty()).then_some(notes)
}

#[cfg(windows)]
pub fn check() -> Result<UpdateInfo, String> {
    let body = crate::net::get_text(RELEASES_URL, 15)?;
    parse_release(&body, current_version())
}

/// Tải zip phát hành, thay exe đang chạy. Trả đường dẫn exe để khởi động lại.
#[cfg(windows)]
pub fn install(url: &str) -> Result<PathBuf, String> {
    if !url.starts_with("https://github.com/phuckhang2020/DHRAutoPrint/releases/download/") {
        return Err(tr!("Nguồn cập nhật không hợp lệ", "Invalid update source"));
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let zip = dir.path().join("update.zip");
    crate::net::download(url, &zip, 300)?;
    let new_exe = dir.path().join(EXE_NAME);
    extract_exe(&zip, &new_exe)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    replace_exe(&exe, &new_exe)?;
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn compares_versions() {
        assert_eq!(compare_versions("1.4.0", "1.3.0"), Ordering::Greater);
        assert_eq!(compare_versions("v1.3.0", "1.3"), Ordering::Equal);
        assert_eq!(compare_versions("1.10.0", "1.9.9"), Ordering::Greater);
        assert_eq!(compare_versions("1.2.9", "1.3.0"), Ordering::Less);
    }

    #[test]
    fn parses_release() {
        let body = r#"{"tag_name":"v1.4.0","body":"Notes","assets":[
            {"name":"other.txt","browser_download_url":"https://x/other.txt"},
            {"name":"DHRAutoPrint-v1.4.0-windows-x64.zip","browser_download_url":"https://x/a.zip"}]}"#;
        let info = parse_release(body, "1.3.0").unwrap();
        assert_eq!(
            (info.latest.as_str(), info.newer, info.url.as_str()),
            ("1.4.0", true, "https://x/a.zip")
        );
        assert!(!parse_release(body, "1.4.0").unwrap().newer);
        let no_zip = r#"{"tag_name":"v9.0.0","assets":[]}"#;
        assert!(!parse_release(no_zip, "1.3.0").unwrap().newer);
        assert!(parse_release("{}", "1.3.0").is_err());
    }

    #[test]
    fn reads_release_notes() {
        let log = "# Changelog\n\n## [Unreleased]\n\n- Next\n\n## [1.4.20] - x\n\n- Twenty\n\n## [1.4.2] - 2026-11-29\n\n### Thêm\n\n- **A** `b`\n  tiếp\n\n## [1.4.1] - x\n\n- Old\n\n## [1.0.0]\n";
        assert_eq!(
            release_notes(log, "1.4.2", false).as_deref(),
            Some("### Thêm\n\n- **A** `b`\n  tiếp")
        );
        assert_eq!(
            release_notes(log, "v1.4.20", false).as_deref(),
            Some("- Twenty")
        );
        // Mục chưa có phần tiếng Anh: dùng tiếng Việt.
        assert_eq!(release_notes(log, "1.4.1", true).as_deref(), Some("- Old"));
        assert_eq!(release_notes(log, "1.0.0", false), None);
        assert_eq!(release_notes(log, "2.0.0", false), None);
        let both = "## [2.0.0]\n\n- Mới\n\n<!-- en -->\n\n- New\n\n## [1.0.0]\n";
        assert_eq!(
            release_notes(both, "2.0.0", false).as_deref(),
            Some("- Mới")
        );
        assert_eq!(release_notes(both, "2.0.0", true).as_deref(), Some("- New"));
        for english in [false, true] {
            let notes = release_notes(CHANGELOG, current_version(), english).unwrap();
            assert!(!notes.contains(ENGLISH_MARKER));
        }
        assert_ne!(
            release_notes(CHANGELOG, current_version(), false),
            release_notes(CHANGELOG, current_version(), true)
        );
    }

    #[test]
    fn extracts_and_replaces_exe() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("u.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        zip.start_file("README.md", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"readme").unwrap();
        zip.start_file(EXE_NAME, zip::write::SimpleFileOptions::default())
            .unwrap();
        let mut exe_bytes = b"MZ".to_vec();
        exe_bytes.resize(2048, 0);
        zip.write_all(&exe_bytes).unwrap();
        zip.finish().unwrap();
        let new_exe = dir.path().join("new.exe");
        extract_exe(&zip_path, &new_exe).unwrap();
        let exe = dir.path().join("app.exe");
        std::fs::write(&exe, b"old").unwrap();
        replace_exe(&exe, &new_exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), exe_bytes);
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"old");
        let bad = dir.path().join("bad.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&bad).unwrap());
        zip.start_file("README.md", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.finish().unwrap();
        assert!(extract_exe(&bad, &new_exe).is_err());
    }
}
