//! Background auto-updater backed by GitHub Releases (`furbyhaxx/openterm`).
//!
//! Mirrors OpenAudible's exact strategy:
//! - Release builds check `furbyhaxx/openterm` GitHub Releases; debug builds only allow loopback.
//! - Android stages the exact-ABI (`arm64-v8a`/`x86_64`) or `universal` APK into the cache dir
//!   and launches Android's package installer only when the user taps **Update**.
//! - Desktop atomically swaps the running binary on close (auto mode) or on demand.

pub mod endpoint;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const DEFAULT_GITHUB_REPO: &str = "furbyhaxx/openterm";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const INITIAL_CHECK_DELAY_SECS: f64 = 12.0;
pub const CHECK_INTERVAL_SECS: f64 = 6.0 * 60.0 * 60.0;
const STAGED_RECORD: &str = "staged.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub html_url: String,
    pub asset_name: String,
    pub download_url: String,
    pub asset_size: u64,
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseCheck {
    UpToDate,
    Available(ReleaseInfo),
    NoCompatibleBuild { version: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Downloading { version: String },
    Ready { version: String },
    NoCompatibleBuild { version: String },
    /// The new program file is in place; it runs after a restart.
    Installed { version: String },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedUpdate {
    pub release: ReleaseInfo,
    pub path: String,
    pub permission_needed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct UpdaterState {
    pub enabled: bool,
    pub status: UpdateStatus,
    pub staged: Option<StagedUpdate>,
    pub skipped_version: Option<String>,
    pub next_check_at: Option<f64>,
    /// Bytes downloaded so far and the size of the file, while a download runs.
    pub progress: Option<(u64, u64)>,
}

impl UpdaterState {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        )
    }

    pub fn ready_release(&self) -> Option<(&ReleaseInfo, &str)> {
        let s = self.staged.as_ref()?;
        if self.skipped_version.as_deref() == Some(s.release.version.as_str()) {
            return None;
        }
        Some((&s.release, &s.path))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallMode {
    ExplicitOnly,
    OnClose,
    Manual,
}

impl InstallMode {
    pub const fn current(auto_enabled: bool) -> Self {
        if cfg!(target_os = "android") {
            Self::ExplicitOnly
        } else if auto_enabled {
            Self::OnClose
        } else {
            Self::Manual
        }
    }
}

pub const fn close_install_supported() -> bool {
    cfg!(not(target_os = "android"))
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    digest: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct StagedRecord {
    release: ReleaseInfo,
    path: String,
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    matches!(
        (parse_semver(candidate), parse_semver(current)),
        (Some(c), Some(cur)) if c > cur
    )
}

fn expected_android_suffix(arch: &str) -> Option<&'static str> {
    match arch {
        "aarch64" => Some("arm64-v8a.apk"),
        "x86_64" => Some("x86_64.apk"),
        _ => None,
    }
}

fn expected_asset_patterns(os: &str, arch: &str) -> &'static [&'static str] {
    match (os, arch) {
        ("linux", "x86_64") => &["linux-x86_64", "x86_64-unknown-linux-gnu"],
        ("linux", "aarch64") => &["linux-aarch64", "aarch64-unknown-linux-gnu"],
        ("macos", "aarch64") => &["macos-aarch64", "darwin-aarch64"],
        ("macos", "x86_64") => &["macos-x86_64", "darwin-x86_64"],
        ("windows", "x86_64") => &["windows-x86_64.exe"],
        _ => &[],
    }
}

fn is_metadata_asset(lower: &str) -> bool {
    lower.ends_with(".sha256") || lower.ends_with(".sig") || lower.ends_with(".asc")
}

fn asset_matches_platform(name: &str, os: &str) -> bool {
    let apk = name.to_ascii_lowercase().ends_with(".apk");
    apk == (os == "android")
}

fn select_asset<'a>(assets: &'a [GhAsset], os: &str, arch: &str) -> Option<&'a GhAsset> {
    let candidates = || {
        assets.iter().filter(|a| {
            !is_metadata_asset(&a.name.to_ascii_lowercase()) && asset_matches_platform(&a.name, os)
        })
    };
    if os == "android" {
        if let Some(suffix) = expected_android_suffix(arch)
            && let Some(asset) = candidates().find(|a| a.name.to_ascii_lowercase().ends_with(suffix))
            {
                return Some(asset);
            }
        return candidates().find(|a| a.name.to_ascii_lowercase().contains("universal"));
    }
    for pat in expected_asset_patterns(os, arch) {
        if let Some(asset) = candidates().find(|a| a.name.to_ascii_lowercase().contains(pat)) {
            return Some(asset);
        }
    }
    None
}

fn extract_sha256(digest: Option<&str>, body: &str, asset_name: &str) -> Option<String> {
    if let Some(d) = digest {
        let hex = d.strip_prefix("sha256:").unwrap_or(d).trim();
        if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hex.to_ascii_lowercase());
        }
    }
    for line in body.lines() {
        if !line.contains(asset_name) {
            continue;
        }
        for token in line.split_whitespace() {
            let clean = token.trim_matches(|c: char| !c.is_ascii_hexdigit());
            if clean.len() == 64 && clean.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Some(clean.to_ascii_lowercase());
            }
        }
    }
    None
}

pub fn parse_release_json(
    json: &str,
    current_version: &str,
    os: &str,
    arch: &str,
) -> Result<ReleaseCheck, String> {
    let rel: GhRelease =
        serde_json::from_str(json).map_err(|e| format!("invalid GitHub release payload: {e}"))?;
    if rel.draft || rel.prerelease {
        return Ok(ReleaseCheck::UpToDate);
    }
    let version = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_owned();
    if !is_newer_version(&version, current_version) {
        return Ok(ReleaseCheck::UpToDate);
    }
    let Some(asset) = select_asset(&rel.assets, os, arch) else {
        return Ok(ReleaseCheck::NoCompatibleBuild { version });
    };
    let notes = rel.body.unwrap_or_default();
    let sha256 = extract_sha256(asset.digest.as_deref(), &notes, &asset.name);
    Ok(ReleaseCheck::Available(ReleaseInfo {
        version,
        tag: rel.tag_name,
        notes,
        html_url: rel.html_url,
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
        sha256,
    }))
}

pub fn check_latest_release(current_version: &str) -> Result<ReleaseCheck, String> {
    let ep = endpoint::resolve()?;
    let mut resp = ureq::get(&ep.url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", &format!("OpenTerm/{current_version}"))
        .call()
        .map_err(|e| format!("Update check failed: {e}"))?;
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Failed reading release metadata: {e}"))?;
    let check = parse_release_json(&body, current_version, std::env::consts::OS, std::env::consts::ARCH)?;
    if let ReleaseCheck::Available(rel) = &check {
        ep.check_download_url(&rel.download_url)?;
    }
    Ok(check)
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn update_cache_dir() -> Result<PathBuf, String> {
    let dir = hobel::dirs::AppDirs::new(crate::platform::STORAGE_APP_ID)
        .map(|d| d.cache().join("updates"))
        .ok_or_else(|| "Cache directory unavailable".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn staged_file_is_valid(path: &Path, release: &ReleaseInfo) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    meta.is_file()
        && (release.asset_size == 0 || meta.len() == release.asset_size)
        && match release.sha256.as_deref() {
            Some(expected) => sha256_file(path)
                .is_ok_and(|actual| actual.eq_ignore_ascii_case(expected)),
            None => true,
        }
}

pub fn load_staged_update() -> Option<(ReleaseInfo, String)> {
    let dir = update_cache_dir().ok()?;
    let raw = std::fs::read_to_string(dir.join(STAGED_RECORD)).ok()?;
    let rec: StagedRecord = serde_json::from_str(&raw).ok()?;
    if !is_newer_version(&rec.release.version, CURRENT_VERSION) {
        return None;
    }
    let p = PathBuf::from(&rec.path);
    if !staged_file_is_valid(&p, &rec.release) {
        return None;
    }
    Some((rec.release, rec.path))
}

pub fn discard_staged(staged_path: &str) {
    let _ = std::fs::remove_file(staged_path);
    if let Ok(dir) = update_cache_dir() {
        let _ = std::fs::remove_file(dir.join(STAGED_RECORD));
    }
}

/// Downloads the release into the cache and checks it. `progress` gets the bytes read so far.
pub fn download_and_stage(release: &ReleaseInfo, mut progress: impl FnMut(u64)) -> Result<PathBuf, String> {
    endpoint::resolve()?.check_download_url(&release.download_url)?;
    let dir = update_cache_dir()?;
    let safe_name: String = release
        .asset_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    let final_path = dir.join(format!("{}-{safe_name}", release.version));
    let part_path = dir.join(format!("{}-{safe_name}.part", release.version));

    let mut resp = ureq::get(&release.download_url)
        .header("Accept", "application/octet-stream")
        .header("User-Agent", &format!("OpenTerm/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("Update download failed: {e}"))?;

    let mut file = std::fs::File::create(&part_path).map_err(|e| e.to_string())?;
    let mut reader = resp.body_mut().as_reader();
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        total += n as u64;
        progress(total);
    }
    drop(file);

    if release.asset_size > 0 && total != release.asset_size {
        let _ = std::fs::remove_file(&part_path);
        return Err(format!("Downloaded size mismatch ({total} != {})", release.asset_size));
    }
    if let Some(expected) = release.sha256.as_deref() {
        let actual = format!("{:x}", hasher.finalize());
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = std::fs::remove_file(&part_path);
            return Err("Update checksum mismatch.".into());
        }
    }
    if !verify_artifact_magic(&part_path, &release.asset_name) {
        let _ = std::fs::remove_file(&part_path);
        return Err("Downloaded file failed format check.".into());
    }

    std::fs::rename(&part_path, &final_path).map_err(|e| e.to_string())?;
    let rec = StagedRecord {
        release: release.clone(),
        path: final_path.to_string_lossy().into_owned(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&rec) {
        let _ = std::fs::write(dir.join(STAGED_RECORD), json);
    }
    Ok(final_path)
}

fn verify_artifact_magic(path: &Path, asset_name: &str) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 4];
    if f.read_exact(&mut header).is_err() {
        return false;
    }
    if asset_name.to_ascii_lowercase().ends_with(".apk") {
        header == [0x50, 0x4B, 0x03, 0x04]
    } else if cfg!(target_os = "linux") {
        header == [0x7F, b'E', b'L', b'F']
    } else {
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyOutcome {
    LaunchedInstaller,
    ReplacedBinary,
    PermissionNeeded,
}

#[cfg(target_os = "android")]
pub fn apply_staged_update(staged_path: &str) -> Result<ApplyOutcome, String> {
    match hobel::android::install_apk(Path::new(staged_path)) {
        Ok(()) => Ok(ApplyOutcome::LaunchedInstaller),
        Err(msg) if msg == "permission_required" => Ok(ApplyOutcome::PermissionNeeded),
        Err(err) => Err(err),
    }
}

#[cfg(not(target_os = "android"))]
pub fn apply_staged_update(staged_path: &str) -> Result<ApplyOutcome, String> {
    let staged = Path::new(staged_path);
    if !staged.is_file() {
        return Err("Staged update file is missing.".into());
    }
    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let parent = current_exe.parent().ok_or("Executable has no parent dir")?;
    let name = current_exe.file_name().and_then(|n| n.to_str()).unwrap_or("openterm");
    let tmp = parent.join(format!(".{name}.update-tmp"));
    std::fs::copy(staged, &tmp).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, &current_exe).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(staged);
    Ok(ApplyOutcome::ReplacedBinary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_android_abi_and_sha256() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "draft": false,
            "prerelease": false,
            "body": "Release notes",
            "html_url": "https://github.com/furbyhaxx/openterm/releases/tag/v0.2.0",
            "assets": [
                {"name": "openterm-arm64-v8a.apk", "browser_download_url": "https://github.com/furbyhaxx/openterm/releases/download/v0.2.0/openterm-arm64-v8a.apk", "size": 100, "digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                {"name": "openterm-x86_64.apk", "browser_download_url": "https://github.com/furbyhaxx/openterm/releases/download/v0.2.0/openterm-x86_64.apk", "size": 100}
            ]
        }"#;
        let check = parse_release_json(json, "0.1.0", "android", "aarch64").unwrap();
        let ReleaseCheck::Available(rel) = check else {
            panic!("expected available release");
        };
        assert_eq!(rel.asset_name, "openterm-arm64-v8a.apk");
        assert!(rel.sha256.is_some());
    }
}
