use crate::tr;
use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Family {
    pub name: String,
    pub months: Option<u32>,
    pub days: i32,
    pub excluded_dates: BTreeSet<NaiveDate>,
    /// Định dạng ngày ghi ra DHR (tự do, kiểu Excel).
    pub date_format: String,
    /// Định dạng đọc Planned Date dạng chữ (một trong `INPUT_FORMATS`; trống = `date_format`).
    #[serde(default)]
    pub input_format: String,
    /// Định dạng riêng của hạn dùng (trống = `date_format`).
    #[serde(default)]
    pub expiry_format: String,
}

pub const INPUT_FORMATS: &[(&str, &str)] = &[
    ("dd/mm/yyyy", "%d/%m/%Y"),
    ("mm/dd/yyyy", "%m/%d/%Y"),
    ("yyyy/mm/dd", "%Y/%m/%d"),
];

impl Family {
    pub fn input_format(&self) -> &str {
        if self.input_format.is_empty() {
            &self.date_format
        } else {
            &self.input_format
        }
    }

    /// Định dạng ghi ra của một nguồn ngày.
    pub fn output_format(&self, kind: &str) -> &str {
        if kind == "expiry_date" && !self.expiry_format.trim().is_empty() {
            &self.expiry_format
        } else {
            &self.date_format
        }
    }
}

/// Tài liệu được chọn của một batch; `issue_date` = `None` thì ghi ngày hôm nay.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentScope {
    pub number: String,
    #[serde(default)]
    pub issue_date: Option<NaiveDate>,
}

/// Phạm vi in của một batch, chọn trước khi kiểm tra.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchScope {
    pub batch: String,
    pub documents: Vec<DocumentScope>,
    /// Để trống Mixing Lot để ghi tay sau.
    #[serde(default)]
    pub blank_mixing: bool,
}

/// Tài liệu trong phạm vi; `None` = không in. Không truyền phạm vi thì in mọi tài liệu.
pub fn in_scope(
    scope: Option<&[BatchScope]>,
    batch: &str,
    document: &str,
) -> Option<DocumentScope> {
    let Some(scope) = scope else {
        return Some(DocumentScope {
            number: document.into(),
            issue_date: None,
        });
    };
    scope
        .iter()
        .find(|s| s.batch == batch)?
        .documents
        .iter()
        .find(|d| d.number == document)
        .cloned()
}

pub fn expiration_date(date: NaiveDate, family: &Family) -> Result<NaiveDate, String> {
    let months = family.months.ok_or(tr!(
        "Family chưa được cấu hình hạn dùng",
        "The family has no expiry rule configured"
    ))?;
    let target = date.checked_add_months(Months::new(months)).ok_or(tr!(
        "Ngày hết hạn nằm ngoài phạm vi hỗ trợ",
        "Expiry date is out of the supported range"
    ))?;
    if target.day() != date.day() {
        return Err(tr!(
            "Không thể cộng {months} tháng vào {date}: tháng đích không có ngày {}",
            "Cannot add {months} months to {date}: the target month has no day {}",
            date.day()
        ));
    }
    let mut result = target;
    for _ in 0..family.days.unsigned_abs() {
        loop {
            result = if family.days < 0 {
                result.checked_sub_days(Days::new(1))
            } else {
                result.checked_add_days(Days::new(1))
            }
            .ok_or(tr!(
                "Ngày hết hạn nằm ngoài phạm vi hỗ trợ",
                "Expiry date is out of the supported range"
            ))?;
            if !family.excluded_dates.contains(&result) {
                break;
            }
        }
    }
    Ok(result)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputValue {
    pub text: String,
    pub numeric: bool,
}

impl From<&str> for InputValue {
    fn from(text: &str) -> Self {
        Self {
            text: text.into(),
            numeric: false,
        }
    }
}

pub type Row = BTreeMap<String, InputValue>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Batch {
    pub sku: String,
    pub number: String,
    pub rows: Vec<Row>,
}

pub fn group_rows(rows: Vec<Row>) -> Result<Vec<Batch>, String> {
    let mut batches: Vec<Batch> = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        let value = |name: &str| {
            row.get(name)
                .filter(|s| !s.text.trim().is_empty())
                .map(|s| s.text.clone())
                .ok_or_else(|| {
                    tr!(
                        "Dòng {} thiếu {name}",
                        "Row {} is missing {name}",
                        index + 2
                    )
                })
        };
        let sku = value("Finished Goods Catalog")?;
        let number = value("Batch Number")?;
        let sub_batch = value("Sub Batch Number")?;
        let existing = batches.iter().position(|batch| batch.number == number);
        if let Some(position) = existing {
            let batch = &mut batches[position];
            if batch.sku != sku {
                return Err(tr!(
                    "Batch {number}: SKU không thống nhất",
                    "Batch {number}: inconsistent SKU"
                ));
            }
            if batch.rows.iter().any(|previous| {
                previous
                    .get("Sub Batch Number")
                    .is_some_and(|v| v.text == sub_batch)
            }) {
                return Err(tr!(
                    "Batch {number}: trùng Sub Batch Number {sub_batch}",
                    "Batch {number}: duplicate Sub Batch Number {sub_batch}"
                ));
            }
            for name in ["Planned Date", "Batch quantity", "Mixing Lot"] {
                if batch.rows[0].get(name) != row.get(name) {
                    return Err(tr!(
                        "Batch {number}: {name} không thống nhất",
                        "Batch {number}: inconsistent {name}"
                    ));
                }
            }
            batch.rows.push(row);
        } else {
            batches.push(Batch {
                sku,
                number,
                rows: vec![row],
            });
        }
    }
    if batches.is_empty() {
        return Err(tr!(
            "Không có dòng dữ liệu để xử lý",
            "No data rows to process"
        ));
    }
    Ok(batches)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn expiration_skips_excluded_dates_in_both_directions() {
        let mut f = Family {
            months: Some(0),
            days: -2,
            excluded_dates: [date("2028-02-29")].into(),
            ..Default::default()
        };
        assert_eq!(
            expiration_date(date("2028-03-01"), &f).unwrap(),
            date("2028-02-27")
        );
        f.days = 2;
        assert_eq!(
            expiration_date(date("2028-02-28"), &f).unwrap(),
            date("2028-03-02")
        );
    }

    #[test]
    fn expiration_rejects_missing_day_in_target_month() {
        let f = Family {
            months: Some(12),
            ..Default::default()
        };
        assert!(expiration_date(date("2028-02-29"), &f).is_err());
    }

    #[test]
    fn groups_in_input_order_and_rejects_duplicates() {
        let row = |sub: &str| -> Row {
            [
                ("Finished Goods Catalog", "SKU"),
                ("Batch Number", "B1"),
                ("Sub Batch Number", sub),
                ("Batch quantity", "2"),
            ]
            .into_iter()
            .map(|(k, v)| (k.into(), InputValue::from(v)))
            .collect()
        };
        let groups = group_rows(vec![row("B1-BA"), row("B1-BB")]).unwrap();
        assert_eq!(groups[0].rows[1]["Sub Batch Number"].text, "B1-BB");
        assert!(group_rows(vec![row("B1-BA"), row("B1-BA")]).is_err());
        let mut other_sku = row("B1-BB");
        other_sku.insert("Finished Goods Catalog".into(), InputValue::from("OTHER"));
        assert!(group_rows(vec![row("B1-BA"), other_sku]).is_err());
    }
}
