//! Chạy script trong cửa sổ WebView2 riêng của app (đăng nhập SSO do người dùng
//! tự làm; app không lưu mật khẩu). Thao tác theo phần tử DOM qua `runtime.js`;
//! gõ phím bằng Chrome DevTools Protocol để Windchill (ExtJS) nhận như người dùng thật.

use crate::tr;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use tauri::webview::{DownloadEvent, NewWindowResponse};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};
use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, ExecuteScriptCompletedHandler};
use windows::core::HSTRING;

use super::locator::{Locator, compile};
use crate::config::{Part, SCRIPT_VARIABLES, Script, Step, parse_expression};

pub const LABEL: &str = "windchill";
const RUNTIME: &str = include_str!("runtime.js");
const POLL: Duration = Duration::from_millis(300);
/// Thời gian tối đa chờ người dùng đăng nhập SSO khi trang chuyển sang trang đăng nhập.
const LOGIN_WAIT: Duration = Duration::from_secs(300);

/// Tiến độ hiển thị trên giao diện (giao diện hỏi định kỳ).
#[derive(Clone, Debug, Default, Serialize)]
pub struct Progress {
    pub running: bool,
    pub task: String,
    pub message: String,
    pub step: usize,
    pub steps: usize,
    pub round: usize,
    pub rounds: usize,
}

#[derive(Default)]
pub struct Control {
    pub cancel: AtomicBool,
    pub progress: Mutex<Progress>,
}

impl Control {
    fn update(&self, f: impl FnOnce(&mut Progress)) {
        if let Ok(mut progress) = self.progress.lock() {
            f(&mut progress);
        }
    }

    fn check_cancel(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(tr!("Đã dừng theo yêu cầu", "Stopped on request"))
        } else {
            Ok(())
        }
    }

    /// Bắt đầu một tác vụ; trả guard tự đặt lại trạng thái khi xong.
    pub fn start(&self, task: &str) -> RunGuard<'_> {
        self.cancel.store(false, Ordering::Relaxed);
        self.update(|p| {
            *p = Progress {
                running: true,
                task: task.into(),
                ..Default::default()
            }
        });
        RunGuard(self)
    }
}

pub struct RunGuard<'a>(&'a Control);

impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        self.0.update(|p| *p = Progress::default());
        if let Ok(mut downloads) = DOWNLOADS.lock() {
            downloads.target = None;
        }
    }
}

/// Quyết định đường dẫn lưu cho file tải về (thay cho hộp thoại Save As).
pub type Placer = Box<dyn Fn(&Path, &str) -> PathBuf + Send>;

/// Nơi lưu file tải về trong lúc chạy script.
pub struct DownloadTarget {
    pub dir: PathBuf,
    /// Đặt tên riêng (vd theo mã tài liệu); mặc định giữ tên gốc, không ghi đè.
    pub place: Option<Placer>,
}

impl DownloadTarget {
    pub fn folder(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
            place: None,
        }
    }

    fn path_for(&self, name: &str) -> PathBuf {
        match &self.place {
            Some(place) => place(&self.dir, name),
            None => unique_path(self.dir.join(name)),
        }
    }
}

struct Downloads {
    target: Option<DownloadTarget>,
    finished: Vec<(PathBuf, bool)>,
}

static DOWNLOADS: Mutex<Downloads> = Mutex::new(Downloads {
    target: None,
    finished: Vec::new(),
});
static POPUPS: AtomicUsize = AtomicUsize::new(0);

pub fn unique_path(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let extension = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| path.with_file_name(format!("{stem} ({n}){extension}")))
        .find(|p| !p.exists())
        .unwrap_or(path)
}

/// Tên file hợp lệ trên Windows (bỏ ký tự cấm, giữ tên không rỗng).
pub fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_string();
    if cleaned.is_empty() {
        "download".into()
    } else {
        cleaned
    }
}

fn parse_url(url: &str) -> Result<Url, String> {
    Url::parse(url.trim()).map_err(|e| {
        tr!(
            "Địa chỉ trang không hợp lệ '{url}': {e}",
            "Invalid page address '{url}': {e}"
        )
    })
}

fn handle_download(event: DownloadEvent<'_>) -> bool {
    match event {
        DownloadEvent::Requested { url, destination } => {
            if let Ok(downloads) = DOWNLOADS.lock()
                && let Some(target) = &downloads.target
            {
                let name = destination
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .or_else(|| url.path_segments()?.next_back().map(str::to_string))
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "download".into());
                let _ = std::fs::create_dir_all(&target.dir);
                // WebView2 từ chối đường dẫn lẫn `/` và `\`: chuẩn hóa về `\`.
                *destination = PathBuf::from(
                    target
                        .path_for(&safe_file_name(&name))
                        .to_string_lossy()
                        .replace('/', "\\"),
                );
            }
        }
        DownloadEvent::Finished { path, success, .. } => {
            if let Ok(mut downloads) = DOWNLOADS.lock() {
                downloads.finished.push((path.unwrap_or_default(), success));
            }
        }
        _ => {}
    }
    true
}

/// Gắn xử lý tải file và popup cho một cửa sổ automation (chính hoặc popup).
/// Popup được tạo thật (giữ `window.opener`, cùng phiên đăng nhập) như trình duyệt.
fn configure<'a>(
    builder: WebviewWindowBuilder<'a, Wry, AppHandle>,
    app: &AppHandle,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    let handle = app.clone();
    builder
        .on_download(|_, event| handle_download(event))
        .on_new_window(move |url, features| {
            let n = POPUPS.fetch_add(1, Ordering::Relaxed) + 1;
            let popup = WebviewWindowBuilder::new(
                &handle,
                format!("{LABEL}-popup-{n}"),
                WebviewUrl::External(Url::parse("about:blank").expect("about:blank")),
            )
            .window_features(features)
            .title(format!(
                "{} · Windchill · DHR Auto Print",
                url.host_str().unwrap_or_default()
            ));
            match configure(popup, &handle).build() {
                Ok(window) => NewWindowResponse::Create { window },
                Err(_) => NewWindowResponse::Allow,
            }
        })
}

/// Mở (hoặc đưa lên trước) cửa sổ Windchill; điều hướng nếu có địa chỉ.
pub fn ensure_window(app: &AppHandle, url: Option<&str>) -> Result<WebviewWindow, String> {
    let url = url
        .filter(|u| !u.trim().is_empty())
        .map(parse_url)
        .transpose()?;
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        if let Some(url) = url {
            window.navigate(url).map_err(|e| e.to_string())?;
        }
        return Ok(window);
    }
    let start = url.unwrap_or_else(|| Url::parse("about:blank").expect("about:blank"));
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(start))
        .title("Windchill · DHR Auto Print")
        .inner_size(1280.0, 860.0);
    configure(builder, app).build().map_err(|e| {
        tr!(
            "Không mở được cửa sổ Windchill: {e}",
            "Could not open the Windchill window: {e}"
        )
    })
}

/// Cửa sổ automation đang mở: popup mới nhất trước, cửa sổ chính sau cùng.
fn windows(app: &AppHandle) -> Vec<WebviewWindow> {
    let prefix = format!("{LABEL}-popup-");
    let mut list: Vec<(usize, WebviewWindow)> = app
        .webview_windows()
        .into_iter()
        .filter_map(|(label, window)| {
            if label == LABEL {
                Some((0, window))
            } else {
                label
                    .strip_prefix(&prefix)
                    .and_then(|n| n.parse().ok())
                    .map(|n| (n, window))
            }
        })
        .collect();
    list.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    list.into_iter().map(|(_, window)| window).collect()
}

fn closed() -> String {
    tr!(
        "Cửa sổ Windchill đã bị đóng",
        "The Windchill window was closed"
    )
}

fn main_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    app.get_webview_window(LABEL).ok_or_else(closed)
}

/// Chạy JavaScript trong trang và trả kết quả JSON.
fn exec(window: &WebviewWindow, code: &str) -> Result<Value, String> {
    let script = format!(
        "{RUNTIME}\n;(function () {{ try {{ return {code}; }} catch (e) {{ return {{ __error: String((e && e.message) || e) }}; }} }})()"
    );
    let (tx, rx) = mpsc::channel::<Result<String, String>>();
    let fail = tx.clone();
    window
        .with_webview(move |webview| {
            let run = move || -> windows::core::Result<()> {
                let core = unsafe { webview.controller().CoreWebView2()? };
                let handler =
                    ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
                        let _ = tx.send(result.map(|_| json).map_err(|e| e.to_string()));
                        Ok(())
                    }));
                unsafe { core.ExecuteScript(&HSTRING::from(script), &handler) }
            };
            if let Err(error) = run() {
                let _ = fail.send(Err(error.to_string()));
            }
        })
        .map_err(|_| closed())?;
    let json = rx
        .recv_timeout(Duration::from_secs(20))
        .map_err(|_| tr!("Trang không phản hồi", "The page is not responding"))??;
    let value: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
    if let Some(error) = value.get("__error").and_then(Value::as_str) {
        return Err(tr!(
            "Lỗi trong trang: {error}",
            "Error in the page: {error}"
        ));
    }
    Ok(value)
}

/// Gọi một lệnh Chrome DevTools Protocol trên trang.
fn cdp(window: &WebviewWindow, method: &str, params: Value) -> Result<Value, String> {
    let method = method.to_string();
    let params = params.to_string();
    let (tx, rx) = mpsc::channel::<Result<String, String>>();
    let fail = tx.clone();
    window
        .with_webview(move |webview| {
            let run = move || -> windows::core::Result<()> {
                let core = unsafe { webview.controller().CoreWebView2()? };
                let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                    move |result, json| {
                        let _ = tx.send(result.map(|_| json).map_err(|e| e.to_string()));
                        Ok(())
                    },
                ));
                unsafe {
                    core.CallDevToolsProtocolMethod(
                        &HSTRING::from(method),
                        &HSTRING::from(params),
                        &handler,
                    )
                }
            };
            if let Err(error) = run() {
                let _ = fail.send(Err(error.to_string()));
            }
        })
        .map_err(|_| closed())?;
    let json = rx
        .recv_timeout(Duration::from_secs(20))
        .map_err(|_| tr!("Trang không phản hồi", "The page is not responding"))??;
    Ok(serde_json::from_str(&json).unwrap_or(Value::Null))
}

fn sleep(control: &Control, duration: Duration) -> Result<(), String> {
    let end = Instant::now() + duration;
    while Instant::now() < end {
        control.check_cancel()?;
        std::thread::sleep(POLL.min(end - Instant::now()));
    }
    Ok(())
}

fn host_of(url: &str) -> Option<String> {
    Url::parse(url)
        .ok()?
        .host_str()
        .map(str::to_ascii_lowercase)
}

fn current_host(window: &WebviewWindow) -> Option<String> {
    exec(window, "window.__dhr.state()")
        .ok()?
        .get("href")
        .and_then(Value::as_str)
        .and_then(host_of)
}

/// Kiểu nội dung của trang đang mở (rỗng nếu chưa đọc được).
fn content_type(window: &WebviewWindow) -> String {
    exec(window, "window.__dhr.contentType()")
        .ok()
        .and_then(|v| v.as_str().map(str::to_ascii_lowercase))
        .unwrap_or_default()
}

/// Chờ phần tử hiển thị (và dùng được nếu `usable`) ở cửa sổ automation mới nhất có nó;
/// trả cửa sổ đó. Khi cửa sổ chính đang ở trang đăng nhập (khác host của script) thì
/// chờ thêm tới `LOGIN_WAIT` để người dùng đăng nhập.
fn wait_for(
    app: &AppHandle,
    locator: &Locator,
    timeout: Duration,
    usable: bool,
    host: Option<&str>,
    control: &Control,
) -> Result<WebviewWindow, String> {
    let started = Instant::now();
    let code = format!("window.__dhr.probe({})", json!(locator));
    let ready = if usable { "usable" } else { "visible" };
    let mut best = Value::Null;
    loop {
        control.check_cancel()?;
        let list = windows(app);
        if list.is_empty() {
            return Err(closed());
        }
        for window in list {
            if let Ok(probe) = exec(&window, &code) {
                if probe
                    .get(ready)
                    .is_some_and(|v| v.as_bool() == Some(true) || v.as_u64().is_some_and(|n| n > 0))
                {
                    return Ok(window);
                }
                let score = |p: &Value| {
                    p.get("visible").and_then(Value::as_u64).unwrap_or(0) * 1000
                        + p.get("count").and_then(Value::as_u64).unwrap_or(0)
                };
                if score(&probe) >= score(&best) {
                    best = probe;
                }
            }
        }
        let away = host.is_some_and(|h| {
            app.get_webview_window(LABEL)
                .and_then(|w| current_host(&w))
                .is_some_and(|c| c != h)
        });
        let limit = if away {
            LOGIN_WAIT.max(timeout)
        } else {
            timeout
        };
        if away {
            control.update(|p| {
                p.message = tr!(
                    "Đang chờ đăng nhập trong cửa sổ Windchill…",
                    "Waiting for you to sign in in the Windchill window…"
                )
            });
        }
        if started.elapsed() >= limit {
            let count = best.get("count").and_then(Value::as_u64).unwrap_or(0);
            let visible = best.get("visible").and_then(Value::as_u64).unwrap_or(0);
            let seconds = limit.as_secs();
            return Err(if count == 0 {
                tr!(
                    "không tìm thấy phần tử sau {seconds} giây",
                    "element not found after {seconds} seconds"
                )
            } else if visible == 0 {
                tr!(
                    "phần tử có trong trang nhưng đang bị ẩn",
                    "the element exists but is hidden"
                )
            } else {
                tr!(
                    "phần tử đang bị vô hiệu (disabled)",
                    "the element is disabled"
                )
            });
        }
        std::thread::sleep(POLL);
    }
}

fn wait_ready(window: &WebviewWindow, control: &Control) -> Result<(), String> {
    sleep(control, Duration::from_millis(800))?;
    let end = Instant::now() + Duration::from_secs(60);
    while Instant::now() < end {
        control.check_cancel()?;
        if exec(window, "window.__dhr.state()").ok().and_then(|s| {
            s.get("ready")
                .and_then(Value::as_str)
                .map(|r| r == "complete")
        }) == Some(true)
        {
            return Ok(());
        }
        std::thread::sleep(POLL);
    }
    Ok(())
}

pub type Vars = BTreeMap<String, String>;

/// Thay biến `{SKU}`… trong giá trị bước (không phân biệt hoa thường).
pub fn substitute(value: &str, vars: &Vars) -> String {
    parse_expression(value)
        .into_iter()
        .map(|part| match part {
            Part::Literal(text) => text.to_string(),
            Part::Token(token) => SCRIPT_VARIABLES
                .iter()
                .find(|v| v.eq_ignore_ascii_case(token.trim()))
                .and_then(|v| vars.get(*v))
                .cloned()
                .unwrap_or_else(|| format!("{{{token}}}")),
        })
        .collect()
}

fn default_timeout(step: &Step) -> Duration {
    Duration::from_secs(u64::from(step.timeout.unwrap_or(
        match step.action.as_str() {
            "download" => 120,
            _ => 30,
        },
    )))
}

fn press_enter(window: &WebviewWindow) -> Result<(), String> {
    for kind in ["keyDown", "keyUp"] {
        let mut params = json!({ "type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "nativeVirtualKeyCode": 13 });
        if kind == "keyDown" {
            params["text"] = json!("\r");
        }
        cdp(window, "Input.dispatchKeyEvent", params)?;
    }
    Ok(())
}

fn ok(result: Value) -> Result<(), String> {
    if result.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(())
    } else {
        Err(tr!(
            "phần tử biến mất trước khi thao tác",
            "the element disappeared before the action"
        ))
    }
}

/// Click rồi chờ file tải xong. Nếu thay vì tải, trình duyệt mở thẳng file (MP3, PDF…
/// ở popup hoặc cửa sổ chính) thì tải lại chính file đó từ trang đang mở.
fn download(
    app: &AppHandle,
    locator: &Locator,
    timeout: Duration,
    host: Option<&str>,
    control: &Control,
) -> Result<PathBuf, String> {
    let window = wait_for(
        app,
        locator,
        Duration::from_secs(30).min(timeout),
        true,
        host,
        control,
    )?;
    let before_windows: Vec<String> = windows(app).iter().map(|w| w.label().to_string()).collect();
    let before = DOWNLOADS.lock().map(|d| d.finished.len()).unwrap_or(0);
    ok(exec(
        &window,
        &format!("window.__dhr.click({})", json!(locator)),
    )?)?;
    control.update(|p| p.message = tr!("Đang chờ tải file…", "Waiting for the download…"));
    let end = Instant::now() + timeout;
    let mut next_check = Instant::now() + Duration::from_millis(1500);
    let mut saved: Vec<String> = Vec::new();
    let result = loop {
        control.check_cancel()?;
        let done = DOWNLOADS
            .lock()
            .ok()
            .and_then(|d| d.finished.get(before).cloned());
        if let Some((path, success)) = done {
            break if success && path.is_file() {
                Ok(path)
            } else {
                Err(tr!("tải file không thành công", "the download failed"))
            };
        }
        if Instant::now() >= end {
            break Err(tr!(
                "không có file nào được tải về sau {} giây",
                "no file was downloaded after {} seconds",
                timeout.as_secs()
            ));
        }
        if Instant::now() >= next_check {
            next_check = Instant::now() + Duration::from_secs(1);
            for w in windows(app) {
                let label = w.label().to_string();
                if saved.contains(&label) {
                    continue;
                }
                let kind = content_type(&w);
                if !kind.is_empty() && !kind.contains("html") {
                    saved.push(label);
                    let _ = exec(&w, "window.__dhr.saveSelf()");
                }
            }
        }
        std::thread::sleep(POLL);
    };
    // Dọn dẹp: đóng popup do bước này mở; cửa sổ chính bị chuyển sang file thì quay lại.
    for w in windows(app) {
        if !before_windows.iter().any(|l| l == w.label()) {
            let _ = w.close();
        }
    }
    if let Ok(main) = main_window(app)
        && saved.iter().any(|l| l == LABEL)
    {
        let _ = exec(&main, "history.back()");
        let _ = wait_ready(&main, control);
    }
    result
}

fn run_step(
    app: &AppHandle,
    step: &Step,
    vars: &Vars,
    host: Option<&str>,
    control: &Control,
    files: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let value = substitute(&step.value, vars);
    let timeout = default_timeout(step);
    let locator = if step.needs_element() {
        Some(compile(&step.element)?)
    } else {
        None
    };
    let target = || json!(locator.as_ref().expect("locator"));
    let find = |usable: bool| {
        wait_for(
            app,
            locator.as_ref().expect("locator"),
            timeout,
            usable,
            host,
            control,
        )
    };
    match step.action.as_str() {
        "open" => {
            let main = main_window(app)?;
            main.navigate(parse_url(&value)?).map_err(|_| closed())?;
            wait_ready(&main, control)?;
        }
        // Đóng cửa sổ sau khi mọi lượt chạy xong (xem `run`).
        "close" => {}
        "delay" => sleep(
            control,
            Duration::from_secs(value.trim().parse().unwrap_or(1)),
        )?,
        "wait" => {
            find(false)?;
        }
        "input" => {
            let window = find(true)?;
            ok(exec(
                &window,
                &format!("window.__dhr.focus({}, true)", target()),
            )?)?;
            if !value.is_empty() {
                // CDP không dùng được thì commit() bên dưới gán giá trị trực tiếp.
                let _ = cdp(&window, "Input.insertText", json!({ "text": value }));
            }
            ok(exec(
                &window,
                &format!("window.__dhr.commit({}, {})", target(), json!(value)),
            )?)?;
        }
        "enter" => {
            let window = find(true)?;
            ok(exec(
                &window,
                &format!("window.__dhr.focus({}, false)", target()),
            )?)?;
            press_enter(&window)?;
        }
        "click" => {
            let window = find(true)?;
            ok(exec(&window, &format!("window.__dhr.click({})", target()))?)?;
            sleep(control, Duration::from_millis(400))?;
        }
        "download" => {
            let path = download(
                app,
                locator.as_ref().expect("locator"),
                timeout,
                host,
                control,
            )?;
            files.push(path);
        }
        other => {
            return Err(tr!(
                "loại thao tác không hợp lệ: {other}",
                "invalid action: {other}"
            ));
        }
    }
    Ok(())
}

/// Chạy script cho từng lượt biến; file tải về được lưu theo `target`. Trả đường dẫn các
/// file của từng lượt (cùng thứ tự với `rounds`).
pub fn run(
    app: &AppHandle,
    script: &Script,
    rounds: &[Vars],
    target: DownloadTarget,
    control: &Control,
) -> Result<Vec<Vec<PathBuf>>, String> {
    let start_url = if script.url.trim().is_empty() {
        script
            .steps
            .iter()
            .find(|s| s.action == "open")
            .map(|s| s.value.clone())
            .unwrap_or_default()
    } else {
        script.url.clone()
    };
    let host = host_of(start_url.trim());
    std::fs::create_dir_all(&target.dir).map_err(|e| {
        tr!(
            "Không tạo được thư mục lưu {}: {e}",
            "Could not create the save folder {}: {e}",
            target.dir.display()
        )
    })?;
    if let Ok(mut downloads) = DOWNLOADS.lock() {
        downloads.target = Some(target);
    }
    let window = ensure_window(app, None)?;
    let mut all = Vec::new();
    control.update(|p| {
        p.rounds = rounds.len();
        p.steps = script.steps.len();
    });
    for (round, vars) in rounds.iter().enumerate() {
        control.check_cancel()?;
        control.update(|p| {
            p.round = round + 1;
            p.step = 0;
            p.message = vars.values().cloned().collect::<Vec<_>>().join(" · ");
        });
        let mut files = Vec::new();
        if !script.url.trim().is_empty() {
            window
                .navigate(parse_url(&substitute(&script.url, vars))?)
                .map_err(|_| closed())?;
            wait_ready(&window, control)?;
        }
        for (index, step) in script.steps.iter().enumerate() {
            control.update(|p| {
                p.step = index + 1;
                p.message = format!("{} · {}", index + 1, step.label);
            });
            run_step(app, step, vars, host.as_deref(), control, &mut files).map_err(|error| {
                let context = vars.values().cloned().collect::<Vec<_>>().join(" · ");
                tr!(
                    "{context} · Bước {} «{}»: {error}",
                    "{context} · Step {} «{}»: {error}",
                    index + 1,
                    step.label
                )
            })?;
        }
        all.push(files);
    }
    if script.steps.iter().any(|s| s.action == "close") {
        for window in windows(app) {
            let _ = window.close();
        }
    }
    Ok(all)
}

/// Tìm thử phần tử và viền đỏ trong cửa sổ Windchill (kể cả popup); trả số phần tử
/// hiển thị khớp.
pub fn highlight(
    app: &AppHandle,
    url: &str,
    element: &str,
    control: &Control,
) -> Result<u64, String> {
    let locator = compile(element)?;
    let opened = app.get_webview_window(LABEL).is_none();
    let main = ensure_window(app, if opened { Some(url) } else { None })?;
    if opened {
        wait_ready(&main, control)?;
    }
    let window =
        wait_for(app, &locator, Duration::from_secs(5), false, None, control).unwrap_or(main);
    let _ = window.set_focus();
    let result = exec(
        &window,
        &format!("window.__dhr.highlight({})", json!(locator)),
    )?;
    Ok(result.get("visible").and_then(Value::as_u64).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes_variables() {
        let vars: Vars = [
            ("SKU".to_string(), "SKU1".to_string()),
            ("Today".to_string(), "2026-11-20".to_string()),
            ("Số Tài liệu".to_string(), "D1".to_string()),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            substitute("{sku}-{Today} {Document Number} {số tài liệu}", &vars),
            "SKU1-2026-11-20 {Document Number} D1"
        );
    }

    #[test]
    fn places_downloads_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(safe_file_name("a/b:c?.csv"), "a_b_c_.csv");
        assert_eq!(safe_file_name(" .. "), "download");
        let target = DownloadTarget::folder(dir.path());
        let first = target.path_for("export.csv");
        std::fs::write(&first, "x").unwrap();
        assert_eq!(
            target.path_for("export.csv"),
            dir.path().join("export (2).csv")
        );
        let custom = DownloadTarget {
            dir: dir.path().to_path_buf(),
            place: Some(Box::new(|dir, name| dir.join(format!("D1_{name}")))),
        };
        assert_eq!(custom.path_for("x.xlsx"), dir.path().join("D1_x.xlsx"));
    }
}
