use crate::{
    error::{AppError, ErrorCode, Result},
    model::{UpdateInfo, UpdateInstaller, UpdateProgress},
    runtime::Runtime,
};
use futures_util::{stream, StreamExt};
use reqwest::{
    header::{CONTENT_RANGE, RANGE},
    redirect::Policy,
    Client, Response,
};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{cmp::Ordering, path::Path, sync::Mutex, time::Duration};
use tauri::Emitter;
use tempfile::TempPath;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

const RELEASE_API: &str = "https://api.github.com/repos/chuanK6/LL-Remote/releases/latest";
pub const RELEASE_PAGE: &str = "https://github.com/chuanK6/LL-Remote/releases/latest";
const DOWNLOAD: &str = "https://github.com/chuanK6/LL-Remote/releases/download";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const MAX_INSTALLER: u64 = 512 * 1024 * 1024;

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

fn setup_name(version: &str) -> String {
    format!("LLRemote-Setup-x64-{version}.exe")
}

impl GithubRelease {
    fn installer(&self, version: &str) -> Option<UpdateInstaller> {
        if self.tag_name != format!("v{version}") {
            return None;
        }
        let name = setup_name(version);
        let find = |filename: &str| {
            let mut matches = self.assets.iter().filter(|a| a.name == filename);
            let asset = matches.next()?;
            let url = format!("{DOWNLOAD}/v{version}/{filename}");
            (matches.next().is_none() && asset.browser_download_url == url).then_some(asset)
        };
        let setup = find(&name)?;
        let checksum = find(&format!("{name}.sha256.txt"))?;
        let digest = setup.digest.as_deref()?.strip_prefix("sha256:")?;
        if !(1..=MAX_INSTALLER).contains(&setup.size)
            || !(1..=1024).contains(&checksum.size)
            || digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        Some(UpdateInstaller {
            size: setup.size,
            sha256: digest.to_ascii_lowercase(),
        })
    }

    fn newer_than(self, current: &Version, installed: bool) -> Option<UpdateInfo> {
        if self.draft || self.prerelease {
            return None;
        }
        let tag = self.tag_name.strip_prefix('v').unwrap_or(&self.tag_name);
        let latest = Version::parse(tag).ok()?;
        if !latest.pre.is_empty()
            || !latest.build.is_empty()
            || latest.cmp_precedence(current) != Ordering::Greater
        {
            return None;
        }
        let version = latest.to_string();
        let installer = if installed {
            self.installer(&version)
        } else {
            None
        };
        Some(UpdateInfo {
            version,
            notes: self.body.unwrap_or_default(),
            published_at: self.published_at,
            installer,
        })
    }
}

#[cfg(windows)]
fn registered(exe: &Path) -> bool {
    use winreg::{
        enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WOW64_64KEY},
        RegKey,
    };
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LL远程",
        KEY_READ | KEY_WOW64_64KEY,
    ) else {
        return false;
    };
    let Ok(root) = key.get_value::<String, _>("InstallLocation") else {
        return false;
    };
    let root = Path::new(&root);
    root.is_absolute()
        && root.join("LLRemote.exe") == exe
        && key
            .get_value::<String, _>("LLProduct")
            .is_ok_and(|s| s == "cn.llremote.desktop")
        && key
            .get_value::<String, _>("DisplayVersion")
            .is_ok_and(|v| v == CURRENT)
        && root.join("install-files.json").is_file()
        && matches!(root.join("portable.flag").try_exists(), Ok(false))
}

#[cfg(not(windows))]
fn registered(_: &Path) -> bool {
    false
}

fn network(error: reqwest::Error) -> AppError {
    if error.is_timeout() {
        AppError::new(ErrorCode::Timeout, "访问 GitHub 超时，请稍后重试。")
    } else {
        AppError::new(
            ErrorCode::NetworkFailed,
            "无法从 GitHub 获取更新，请检查网络或前往发布页下载。",
        )
    }
}

fn invalid() -> AppError {
    AppError::new(
        ErrorCode::InvalidInput,
        "安装包与发布信息不符，已停止更新。请重新检查更新。",
    )
}

fn client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .redirect(Policy::custom(|attempt| {
            let target = attempt.url();
            if attempt.previous().len() < 5
                && target.scheme() == "https"
                && target.port_or_known_default() == Some(443)
                && matches!(
                    target.host_str(),
                    Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
                )
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(30 * 60))
        .user_agent(concat!("LLRemote/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(network)
}

async fn small_body(mut response: Response, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        if data.len() + chunk.len() > limit {
            return Err(invalid());
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

async fn latest_release(client: &Client) -> Result<GithubRelease> {
    let response = client
        .get(RELEASE_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(network)?
        .error_for_status()
        .map_err(network)?;
    if response.url().as_str() != RELEASE_API || response.status() != 200 {
        return Err(invalid());
    }
    serde_json::from_slice(&small_body(response, 1024 * 1024).await?).map_err(|_| {
        AppError::new(
            ErrorCode::NetworkFailed,
            "无法读取 GitHub 发布信息，请稍后重试。",
        )
    })
}

pub async fn check_for_update(runtime: &Runtime) -> Result<Option<UpdateInfo>> {
    let current = Version::parse(CURRENT).map_err(|_| invalid())?;
    let installed = !runtime.portable && registered(&runtime.executable);
    Ok(latest_release(&client()?)
        .await?
        .newer_than(&current, installed))
}

const PART: u64 = 1024 * 1024;

async fn fetch_part(client: &Client, url: &str, start: u64, total: u64) -> Result<Response> {
    let end = (start + PART).min(total) - 1;
    let response = client
        .get(url)
        .header(RANGE, format!("bytes={start}-{end}"))
        .send()
        .await
        .map_err(network)?
        .error_for_status()
        .map_err(network)?;
    validate_range(&response, start, end, total)?;
    Ok(response)
}

fn validate_range(response: &Response, start: u64, end: u64, total: u64) -> Result<()> {
    if start == 0 && response.status() == 200 {
        return Ok(());
    }
    let range = format!("bytes {start}-{end}/{total}");
    if response.status() != 206
        || response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|s| s.to_str().ok())
            != Some(&range)
        || response
            .content_length()
            .is_some_and(|n| n != end - start + 1)
    {
        return Err(invalid());
    }
    Ok(())
}

async fn save_installer(
    client: &Client,
    mut response: Response,
    expected: &UpdateInstaller,
    progress: &impl Fn(&'static str, u64, u64),
) -> Result<TempPath> {
    let total = expected.size;
    let first = if response.status() == 206 {
        PART.min(total)
    } else {
        total
    };
    if response.content_length().is_some_and(|size| size != first) {
        return Err(invalid());
    }
    let (file, path) = tempfile::Builder::new()
        .prefix("LLRemote-Update-")
        .suffix(".exe")
        .tempfile()?
        .into_parts();
    let mut output = tokio::fs::File::from_std(file);
    let mut hash = Sha256::new();
    let mut received = 0;
    let mut reported = 0;
    while let Some(data) = response.chunk().await.map_err(network)? {
        received += data.len() as u64;
        if received > first {
            return Err(invalid());
        }
        hash.update(&data);
        output.write_all(&data).await?;
        if received == total || received - reported >= 256 * 1024 {
            reported = received;
            progress("downloading", received, total);
        }
    }
    if received != first {
        return Err(invalid());
    }
    // Keep memory bounded, and write and hash in order even if ranges finish out of order.
    let url = response.url().as_str();
    let parts = stream::iter((first..total).step_by(PART as usize))
        .map(|start| async move {
            let size = PART.min(total - start) as usize;
            for attempt in 0..=2 {
                let result = async {
                    let response = fetch_part(client, url, start, total).await?;
                    small_body(response, size).await
                }
                .await;
                match result {
                    Ok(bytes) if bytes.len() == size => return Ok(bytes),
                    Ok(_) => return Err(invalid()),
                    Err(error) if !error.retryable || attempt == 2 => return Err(error),
                    Err(_) => tokio::time::sleep(Duration::from_secs(attempt + 1)).await,
                }
            }
            Err(invalid())
        })
        .buffered(4);
    tokio::pin!(parts);
    while let Some(part) = parts.next().await {
        let bytes = part?;
        hash.update(&bytes);
        output.write_all(&bytes).await?;
        received += bytes.len() as u64;
        progress("downloading", received, total);
    }
    output.flush().await?;
    if received != total || format!("{:x}", hash.finalize()) != expected.sha256 {
        return Err(invalid());
    }
    Ok(path)
}

async fn download(
    version: &str,
    installer: &UpdateInstaller,
    progress: &impl Fn(&'static str, u64, u64),
) -> Result<TempPath> {
    let name = setup_name(version);
    let url = format!("{DOWNLOAD}/v{version}/{name}");
    let client = client()?;
    let checksum = client
        .get(format!("{url}.sha256.txt"))
        .send()
        .await
        .map_err(network)?
        .error_for_status()
        .map_err(network)?;
    if checksum.status() != 200 {
        return Err(invalid());
    }
    let data = small_body(checksum, 1024).await?;
    if std::str::from_utf8(&data)
        .map_err(|_| invalid())?
        .trim_end()
        != format!("{}  {name}", installer.sha256)
    {
        return Err(invalid());
    }
    let first = fetch_part(&client, &url, 0, installer.size).await?;
    save_installer(&client, first, installer, progress).await
}

#[derive(Default)]
pub struct Updater {
    running: Mutex<UpdateState>,
}

#[derive(Default)]
enum UpdateState {
    #[default]
    Idle,
    Downloading(CancellationToken),
    Installing,
}

struct DownloadGuard<'a>(&'a Updater);
impl Drop for DownloadGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.0.running.lock() {
            *slot = UpdateState::Idle;
        }
    }
}

fn busy() -> AppError {
    AppError::new(ErrorCode::Busy, "正在执行其他操作，请稍后重试。")
}
fn canceled() -> AppError {
    AppError::new(ErrorCode::Canceled, "已取消下载。")
}

impl Updater {
    fn begin(&self) -> Result<(DownloadGuard<'_>, CancellationToken)> {
        let mut slot = self.running.lock().map_err(|_| busy())?;
        if !matches!(*slot, UpdateState::Idle) {
            return Err(busy());
        }
        let token = CancellationToken::new();
        *slot = UpdateState::Downloading(token.clone());
        Ok((DownloadGuard(self), token))
    }

    pub fn cancel(&self) -> Result<bool> {
        let slot = self.running.lock().map_err(|_| busy())?;
        if let UpdateState::Downloading(token) = &*slot {
            token.cancel();
            return Ok(true);
        }
        Ok(false)
    }

    pub async fn install(&self, runtime: &Runtime, version: String, sha256: String) -> Result<()> {
        if runtime.portable || !registered(&runtime.executable) {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                "仅支持在当前用户已登记的安装版中在线更新。",
            ));
        }
        let (_guard, cancel) = self.begin()?;
        let progress = |phase, received, total| {
            let _ = runtime.app.emit_to(
                "main",
                "ll:update-progress",
                UpdateProgress {
                    phase,
                    received,
                    total,
                },
            );
        };
        let path = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(canceled()),
            result = async {
                runtime.ensure_update_idle().await?;
                // Re-read the fixed endpoint. Never use a download URL or path from the webview.
                let info = check_for_update(runtime).await?.ok_or_else(invalid)?;
                let installer = info.installer.ok_or_else(invalid)?;
                if info.version != version || installer.sha256 != sha256 { return Err(invalid()); }
                tokio::time::timeout(Duration::from_secs(30 * 60), download(&info.version, &installer, &progress))
                    .await.map_err(|_| AppError::new(ErrorCode::Timeout, "下载安装包超时，请重试或前往发布页手动下载。"))?
            } => result?,
        };
        progress("verifying", 0, 0);
        let mut helper = handoff(&path, &runtime.executable, &version, &sha256).await?;
        {
            // Exclude a new outgoing connection or account/service change at the handoff.
            let _permit = runtime.gate.try_acquire().map_err(|_| busy())?;
            let _admin =
                tokio::time::timeout(Duration::from_secs(5), runtime.administrative_lock.lock())
                    .await
                    .map_err(|_| busy())?;
            runtime.ensure_update_idle().await?;
            if !registered(&runtime.executable) {
                return Err(invalid());
            }
            {
                let mut slot = self.running.lock().map_err(|_| busy())?;
                if cancel.is_cancelled() {
                    return Err(canceled());
                }
                *slot = UpdateState::Installing;
            }
            let mut input = helper.stdin.take().ok_or_else(handoff_error)?;
            if runtime
                .exiting
                .swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                return Err(busy());
            }
            if input.write_all(b"INSTALL\n").await.is_err() {
                runtime
                    .exiting
                    .store(false, std::sync::atomic::Ordering::SeqCst);
                return Err(handoff_error());
            }
            progress("installing", 0, 0);
        }
        runtime.finish_quit(false).await;
        Ok(())
    }
}

fn handoff_error() -> AppError {
    AppError::new(
        ErrorCode::SystemFailed,
        "无法准备升级，请确认安装文件完整且 Windows PowerShell 可用，或前往发布页手动下载。",
    )
}

#[cfg(windows)]
async fn handoff(
    path: &Path,
    exe: &Path,
    version: &str,
    sha256: &str,
) -> Result<tokio::process::Child> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::{path::PathBuf, process::Stdio};
    use tokio::io::{AsyncBufReadExt, BufReader};
    let system =
        PathBuf::from(std::env::var_os("SystemRoot").ok_or_else(handoff_error)?).join("System32");
    let script = include_str!("../../scripts/installer/Update.ps1");
    let encoded = STANDARD.encode(
        script
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    let mut child =
        tokio::process::Command::new(system.join("WindowsPowerShell/v1.0/powershell.exe"))
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-EncodedCommand",
                &encoded,
            ])
            .current_dir(&system)
            .creation_flags(0x08000000)
            .env("LL_UPDATE_PARENT", std::process::id().to_string())
            .env("LL_UPDATE_EXE", exe)
            .env("LL_UPDATE_FROM", CURRENT)
            .env("LL_UPDATE_TO", version)
            .env("LL_UPDATE_SETUP", path)
            .env("LL_UPDATE_SHA256", sha256)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| handoff_error())?;
    let mut output = BufReader::new(child.stdout.take().ok_or_else(handoff_error)?);
    let mut line = String::new();
    let ready = tokio::time::timeout(Duration::from_secs(20), output.read_line(&mut line)).await;
    if !matches!(ready, Ok(Ok(_))) || line.trim() != "READY" {
        return Err(handoff_error());
    }
    Ok(child)
}

#[cfg(not(windows))]
async fn handoff(_: &Path, _: &Path, _: &str, _: &str) -> Result<tokio::process::Child> {
    Err(handoff_error())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> GithubRelease {
        let name = setup_name("0.1.10");
        let url = format!("{DOWNLOAD}/v0.1.10/{name}");
        serde_json::from_value(serde_json::json!({
            "tag_name": "v0.1.10", "draft": false, "prerelease": false, "body": "升级说明",
            "assets": [
                { "name": name, "size": 108, "digest": format!("sha256:{}", "b".repeat(64)), "browser_download_url": url },
                { "name": format!("{name}.sha256.txt"), "size": 96, "browser_download_url": format!("{url}.sha256.txt") }
            ]
        })).unwrap()
    }

    #[test]
    fn suggests_only_a_newer_stable_release() {
        let current = Version::parse("0.1.9").unwrap();
        let info = release().newer_than(&current, true).unwrap();
        assert_eq!(info.version, "0.1.10");
        assert_eq!(info.notes, "升级说明");
        assert_eq!(info.installer.unwrap().size, 108);
        assert!(release()
            .newer_than(&current, false)
            .unwrap()
            .installer
            .is_none());
        for modify in [
            |r: &mut GithubRelease| r.draft = true,
            |r: &mut GithubRelease| r.prerelease = true,
        ] {
            let mut r = release();
            modify(&mut r);
            assert!(r.newer_than(&current, true).is_none());
        }
        for tag in [
            "v0.1.8",
            "v0.1.9",
            "v0.1.9+build.2",
            "v0.2.0-rc.1",
            "v0.2.0+build",
            "latest",
        ] {
            let mut r = release();
            r.tag_name = tag.into();
            assert!(r.newer_than(&current, true).is_none(), "{tag}");
        }
    }

    #[test]
    fn incomplete_or_wrong_assets_only_allow_manual_updates() {
        for modify in [
            |r: &mut GithubRelease| {
                r.assets.pop();
            },
            |r: &mut GithubRelease| r.assets[0].name = "other.exe".into(),
            |r: &mut GithubRelease| r.assets[0].digest = None,
            |r: &mut GithubRelease| r.assets[0].digest = Some("sha256:incorrect".into()),
            |r: &mut GithubRelease| r.assets[0].size = MAX_INSTALLER + 1,
            |r: &mut GithubRelease| r.assets[1].browser_download_url = "https://example.org".into(),
            |r: &mut GithubRelease| r.assets.push(release().assets.remove(0)),
        ] {
            let mut r = release();
            modify(&mut r);
            assert!(r.installer("0.1.10").is_none());
        }
    }

    #[test]
    fn serializes_downloads_and_does_not_reuse_a_canceled_token() {
        let updater = Updater::default();
        assert!(!updater.cancel().unwrap());
        let (guard, cancel) = updater.begin().unwrap();
        assert!(updater.begin().is_err());
        assert!(updater.cancel().unwrap());
        assert!(cancel.is_cancelled());
        drop(guard);
        assert!(!updater.begin().unwrap().1.is_cancelled());
    }

    #[tokio::test]
    async fn validates_downloaded_bytes_and_removes_temporary_file() {
        let expected = UpdateInstaller {
            size: 3,
            sha256: format!("{:x}", Sha256::digest(b"abc")),
        };
        for data in ["ab", "abcd", "def", "abc"] {
            let response = reqwest::Response::from(tauri::http::Response::new(data));
            let result =
                save_installer(&client().unwrap(), response, &expected, &|_, _, _| {}).await;
            if data == "abc" {
                let path = result.unwrap();
                let name = path.to_owned();
                assert_eq!(std::fs::read(&path).unwrap(), b"abc");
                drop(path);
                assert!(!name.exists());
            } else {
                assert!(result.is_err());
            }
        }
    }

    #[test]
    fn rejects_wrong_range_or_full_body_in_the_middle() {
        let response = reqwest::Response::from(
            tauri::http::Response::builder()
                .status(206)
                .header(CONTENT_RANGE, "bytes 3-5/6")
                .body("abc")
                .unwrap(),
        );
        assert!(validate_range(&response, 3, 5, 6).is_ok());
        assert!(validate_range(&response, 0, 2, 6).is_err());
        assert!(validate_range(&response, 3, 5, 7).is_err());
        let full = reqwest::Response::from(tauri::http::Response::new("abcdef"));
        assert!(validate_range(&full, 0, 2, 6).is_ok());
        assert!(validate_range(&full, 3, 5, 6).is_err());
    }

    #[tokio::test]
    #[ignore = "Downloads and verifies the latest public Windows installer without executing it"]
    async fn github_installer_readback() {
        let info = latest_release(&client().unwrap())
            .await
            .unwrap()
            .newer_than(&Version::new(0, 0, 0), true)
            .unwrap();
        let installer = info.installer.unwrap();
        let path = download(&info.version, &installer, &|_, _, _| {})
            .await
            .unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), installer.size);
        println!("Verified {} ({} bytes)", info.version, installer.size);
    }
}
