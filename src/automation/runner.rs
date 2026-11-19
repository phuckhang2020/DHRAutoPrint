//! Chạy script trong cửa sổ WebView2 riêng của app (đăng nhập SSO do người dùng
//! tự làm; app không lưu mật khẩu). Thao tác theo phần tử DOM qua `runtime.js`;
//! gõ phím bằng Chrome DevTools Protocol để Windchill (ExtJS) nhận như người dùng thật.

use crate::tr;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use tauri::webview::{DownloadEvent, NewWindowResponse};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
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
            downloads.dir = None;
        }
    }
}

struct Downloads {
    dir: Option<PathBuf>,
    finished: Vec<(PathBuf, bool)>,
}

static DOWNLOADS: Mutex<Downloads> = Mutex::new(Downloads {
    dir: None,
    finished: Vec::new(),
});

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

fn parse_url(url: &str) -> Result<Url, String> {
    Url::parse(url.trim()).map_err(|e| {
        tr!(
            "Địa chỉ trang không hợp lệ '{url}': {e}",
            "Invalid page address '{url}': {e}"
        )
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
    let handle = app.clone();
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(start))
        .title("Windchill · DHR Auto Print")
        .inner_size(1280.0, 860.0)
        .on_download(|_, event| {
            match event {
                DownloadEvent::Requested { url, destination } => {
                    if let Ok(downloads) = DOWNLOADS.lock()
                        && let Some(dir) = &downloads.dir
                    {
                        let name = destination
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .or_else(|| url.path_segments()?.next_back().map(str::to_string))
                            .filter(|n| !n.is_empty())
                            .unwrap_or_else(|| "download".into());
                        *destination = unique_path(dir.join(name));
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
        })
        // Trang mở cửa sổ mới (popup): mở ngay trong cửa sổ này để script điều khiển được.
        .on_new_window(move |url, _| {
            if let Some(window) = handle.get_webview_window(LABEL) {
                let _ = window.navigate(url);
            }
            NewWindowResponse::Deny
        })
        .build()
        .map_err(|e| {
            tr!(
                "Không mở được cửa sổ Windchill: {e}",
                "Could not open the Windchill window: {e}"
            )
        })
}

fn closed() -> String {
    tr!(
        "Cửa sổ Windchill đã bị đóng",
        "The Windchill window was closed"
    )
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

/// Chờ phần tử hiển thị (và dùng được nếu `usable`). Khi trang đang ở trang đăng nhập
/// (khác host của script) thì chờ thêm tới `LOGIN_WAIT` để người dùng đăng nhập.
fn wait_for(
    window: &WebviewWindow,
    locator: &Locator,
    timeout: Duration,
    usable: bool,
    host: Option<&str>,
    control: &Control,
) -> Result<(), String> {
    let started = Instant::now();
    let code = format!("window.__dhr.probe({})", json!(locator));
    let mut last = Value::Null;
    loop {
        control.check_cancel()?;
        if let Ok(probe) = exec(window, &code) {
            let ready = if usable { "usable" } else { "visible" };
            if probe
                .get(ready)
                .is_some_and(|v| v.as_bool() == Some(true) || v.as_u64().is_some_and(|n| n > 0))
            {
                return Ok(());
            }
            last = probe;
        }
        let away = host.is_some_and(|h| current_host(window).is_some_and(|c| c != h));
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
            let count = last.get("count").and_then(Value::as_u64).unwrap_or(0);
            let visible = last.get("visible").and_then(Value::as_u64).unwrap_or(0);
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

fn run_step(
    window: &WebviewWindow,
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
    let ok = |result: Value| -> Result<(), String> {
        if result.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(())
        } else {
            Err(tr!(
                "phần tử biến mất trước khi thao tác",
                "the element disappeared before the action"
            ))
        }
    };
    match step.action.as_str() {
        "open" => {
            window.navigate(parse_url(&value)?).map_err(|_| closed())?;
            wait_ready(window, control)?;
        }
        "delay" => sleep(
            control,
            Duration::from_secs(value.trim().parse().unwrap_or(1)),
        )?,
        "wait" => wait_for(
            window,
            locator.as_ref().expect("locator"),
            timeout,
            false,
            host,
            control,
        )?,
        "input" => {
            wait_for(
                window,
                locator.as_ref().expect("locator"),
                timeout,
                true,
                host,
                control,
            )?;
            ok(exec(
                window,
                &format!("window.__dhr.focus({}, true)", target()),
            )?)?;
            if !value.is_empty()
                && cdp(window, "Input.insertText", json!({ "text": value })).is_err()
            {
                // CDP không dùng được: commit() bên dưới gán giá trị trực tiếp.
            }
            ok(exec(
                window,
                &format!("window.__dhr.commit({}, {})", target(), json!(value)),
            )?)?;
        }
        "enter" => {
            wait_for(
                window,
                locator.as_ref().expect("locator"),
                timeout,
                true,
                host,
                control,
            )?;
            ok(exec(
                window,
                &format!("window.__dhr.focus({}, false)", target()),
            )?)?;
            press_enter(window)?;
        }
        "click" => {
            wait_for(
                window,
                locator.as_ref().expect("locator"),
                timeout,
                true,
                host,
                control,
            )?;
            ok(exec(window, &format!("window.__dhr.click({})", target()))?)?;
            sleep(control, Duration::from_millis(400))?;
        }
        "download" => {
            wait_for(
                window,
                locator.as_ref().expect("locator"),
                Duration::from_secs(30).min(timeout),
                true,
                host,
                control,
            )?;
            let before = DOWNLOADS.lock().map(|d| d.finished.len()).unwrap_or(0);
            ok(exec(window, &format!("window.__dhr.click({})", target()))?)?;
            control.update(|p| p.message = tr!("Đang chờ tải file…", "Waiting for the download…"));
            let end = Instant::now() + timeout;
            loop {
                control.check_cancel()?;
                let done = DOWNLOADS
                    .lock()
                    .ok()
                    .and_then(|d| d.finished.get(before).cloned());
                if let Some((path, success)) = done {
                    if !success || !path.is_file() {
                        return Err(tr!("tải file không thành công", "the download failed"));
                    }
                    files.push(path);
                    break;
                }
                if Instant::now() >= end {
                    return Err(tr!(
                        "không có file nào được tải về sau {} giây",
                        "no file was downloaded after {} seconds",
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(POLL);
            }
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

/// Chạy script cho từng lượt biến; trả các file đã tải về (trong `dir`).
pub fn run(
    app: &AppHandle,
    script: &Script,
    rounds: &[Vars],
    dir: &Path,
    control: &Control,
) -> Result<Vec<PathBuf>, String> {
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
    if let Ok(mut downloads) = DOWNLOADS.lock() {
        downloads.dir = Some(dir.to_path_buf());
    }
    let window = ensure_window(app, None)?;
    let mut files = Vec::new();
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
            run_step(&window, step, vars, host.as_deref(), control, &mut files).map_err(
                |error| {
                    let context = vars.values().cloned().collect::<Vec<_>>().join(" · ");
                    tr!(
                        "{context} · Bước {} «{}»: {error}",
                        "{context} · Step {} «{}»: {error}",
                        index + 1,
                        step.label
                    )
                },
            )?;
        }
    }
    Ok(files)
}

/// Tìm thử phần tử và viền đỏ trong cửa sổ Windchill; trả số phần tử hiển thị khớp.
pub fn highlight(
    app: &AppHandle,
    url: &str,
    element: &str,
    control: &Control,
) -> Result<u64, String> {
    let locator = compile(element)?;
    let opened = app.get_webview_window(LABEL).is_none();
    let window = ensure_window(app, if opened { Some(url) } else { None })?;
    let _ = window.set_focus();
    if opened {
        wait_ready(&window, control)?;
    }
    let _ = wait_for(
        &window,
        &locator,
        Duration::from_secs(5),
        false,
        None,
        control,
    );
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
        ]
        .into_iter()
        .collect();
        assert_eq!(
            substitute("{sku}-{Today} {Document Number}", &vars),
            "SKU1-2026-11-20 {Document Number}"
        );
    }
}
