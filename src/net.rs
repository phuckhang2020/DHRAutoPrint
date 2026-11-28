//! Tải dữ liệu HTTP(S) qua PowerShell `Invoke-WebRequest`: dùng proxy và thông tin đăng
//! nhập mặc định của Windows (mạng công ty) mà không cần thêm thư viện HTTP.

use crate::tr;
use std::path::Path;

/// Tải `url` vào file `path`. URL và đường dẫn truyền qua biến môi trường, không ghép
/// vào lệnh PowerShell.
#[cfg(windows)]
pub fn download(url: &str, path: &Path, timeout_secs: u32) -> Result<(), String> {
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'; \
        [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); \
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
        [Net.WebRequest]::DefaultWebProxy.Credentials = [Net.CredentialCache]::DefaultCredentials; \
        Invoke-WebRequest -Uri $env:DHR_NET_URL -OutFile $env:DHR_NET_FILE -UseBasicParsing -UseDefaultCredentials \
        -TimeoutSec ([int]$env:DHR_NET_TIMEOUT) -Headers @{ 'User-Agent' = 'DHRAutoPrint' }";
    let output = crate::excel::powershell()?
        .env("DHR_NET_URL", url)
        .env("DHR_NET_FILE", path)
        .env("DHR_NET_TIMEOUT", timeout_secs.to_string())
        .args(["-Command", SCRIPT])
        .output()
        .map_err(|e| {
            tr!(
                "Không chạy được PowerShell: {e}",
                "Could not run PowerShell: {e}"
            )
        })?;
    if !output.status.success() || !path.is_file() {
        return Err(tr!(
            "Không kết nối được (kiểm tra Internet): {}",
            "Could not connect (check the Internet connection): {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

/// Nội dung văn bản (UTF-8) của `url`.
#[cfg(windows)]
pub fn get_text(url: &str, timeout_secs: u32) -> Result<String, String> {
    let dir = tempfile::tempdir().map_err(|e| {
        tr!(
            "Không tạo được thư mục tạm: {e}",
            "Could not create a temporary folder: {e}"
        )
    })?;
    let path = dir.path().join("response");
    download(url, &path, timeout_secs)?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
