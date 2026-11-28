//! Dịch tên ngắn (tên Loại giá trị tùy chỉnh) giữa tiếng Việt và tiếng Anh bằng dịch vụ
//! Google Translate miễn phí. Chỉ gửi đúng chuỗi cần dịch.

use crate::tr;
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Translation {
    /// Ngôn ngữ của chuỗi gốc: `vi` hoặc `en`.
    pub source: String,
    pub vi: String,
    pub en: String,
}

/// Có ký tự riêng của tiếng Việt (chữ có dấu, đ) thì là tiếng Việt, ngược lại tiếng Anh.
pub fn detect(text: &str) -> &'static str {
    const MARKS: &str = "àáạảãâầấậẩẫăằắặẳẵèéẹẻẽêềếệểễìíịỉĩòóọỏõôồốộổỗơờớợởỡùúụủũưừứựửữỳýỵỷỹđ";
    let vietnamese = text
        .chars()
        .flat_map(char::to_lowercase)
        .any(|c| MARKS.contains(c));
    if vietnamese { "vi" } else { "en" }
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn request_url(text: &str, from: &str, to: &str) -> String {
    format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&dt=t&sl={from}&tl={to}&q={}",
        percent_encode(text)
    )
}

/// Ghép bản dịch từ phản hồi `[[["dịch","gốc",…],…],…]`.
pub fn parse_response(body: &str) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_str(body.trim()).map_err(|e| {
        tr!(
            "Phản hồi dịch không hợp lệ: {e}",
            "Invalid translation response: {e}"
        )
    })?;
    let text: String = value
        .get(0)
        .and_then(|v| v.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|p| p.get(0).and_then(|t| t.as_str()))
                .collect()
        })
        .unwrap_or_default();
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err(tr!("Không nhận được bản dịch", "No translation received"));
    }
    Ok(text)
}

/// Nhận ngôn ngữ của `text` và dịch sang ngôn ngữ còn lại.
#[cfg(windows)]
pub fn translate(text: &str) -> Result<Translation, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(tr!("Chưa nhập tên", "The name is empty"));
    }
    let source = detect(text);
    let target = if source == "vi" { "en" } else { "vi" };
    let body = crate::net::get_text(&request_url(text, source, target), 10)?;
    let translated = parse_response(&body)?;
    let (vi, en) = if source == "vi" {
        (text.to_string(), translated)
    } else {
        (translated, text.to_string())
    };
    Ok(Translation {
        source: source.into(),
        vi,
        en,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_language() {
        assert_eq!(detect("Ngày tháng"), "vi");
        assert_eq!(detect("ĐỊNH MỨC"), "vi");
        assert_eq!(detect("Dates"), "en");
        assert_eq!(detect("Dung dich"), "en");
    }

    #[test]
    fn builds_url_and_parses_response() {
        assert!(request_url("Ngày a&b", "vi", "en").ends_with("q=Ng%C3%A0y%20a%26b"));
        let body = r#"[[["Date ","Ngày ",null],["and time","và giờ",null]],null,"vi"]"#;
        assert_eq!(parse_response(body).unwrap(), "Date and time");
        assert!(parse_response("[[],null]").is_err());
        assert!(parse_response("<html>").is_err());
    }
}
