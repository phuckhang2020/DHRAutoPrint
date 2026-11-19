//! "Biên dịch" element người dùng dán từ DevTools (Copy element / Copy selector /
//! Copy XPath / Copy JS path) thành bộ chọn CSS hoặc XPath ổn định.

use crate::tr;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Locator {
    /// "css" | "xpath"
    pub kind: String,
    pub value: String,
    /// Cảnh báo cho người dùng (bộ chọn dễ gãy khi trang thay đổi); rỗng nếu ổn.
    pub note: String,
}

/// Id do framework sinh tự động (ExtJS của Windchill: `ext-gen1234`, `ext-comp-1005`…)
/// thay đổi mỗi lần tải trang nên không dùng làm bộ chọn.
pub fn is_dynamic_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    let mut run = 0;
    let mut longest = 0;
    for b in lower.bytes() {
        run = if b.is_ascii_digit() { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    lower.starts_with("ext-")
        || lower.starts_with("x-auto")
        || lower.starts_with("gen")
        || lower.starts_with("jquery")
        || lower.starts_with("ember")
        || lower.starts_with("react-")
        || lower.starts_with(':')
        || longest >= 3
}

fn css_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn xpath_string(value: &str) -> String {
    if !value.contains('"') {
        format!("\"{value}\"")
    } else if !value.contains('\'') {
        format!("'{value}'")
    } else {
        let parts: Vec<_> = value.split('"').map(|p| format!("\"{p}\"")).collect();
        format!("concat({})", parts.join(", '\"', "))
    }
}

fn decode_entities(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Thẻ mở đầu tiên của đoạn HTML: (tên thẻ, thuộc tính, phần còn lại sau `>`).
/// Thẻ mở: (tên thẻ, thuộc tính, phần còn lại sau `>`).
type OpenTag<'a> = (String, Vec<(String, String)>, &'a str);

fn parse_open_tag(html: &str) -> Option<OpenTag<'_>> {
    let rest = html.trim_start().strip_prefix('<')?;
    let name_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b':')
        .count();
    if name_len == 0 {
        return None;
    }
    let tag = rest[..name_len].to_ascii_lowercase();
    let bytes = rest.as_bytes();
    let mut i = name_len;
    let mut attributes = Vec::new();
    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return Some((tag, attributes, ""));
        }
        if bytes[i] == b'>' {
            return Some((tag, attributes, &rest[i + 1..]));
        }
        if bytes[i] == b'/' {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'=' | b'>' | b'/')
        {
            i += 1;
        }
        let name = rest[start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
                let quote = bytes[i];
                let begin = i + 1;
                let end = rest[begin..]
                    .bytes()
                    .position(|b| b == quote)
                    .map_or(rest.len(), |p| begin + p);
                value = rest[begin..end].to_string();
                i = (end + 1).min(rest.len());
            } else {
                let begin = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                value = rest[begin..i].to_string();
            }
        }
        if !name.is_empty() {
            attributes.push((name, decode_entities(&value)));
        }
    }
}

/// Chữ hiển thị trong đoạn HTML (bỏ thẻ, gộp khoảng trắng).
fn visible_text(html: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => {
                in_tag = true;
                text.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    decode_entities(&text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn from_html(html: &str) -> Result<Locator, String> {
    let (tag, attributes, rest) = parse_open_tag(html).ok_or_else(|| {
        tr!(
            "Không đọc được thẻ HTML; hãy dán lại bằng Copy element",
            "Could not read the HTML tag; paste it again with Copy element"
        )
    })?;
    let attr = |name: &str| {
        attributes
            .iter()
            .find(|(n, v)| n == name && !v.trim().is_empty())
            .map(|(_, v)| v.trim().to_string())
    };
    let css = |name: &str, value: &str| Locator {
        kind: "css".into(),
        value: format!("{tag}[{name}={}]", css_string(value)),
        note: String::new(),
    };
    if let Some(id) = attr("id").filter(|id| !is_dynamic_id(id)) {
        return Ok(css("id", &id));
    }
    for name in [
        "name",
        "aria-label",
        "title",
        "placeholder",
        "alt",
        "data-testid",
        "data-test",
        "data-qa",
        "data-name",
        "data-action",
    ] {
        if let Some(value) = attr(name) {
            return Ok(css(name, &value));
        }
    }
    if matches!(tag.as_str(), "input" | "button")
        && let Some(value) = attr("value")
    {
        return Ok(css("value", &value));
    }
    let text = visible_text(rest);
    if !text.is_empty() && text.chars().count() <= 80 {
        return Ok(Locator {
            kind: "xpath".into(),
            value: format!("//{tag}[normalize-space()={}]", xpath_string(&text)),
            note: String::new(),
        });
    }
    if let Some(href) = attr("href").filter(|h| !h.starts_with("javascript")) {
        return Ok(css("href", &href));
    }
    let classes: Vec<_> = attr("class")
        .unwrap_or_default()
        .split_whitespace()
        .filter(|c| !is_dynamic_id(c))
        .map(|c| format!(".{c}"))
        .collect();
    if !classes.is_empty() {
        return Ok(Locator {
            kind: "css".into(),
            value: format!("{tag}{}", classes.join("")),
            note: tr!(
                "Chỉ nhận diện được theo class nên có thể trúng nhiều phần tử; nên dán phần tử có id/name/nhãn rõ ràng hơn",
                "Only classes identify this element, so it may match several elements; paste an element with a clearer id/name/label"
            ),
        });
    }
    Err(tr!(
        "Phần tử không có thuộc tính ổn định (id, name, nhãn, chữ hiển thị); hãy chọn phần tử cha/con rõ ràng hơn hoặc dùng Copy XPath",
        "The element has no stable attribute (id, name, label, visible text); pick a clearer parent/child element or use Copy XPath"
    ))
}

/// Cảnh báo cho bộ chọn CSS/XPath người dùng dán trực tiếp.
fn selector_note(value: &str) -> String {
    let mut ids = Vec::new();
    for (prefix, end) in [
        ("#", None),
        ("@id=\"", Some('"')),
        ("@id='", Some('\'')),
        ("[id=\"", Some('"')),
    ] {
        let mut rest = value;
        while let Some(pos) = rest.find(prefix) {
            let after = &rest[pos + prefix.len()..];
            let id: String = match end {
                Some(end) => after.chars().take_while(|c| *c != end).collect(),
                None => after
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                    .collect(),
            };
            ids.push(id);
            rest = after;
        }
    }
    if ids.iter().any(|id| is_dynamic_id(id)) {
        tr!(
            "Bộ chọn dùng id sinh tự động, có thể đổi mỗi lần tải trang; nên dán bằng Copy element",
            "The selector uses an auto-generated id that may change on every page load; paste with Copy element instead"
        )
    } else if value.contains("nth-child")
        || value.contains("nth-of-type")
        || value.contains("]/") && value.matches('[').count() > 3
    {
        tr!(
            "Bộ chọn theo vị trí dễ gãy khi bố cục trang thay đổi",
            "Position-based selectors break easily when the page layout changes"
        )
    } else {
        String::new()
    }
}

/// Chuỗi trong `document.querySelector("...")` (Copy JS path).
fn js_path_selector(raw: &str) -> Option<String> {
    let rest = raw.strip_prefix("document.querySelector(")?;
    let quote = rest
        .chars()
        .next()
        .filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let inner = &rest[1..];
    let end = inner.find(quote)?;
    if inner[end..].contains("shadowRoot") || inner[end..].contains("querySelector") {
        return None;
    }
    Some(inner[..end].replace("\\\"", "\""))
}

pub fn compile(raw: &str) -> Result<Locator, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(tr!("Chưa nhập element", "No element entered"));
    }
    if raw.starts_with('<') {
        return from_html(raw);
    }
    if raw.starts_with('/') || raw.starts_with("(/") || raw.starts_with("./") {
        return Ok(Locator {
            kind: "xpath".into(),
            value: raw.into(),
            note: selector_note(raw),
        });
    }
    let css = if raw.starts_with("document.") {
        js_path_selector(raw).ok_or_else(|| {
            tr!(
                "JS path này dùng shadow DOM hoặc nhiều tầng; hãy dùng Copy element",
                "This JS path uses shadow DOM or several levels; use Copy element instead"
            )
        })?
    } else {
        raw.to_string()
    };
    Ok(Locator {
        kind: "css".into(),
        note: selector_note(&css),
        value: css,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(raw: &str) -> (String, String) {
        let l = compile(raw).unwrap();
        (l.kind, l.value)
    }

    #[test]
    fn compiles_outer_html() {
        assert_eq!(
            value(r#"<input id="ext-gen1234" name="keyword" class="x-form-text" type="text">"#),
            ("css".into(), r#"input[name="keyword"]"#.into())
        );
        assert_eq!(
            value(r#"<input id="searchBox" type="text">"#),
            ("css".into(), r#"input[id="searchBox"]"#.into())
        );
        assert_eq!(
            value(
                r#"<button id="ext-comp-1005" class="x-btn"><span class="x-btn-inner">  Search&nbsp;</span></button>"#
            ),
            (
                "xpath".into(),
                r#"//button[normalize-space()="Search"]"#.into()
            )
        );
        assert_eq!(
            value(r#"<a href="javascript:void(0)" aria-label='Export "List"'>x</a>"#),
            ("css".into(), r#"a[aria-label="Export \"List\""]"#.into())
        );
        assert_eq!(
            value(r#"<span>Say "hi" it's</span>"#).1,
            r#"//span[normalize-space()=concat("Say ", '"', "hi", '"', " it's")]"#
        );
        let weak = compile(r#"<div class="x-grid ext-gen77"></div>"#).unwrap();
        assert_eq!(weak.value, "div.x-grid");
        assert!(!weak.note.is_empty());
        assert!(compile("<div></div>").is_err());
        assert!(compile("< >").is_err());
    }

    #[test]
    fn keeps_selectors_and_warns_on_fragile_ones() {
        assert_eq!(
            value("//input[@name='q']"),
            ("xpath".into(), "//input[@name='q']".into())
        );
        assert_eq!(value("#searchBox"), ("css".into(), "#searchBox".into()));
        assert!(!compile("#ext-gen1234").unwrap().note.is_empty());
        assert!(
            !compile("//*[@id=\"ext-comp-1005\"]/div")
                .unwrap()
                .note
                .is_empty()
        );
        assert!(!compile("div > span:nth-child(3)").unwrap().note.is_empty());
        assert!(compile("input[name=q]").unwrap().note.is_empty());
        assert_eq!(
            value(r##"document.querySelector("#main > input")"##),
            ("css".into(), "#main > input".into())
        );
        assert!(compile("document.querySelector(\"x\").shadowRoot.querySelector(\"y\")").is_err());
        assert!(compile("   ").is_err());
    }

    #[test]
    fn detects_dynamic_ids() {
        for id in [
            "ext-gen1234",
            "ext-comp-1005",
            "x-auto-12",
            "gen123",
            "field1234",
            ":r1:",
        ] {
            assert!(is_dynamic_id(id), "{id}");
        }
        for id in ["searchBox", "keyword", "btn-export", "row12"] {
            assert!(!is_dynamic_id(id), "{id}");
        }
    }
}
