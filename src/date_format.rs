//! Định dạng ngày tự do kiểu Excel (`dd-mmm-yyyy`, `yyyy.mm.dd`, `"Ngày" dd/mm/yyyy`…):
//! kiểm tra, hiển thị dạng chữ và chuyển sang NumberFormat của Excel.

use chrono::{Datelike, NaiveDate};

use crate::tr;

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Day(usize),
    Month(usize),
    Year(usize),
    Literal(char),
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

fn parse(format: &str) -> Result<Vec<Token>, String> {
    let invalid = |part: &str| {
        tr!(
            "Định dạng ngày '{format}' không hợp lệ ở '{part}'. Dùng d, dd, ddd, dddd, m, mm, mmm, mmmm, yy, yyyy, dấu phân cách; chữ khác đặt trong ngoặc kép.",
            "Invalid date format '{format}' at '{part}'. Use d, dd, ddd, dddd, m, mm, mmm, mmmm, yy, yyyy and separators; put other text in double quotes."
        )
    };
    let chars: Vec<char> = format.trim().chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c.to_ascii_lowercase() {
            code @ ('d' | 'm' | 'y') => {
                let len = chars[i..]
                    .iter()
                    .take_while(|c| c.to_ascii_lowercase() == code)
                    .count();
                tokens.push(match (code, len) {
                    ('d', 1..=4) => Token::Day(len),
                    ('m', 1..=4) => Token::Month(len),
                    ('y', 2 | 4) => Token::Year(len),
                    _ => return Err(invalid(&chars[i..i + len].iter().collect::<String>())),
                });
                i += len;
            }
            '"' => {
                let Some(len) = chars[i + 1..].iter().position(|&c| c == '"') else {
                    return Err(invalid("\""));
                };
                tokens.extend(
                    chars[i + 1..i + 1 + len]
                        .iter()
                        .copied()
                        .map(Token::Literal),
                );
                i += len + 2;
            }
            ' ' | '/' | '-' | '.' | ',' | '_' | '(' | ')' => {
                tokens.push(Token::Literal(c));
                i += 1;
            }
            _ => return Err(invalid(&c.to_string())),
        }
    }
    if tokens.iter().all(|t| matches!(t, Token::Literal(_))) {
        return Err(tr!(
            "Định dạng ngày '{format}' chưa có ngày, tháng hoặc năm",
            "Date format '{format}' has no day, month or year"
        ));
    }
    Ok(tokens)
}

pub fn validate(format: &str) -> Result<(), String> {
    parse(format).map(|_| ())
}

/// Ngày dạng chữ (tên tháng/thứ luôn bằng tiếng Anh).
pub fn render(date: NaiveDate, format: &str) -> Result<String, String> {
    let day_name = DAYS[date.weekday().num_days_from_monday() as usize];
    let month_name = MONTHS[date.month0() as usize];
    Ok(parse(format)?
        .into_iter()
        .map(|token| match token {
            Token::Day(1) => date.day().to_string(),
            Token::Day(2) => format!("{:02}", date.day()),
            Token::Day(3) => day_name[..3].to_string(),
            Token::Day(_) => day_name.to_string(),
            Token::Month(1) => date.month().to_string(),
            Token::Month(2) => format!("{:02}", date.month()),
            Token::Month(3) => month_name[..3].to_string(),
            Token::Month(_) => month_name.to_string(),
            Token::Year(2) => format!("{:02}", date.year().rem_euclid(100)),
            Token::Year(_) => format!("{:04}", date.year()),
            Token::Literal(c) => c.to_string(),
        })
        .collect())
}

/// NumberFormat cho Excel: ký tự thường được escape để Excel không đổi theo dấu phân cách
/// ngày của Windows; có tên tháng/thứ thì khoá ngôn ngữ tiếng Anh (`[$-409]`).
pub fn to_excel(format: &str) -> Result<String, String> {
    let tokens = parse(format)?;
    let mut out = String::new();
    if tokens
        .iter()
        .any(|t| matches!(t, Token::Day(3..) | Token::Month(3..)))
    {
        out.push_str("[$-409]");
    }
    for token in tokens {
        match token {
            Token::Day(n) => out.push_str(&"d".repeat(n)),
            Token::Month(n) => out.push_str(&"m".repeat(n)),
            Token::Year(n) => out.push_str(&"y".repeat(n)),
            Token::Literal(c) => {
                if !matches!(c, ' ' | '-') {
                    out.push('\\');
                }
                out.push(c);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_and_converts_formats() {
        let date = NaiveDate::from_ymd_opt(2026, 3, 5).unwrap();
        for (format, text, excel) in [
            ("yyyy/mm/dd", "2026/03/05", "yyyy\\/mm\\/dd"),
            ("DD-MMM-YYYY", "05-Mar-2026", "[$-409]dd-mmm-yyyy"),
            ("d.m.yy", "5.3.26", "d\\.m\\.yy"),
            ("mmmm yyyy", "March 2026", "[$-409]mmmm yyyy"),
            ("ddd dd", "Thu 05", "[$-409]ddd dd"),
            ("yyyymmdd", "20260305", "yyyymmdd"),
            ("\"HSD\" mm/yyyy", "HSD 03/2026", "\\H\\S\\D mm\\/yyyy"),
        ] {
            assert_eq!(render(date, format).unwrap(), text);
            assert_eq!(to_excel(format).unwrap(), excel);
        }
    }

    #[test]
    fn rejects_invalid_formats() {
        for format in [
            "", "   ", "/", "yyy", "y", "ddddd", "hh:mm", "dd;mm", "0", "\"dd", "General",
        ] {
            assert!(validate(format).is_err(), "{format}");
        }
    }
}
