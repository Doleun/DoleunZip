use std::cmp::Ordering;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::theme;

const DEFAULT_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/Doleun/DoleunZip/main/latest.json";
const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
const MAX_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone)]
struct Version(Vec<u64>);

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_start_matches('v');
        if text.is_empty() {
            return None;
        }
        let mut parts = Vec::new();
        for part in text.split('.') {
            if part.is_empty() {
                return None;
            }
            parts.push(part.parse::<u64>().ok()?);
        }
        Some(Self(parts))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let len = self.0.len().max(other.0.len());
        for index in 0..len {
            let left = self.0.get(index).copied().unwrap_or(0);
            let right = other.0.get(index).copied().unwrap_or(0);
            match left.cmp(&right) {
                Ordering::Equal => {}
                other => return other,
            }
        }
        Ordering::Equal
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

fn test_endpoint() -> bool {
    std::env::var_os("DOLEUNZIP_UPDATE_URL").is_some()
}

fn manifest_urls() -> Vec<String> {
    if let Ok(value) = std::env::var("DOLEUNZIP_UPDATE_URL") {
        if !value.trim().is_empty() {
            return vec![value];
        }
    }
    vec![
        DEFAULT_MANIFEST_URL.to_string(),
        "https://cdn.jsdelivr.net/gh/Doleun/DoleunZip@main/latest.json".to_string(),
    ]
}

fn agent() -> Result<ureq::Agent, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(6)))
        .https_only(!test_endpoint())
        .user_agent(concat!("DoleunZip/", env!("CARGO_PKG_VERSION")))
        .build();
    Ok(config.into())
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn update_due(last_check: u64) -> bool {
    now_secs().saturating_sub(last_check) >= CHECK_INTERVAL_SECS
}

pub fn auto_check_available() -> bool {
    !cfg!(debug_assertions) || test_endpoint()
}

fn url_allowed(url: &str) -> bool {
    if test_endpoint() {
        url.starts_with("http://") || url.starts_with("https://")
    } else {
        url.starts_with("https://github.com/Doleun/DoleunZip/releases/download/")
    }
}

fn fetch_manifest() -> Result<Manifest, String> {
    let urls = manifest_urls();
    let mut last_error = String::new();
    for round in 0..2 {
        for url in &urls {
            match fetch_manifest_once(url) {
                Ok(manifest) => return Ok(manifest),
                Err(error) => last_error = error,
            }
        }
        if round == 0 {
            thread::sleep(Duration::from_millis(400));
        }
    }
    Err(last_error)
}

fn fetch_manifest_once(url: &str) -> Result<Manifest, String> {
    if !url.starts_with("https://") && !test_endpoint() {
        return Err("업데이트 주소가 올바르지 않습니다.".to_string());
    }

    let agent = agent()?;
    let mut response = agent
        .get(url)
        .call()
        .map_err(|error| format!("업데이트 확인에 실패했습니다: {error}"))?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| format!("업데이트 정보를 읽지 못했습니다: {error}"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let manifest: Manifest = serde_json::from_str(text)
        .map_err(|error| format!("업데이트 정보가 올바르지 않습니다: {error}"))?;

    if Version::parse(&manifest.version).is_none() {
        return Err("업데이트 버전이 올바르지 않습니다.".to_string());
    }
    if !url_allowed(&manifest.url) {
        return Err("업데이트 파일 주소가 올바르지 않습니다.".to_string());
    }
    if manifest.sha256.len() != 64 || !manifest.sha256.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err("업데이트 해시가 올바르지 않습니다.".to_string());
    }
    Ok(manifest)
}

pub fn check_now() -> Result<Option<Manifest>, String> {
    let manifest = fetch_manifest()?;
    let latest = Version::parse(&manifest.version)
        .ok_or_else(|| "업데이트 버전이 올바르지 않습니다.".to_string())?;
    let current = Version::parse(env!("CARGO_PKG_VERSION"))
        .ok_or_else(|| "현재 버전이 올바르지 않습니다.".to_string())?;
    Ok((latest > current).then_some(manifest))
}

pub enum CheckMessage {
    Done(Result<Option<Manifest>, String>),
}

pub fn spawn_check(ctx: egui::Context, viewport: egui::ViewportId) -> Receiver<CheckMessage> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check_now))
            .unwrap_or_else(|payload| {
                Err(format!(
                    "업데이트 확인 중 문제가 발생했습니다: {}",
                    panic_text(&payload)
                ))
            });
        let _ = tx.send(CheckMessage::Done(result));
        ctx.request_repaint_of(viewport);
    });
    rx
}

fn panic_text(payload: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "알 수 없는 오류".to_string()
    }
}

pub enum DownloadMessage {
    Progress(u8),
    Done(Result<PathBuf, String>),
}

pub fn spawn_download(
    ctx: egui::Context,
    viewport: egui::ViewportId,
    manifest: Manifest,
) -> Receiver<DownloadMessage> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = download_manifest(&manifest, &tx);
        let _ = tx.send(DownloadMessage::Done(result));
        ctx.request_repaint_of(viewport);
    });
    rx
}

fn download_manifest(manifest: &Manifest, tx: &Sender<DownloadMessage>) -> Result<PathBuf, String> {
    let agent = agent()?;
    let mut response = agent
        .get(&manifest.url)
        .call()
        .map_err(|error| format!("업데이트 파일을 내려받지 못했습니다: {error}"))?;
    let total = response.body().content_length();
    let mut reader = response.body_mut().as_reader();

    let version: String = manifest
        .version
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
        .collect();
    let path = std::env::temp_dir().join(format!("DoleunZip-{version}-setup.exe"));

    let result = (|| {
        let mut file = fs::File::create(&path)
            .map_err(|error| format!("업데이트 파일을 만들지 못했습니다: {error}"))?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        let mut received = 0u64;
        let mut last_percent = 101u8;

        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|error| format!("업데이트 파일을 읽지 못했습니다: {error}"))?;
            if read == 0 {
                break;
            }
            received = received.saturating_add(read as u64);
            if received > MAX_DOWNLOAD_BYTES {
                return Err("업데이트 파일이 너무 큽니다.".to_string());
            }
            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read])
                .map_err(|error| format!("업데이트 파일을 쓰지 못했습니다: {error}"))?;

            if let Some(total) = total.filter(|total| *total > 0) {
                let percent = ((received.saturating_mul(100)) / total).min(99) as u8;
                if percent != last_percent {
                    last_percent = percent;
                    let _ = tx.send(DownloadMessage::Progress(percent));
                }
            }
        }

        file.flush()
            .map_err(|error| format!("업데이트 파일을 마무리하지 못했습니다: {error}"))?;
        drop(file);

        let digest = hasher.finalize();
        let hash = hex(&digest);
        if !hash.eq_ignore_ascii_case(manifest.sha256.trim()) {
            return Err("업데이트 파일 검증에 실패했습니다.".to_string());
        }
        let _ = tx.send(DownloadMessage::Progress(100));
        Ok(path.clone())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&path);
    }
    result
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
    }
    text
}

pub fn launch_installer(path: &Path) -> Result<(), String> {
    if !path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
    {
        return Err("업데이트 파일이 실행 파일이 아닙니다.".to_string());
    }
    std::process::Command::new(path)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("업데이트 설치 파일을 실행하지 못했습니다: {error}"))
}

#[derive(Default)]
pub struct UpdateController {
    check_rx: Option<Receiver<CheckMessage>>,
    download_rx: Option<Receiver<DownloadMessage>>,
    available: Option<Manifest>,
    dismissed: Option<String>,
    progress: Option<u8>,
    error: Option<String>,
    status: Option<String>,
    manual: bool,
    ready: Option<PathBuf>,
    retries_left: u8,
    retry_pending: bool,
}

impl UpdateController {
    pub fn is_checking(&self) -> bool {
        self.check_rx.is_some()
    }

    pub fn is_downloading(&self) -> bool {
        self.download_rx.is_some()
    }

    #[cfg(debug_assertions)]
    pub fn has_update(&self) -> bool {
        self.available.is_some()
    }

    #[cfg(debug_assertions)]
    pub fn start_download_now(&mut self, ctx: &egui::Context) {
        self.start_download(ctx, egui::ViewportId::ROOT);
    }

    pub fn start_check(&mut self, ctx: &egui::Context, viewport: egui::ViewportId, manual: bool) {
        if self.is_checking() || self.is_downloading() {
            return;
        }
        self.retries_left = 1;
        self.retry_pending = false;
        self.begin_check(ctx, viewport, manual);
    }

    pub fn take_retry(&mut self) -> bool {
        let retry = self.retry_pending;
        self.retry_pending = false;
        retry
    }

    pub fn retry_check(&mut self, ctx: &egui::Context) {
        if self.is_checking() || self.is_downloading() {
            return;
        }
        self.begin_check(ctx, egui::ViewportId::ROOT, self.manual);
    }

    fn begin_check(&mut self, ctx: &egui::Context, viewport: egui::ViewportId, manual: bool) {
        self.manual = manual;
        self.error = None;
        self.status = None;
        self.progress = None;
        self.ready = None;
        if manual {
            self.available = None;
            self.dismissed = None;
        }
        self.check_rx = Some(spawn_check(ctx.clone(), viewport));
        ctx.request_repaint_of(viewport);
    }

    fn start_download(&mut self, ctx: &egui::Context, viewport: egui::ViewportId) {
        if self.is_downloading() {
            return;
        }
        let Some(manifest) = self.available.clone() else {
            return;
        };
        self.error = None;
        self.progress = Some(0);
        self.download_rx = Some(spawn_download(ctx.clone(), viewport, manifest));
        ctx.request_repaint_of(viewport);
    }

    pub fn poll(&mut self) {
        let mut check_messages = Vec::new();
        if let Some(rx) = &self.check_rx {
            let mut received = false;
            loop {
                match rx.try_recv() {
                    Ok(message) => {
                        received = true;
                        check_messages.push(message);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if !received {
                            if self.retries_left > 0 {
                                self.retries_left -= 1;
                                self.retry_pending = true;
                            } else {
                                check_messages.push(CheckMessage::Done(Err(
                                    "업데이트 확인에 실패했습니다. 다시 시도해 주세요.".to_string(),
                                )));
                            }
                        }
                        break;
                    }
                }
            }
        }
        if self.retry_pending {
            self.check_rx = None;
        }
        for CheckMessage::Done(result) in check_messages {
            self.check_rx = None;
            match result {
                Ok(Some(manifest)) => {
                    self.status = None;
                    self.error = None;
                    self.available = Some(manifest);
                    self.dismissed = None;
                }
                Ok(None) => {
                    self.error = None;
                    if self.manual {
                        self.status = Some("최신 버전입니다.".to_string());
                    }
                }
                Err(error) => {
                    if self.manual {
                        self.error = Some(error);
                    }
                }
            }
        }

        let mut download_messages = Vec::new();
        if let Some(rx) = &self.download_rx {
            let mut received = false;
            loop {
                match rx.try_recv() {
                    Ok(message) => {
                        received = true;
                        download_messages.push(message);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if !received {
                            download_messages.push(DownloadMessage::Done(Err(
                                "업데이트 다운로드가 중단되었습니다.".to_string(),
                            )));
                        }
                        break;
                    }
                }
            }
        }
        for message in download_messages {
            match message {
                DownloadMessage::Progress(progress) => {
                    self.progress = Some(progress);
                }
                DownloadMessage::Done(result) => {
                    self.download_rx = None;
                    match result {
                        Ok(path) => {
                            self.progress = Some(100);
                            self.ready = Some(path);
                        }
                        Err(error) => {
                            self.progress = None;
                            self.error = Some(error);
                        }
                    }
                }
            }
        }
    }

    pub fn take_ready(&mut self) -> Option<PathBuf> {
        self.ready.take()
    }

    pub fn set_error(&mut self, error: String) {
        self.error = Some(error);
    }

    pub fn settings_status(&self) -> Option<String> {
        if self.is_checking() {
            return Some("확인 중...".to_string());
        }
        if self.is_downloading() {
            return Some("업데이트 다운로드 중...".to_string());
        }
        if self.error.is_some() {
            return None;
        }
        if let Some(manifest) = &self.available {
            return Some(format!("새 버전 {}이 있습니다.", manifest.version));
        }
        self.status.clone()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn window(&mut self, ctx: &egui::Context) {
        let Some(manifest) = self.available.clone() else {
            return;
        };
        if self.dismissed.as_deref() == Some(manifest.version.as_str()) && !self.is_downloading() {
            return;
        }

        let mut open = true;
        let mut later = false;
        let mut start = false;

        egui::Window::new("업데이트")
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(theme::strong(
                    format!("새 버전 {}이 있습니다", manifest.version),
                    18.0,
                ));
                ui.label(
                    egui::RichText::new(format!("현재 버전 {}", env!("CARGO_PKG_VERSION")))
                        .font(theme::regular(13.0))
                        .color(theme::text_muted()),
                );

                if !manifest.notes.trim().is_empty() {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(manifest.notes.trim()).font(theme::regular(13.0)));
                }

                ui.add_space(10.0);
                if self.is_downloading() {
                    let progress = f32::from(self.progress.unwrap_or(0)) / 100.0;
                    ui.add(egui::ProgressBar::new(progress).show_percentage());
                    ui.label(
                        egui::RichText::new("다운로드 중...")
                            .font(theme::regular(13.0))
                            .color(theme::text_muted()),
                    );
                } else if let Some(error) = &self.error {
                    ui.colored_label(theme::DANGER, error);
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("나중에").clicked() {
                        later = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !self.is_downloading(),
                                egui::Button::new("지금 업데이트")
                                    .min_size(egui::vec2(120.0, 40.0)),
                            )
                            .clicked()
                        {
                            start = true;
                        }
                    });
                });
            });

        if !open || later {
            self.dismissed = Some(manifest.version.clone());
        }
        if start {
            self.start_download(ctx, egui::ViewportId::ROOT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(Version::parse("0.2.0").unwrap() > Version::parse("0.1.9").unwrap());
        assert_eq!(
            Version::parse("0.2").unwrap(),
            Version::parse("0.2.0").unwrap()
        );
        assert!(Version::parse("v1.0.0").unwrap() > Version::parse("0.9.9").unwrap());
        assert!(Version::parse("0.2.0-beta").is_none());
    }

    #[test]
    fn parses_manifest() {
        let manifest: Manifest = serde_json::from_str(
            r#"{"version":"0.2.0","url":"https://github.com/Doleun/DoleunZip/releases/download/v0.2.0/DoleunZip-0.2.0-setup.exe","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","notes":"test"}"#,
        )
        .unwrap();
        assert_eq!(manifest.version, "0.2.0");
        assert_eq!(manifest.notes, "test");
    }

    #[test]
    fn formats_sha256_hex() {
        assert_eq!(hex(&[0x00, 0x0f, 0xff]), "000fff");
    }
}
