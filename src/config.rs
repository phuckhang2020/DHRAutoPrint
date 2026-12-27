use crate::tr;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::domain::Family;
use crate::solution::SolutionData;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub families: Vec<Family>,
    #[serde(default)]
    pub skus: Vec<Sku>,
    /// Giá trị tùy chỉnh dùng chung cho mọi SKU (nguồn ánh xạ `custom`).
    #[serde(default)]
    pub custom_values: Vec<CustomValue>,
    /// Loại của giá trị tùy chỉnh.
    #[serde(default)]
    pub custom_categories: Vec<CustomCategory>,
    /// Script tự động hóa Windchill (kiểm tra phiên bản, tải tài liệu).
    #[serde(default)]
    pub automation: Automation,
    /// Bảng tính lượng dung dịch / lượng nước (nguồn `solution_quantity`, `water_quantity`, `line`).
    #[serde(default)]
    pub solutions: SolutionData,
}

/// Tự động hóa trình duyệt cho Windchill.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Automation {
    /// Script kiểm tra phiên bản SKU: tải về file export (Excel/CSV) danh sách SKU.
    /// Cấu hình cũ chỉ có một script `check` (dùng cho SKU).
    #[serde(alias = "check")]
    pub sku_check: Script,
    /// Script kiểm tra phiên bản tài liệu: tải về file export danh sách tài liệu.
    pub doc_check: Script,
    /// Script tải tài liệu mới cho một mã tài liệu.
    pub download: Script,
    /// Tên cột dùng chung của cấu hình cũ; chỉ đọc, `Settings::migrate` chép vào từng script.
    #[serde(skip_serializing)]
    pub columns: Option<ExportColumns>,
    /// Thư mục lưu file export tải về (rỗng = thư mục `exports` trong dữ liệu app).
    pub export_folder: String,
    /// Cách cập nhật dữ liệu phiên bản.
    pub update: UpdatePolicy,
    /// Sau khi tải tài liệu: `auto` (rỗng) = tạo version mới làm hiện hành và lưu;
    /// `manual` = chỉ lưu file vào thư mục SKU.
    pub download_mode: String,
}

/// Loại dữ liệu phiên bản.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VersionKind {
    Sku,
    Document,
}

impl VersionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sku => "sku",
            Self::Document => "document",
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Sku => tr!("phiên bản SKU", "SKU versions"),
            Self::Document => tr!("phiên bản tài liệu", "document versions"),
        }
    }
}

pub const UPDATE_MODES: &[&str] = &["manual_all", "manual_each", "auto_startup", "auto_schedule"];

/// Cách cập nhật dữ liệu phiên bản.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatePolicy {
    /// manual_all | manual_each | auto_startup | auto_schedule
    pub mode: String,
    /// Giờ cập nhật mỗi ngày (`HH:MM`) cho `auto_schedule`.
    pub times: Vec<String>,
}

impl Default for UpdatePolicy {
    fn default() -> Self {
        Self {
            mode: "manual_all".into(),
            times: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Script {
    /// Trang mở đầu tiên.
    pub url: String,
    /// "once" | "sku" | "document" (chỉ dùng cho script kiểm tra).
    pub repeat: String,
    pub steps: Vec<Step>,
    /// Tên cột trong file export (chỉ dùng cho script kiểm tra).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<ExportColumns>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub label: String,
    /// Nguyên văn element dán từ DevTools (HTML, CSS selector hoặc XPath).
    pub element: String,
    /// open | input | click | enter | wait | download | delay
    pub action: String,
    /// input/open: chữ có thể chứa biến `{SKU}`…; delay: số giây.
    pub value: String,
    /// Giây chờ phần tử xuất hiện (mặc định theo loại bước).
    pub timeout: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportColumns {
    pub number: String,
    pub version: String,
    pub state: String,
    /// Trạng thái được coi là có hiệu lực (không phân biệt hoa thường).
    pub states: Vec<String>,
}

impl Default for ExportColumns {
    fn default() -> Self {
        Self {
            number: "Number".into(),
            version: "Version".into(),
            state: "State".into(),
            states: vec!["Released".into()],
        }
    }
}

pub const STEP_ACTIONS: &[&str] = &[
    "open", "input", "click", "enter", "wait", "download", "delay", "close",
];
/// Biến dùng được trong giá trị của bước.
pub const SCRIPT_VARIABLES: &[&str] = &[
    "SKU",
    "Document Number",
    "Số Tài liệu",
    "Version",
    "Revision",
    "Today",
];

impl Step {
    pub fn needs_element(&self) -> bool {
        matches!(
            self.action.as_str(),
            "input" | "click" | "enter" | "wait" | "download"
        )
    }
}

impl Script {
    pub fn is_configured(&self) -> bool {
        !self.steps.is_empty()
    }

    /// Tên cột của file export (mặc định nếu chưa cấu hình).
    pub fn export_columns(&self) -> ExportColumns {
        self.columns.clone().unwrap_or_default()
    }

    fn validate(&self, name: &str, check: bool) -> Result<(), String> {
        if !self.is_configured() {
            return Ok(());
        }
        if !matches!(self.repeat.as_str(), "" | "once" | "sku" | "document") {
            return Err(tr!(
                "Script {name}: kiểu lặp không hợp lệ",
                "Script {name}: invalid repeat mode"
            ));
        }
        if self.url.trim().is_empty() && self.steps.first().is_none_or(|s| s.action != "open") {
            return Err(tr!(
                "Script {name}: cần địa chỉ trang hoặc bước đầu tiên là Mở trang",
                "Script {name}: needs a page address or an Open page first step"
            ));
        }
        for (index, step) in self.steps.iter().enumerate() {
            let label = format!("{} «{}»", index + 1, step.label);
            if !STEP_ACTIONS.contains(&step.action.as_str()) {
                return Err(tr!(
                    "Script {name}, bước {label}: loại thao tác không hợp lệ",
                    "Script {name}, step {label}: invalid action"
                ));
            }
            if step.needs_element() {
                crate::automation::locator::compile(&step.element).map_err(|error| {
                    tr!(
                        "Script {name}, bước {label}: {error}",
                        "Script {name}, step {label}: {error}"
                    )
                })?;
            }
            if step.action == "close" && index + 1 != self.steps.len() {
                return Err(tr!(
                    "Script {name}, bước {label}: Đóng cửa sổ phải là bước cuối cùng",
                    "Script {name}, step {label}: Close window must be the last step"
                ));
            }
            if step.action == "open" && step.value.trim().is_empty() {
                return Err(tr!(
                    "Script {name}, bước {label}: chưa nhập địa chỉ trang",
                    "Script {name}, step {label}: no page address"
                ));
            }
            if step.action == "delay"
                && !step
                    .value
                    .trim()
                    .parse::<u32>()
                    .is_ok_and(|n| (1..=600).contains(&n))
            {
                return Err(tr!(
                    "Script {name}, bước {label}: thời gian chờ phải từ 1 đến 600 giây",
                    "Script {name}, step {label}: the delay must be 1 to 600 seconds"
                ));
            }
            if step.timeout.is_some_and(|n| n == 0 || n > 1800) {
                return Err(tr!(
                    "Script {name}, bước {label}: thời gian chờ phần tử phải từ 1 đến 1800 giây",
                    "Script {name}, step {label}: the element timeout must be 1 to 1800 seconds"
                ));
            }
            for part in parse_expression(&step.value) {
                if let Part::Token(token) = part
                    && !SCRIPT_VARIABLES.iter().any(|v| same_name(v, token))
                {
                    return Err(tr!(
                        "Script {name}, bước {label}: không có biến {{{token}}}",
                        "Script {name}, step {label}: unknown variable {{{token}}}"
                    ));
                }
            }
        }
        if check && !self.steps.iter().any(|s| s.action == "download") {
            return Err(tr!(
                "Script {name} cần ít nhất một bước Tải file để lấy file export",
                "Script {name} needs at least one Download step to get the export file"
            ));
        }
        if !check && !self.steps.iter().any(|s| s.action == "download") {
            return Err(tr!(
                "Script {name} cần một bước Tải file để tải tài liệu",
                "Script {name} needs a Download step to get the document"
            ));
        }
        Ok(())
    }
}

impl Automation {
    pub fn check_script(&self, kind: VersionKind) -> &Script {
        match kind {
            VersionKind::Sku => &self.sku_check,
            VersionKind::Document => &self.doc_check,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let folder = self.export_folder.trim();
        if !folder.is_empty() && !std::path::Path::new(folder).is_absolute() {
            return Err(tr!(
                "Thư mục lưu file export phải là đường dẫn đầy đủ (vd D:\\Windchill\\Export)",
                "The export folder must be a full path (e.g. D:\\Windchill\\Export)"
            ));
        }
        for kind in [VersionKind::Sku, VersionKind::Document] {
            let script = self.check_script(kind);
            let name = tr!("kiểm tra {}", "{} check", kind.label());
            script.validate(&name, true)?;
            let c = script.export_columns();
            if script.is_configured()
                && [&c.number, &c.version, &c.state]
                    .iter()
                    .any(|n| n.trim().is_empty())
            {
                return Err(tr!(
                    "Script {name}: cần tên cột Number, Version và State của file export",
                    "Script {name}: the Number, Version and State column names of the export file are required"
                ));
            }
        }
        self.download
            .validate(&tr!("tải tài liệu", "document download"), false)?;
        if !matches!(self.download_mode.as_str(), "" | "auto" | "manual") {
            return Err(tr!(
                "Chế độ tải tài liệu không hợp lệ",
                "Invalid document download mode"
            ));
        }
        self.update.validate()
    }
}

/// Giờ `HH:MM` hợp lệ.
pub fn valid_time(text: &str) -> bool {
    let Some((h, m)) = text.trim().split_once(':') else {
        return false;
    };
    h.len() == 2
        && m.len() == 2
        && h.parse::<u32>().is_ok_and(|h| h < 24)
        && m.parse::<u32>().is_ok_and(|m| m < 60)
}

impl UpdatePolicy {
    fn validate(&self) -> Result<(), String> {
        if !UPDATE_MODES.contains(&self.mode.as_str()) {
            return Err(tr!(
                "Chế độ cập nhật dữ liệu phiên bản không hợp lệ",
                "Invalid version data update mode"
            ));
        }
        if let Some(bad) = self.times.iter().find(|t| !valid_time(t)) {
            return Err(tr!(
                "Giờ cập nhật «{bad}» không hợp lệ (định dạng HH:MM, vd 07:30)",
                "Update time «{bad}» is invalid (format HH:MM, e.g. 07:30)"
            ));
        }
        if self.mode == "auto_schedule" && self.times.is_empty() {
            return Err(tr!(
                "Chế độ hẹn giờ cần ít nhất một giờ cập nhật",
                "Scheduled mode needs at least one update time"
            ));
        }
        Ok(())
    }
}

/// Giá trị tùy chỉnh: biểu thức có thể chứa token `{Tên}` (nguồn mặc định hoặc
/// giá trị tùy chỉnh khác). Bắt đầu bằng `=` là công thức Excel, ngược lại là
/// text ghép chuỗi.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CustomValue {
    pub name: String,
    pub expression: String,
    /// Id của Loại (`Settings.custom_categories`); rỗng = chưa phân loại.
    #[serde(default)]
    pub category: String,
}

/// Loại (nhóm) do người dùng tạo cho giá trị tùy chỉnh, tên song ngữ.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CustomCategory {
    pub id: String,
    #[serde(default)]
    pub vi: String,
    #[serde(default)]
    pub en: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Sku {
    pub code: String,
    pub family: String,
    pub documents: Vec<Document>,
    /// Thông số đóng gói cho nguồn Alu Label / Carton Label.
    #[serde(default)]
    pub packing: Packing,
    /// Preset: nhóm tài liệu chọn nhanh trước khi kiểm tra.
    #[serde(default)]
    pub print_sets: Vec<PrintSet>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintSet {
    pub name: String,
    pub documents: Vec<String>,
    /// Bắt buộc có Mixing Lot; `false` = để trống, ghi tay sau.
    #[serde(default = "required")]
    pub require_mixing: bool,
}

fn required() -> bool {
    true
}

/// Thông số đóng gói của SKU (trống = chưa thiết lập; buffer trống = 1).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Packing {
    /// Số kit trong một túi nhôm.
    pub kits_per_bag: Option<u32>,
    /// Số túi nhôm trong một thùng.
    pub bags_per_carton: Option<u32>,
    /// Tỉ lệ buffer nhãn túi nhôm.
    pub alu_buffer: Option<f64>,
    /// Tỉ lệ buffer nhãn carton.
    pub carton_buffer: Option<f64>,
}

/// Số nhãn carton dán trên mỗi thùng.
const CARTON_LABELS_PER_CARTON: f64 = 2.0;

/// ROUNDUP(x, 0) của Excel; bỏ sai số dấu phẩy động (vd 99.00000000000001 → 99).
fn round_up(value: f64) -> f64 {
    ((value * 1e9).round() / 1e9).ceil()
}

impl Packing {
    pub fn validate(&self) -> Result<(), String> {
        if [self.kits_per_bag, self.bags_per_carton].contains(&Some(0)) {
            return Err(tr!(
                "số kit/túi nhôm và số túi nhôm/thùng phải từ 1 trở lên",
                "kits per aluminium bag and bags per carton must be at least 1"
            ));
        }
        if [self.alu_buffer, self.carton_buffer]
            .iter()
            .flatten()
            .any(|b| !(b.is_finite() && *b > 0.0 && *b <= 10.0))
        {
            return Err(tr!(
                "tỉ lệ buffer nhãn phải lớn hơn 0 và không quá 10",
                "the label buffer ratio must be greater than 0 and at most 10"
            ));
        }
        Ok(())
    }

    fn kits(&self, sku: &str) -> Result<f64, String> {
        self.kits_per_bag.map(f64::from).ok_or_else(|| {
            tr!(
                "SKU {sku} chưa thiết lập số kit/túi nhôm (cấu hình SKU → Đóng gói)",
                "SKU {sku} has no kits per aluminium bag set (SKU settings → Packing)"
            )
        })
    }

    /// Nhãn túi nhôm = ROUNDUP(BQ / kit/túi × buffer, 0).
    pub fn alu_labels(&self, sku: &str, quantity: f64) -> Result<f64, String> {
        let kits = self.kits(sku)?;
        Ok(round_up(quantity / kits * self.alu_buffer.unwrap_or(1.0)))
    }

    /// Nhãn carton = ROUNDUP(BQ / (kit/túi × túi/thùng) × buffer, 0) × 2 nhãn/thùng.
    pub fn carton_labels(&self, sku: &str, quantity: f64) -> Result<f64, String> {
        let kits = self.kits(sku)?;
        let bags = self.bags_per_carton.map(f64::from).ok_or_else(|| {
            tr!(
                "SKU {sku} chưa thiết lập số túi nhôm/thùng (cấu hình SKU → Đóng gói)",
                "SKU {sku} has no aluminium bags per carton set (SKU settings → Packing)"
            )
        })?;
        Ok(
            round_up(quantity / (kits * bags) * self.carton_buffer.unwrap_or(1.0))
                * CARTON_LABELS_PER_CARTON,
        )
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Document {
    pub number: String,
    pub name: String,
    pub active_version: String,
    pub versions: Vec<DocumentVersion>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DocumentVersion {
    pub version: String,
    pub template: String,
    pub check_version: bool,
    pub version_sheet: String,
    pub version_cell: String,
    pub max_sublots: Option<usize>,
    pub sheets: Vec<PrintSheet>,
    pub mappings: Vec<Mapping>,
    /// In 2 mặt: "" (theo template/máy in) | "simplex" | "long" | "short".
    #[serde(default)]
    pub duplex: String,
}

pub const DUPLEX_MODES: &[&str] = &["simplex", "long", "short"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PrintSheet {
    pub name: String,
    /// Sub-batch đầu tiên của sheet (từ 0); `None` = sheet chung, luôn được in.
    pub sublot_index: Option<usize>,
    /// Sub-batch cuối khi một sheet chứa nhiều sub liền mạch; `None` = chỉ một sub.
    #[serde(default)]
    pub sublot_last: Option<usize>,
    /// Thiết lập trang áp lên bản sao trước khi in; `None` = theo template.
    #[serde(default)]
    pub page: Option<PageSetup>,
    /// Số trang in của sheet theo template (`None` = chưa khai báo).
    #[serde(default)]
    pub page_count: Option<u32>,
}

impl PrintSheet {
    /// Khoảng sub-batch của sheet; `None` = sheet chung.
    pub fn sublots(&self) -> Option<std::ops::RangeInclusive<usize>> {
        self.sublot_index
            .map(|first| first..=self.sublot_last.unwrap_or(first))
    }
}

/// Thiết lập trang in lưu trong cấu hình (trường rỗng/`None` = giữ theo template).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageSetup {
    /// Vùng in dạng `A1:L36`.
    pub print_area: String,
    /// "" | "portrait" | "landscape"
    pub orientation: String,
    /// "" | "a4" | "a3" | "a5" | "letter" | "legal"
    pub paper: String,
    /// "" (giữ) | "scale" (tỉ lệ %) | "pages" (vừa số trang)
    pub fit: String,
    pub scale: Option<u32>,
    /// Số trang ngang/dọc khi `fit = "pages"`; `None` = tự động.
    pub fit_wide: Option<u32>,
    pub fit_tall: Option<u32>,
    /// Ngắt trang thủ công trước các dòng này.
    pub row_breaks: Vec<u32>,
    /// Ngắt trang thủ công trước các cột này (chữ cột, vd `M`).
    pub col_breaks: Vec<String>,
}

pub const PAPERS: &[&str] = &["a4", "a3", "a5", "letter", "legal"];

impl PageSetup {
    pub fn validate(&self) -> Result<(), String> {
        let invalid = |what: String| {
            Err(tr!(
                "thiết lập trang không hợp lệ: {what}",
                "invalid page setup: {what}"
            ))
        };
        if !self.print_area.trim().is_empty() && parse_target(&self.print_area).is_none() {
            return invalid(self.print_area.clone());
        }
        if !matches!(self.orientation.as_str(), "" | "portrait" | "landscape") {
            return invalid(self.orientation.clone());
        }
        if !self.paper.is_empty() && !PAPERS.contains(&self.paper.as_str()) {
            return invalid(self.paper.clone());
        }
        match self.fit.as_str() {
            "" => {}
            "scale" => {
                if !self.scale.is_some_and(|n| (10..=400).contains(&n)) {
                    return Err(tr!(
                        "tỉ lệ in phải từ 10 đến 400%",
                        "print scale must be between 10 and 400%"
                    ));
                }
            }
            "pages" => {
                if self.fit_wide.is_none() && self.fit_tall.is_none()
                    || [self.fit_wide, self.fit_tall]
                        .iter()
                        .any(|n| n.is_some_and(|n| !(1..=100).contains(&n)))
                {
                    return Err(tr!(
                        "Fit theo số trang cần số trang ngang hoặc dọc từ 1 đến 100",
                        "Fit to pages needs pages wide or tall between 1 and 100"
                    ));
                }
            }
            other => return invalid(other.to_string()),
        }
        if self.row_breaks.windows(2).any(|w| w[0] >= w[1])
            || self
                .row_breaks
                .iter()
                .any(|&row| !(2..=1_048_576).contains(&row))
        {
            return Err(tr!(
                "ngắt dòng phải tăng dần, không trùng, từ 2 đến 1048576",
                "row breaks must be ascending, unique and between 2 and 1048576"
            ));
        }
        let columns: Vec<_> = self
            .col_breaks
            .iter()
            .map(|c| parse_cell(&format!("{}1", c.trim())).map(|(col, _)| col))
            .collect();
        if columns.iter().any(|c| c.is_none_or(|c| c < 2))
            || columns.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(tr!(
                "ngắt cột phải là chữ cột (từ B), tăng dần, không trùng",
                "column breaks must be column letters (from B), ascending and unique"
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Mapping {
    pub sheet: String,
    pub cell: String,
    pub kind: String,
    pub argument: String,
    pub sublot_index: Option<usize>,
    #[serde(default)]
    pub default_value: String,
    /// Định dạng áp lên ô khi in; `None` = giữ theo template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<CellFormat>,
}

/// Định dạng ô đọc từ template (trường rỗng/`None` = giữ theo template).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CellFormat {
    pub font_name: String,
    pub font_size: Option<f64>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    /// Màu chữ `#RRGGBB`.
    pub color: String,
    pub number_format: String,
    /// "" | left | center | right | justify
    pub h_align: String,
    /// "" | top | center | bottom
    pub v_align: String,
    pub wrap: Option<bool>,
}

impl CellFormat {
    pub fn validate(&self) -> Result<(), String> {
        if self.font_size.is_some_and(|s| !(1.0..=409.0).contains(&s)) {
            return Err(tr!(
                "cỡ chữ phải từ 1 đến 409",
                "the font size must be 1 to 409"
            ));
        }
        let color = self.color.trim();
        if !color.is_empty()
            && !(color.len() == 7
                && color.starts_with('#')
                && color[1..].chars().all(|c| c.is_ascii_hexdigit()))
        {
            return Err(tr!(
                "màu chữ «{color}» không hợp lệ (dạng #RRGGBB)",
                "font colour «{color}» is invalid (format #RRGGBB)"
            ));
        }
        if !matches!(
            self.h_align.as_str(),
            "" | "left" | "center" | "right" | "justify"
        ) || !matches!(self.v_align.as_str(), "" | "top" | "center" | "bottom")
        {
            return Err(tr!("căn lề không hợp lệ", "invalid alignment"));
        }
        Ok(())
    }
}

/// Nguồn dữ liệu cho một ô trong template.
pub const KINDS: &[&str] = &[
    "text",
    "number",
    "batch",
    "sub_batch",
    "sub_batch_text",
    "mixing_batch",
    "batch_quantity",
    "sub_batch_quantity",
    "sub_batch_count",
    "min_sub_batch_quantity",
    "max_sub_batch_quantity",
    "issue_date",
    "manufacturing_date",
    "expiry_date",
    "formula",
    "custom",
    "sku_revision",
    "line",
    "solution_quantity",
    "water_quantity",
    "alu_label",
    "carton_label",
];

/// Nguồn mặc định dùng được làm token `{Tên}` trong giá trị tùy chỉnh.
pub const TOKEN_SOURCES: &[(&str, &str)] = &[
    ("Batch", "batch"),
    ("Sub-Batch", "sub_batch"),
    ("Sub-Batch (text)", "sub_batch_text"),
    ("Mixing Batch", "mixing_batch"),
    ("Batch Quantity", "batch_quantity"),
    ("Sub-Batch Quantity", "sub_batch_quantity"),
    ("Sub-Batch Count", "sub_batch_count"),
    ("Min Sub-Batch Quantity", "min_sub_batch_quantity"),
    ("Max Sub-Batch Quantity", "max_sub_batch_quantity"),
    ("Issue Date", "issue_date"),
    ("Manufacturing Date", "manufacturing_date"),
    ("Expiry Date", "expiry_date"),
    ("SKU Revision", "sku_revision"),
    ("Line", "line"),
    ("Alu Label", "alu_label"),
    ("Carton Label", "carton_label"),
];

/// Nguồn có tham số là tên dung dịch; token tương ứng là `{<tiền tố> <dung dịch>}`.
pub const SOLUTION_TOKENS: &[(&str, &str)] = &[
    ("Solution", "solution_quantity"),
    ("Water", "water_quantity"),
];

/// Số ô tối đa của một vùng ánh xạ (Excel được điều khiển từng ô qua COM).
pub const MAX_RANGE_CELLS: u64 = 5_000;

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Nguồn mặc định ứng với token `{name}` (không phân biệt hoa thường).
pub fn token_kind(name: &str) -> Option<&'static str> {
    TOKEN_SOURCES
        .iter()
        .find(|(label, _)| same_name(label, name))
        .map(|(_, kind)| *kind)
}

/// Nguồn ứng với token `{name}`: nguồn mặc định (tham số rỗng) hoặc token dung
/// dịch như `{Solution SOL1}` / `{Water SOL1}` (tham số = tên dung dịch).
pub fn token_source(name: &str) -> Option<(&'static str, String)> {
    if let Some(kind) = token_kind(name) {
        return Some((kind, String::new()));
    }
    let name = name.trim();
    SOLUTION_TOKENS.iter().find_map(|(prefix, kind)| {
        let head = name.get(..prefix.len())?;
        let rest = &name[prefix.len()..];
        (head.eq_ignore_ascii_case(prefix) && rest.starts_with(char::is_whitespace))
            .then(|| (*kind, rest.trim().to_string()))
            .filter(|(_, solution)| !solution.is_empty())
    })
}

/// Nguồn cần tên dung dịch ở cột giá trị.
pub fn is_solution_kind(kind: &str) -> bool {
    matches!(kind, "solution_quantity" | "water_quantity")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    Literal(&'a str),
    Token(&'a str),
}

/// Tách biểu thức thành đoạn chữ và token `{Tên}`. Ngoặc nhọn không khép kín
/// được giữ nguyên như chữ.
pub fn parse_expression(expression: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut rest = expression;
    let mut literal_start = 0;
    let mut offset = 0;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        match after.find(['{', '}']) {
            Some(end) if after.as_bytes()[end] == b'}' && !after[..end].trim().is_empty() => {
                let token_start = offset + start;
                if token_start > literal_start {
                    parts.push(Part::Literal(&expression[literal_start..token_start]));
                }
                parts.push(Part::Token(after[..end].trim()));
                offset += start + 1 + end + 1;
                literal_start = offset;
                rest = &after[end + 1..];
            }
            _ => {
                offset += start + 1;
                rest = after;
            }
        }
    }
    if literal_start < expression.len() {
        parts.push(Part::Literal(&expression[literal_start..]));
    }
    parts
}

/// Vùng ô (đã chuẩn hoá góc), cột/dòng tính từ 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Rect {
    pub fn cells(&self) -> u64 {
        u64::from(self.right - self.left + 1) * u64::from(self.bottom - self.top + 1)
    }

    pub fn overlaps(&self, other: &Rect) -> bool {
        self.left <= other.right
            && other.left <= self.right
            && self.top <= other.bottom
            && other.top <= self.bottom
    }
}

/// Đọc địa chỉ một ô dạng `A1` thành (cột, dòng).
pub fn parse_cell(value: &str) -> Option<(u32, u32)> {
    let value = value.trim();
    let letters = value.bytes().take_while(u8::is_ascii_alphabetic).count();
    if letters == 0 || letters > 3 || letters == value.len() {
        return None;
    }
    let (column, row) = value.split_at(letters);
    if !row.bytes().all(|b| b.is_ascii_digit()) || row.starts_with('0') {
        return None;
    }
    let column = column.bytes().fold(0u32, |v, b| {
        v * 26 + u32::from(b.to_ascii_uppercase() - b'A' + 1)
    });
    let row = row.parse::<u32>().ok()?;
    (column <= 16_384 && row <= 1_048_576).then_some((column, row))
}

/// Đọc ô `A1` hoặc vùng `A1:D3` (cho phép đảo góc `D3:A1`).
pub fn parse_target(value: &str) -> Option<Rect> {
    let (a, b) = match value.trim().split_once(':') {
        Some((a, b)) => (parse_cell(a)?, parse_cell(b)?),
        None => {
            let cell = parse_cell(value)?;
            (cell, cell)
        }
    };
    Some(Rect {
        left: a.0.min(b.0),
        top: a.1.min(b.1),
        right: a.0.max(b.0),
        bottom: a.1.max(b.1),
    })
}

/// Nguồn giá trị cố định: tham số là giá trị ghi nguyên vào ô.
pub fn is_value_kind(kind: &str) -> bool {
    matches!(kind, "text" | "number")
}

/// Nguồn lấy theo từng sub-batch (cần thứ tự sub-batch).
pub fn is_sublot_kind(kind: &str) -> bool {
    matches!(kind, "sub_batch" | "sub_batch_text" | "sub_batch_quantity")
}

impl Mapping {
    /// Chuyển cấu hình đã lưu theo mô hình cũ sang mô hình hiện tại.
    fn migrate(&mut self) {
        let column = self.argument.trim().to_owned();
        let default = std::mem::take(&mut self.default_value);
        let (kind, argument): (&str, String) = match (self.kind.as_str(), column.as_str()) {
            ("input" | "input_number", "Batch Number") => ("batch", String::new()),
            ("input" | "input_number", "Mixing Lot") => ("mixing_batch", String::new()),
            ("input" | "input_number", "Batch quantity") => ("batch_quantity", String::new()),
            ("sublot_input" | "sublot_number", "Sub Batch Number") => ("sub_batch", String::new()),
            ("sublot_input" | "sublot_number", "Sub Batch Quantity") => {
                ("sub_batch_quantity", String::new())
            }
            // Trường nhập tay cũ: giá trị mặc định trở thành giá trị cố định.
            ("input" | "sublot_input" | "manual", _) => ("text", default),
            ("input_number" | "sublot_number" | "manual_number", _) => ("number", default),
            ("text" | "number", _) => {
                let kind = if self.kind == "text" {
                    "text"
                } else {
                    "number"
                };
                if default.is_empty() {
                    (kind, self.argument.clone())
                } else {
                    (kind, default)
                }
            }
            ("constant", _) => ("text", self.argument.clone()),
            ("constant_number", _) => ("number", self.argument.clone()),
            ("sublot_suffix", _) => ("sub_batch_text", String::new()),
            ("sublot_count", _) => ("number", String::new()),
            ("print_date", _) => ("issue_date", String::new()),
            ("expiration_date", _) => ("expiry_date", String::new()),
            _ => return,
        };
        if is_value_kind(kind) {
            self.sublot_index = None;
        }
        self.kind = kind.into();
        self.argument = argument;
    }
}

impl Settings {
    /// Chuyển cấu hình đã lưu theo danh sách nguồn cũ sang danh sách hiện tại.
    pub fn migrate(&mut self) {
        for family in &mut self.families {
            if family.date_format == "yyyy-mm-dd" {
                family.date_format = "yyyy/mm/dd".into();
            }
            // Bản cũ dùng một định dạng cho cả đọc lẫn ghi.
            if family.input_format.is_empty() {
                family.input_format = family.date_format.clone();
            }
        }
        let automation = &mut self.automation;
        let legacy = automation.columns.take();
        for script in [&mut automation.sku_check, &mut automation.doc_check] {
            if script.columns.is_none() {
                script.columns = Some(legacy.clone().unwrap_or_default());
            }
        }
        for sku in &mut self.skus {
            for doc in &mut sku.documents {
                for version in &mut doc.versions {
                    for mapping in &mut version.mappings {
                        mapping.migrate();
                    }
                }
            }
        }
    }

    /// Giá trị tùy chỉnh theo tên (không phân biệt hoa thường).
    pub fn custom(&self, name: &str) -> Option<&CustomValue> {
        self.custom_values.iter().find(|c| same_name(&c.name, name))
    }

    /// Giá trị tùy chỉnh có dùng (trực tiếp hoặc lồng) nguồn sub-batch không.
    pub fn custom_needs_sublot(&self, name: &str) -> bool {
        self.custom_uses(name, is_sublot_kind)
    }

    /// Giá trị tùy chỉnh (kể cả lồng nhau) có dùng nguồn thỏa `pred` không.
    pub fn custom_uses(&self, name: &str, pred: fn(&str) -> bool) -> bool {
        self.custom_uses_inner(name, pred, &mut Vec::new())
    }

    fn custom_uses_inner(
        &self,
        name: &str,
        pred: fn(&str) -> bool,
        stack: &mut Vec<String>,
    ) -> bool {
        let Some(custom) = self.custom(name) else {
            return false;
        };
        let key = custom.name.trim().to_lowercase();
        if stack.contains(&key) {
            return false;
        }
        stack.push(key);
        let result = parse_expression(&custom.expression)
            .iter()
            .any(|part| match part {
                Part::Token(token) => match token_source(token) {
                    Some((kind, _)) => pred(kind),
                    None => self.custom_uses_inner(token, pred, stack),
                },
                Part::Literal(_) => false,
            });
        stack.pop();
        result
    }

    /// Ánh xạ cần thứ tự sub-batch (nguồn sub-batch hoặc custom dùng sub-batch).
    pub fn needs_sublot(&self, mapping: &Mapping) -> bool {
        is_sublot_kind(&mapping.kind)
            || (mapping.kind == "custom" && self.custom_needs_sublot(&mapping.argument))
    }

    /// Tìm vòng lặp tham chiếu giữa các giá trị tùy chỉnh; trả tên bị lặp.
    fn custom_cycle<'a>(
        &'a self,
        custom: &'a CustomValue,
        stack: &mut Vec<&'a str>,
    ) -> Option<&'a str> {
        if stack.iter().any(|name| same_name(name, &custom.name)) {
            return Some(&custom.name);
        }
        stack.push(&custom.name);
        for part in parse_expression(&custom.expression) {
            if let Part::Token(token) = part
                && token_source(token).is_none()
                && let Some(next) = self.custom(token)
                && let Some(name) = self.custom_cycle(next, stack)
            {
                return Some(name);
            }
        }
        stack.pop();
        None
    }

    fn validate_custom_values(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        for category in &self.custom_categories {
            if category.id.trim().is_empty() || !ids.insert(category.id.as_str()) {
                return Err(tr!(
                    "Mã Loại trống hoặc trùng",
                    "A category id is empty or duplicated"
                ));
            }
            if category.vi.trim().is_empty() && category.en.trim().is_empty() {
                return Err(tr!("Loại chưa có tên", "A category has no name"));
            }
        }
        let mut names = HashSet::new();
        for custom in &self.custom_values {
            let name = custom.name.trim();
            if name.is_empty()
                || name.contains(['{', '}'])
                || token_source(name).is_some()
                || !names.insert(name.to_lowercase())
            {
                return Err(tr!(
                    "Tên giá trị tùy chỉnh '{name}' trống, trùng, trùng nguồn mặc định hoặc chứa {{ }}",
                    "Custom value name '{name}' is empty, duplicated, clashes with a built-in source or contains {{ }}"
                ));
            }
            if !custom.category.is_empty() && !ids.contains(custom.category.as_str()) {
                return Err(tr!(
                    "Giá trị tùy chỉnh {name}: Loại không tồn tại",
                    "Custom value {name}: the category does not exist"
                ));
            }
            let expression = custom.expression.trim();
            if expression.is_empty() || expression == "=" {
                return Err(tr!(
                    "Giá trị tùy chỉnh {name}: chưa có biểu thức",
                    "Custom value {name}: the expression is empty"
                ));
            }
            let formula = expression.starts_with('=');
            for part in parse_expression(expression) {
                let Part::Token(token) = part else { continue };
                if let Some((kind, solution)) = token_source(token) {
                    if is_solution_kind(kind) && !self.solutions.has_solution(&solution) {
                        return Err(tr!(
                            "Giá trị tùy chỉnh {name}: dung dịch {solution} chưa được khai báo trong tab Dung dịch",
                            "Custom value {name}: solution {solution} is not configured in the Solutions tab"
                        ));
                    }
                    continue;
                }
                let Some(other) = self.custom(token) else {
                    return Err(tr!(
                        "Giá trị tùy chỉnh {name}: không có giá trị {{{token}}}",
                        "Custom value {name}: unknown value {{{token}}}"
                    ));
                };
                if !formula && other.expression.trim().starts_with('=') {
                    return Err(tr!(
                        "Giá trị tùy chỉnh {name} là text nên không dùng được công thức {{{token}}}; hãy bắt đầu biểu thức bằng =",
                        "Custom value {name} is text so it cannot use formula {{{token}}}; start the expression with ="
                    ));
                }
            }
        }
        for custom in &self.custom_values {
            if let Some(name) = self.custom_cycle(custom, &mut Vec::new()) {
                return Err(tr!(
                    "Giá trị tùy chỉnh {name} tham chiếu vòng lặp",
                    "Custom value {name} has a circular reference"
                ));
            }
        }
        Ok(())
    }

    pub fn validate_draft(&self) -> Result<(), String> {
        self.validate_custom_values()?;
        self.automation.validate()?;
        self.solutions.validate()?;
        let mut families = HashSet::new();
        for family in &self.families {
            if family.name.trim().is_empty() || !families.insert(&family.name) {
                return Err(tr!(
                    "Tên family không được trống hoặc trùng",
                    "Family name must not be empty or duplicated"
                ));
            }
            for kind in ["manufacturing_date", "expiry_date"] {
                crate::date_format::validate(family.output_format(kind))
                    .map_err(|e| format!("Family {}: {e}", family.name))?;
            }
            if !crate::domain::INPUT_FORMATS
                .iter()
                .any(|(name, _)| *name == family.input_format())
            {
                return Err(tr!(
                    "Family {}: định dạng đọc Planned Date không hợp lệ",
                    "Family {}: invalid Planned Date input format",
                    family.name
                ));
            }
            if family.days.unsigned_abs() > 36_600 {
                return Err(tr!(
                    "Family {}: số ngày phải trong khoảng -36600 đến 36600",
                    "Family {}: days must be between -36600 and 36600",
                    family.name
                ));
            }
        }
        let mut sku_codes = HashSet::new();
        for sku in &self.skus {
            if sku.code.trim().is_empty() || !sku_codes.insert(&sku.code) {
                return Err(tr!(
                    "SKU không được trống hoặc trùng",
                    "SKU must not be empty or duplicated"
                ));
            }
            if !sku.family.is_empty() && !families.contains(&sku.family) {
                return Err(tr!(
                    "SKU {}: family không tồn tại",
                    "SKU {}: family does not exist",
                    sku.code
                ));
            }
            sku.packing
                .validate()
                .map_err(|e| format!("SKU {}: {e}", sku.code))?;
            let mut sets = HashSet::new();
            for set in &sku.print_sets {
                if set.name.trim().is_empty() || !sets.insert(set.name.trim().to_lowercase()) {
                    return Err(tr!(
                        "SKU {}: tên Preset trống hoặc trùng",
                        "SKU {}: Preset name is empty or duplicated",
                        sku.code
                    ));
                }
            }
            let mut numbers = HashSet::new();
            for doc in &sku.documents {
                if doc.number.trim().is_empty() || !numbers.insert(&doc.number) {
                    return Err(tr!(
                        "SKU {}: mã tài liệu trống hoặc trùng",
                        "SKU {}: document number is empty or duplicated",
                        sku.code
                    ));
                }
                let mut versions = HashSet::new();
                for version in &doc.versions {
                    if !versions.insert(&version.version) {
                        return Err(tr!(
                            "{}: phiên bản bị trùng",
                            "{}: duplicate version",
                            doc.number
                        ));
                    }
                    if !version.duplex.is_empty()
                        && !DUPLEX_MODES.contains(&version.duplex.as_str())
                    {
                        return Err(tr!(
                            "{}: chế độ in 2 mặt không hợp lệ ({})",
                            "{}: invalid duplex mode ({})",
                            doc.number,
                            version.duplex
                        ));
                    }
                    if version.max_sublots == Some(0) {
                        return Err(tr!(
                            "{}: số lượng sub-batch phải lớn hơn 0",
                            "{}: number of sub-batches must be greater than 0",
                            doc.number
                        ));
                    }
                    let mut targets: Vec<(&str, Rect, &str)> = Vec::new();
                    for mapping in &version.mappings {
                        let rect = parse_target(&mapping.cell);
                        let Some(rect) = rect.filter(|_| !mapping.sheet.trim().is_empty()) else {
                            return Err(tr!(
                                "{}: worksheet hoặc ô/vùng ánh xạ không hợp lệ ({})",
                                "{}: invalid mapping worksheet or cell/range ({})",
                                doc.number,
                                mapping.cell
                            ));
                        };
                        if let Some(format) = &mapping.format {
                            format.validate().map_err(|error| {
                                format!(
                                    "{}: {}!{}: {error}",
                                    doc.number, mapping.sheet, mapping.cell
                                )
                            })?;
                        }
                        if rect.cells() > MAX_RANGE_CELLS {
                            return Err(tr!(
                                "{}: vùng {}!{} vượt quá {} ô",
                                "{}: range {}!{} exceeds {} cells",
                                doc.number,
                                mapping.sheet,
                                mapping.cell,
                                MAX_RANGE_CELLS
                            ));
                        }
                        if let Some((_, _, other)) = targets
                            .iter()
                            .find(|(sheet, r, _)| *sheet == mapping.sheet && r.overlaps(&rect))
                        {
                            return Err(tr!(
                                "{}: ô/vùng {}!{} chồng lấn với {} (ô bị ánh xạ nhiều lần)",
                                "{}: cell/range {}!{} overlaps {} (cell mapped more than once)",
                                doc.number,
                                mapping.sheet,
                                mapping.cell,
                                other
                            ));
                        }
                        targets.push((&mapping.sheet, rect, &mapping.cell));
                        if mapping.kind == "custom" && self.custom(&mapping.argument).is_none() {
                            return Err(tr!(
                                "{}: ô {} dùng giá trị tùy chỉnh không tồn tại '{}'",
                                "{}: cell {} uses a custom value that does not exist '{}'",
                                doc.number,
                                mapping.cell,
                                mapping.argument
                            ));
                        }
                        if !KINDS.contains(&mapping.kind.as_str()) {
                            return Err(tr!(
                                "{}: loại nguồn dữ liệu không hợp lệ",
                                "{}: invalid data source",
                                doc.number
                            ));
                        }
                        if is_solution_kind(&mapping.kind)
                            && !self.solutions.has_solution(&mapping.argument)
                        {
                            return Err(tr!(
                                "{}: ô {} cần chọn dung dịch đã khai báo trong tab Dung dịch",
                                "{}: cell {} needs a solution configured in the Solutions tab",
                                doc.number,
                                mapping.cell
                            ));
                        }
                        if mapping.kind == "formula" && !mapping.argument.starts_with('=') {
                            return Err(tr!(
                                "{}: công thức phải bắt đầu bằng =",
                                "{}: formulas must start with =",
                                doc.number
                            ));
                        }
                        if self.needs_sublot(mapping) && mapping.sublot_index.is_none() {
                            return Err(tr!(
                                "{}: ô {} cần thứ tự sub-batch",
                                "{}: cell {} needs a sub-batch number",
                                doc.number,
                                mapping.cell
                            ));
                        }
                    }
                    let mut sheets = HashSet::new();
                    for sheet in &version.sheets {
                        if sheet.name.trim().is_empty() || !sheets.insert(&sheet.name) {
                            return Err(tr!(
                                "{}: worksheet in trống hoặc trùng",
                                "{}: print worksheet is empty or duplicated",
                                doc.number
                            ));
                        }
                        if let Some(last) = sheet.sublot_last
                            && sheet.sublot_index.is_none_or(|first| last < first)
                        {
                            return Err(tr!(
                                "{} · {}: khoảng sub-batch không hợp lệ",
                                "{} · {}: invalid sub-batch range",
                                doc.number,
                                sheet.name
                            ));
                        }
                        if sheet.page_count.is_some_and(|n| !(1..=1000).contains(&n)) {
                            return Err(tr!(
                                "{} · {}: số trang phải từ 1 đến 1000",
                                "{} · {}: page count must be between 1 and 1000",
                                doc.number,
                                sheet.name
                            ));
                        }
                        if let Some(page) = &sheet.page {
                            page.validate().map_err(|error| {
                                format!("{} · {}: {error}", doc.number, sheet.name)
                            })?;
                        }
                    }
                    if version.check_version
                        && (version.version_sheet.trim().is_empty()
                            || !valid_cell(&version.version_cell))
                    {
                        return Err(tr!(
                            "{}: ô kiểm tra phiên bản không hợp lệ",
                            "{}: invalid version check cell",
                            doc.number
                        ));
                    }
                }
                if !doc.active_version.is_empty() && !versions.contains(&doc.active_version) {
                    return Err(tr!(
                        "{}: phiên bản hiện hành không tồn tại",
                        "{}: active version does not exist",
                        doc.number
                    ));
                }
            }
        }
        Ok(())
    }
}

pub fn valid_cell(value: &str) -> bool {
    parse_cell(value).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapping(
        sheet: &str,
        cell: &str,
        kind: &str,
        argument: &str,
        index: Option<usize>,
    ) -> Mapping {
        Mapping {
            sheet: sheet.into(),
            cell: cell.into(),
            kind: kind.into(),
            argument: argument.into(),
            sublot_index: index,
            default_value: String::new(),
            format: None,
        }
    }

    #[test]
    fn reads_solution_tokens_and_old_settings_without_solutions() {
        assert_eq!(token_source("Line"), Some(("line", String::new())));
        assert_eq!(
            token_source(" solution  SOL2 "),
            Some(("solution_quantity", "SOL2".into()))
        );
        assert_eq!(
            token_source("Water SOL3"),
            Some(("water_quantity", "SOL3".into()))
        );
        assert_eq!(token_source("Solution"), None);
        assert_eq!(token_source("SolutionX"), None);
        let settings: Settings = serde_json::from_str(r#"{"skus":[]}"#).unwrap();
        assert_eq!(settings.solutions, SolutionData::default());
        assert_eq!(settings.solutions.lot_line_position, 7);
    }

    #[test]
    fn validates_excel_cell_boundaries() {
        for cell in ["A1", "XFD1048576", "e12"] {
            assert!(valid_cell(cell));
        }
        for cell in ["A0", "XFE1", "A1048577", "A1:B2", "$A$1", "ZZZZ1"] {
            assert!(!valid_cell(cell));
        }
    }

    #[test]
    fn computes_packing_labels() {
        let packing = Packing {
            kits_per_bag: Some(8),
            bags_per_carton: Some(2),
            alu_buffer: Some(0.99),
            carton_buffer: Some(0.99),
        };
        for (quantity, alu, carton) in [
            (7992.0, 990.0, 990.0),
            (1600.0, 198.0, 198.0),
            (1000.0, 124.0, 124.0),
        ] {
            assert_eq!(packing.alu_labels("S", quantity).unwrap(), alu);
            assert_eq!(packing.carton_labels("S", quantity).unwrap(), carton);
        }
        // Buffer trống = 1.
        let plain = Packing {
            alu_buffer: None,
            carton_buffer: None,
            ..packing.clone()
        };
        assert_eq!(plain.alu_labels("S", 1000.0).unwrap(), 125.0);
        assert_eq!(plain.carton_labels("S", 1000.0).unwrap(), 126.0);
        // 3 kit/túi, 8 túi/thùng: Alu = ROUNDUP(BQ/3×0.99), Carton = ROUNDUP(BQ/24×0.99)×2.
        let real = Packing {
            kits_per_bag: Some(3),
            bags_per_carton: Some(8),
            alu_buffer: Some(0.99),
            carton_buffer: Some(0.99),
        };
        assert_eq!(real.alu_labels("S", 7195.0).unwrap(), 2375.0);
        assert_eq!(real.carton_labels("S", 7195.0).unwrap(), 594.0);
        let no_bags = Packing {
            bags_per_carton: None,
            ..packing.clone()
        };
        assert!(
            no_bags
                .carton_labels("S", 1000.0)
                .unwrap_err()
                .contains("S")
        );
        assert_eq!(no_bags.alu_labels("S", 1000.0).unwrap(), 124.0);
        assert!(Packing::default().alu_labels("S", 1000.0).is_err());
        assert!(packing.validate().is_ok());
        for bad in [
            Packing {
                kits_per_bag: Some(0),
                ..Default::default()
            },
            Packing {
                carton_buffer: Some(0.0),
                ..Default::default()
            },
            Packing {
                alu_buffer: Some(f64::NAN),
                ..Default::default()
            },
        ] {
            assert!(bad.validate().is_err());
        }
        let mut settings = settings_with(vec![], &[]);
        settings.skus[0].packing.kits_per_bag = Some(0);
        assert!(settings.validate_draft().unwrap_err().contains("SKU"));
        // Cấu hình cũ không có `packing`.
        let sku: Sku = serde_json::from_str(r#"{"code":"S","family":"","documents":[]}"#).unwrap();
        assert_eq!(sku.packing, Packing::default());
        assert_eq!(
            token_source("alu label"),
            Some(("alu_label", String::new()))
        );
    }

    fn settings_with(mappings: Vec<Mapping>, customs: &[(&str, &str)]) -> Settings {
        Settings {
            custom_values: customs
                .iter()
                .map(|(name, expression)| CustomValue {
                    name: (*name).into(),
                    expression: (*expression).into(),
                    ..Default::default()
                })
                .collect(),
            skus: vec![Sku {
                code: "SKU".into(),
                documents: vec![Document {
                    number: "D1".into(),
                    versions: vec![DocumentVersion {
                        mappings,
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn validates_custom_categories() {
        let mut settings = settings_with(vec![], &[("A", "x")]);
        settings.custom_values[0].category = "c1".into();
        assert!(settings.validate_custom_values().is_err());
        settings.custom_categories = vec![CustomCategory {
            id: "c1".into(),
            vi: "Ngày".into(),
            en: String::new(),
        }];
        assert!(settings.validate_custom_values().is_ok());
        settings
            .custom_categories
            .push(settings.custom_categories[0].clone());
        assert!(settings.validate_custom_values().is_err());
        let old: CustomValue = serde_json::from_str(r#"{"name":"A","expression":"x"}"#).unwrap();
        assert_eq!(old.category, "");
    }

    #[test]
    fn validates_automation_scripts() {
        let step = |action: &str, element: &str, value: &str| Step {
            label: "x".into(),
            element: element.into(),
            action: action.into(),
            value: value.into(),
            timeout: None,
        };
        let with = |check: Vec<Step>, download: Vec<Step>| Settings {
            automation: Automation {
                sku_check: Script {
                    url: "https://example.com/app".into(),
                    repeat: "sku".into(),
                    steps: check,
                    ..Default::default()
                },
                download: Script {
                    url: "https://example.com/app".into(),
                    steps: download,
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(Settings::default().validate_draft().is_ok());
        let ok = vec![
            step("input", r#"<input name="q">"#, "{SKU}"),
            step("enter", "input[name=q]", ""),
            step("delay", "", "2"),
            step("download", "//a[text()='Export']", ""),
        ];
        assert!(with(ok.clone(), vec![]).validate_draft().is_ok());
        let mut closing = ok.clone();
        closing.push(step("close", "", ""));
        assert!(with(closing.clone(), vec![]).validate_draft().is_ok());
        closing.swap(0, 4);
        assert!(with(closing, vec![]).validate_draft().is_err());
        let fails = [
            vec![step("input", "<input>", "{SKU}"), step("download", "a", "")],
            vec![
                step("input", "input", "{Unknown}"),
                step("download", "a", ""),
            ],
            vec![step("delay", "", "0"), step("download", "a", "")],
            vec![step("fly", "a", ""), step("download", "a", "")],
            vec![step("click", "a", "")],
        ];
        for steps in fails {
            assert!(
                with(steps.clone(), vec![]).validate_draft().is_err(),
                "{steps:?}"
            );
        }
        assert!(
            with(ok, vec![step("click", "a", "")])
                .validate_draft()
                .is_err()
        );
    }

    #[test]
    fn migrates_single_check_script() {
        let json = r#"{"automation":{"check":{"url":"https://example.com","repeat":"sku","steps":[]},"columns":{"number":"No","version":"Ver","state":"St","states":["Released"]}}}"#;
        let mut settings: Settings = serde_json::from_str(json).unwrap();
        settings.migrate();
        let a = &settings.automation;
        assert_eq!(a.sku_check.url, "https://example.com");
        assert_eq!(a.sku_check.export_columns().number, "No");
        assert_eq!(a.doc_check.export_columns().version, "Ver");
        assert_eq!(a.update.mode, "manual_all");
        let saved = serde_json::to_value(&settings).unwrap();
        assert!(saved["automation"].get("check").is_none());
        assert!(saved["automation"].get("columns").is_none());
        assert_eq!(saved["automation"]["sku_check"]["columns"]["number"], "No");
        let mut fresh = Settings::default();
        fresh.migrate();
        assert_eq!(fresh.automation.doc_check.export_columns().number, "Number");
    }

    #[test]
    fn migrates_iso_date_format_and_validates_cell_format() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"families":[{"name":"F","months":null,"days":0,"excluded_dates":[],"date_format":"yyyy-mm-dd"}]}"#)
                .unwrap();
        settings.migrate();
        assert_eq!(settings.families[0].date_format, "yyyy/mm/dd");
        // Định dạng đọc lấy theo cấu hình cũ; đổi định dạng ghi ra không ảnh hưởng việc đọc.
        assert_eq!(settings.families[0].input_format, "yyyy/mm/dd");
        settings.families[0].date_format = "dd-mmm-yyyy".into();
        settings.families[0].expiry_format = "mm/yyyy".into();
        assert!(settings.validate_draft().is_ok());
        assert_eq!(settings.families[0].output_format("expiry_date"), "mm/yyyy");
        settings.families[0].expiry_format = "hh:mm".into();
        assert!(settings.validate_draft().is_err());
        let ok = CellFormat {
            font_name: "Arial".into(),
            font_size: Some(10.5),
            color: "#1F4E79".into(),
            h_align: "center".into(),
            v_align: "bottom".into(),
            ..Default::default()
        };
        assert!(ok.validate().is_ok());
        assert!(CellFormat::default().validate().is_ok());
        for bad in [
            CellFormat {
                font_size: Some(0.0),
                ..ok.clone()
            },
            CellFormat {
                color: "red".into(),
                ..ok.clone()
            },
            CellFormat {
                h_align: "middle".into(),
                ..ok.clone()
            },
        ] {
            assert!(bad.validate().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn validates_update_policy() {
        let policy = |mode: &str, times: &[&str]| Settings {
            automation: Automation {
                update: UpdatePolicy {
                    mode: mode.into(),
                    times: times.iter().map(|t| t.to_string()).collect(),
                },
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(policy("manual_each", &[]).validate_draft().is_ok());
        assert!(
            policy("auto_schedule", &["07:30", "23:59"])
                .validate_draft()
                .is_ok()
        );
        assert!(policy("auto_schedule", &[]).validate_draft().is_err());
        assert!(policy("auto_schedule", &["7:30"]).validate_draft().is_err());
        assert!(
            policy("auto_schedule", &["24:00"])
                .validate_draft()
                .is_err()
        );
        assert!(policy("sometimes", &[]).validate_draft().is_err());
    }

    #[test]
    fn validates_page_setup() {
        let ok = PageSetup {
            print_area: "A1:L36".into(),
            orientation: "landscape".into(),
            paper: "a4".into(),
            fit: "pages".into(),
            fit_wide: Some(1),
            row_breaks: vec![20, 40],
            col_breaks: vec!["M".into()],
            ..Default::default()
        };
        assert!(ok.validate().is_ok());
        assert!(PageSetup::default().validate().is_ok());
        let bad = [
            PageSetup {
                print_area: "A1:".into(),
                ..ok.clone()
            },
            PageSetup {
                orientation: "up".into(),
                ..ok.clone()
            },
            PageSetup {
                paper: "b5".into(),
                ..ok.clone()
            },
            PageSetup {
                fit_wide: None,
                ..ok.clone()
            },
            PageSetup {
                fit: "scale".into(),
                scale: Some(5),
                ..ok.clone()
            },
            PageSetup {
                row_breaks: vec![40, 20],
                ..ok.clone()
            },
            PageSetup {
                row_breaks: vec![1],
                ..ok.clone()
            },
            PageSetup {
                col_breaks: vec!["A".into()],
                ..ok.clone()
            },
            PageSetup {
                col_breaks: vec!["1".into()],
                ..ok.clone()
            },
        ];
        for page in bad {
            assert!(page.validate().is_err(), "{page:?}");
        }
        let set: PrintSet = serde_json::from_str(r#"{"name":"P","documents":["D1"]}"#).unwrap();
        assert!(set.require_mixing);
        let single: PrintSheet = serde_json::from_str(r#"{"name":"S","sublot_index":2}"#).unwrap();
        assert_eq!(single.sublots(), Some(2..=2));
        let old: PrintSheet = serde_json::from_str(r#"{"name":"S","sublot_index":null}"#).unwrap();
        assert_eq!(old.sublots(), None);
        assert!(old.page.is_none());
        let partial: PageSetup = serde_json::from_str(r#"{"fit":"scale","scale":90}"#).unwrap();
        assert!(partial.validate().is_ok());
    }

    #[test]
    fn parses_ranges_and_detects_overlaps() {
        let rect = parse_target("d3:A1").unwrap();
        assert_eq!((rect.left, rect.top, rect.right, rect.bottom), (1, 1, 4, 3));
        assert_eq!(rect.cells(), 12);
        assert_eq!(parse_target(" B2 ").unwrap().cells(), 1);
        for bad in ["A1:", ":B2", "A1:B2:C3", "A0:B2", "1A"] {
            assert!(parse_target(bad).is_none(), "{bad}");
        }
        let ok = settings_with(
            vec![
                mapping("S", "A1:B2", "text", "x", None),
                mapping("S", "C1:C9", "text", "x", None),
                mapping("T", "A1", "text", "x", None),
            ],
            &[],
        );
        assert!(ok.validate_draft().is_ok());
        let overlap = settings_with(
            vec![
                mapping("S", "A1:B2", "text", "x", None),
                mapping("S", "b2", "text", "x", None),
            ],
            &[],
        );
        assert!(overlap.validate_draft().unwrap_err().contains("chồng lấn"));
        let large = settings_with(vec![mapping("S", "A1:Z1000", "text", "x", None)], &[]);
        assert!(large.validate_draft().is_err());
    }

    #[test]
    fn parses_expression_tokens() {
        assert_eq!(
            parse_expression("={Batch Quantity}*5%&{x"),
            vec![
                Part::Literal("="),
                Part::Token("Batch Quantity"),
                Part::Literal("*5%&{x"),
            ]
        );
        assert_eq!(
            parse_expression("{ Batch }-{}{A}"),
            vec![Part::Token("Batch"), Part::Literal("-{}"), Part::Token("A"),]
        );
    }

    #[test]
    fn validates_custom_values() {
        let custom = |argument: &str, index| {
            settings_with(
                vec![mapping("S", "A1", "custom", argument, index)],
                &[
                    ("Buffer", "={Batch Quantity}*5%"),
                    ("Label", "{Batch}-{Sub-Batch (text)}"),
                    ("Nested", "={Buffer}+1"),
                ],
            )
        };
        assert!(custom("buffer", None).validate_draft().is_ok());
        assert!(custom("Nested", None).validate_draft().is_ok());
        assert!(custom("Missing", None).validate_draft().is_err());
        assert!(custom("Label", None).validate_draft().is_err());
        assert!(custom("Label", Some(0)).validate_draft().is_ok());
        let bad = |customs: &[(&str, &str)]| settings_with(vec![], customs).validate_draft();
        assert!(bad(&[("A", "={B}"), ("B", "={A}")]).is_err());
        assert!(bad(&[("A", "{Unknown}")]).is_err());
        assert!(bad(&[("A", "={Batch}"), ("B", "{A}")]).is_err());
        assert!(bad(&[("Batch", "x")]).is_err());
        assert!(bad(&[("A", "x"), ("a", "y")]).is_err());
        assert!(bad(&[("A", "=")]).is_err());
        assert!(bad(&[("A", "={Batch}"), ("B", "=IF($C$1=\"A\",\"Y\",\"N\")")]).is_ok());
    }

    #[test]
    fn rejects_duplicate_targets_and_bad_version() {
        let mut settings = Settings::default();
        let v = DocumentVersion {
            mappings: vec![
                mapping("Sheet", "A1", "text", "A", None),
                mapping("Sheet", "a1", "text", "B", None),
            ],
            ..Default::default()
        };
        settings.skus.push(Sku {
            code: "SKU".into(),
            documents: vec![Document {
                number: "D1".into(),
                versions: vec![v],
                ..Default::default()
            }],
            ..Default::default()
        });
        assert!(settings.validate_draft().is_err());
    }

    #[test]
    fn validates_duplex_mode() {
        let with = |duplex: &str| {
            let mut settings = Settings::default();
            settings.skus.push(Sku {
                code: "SKU".into(),
                documents: vec![Document {
                    number: "D1".into(),
                    versions: vec![DocumentVersion {
                        duplex: duplex.into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            });
            settings.validate_draft()
        };
        for ok in ["", "simplex", "long", "short"] {
            assert!(with(ok).is_ok(), "{ok}");
        }
        assert!(with("both").is_err());
        let old: DocumentVersion = serde_json::from_str(
            r#"{"version":"A","template":"","check_version":false,"version_sheet":"","version_cell":"","max_sublots":null,"sheets":[],"mappings":[]}"#,
        )
        .unwrap();
        assert_eq!(old.duplex, "");
    }

    #[test]
    fn migrates_legacy_source_kinds() {
        let cases = [
            ("input", "Batch Number", "", None, "batch", ""),
            ("input", "Mixing Lot", "", None, "mixing_batch", ""),
            (
                "input_number",
                "Batch quantity",
                "",
                None,
                "batch_quantity",
                "",
            ),
            (
                "sublot_input",
                "Sub Batch Number",
                "",
                Some(1),
                "sub_batch",
                "",
            ),
            (
                "sublot_number",
                "Sub Batch Quantity",
                "",
                Some(1),
                "sub_batch_quantity",
                "",
            ),
            ("sublot_suffix", "", "", Some(1), "sub_batch_text", ""),
            ("sublot_count", "", "", None, "number", ""),
            ("input", "Line", "", None, "text", ""),
            ("manual_number", "Qty", "100", None, "number", "100"),
            ("manual", "Revision", "", None, "text", ""),
            ("text", "Revision", "A", None, "text", "A"),
            ("number", "42", "", None, "number", "42"),
            ("constant", "ABC", "", None, "text", "ABC"),
            ("print_date", "", "", None, "issue_date", ""),
            ("expiration_date", "", "", None, "expiry_date", ""),
            ("formula", "=B1", "", None, "formula", "=B1"),
        ];
        for (kind, argument, default, index, new_kind, new_argument) in cases {
            let mut m = mapping("S", "A1", kind, argument, index);
            m.default_value = default.into();
            m.migrate();
            assert_eq!(
                (
                    m.kind.as_str(),
                    m.argument.as_str(),
                    m.default_value.as_str()
                ),
                (new_kind, new_argument, ""),
                "{kind} {argument}"
            );
            assert!(KINDS.contains(&m.kind.as_str()));
        }
    }

    #[test]
    fn reports_errors_in_selected_language() {
        let settings = Settings {
            skus: vec![Sku::default()],
            ..Default::default()
        };
        assert_eq!(
            settings.validate_draft().unwrap_err(),
            "SKU không được trống hoặc trùng"
        );
        crate::i18n::TEST_ENGLISH.with(|english| english.set(Some(true)));
        assert_eq!(
            settings.validate_draft().unwrap_err(),
            "SKU must not be empty or duplicated"
        );
        crate::i18n::TEST_ENGLISH.with(|english| english.set(None));
    }
}
