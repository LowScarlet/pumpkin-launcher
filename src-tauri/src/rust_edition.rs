//! Native Rust Edition client management (`horizon-rust/horizon` standalone game client
//! via official Horizon Launch API 0.1.2, plus generic GitHub/local Rust Minecraft clients):
//! cross-platform GitHub Releases lookup & extraction (Windows `.zip` & Linux `.tar.gz`),
//! automatic `horizon-prepare` resource preparation with live JSON progress, Microsoft
//! `--session-stdin` handover, and live console streaming.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use lighty_launcher::prelude::{EventBus, MicrosoftAuth, UserProfile};
use reqwest::Client;
use secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::Semaphore;

use crate::backend::{
    BackendInner, emit_inner_snapshot, resolve_minecraft_server_target,
    sync_discord_presence_parts,
};
use crate::config::{
    AuthMode, DEFAULT_HORIZON_REPO, DEFAULT_HORIZON_TAG, DEFAULT_HORIZON_VOICE_REPO, Edition,
    InstanceProfile, KEYRING_SERVICE, LauncherConfig, RustClientSource, load_ms_refresh_token_for,
    save_ms_refresh_token_for, validate_offline_username,
};
use crate::discord_rpc::{
    DiscordRpcManager, extract_custom_zone_from_log, parse_horizon_status_json,
    parse_mc_presence_log, unix_now_secs,
};
use crate::servers_dat::ensure_server_registered;

const USER_AGENT: &str = "PumpkinLauncher/1.0 (https://pumpkinproject.my.id)";
const MOJANG_MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RustReleaseOption {
    pub tag_name: String,
    pub name: String,
    pub asset_name: String,
    pub download_url: String,
    pub size_bytes: u64,
    pub published_at: String,
    pub is_zip: bool,
    pub prerelease: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RustBinaryStatus {
    pub installed: bool,
    pub executable_path: Option<String>,
    pub filename: Option<String>,
    pub bin_dir: String,
}

#[derive(Debug, Deserialize)]
struct GitHubReleaseRaw {
    tag_name: String,
    name: Option<String>,
    published_at: Option<String>,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<GitHubAssetRaw>,
}

#[derive(Debug, Deserialize)]
struct GitHubAssetRaw {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct HorizonPrepareLaunchApi {
    minecraft: Option<String>,
    java_major: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct HorizonPrepareProgressLine {
    message: Option<String>,
    fraction: Option<f32>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MojangManifest {
    versions: Vec<MojangManifestEntry>,
}

#[derive(Debug, Deserialize)]
struct MojangManifestEntry {
    id: String,
    url: String,
}

fn http_client(timeout_secs: u64) -> anyhow::Result<Client> {
    Ok(Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(timeout_secs))
        .build()?)
}

/// Fetches releases from `https://api.github.com/repos/{owner}/{repo}/releases` and picks
/// standalone game assets matching the current OS (Windows x64 `.zip`/`.exe` or Linux x86_64 `.tar.gz`/`.zip`).
/// For `horizon-rust/horizon`, automatically filters out `launcher@*`, `sdk-*`, and `mod-index-*` tags
/// so only real standalone game client releases (`nightly`, `nightly-*`, `v*`) are returned.
pub async fn fetch_github_releases(repo: &str) -> anyhow::Result<Vec<RustReleaseOption>> {
    let cleaned = normalize_repo_slug(repo)?;
    let is_horizon_repo = cleaned.eq_ignore_ascii_case("horizon-rust/horizon");
    let is_pumpkin_voice_repo = cleaned.eq_ignore_ascii_case(DEFAULT_HORIZON_VOICE_REPO);
    let url = format!("https://api.github.com/repos/{cleaned}/releases?per_page=30");
    let resp = http_client(15)?.get(&url).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("GitHub Releases HTTP {} untuk repo {cleaned}", resp.status());
    }
    let releases: Vec<GitHubReleaseRaw> = resp.json().await?;
    let mut out = Vec::new();
    for rel in releases {
        if is_horizon_repo && is_non_game_horizon_tag(&rel.tag_name) {
            continue;
        }
        if is_pumpkin_voice_repo
            && !rel.tag_name.trim().to_ascii_lowercase().starts_with("horizon-")
        {
            continue;
        }
        if let Some(asset) = pick_platform_asset(&rel.assets) {
            let lower = asset.name.to_lowercase();
            let is_zip = lower.ends_with(".zip") || lower.ends_with(".tar.gz");
            out.push(RustReleaseOption {
                tag_name: rel.tag_name.clone(),
                name: rel
                    .name
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(rel.tag_name),
                asset_name: asset.name.clone(),
                download_url: asset.browser_download_url.clone(),
                size_bytes: asset.size,
                published_at: rel.published_at.unwrap_or_default(),
                is_zip,
                prerelease: rel.prerelease,
            });
        }
    }
    Ok(out)
}

fn is_non_game_horizon_tag(tag: &str) -> bool {
    let lower = tag.trim().to_ascii_lowercase();
    lower.starts_with("launcher@")
        || lower.starts_with("sdk-")
        || lower.starts_with("mod-index-")
}

fn normalize_repo_slug(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw
        .trim()
        .trim_start_matches("https://github.com/")
        .trim_start_matches("http://github.com/")
        .trim_end_matches('/')
        .trim_end_matches(".git");
    let parts: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() != 2 {
        anyhow::bail!("Format repo GitHub harus 'owner/repo' (contoh: horizon-rust/horizon).");
    }
    Ok(format!("{}/{}", parts[0], parts[1]))
}

fn pick_platform_asset(assets: &[GitHubAssetRaw]) -> Option<&GitHubAssetRaw> {
    let mut best: Option<(i32, &GitHubAssetRaw)> = None;
    for asset in assets {
        let lower = asset.name.to_lowercase();
        // Never pick server-only, source-only, launcher-only, or checksum files
        if lower.contains("server")
            || lower.contains("source")
            || lower.contains("launcher")
            || lower.ends_with(".sig")
            || lower.ends_with(".json")
            || lower.ends_with(".txt")
        {
            continue;
        }

        if cfg!(target_os = "windows") {
            if !(lower.ends_with(".zip") || lower.ends_with(".exe")) {
                continue;
            }
            let is_win = lower.contains("win") || lower.ends_with(".exe");
            if !is_win {
                continue;
            }
            let mut score = 10;
            if lower.contains("x64") || lower.contains("x86_64") || lower.contains("amd64") {
                score += 25;
            }
            if lower.contains("arm64") || lower.contains("aarch64") {
                score -= 20;
            }
            if lower.ends_with(".zip") {
                score += 30;
            }
            if lower.contains("setup") || lower.contains("installer") {
                score -= 15;
            }
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, asset));
            }
        } else {
            // Linux x86_64
            if !(lower.ends_with(".tar.gz") || lower.ends_with(".zip")) {
                continue;
            }
            if !lower.contains("linux") {
                continue;
            }
            let mut score = 10;
            if lower.contains("x86_64") || lower.contains("x64") || lower.contains("amd64") {
                score += 25;
            }
            if lower.contains("musl") {
                score -= 5; // Prefer glibc build on desktop Linux
            }
            if lower.ends_with(".tar.gz") {
                score += 15;
            }
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, asset));
            }
        }
    }
    best.map(|(_, a)| a)
}

pub fn inspect_rust_binary(instance: &InstanceProfile) -> RustBinaryStatus {
    let bin_dir = LauncherConfig::instance_bin_dir(&instance.id);
    let found = find_installed_rust_binary(instance);
    let filename = found
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned());
    RustBinaryStatus {
        installed: found.is_some(),
        executable_path: found.map(|p| p.display().to_string()),
        filename,
        bin_dir: bin_dir.display().to_string(),
    }
}

pub fn find_installed_rust_binary(instance: &InstanceProfile) -> Option<PathBuf> {
    let custom = instance.rust_executable_path.trim();
    if !custom.is_empty() {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
        let rel = LauncherConfig::instance_dir(&instance.id).join(custom);
        if rel.is_file() {
            return Some(rel);
        }
    }

    let bin_dir = LauncherConfig::instance_bin_dir(&instance.id);
    if !bin_dir.exists() {
        return None;
    }

    let mut candidates = Vec::new();
    collect_binary_candidates(&bin_dir, 0, &mut candidates);
    candidates.sort_by_key(|p| {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let rank = if name == "horizon-client.exe" || name == "horizon-client" {
            0
        } else if name == "horizon.exe" || name == "horizon" {
            1
        } else if name.contains("client") && !name.contains("prepare") {
            5
        } else if name.contains("prepare")
            || name.contains("server")
            || name.contains("ctl")
            || name.contains("unins")
            || name.contains("crash")
        {
            100
        } else if name.contains("setup") || name.contains("installer") || name.contains("launcher") {
            80
        } else {
            20
        };
        (rank, name)
    });
    candidates
        .into_iter()
        .find(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            !name.contains("prepare") && !name.contains("unins")
        })
}

fn find_horizon_prepare_binary(exe_path: &Path, bin_dir: &Path) -> Option<PathBuf> {
    let target_name = if cfg!(target_os = "windows") {
        "horizon-prepare.exe"
    } else {
        "horizon-prepare"
    };
    if let Some(parent) = exe_path.parent() {
        let beside = parent.join(target_name);
        if beside.is_file() {
            return Some(beside);
        }
    }
    let mut candidates = Vec::new();
    collect_binary_candidates(bin_dir, 0, &mut candidates);
    candidates.into_iter().find(|p| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(target_name))
    })
}

fn collect_binary_candidates(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_binary_candidates(&path, depth + 1, out);
        } else if path.is_file() {
            if cfg!(target_os = "windows") {
                if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                {
                    out.push(path);
                }
            } else {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let known_bin = name == "horizon-client"
                    || name == "horizon-prepare"
                    || name == "horizon"
                    || name == "pomme-client";
                #[cfg(unix)]
                let is_exec = {
                    use std::os::unix::fs::PermissionsExt;
                    path.metadata()
                        .map(|m| m.permissions().mode() & 0o111 != 0)
                        .unwrap_or(false)
                };
                #[cfg(not(unix))]
                let is_exec = false;
                if known_bin || (is_exec && !name.contains('.')) {
                    out.push(path);
                }
            }
        }
    }
}

/// Downloads and extracts a release from GitHub into `instances/<id>/bin/`.
pub async fn download_rust_release(
    app: &AppHandle,
    inner: &Arc<Mutex<BackendInner>>,
    instance_id: &str,
    repo: &str,
    requested_tag: &str,
) -> anyhow::Result<PathBuf> {
    let mut active_repo = repo.to_string();
    let mut active_tag = requested_tag.to_string();
    let mut releases = fetch_github_releases(&active_repo).await.unwrap_or_default();
    if releases.is_empty()
        && normalize_repo_slug(&active_repo)
            .is_ok_and(|s| s.eq_ignore_ascii_case(DEFAULT_HORIZON_VOICE_REPO))
    {
        if let Ok(mut s) = inner.lock() {
            s.push_log(
                "[Horizon] Rilis Horizon PumpkinCraft belum tersedia; menggunakan horizon-rust/horizon (nightly)...",
            );
        }
        emit_inner_snapshot(inner, app);
        active_repo = DEFAULT_HORIZON_REPO.to_string();
        active_tag = DEFAULT_HORIZON_TAG.to_string();
        releases = fetch_github_releases(&active_repo).await?;
    }
    let req = active_tag.trim();
    let selected = if !req.is_empty() && req != "latest" {
        releases
            .iter()
            .find(|r| r.tag_name == req)
            .or_else(|| releases.iter().find(|r| r.tag_name == "nightly"))
            .or_else(|| releases.iter().find(|r| !r.prerelease))
            .or_else(|| releases.first())
    } else {
        releases
            .iter()
            .find(|r| r.tag_name == "nightly")
            .or_else(|| releases.iter().find(|r| !r.prerelease))
            .or_else(|| releases.first())
    }
    .ok_or_else(|| {
        anyhow::anyhow!(
            "Tidak ditemukan rilis game client untuk sistem operasi ini di GitHub repo '{active_repo}'."
        )
    })?;

    if let Ok(mut s) = inner.lock() {
        s.phase = format!("Mengunduh {} ({})...", selected.asset_name, selected.tag_name);
        s.downloaded_bytes = 0;
        s.total_bytes = selected.size_bytes;
        s.progress = (selected.size_bytes > 0).then_some(0.0);
        s.push_log(format!(
            "[Rust] Mengunduh {} dari {active_repo} ({})...",
            selected.asset_name, selected.tag_name
        ));
    }
    emit_inner_snapshot(inner, app);

    let bin_dir = LauncherConfig::instance_bin_dir(instance_id);
    std::fs::create_dir_all(&bin_dir)?;

    let mut resp = http_client(300)?.get(&selected.download_url).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("Gagal unduh asset GitHub HTTP {}", resp.status());
    }

    let total = resp.content_length().unwrap_or(selected.size_bytes);
    if let Ok(mut s) = inner.lock() {
        s.total_bytes = total;
    }

    let temp_path = bin_dir.join(&selected.asset_name);
    let mut file = std::fs::File::create(&temp_path)?;
    let mut downloaded: u64 = 0;
    let mut last_emit: u64 = 0;

    while let Some(chunk) = resp.chunk().await? {
        file.write_all(&chunk)?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded.saturating_sub(last_emit) >= 256 * 1024 || downloaded == total {
            last_emit = downloaded;
            if let Ok(mut s) = inner.lock() {
                s.downloaded_bytes = downloaded;
                if total > 0 {
                    s.progress = Some((downloaded as f32 / total as f32).clamp(0.0, 1.0));
                }
            }
            emit_inner_snapshot(inner, app);
        }
    }
    file.flush()?;
    drop(file);

    let lower_asset = selected.asset_name.to_lowercase();
    if lower_asset.ends_with(".zip") {
        if let Ok(mut s) = inner.lock() {
            s.phase = format!("Mengekstrak {}...", selected.asset_name);
            s.progress = None;
            s.push_log(format!("[Rust] Mengekstrak ZIP ke {}...", bin_dir.display()));
        }
        emit_inner_snapshot(inner, app);

        let zip_path = temp_path.clone();
        let extract_dir = bin_dir.clone();
        tokio::task::spawn_blocking(move || extract_zip_archive(&zip_path, &extract_dir))
            .await??;
        let _ = std::fs::remove_file(&temp_path);
    } else if lower_asset.ends_with(".tar.gz") {
        if let Ok(mut s) = inner.lock() {
            s.phase = format!("Mengekstrak {}...", selected.asset_name);
            s.progress = None;
            s.push_log(format!("[Rust] Mengekstrak tar.gz ke {}...", bin_dir.display()));
        }
        emit_inner_snapshot(inner, app);

        let status = Command::new("tar")
            .args([
                "-xzf",
                &temp_path.display().to_string(),
                "-C",
                &bin_dir.display().to_string(),
            ])
            .status()
            .await?;
        let _ = std::fs::remove_file(&temp_path);
        if !status.success() {
            anyhow::bail!("Gagal mengekstrak arsip .tar.gz (exit {status}).");
        }
    }

    let mut probe = InstanceProfile::default_rust_pumpkincraft();
    probe.id = instance_id.to_string();
    let exe = find_installed_rust_binary(&probe)
        .ok_or_else(|| anyhow::anyhow!("File executable client tidak ditemukan setelah ekstraksi di bin/."))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755));
        if let Some(prep) = find_horizon_prepare_binary(&exe, &bin_dir) {
            let _ = std::fs::set_permissions(&prep, std::fs::Permissions::from_mode(0o755));
        }
    }

    if let Ok(mut s) = inner.lock() {
        s.phase = format!(
            "Rust client siap: {}",
            exe.file_name().unwrap_or_default().to_string_lossy()
        );
        s.progress = None;
        s.push_log(format!("[Rust] Binary siap: {}", exe.display()));
    }
    emit_inner_snapshot(inner, app);

    Ok(exe)
}

fn extract_zip_archive(zip_path: &Path, dst_dir: &Path) -> anyhow::Result<()> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx)?;
        let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = dst_dir.join(rel_path);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out_file = std::fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out_file)?;
        }
    }
    Ok(())
}

/// Downloads a file over HTTPS to `dst` if it does not already exist on disk.
async fn ensure_downloaded(url: &str, dst: &Path) -> anyhow::Result<()> {
    if dst.is_file() && dst.metadata().map(|m| m.len() > 0).unwrap_or(false) {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let resp = http_client(180)?.get(url).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("Gagal unduh {} (HTTP {})", url, resp.status());
    }
    let bytes = resp.bytes().await?;
    let tmp = dst.with_extension("part");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, dst)?;
    Ok(())
}

/// Finds a locally installed Java home directory under `LauncherConfig::java_dir()` (or `JAVA_HOME`).
fn find_java_home_for_horizon(preferred_major: Option<u32>) -> Option<PathBuf> {
    let java_exe_name = if cfg!(target_os = "windows") {
        "java.exe"
    } else {
        "java"
    };

    let mut homes: Vec<PathBuf> = Vec::new();
    let jre_root = LauncherConfig::java_dir();
    if jre_root.is_dir() {
        fn scan(dir: &Path, depth: usize, exe_name: &str, out: &mut Vec<PathBuf>) {
            if depth > 4 {
                return;
            }
            if dir.join("bin").join(exe_name).is_file() {
                out.push(dir.to_path_buf());
                return;
            }
            if let Ok(entries) = std::fs::read_dir(dir) {
                for e in entries.flatten() {
                    if e.path().is_dir() {
                        scan(&e.path(), depth + 1, exe_name, out);
                    }
                }
            }
        }
        scan(&jre_root, 0, java_exe_name, &mut homes);
    }

    if let Some(major) = preferred_major {
        let needle = major.to_string();
        if let Some(hit) = homes
            .iter()
            .find(|h| h.to_string_lossy().contains(&needle))
        {
            return Some(hit.clone());
        }
    }
    if let Some(first) = homes.into_iter().next() {
        return Some(first);
    }
    if let Ok(env_home) = std::env::var("JAVA_HOME") {
        let p = PathBuf::from(env_home);
        if p.join("bin").join(java_exe_name).is_file() {
            return Some(p);
        }
    }
    None
}

#[derive(Debug, Deserialize)]
struct ResearchLockFile {
    minecraft: Option<ResearchLockMinecraft>,
}

#[derive(Debug, Deserialize)]
struct ResearchLockMinecraft {
    version: Option<String>,
    manifest_sha1: Option<String>,
    java_major: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct MojangAssetIndexDoc {
    objects: HashMap<String, MojangAssetObj>,
}

#[derive(Debug, Deserialize)]
struct MojangAssetObj {
    hash: String,
}

fn library_allowed_for_current_os(lib: &serde_json::Value) -> bool {
    let Some(rules) = lib.get("rules").and_then(|r| r.as_array()) else {
        return true;
    };
    if rules.is_empty() {
        return true;
    }
    let current_os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    };
    let mut allowed = false;
    for rule in rules {
        let action = rule.get("action").and_then(|a| a.as_str()).unwrap_or("allow");
        let os_match = match rule.get("os").and_then(|o| o.get("name")).and_then(|n| n.as_str()) {
            Some(name) => name == current_os,
            None => true,
        };
        if os_match {
            allowed = action == "allow";
        }
    }
    allowed
}

#[cfg(target_os = "windows")]
fn apply_no_window(cmd: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(target_os = "windows"))]
fn apply_no_window(_cmd: &mut Command) {}

/// Runs `horizon-prepare` once per Minecraft version so `horizon-client --resources` has
/// verified vanilla tables, textures, and sounds. Uses `research-lock.json` pinned manifest SHA-1
/// and concurrently downloads missing libraries/assets (reusing local Java instance caches).
async fn ensure_horizon_resources_prepared(
    app: &AppHandle,
    inner: &Arc<Mutex<BackendInner>>,
    prepare_bin: &Path,
    fallback_mc_version: &str,
) -> anyhow::Result<PathBuf> {
    let prep_dir = prepare_bin
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();

    // 1. Read `research-lock.json` beside `horizon-prepare` + query `--launch-api`
    let lock_mc = std::fs::read_to_string(prep_dir.join("research-lock.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<ResearchLockFile>(&raw).ok())
        .and_then(|l| l.minecraft);

    let mut api_cmd = Command::new(prepare_bin);
    api_cmd.current_dir(&prep_dir).arg("--launch-api");
    apply_no_window(&mut api_cmd);
    let api_out = api_cmd.output().await;
    let (pinned_mc, java_major) = match api_out {
        Ok(o) if o.status.success() => {
            let parsed = serde_json::from_slice::<HorizonPrepareLaunchApi>(&o.stdout).ok();
            let mc = parsed
                .as_ref()
                .and_then(|p| p.minecraft.clone())
                .or_else(|| lock_mc.as_ref().and_then(|m| m.version.clone()))
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| fallback_mc_version.to_string());
            let jv = parsed
                .and_then(|p| p.java_major)
                .or_else(|| lock_mc.as_ref().and_then(|m| m.java_major));
            (mc, jv)
        }
        _ => (
            lock_mc
                .as_ref()
                .and_then(|m| m.version.clone())
                .unwrap_or_else(|| fallback_mc_version.to_string()),
            lock_mc.as_ref().and_then(|m| m.java_major),
        ),
    };
    let pinned_manifest_sha1 = lock_mc
        .as_ref()
        .and_then(|m| m.manifest_sha1.clone())
        .filter(|s| s.len() == 40);

    let horizon_cache = LauncherConfig::horizon_cache_dir();
    let prepared_dir = horizon_cache.join("resources").join(&pinned_mc);
    std::fs::create_dir_all(&prepared_dir)?;

    // 2. Fast path: check if already prepared and up-to-date
    let mut check_cmd = Command::new(prepare_bin);
    check_cmd
        .current_dir(&prep_dir)
        .args(["--check", "--output", &prepared_dir.display().to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    apply_no_window(&mut check_cmd);
    let check_ok = check_cmd.status().await.is_ok_and(|s| s.success());
    if check_ok {
        if let Ok(mut s) = inner.lock() {
            s.push_log(format!(
                "[Horizon] Resource MC {pinned_mc} sudah siap ({}).",
                prepared_dir.display()
            ));
        }
        return Ok(prepared_dir);
    }

    // 3. Download exact pinned Mojang version.json, client.jar, server.jar, libraries & assets
    if let Ok(mut s) = inner.lock() {
        s.phase = format!("Menyiapkan file Minecraft {pinned_mc} untuk Horizon...");
        s.progress = Some(0.03);
        s.push_log(format!(
            "[Horizon] Menyiapkan aset & resource Minecraft {pinned_mc} (hanya sekali)..."
        ));
    }
    emit_inner_snapshot(inner, app);

    let mc_staging = horizon_cache.join(format!("mc-{pinned_mc}"));
    let libraries_dir = mc_staging.join("libraries");
    let assets_dir = mc_staging.join("assets");
    std::fs::create_dir_all(&libraries_dir)?;
    std::fs::create_dir_all(assets_dir.join("indexes"))?;
    std::fs::create_dir_all(assets_dir.join("objects"))?;

    let version_json_path = mc_staging.join(format!("{pinned_mc}.json"));
    if let Some(ref sha1) = pinned_manifest_sha1 {
        let pinned_url = format!("https://piston-meta.mojang.com/v1/packages/{sha1}/{pinned_mc}.json");
        // Always refresh if file doesn't exist or doesn't match expected pinned manifest
        let resp = http_client(30)?.get(&pinned_url).send().await?.error_for_status()?;
        let bytes = resp.bytes().await?;
        std::fs::write(&version_json_path, &bytes)?;
    } else if !version_json_path.is_file() {
        let manifest: MojangManifest = http_client(20)?
            .get(MOJANG_MANIFEST_URL)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let ver_entry = manifest
            .versions
            .into_iter()
            .find(|v| v.id == pinned_mc)
            .ok_or_else(|| {
                anyhow::anyhow!("Versi Minecraft {pinned_mc} tidak ditemukan di Mojang.")
            })?;
        ensure_downloaded(&ver_entry.url, &version_json_path).await?;
    }

    let ver_json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&version_json_path)?)?;

    let client_url = ver_json["downloads"]["client"]["url"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("URL client.jar tidak ditemukan di version JSON."))?;
    let server_url = ver_json["downloads"]["server"]["url"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("URL server.jar tidak ditemukan di version JSON."))?;

    let client_jar_path = mc_staging.join(format!("{pinned_mc}.jar"));
    let server_jar_path = mc_staging.join(format!("server-{pinned_mc}.jar"));

    if let Ok(mut s) = inner.lock() {
        s.phase = format!("Mengunduh client & server jar MC {pinned_mc}...");
        s.progress = Some(0.08);
    }
    emit_inner_snapshot(inner, app);
    ensure_downloaded(client_url, &client_jar_path).await?;
    ensure_downloaded(server_url, &server_jar_path).await?;

    // 3b. Concurrently download Maven libraries listed in version.json
    let mut lib_jobs: Vec<(String, PathBuf)> = Vec::new();
    if let Some(libs) = ver_json.get("libraries").and_then(|l| l.as_array()) {
        for lib in libs {
            if !library_allowed_for_current_os(lib) {
                continue;
            }
            if let Some(art) = lib.get("downloads").and_then(|d| d.get("artifact"))
                && let (Some(rel_path), Some(url)) = (
                    art.get("path").and_then(|p| p.as_str()),
                    art.get("url").and_then(|u| u.as_str()),
                )
            {
                let dst = libraries_dir.join(rel_path);
                if !dst.is_file() {
                    lib_jobs.push((url.to_string(), dst));
                }
            }
        }
    }

    if !lib_jobs.is_empty() {
        let total_libs = lib_jobs.len();
        if let Ok(mut s) = inner.lock() {
            s.phase = format!("Mengunduh libraries MC {pinned_mc} (0/{total_libs})...");
            s.progress = Some(0.12);
            s.push_log(format!(
                "[Horizon] Mengunduh {total_libs} library Maven MC {pinned_mc}..."
            ));
        }
        emit_inner_snapshot(inner, app);

        let dl_client = Arc::new(http_client(60)?);
        let sem = Arc::new(Semaphore::new(10));
        let done_count = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::with_capacity(total_libs);
        for (url, dst) in lib_jobs {
            let c = Arc::clone(&dl_client);
            let sm = Arc::clone(&sem);
            let dc = Arc::clone(&done_count);
            let log_inner = Arc::clone(inner);
            let log_app = app.clone();
            let mc_label = pinned_mc.clone();
            handles.push(tokio::spawn(async move {
                let _permit = sm.acquire().await.ok();
                if let Some(parent) = dst.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let resp = c.get(&url).send().await?.error_for_status()?;
                let bytes = resp.bytes().await?;
                let tmp = dst.with_extension("part");
                std::fs::write(&tmp, &bytes)?;
                std::fs::rename(&tmp, &dst)?;
                let finished = dc.fetch_add(1, Ordering::Relaxed) + 1;
                if finished % 5 == 0 || finished == total_libs {
                    if let Ok(mut s) = log_inner.lock() {
                        s.phase =
                            format!("Mengunduh libraries MC {mc_label} ({finished}/{total_libs})...");
                        s.progress = Some(0.12 + (finished as f32 / total_libs as f32) * 0.13);
                    }
                    emit_inner_snapshot(&log_inner, &log_app);
                }
                Ok::<(), anyhow::Error>(())
            }));
        }
        for h in handles {
            h.await??;
        }
    }

    // 3c. Download asset index & missing asset objects (reusing any existing local instance caches)
    if let (Some(asset_id), Some(asset_url)) = (
        ver_json["assetIndex"]["id"].as_str(),
        ver_json["assetIndex"]["url"].as_str(),
    ) {
        let index_path = assets_dir.join("indexes").join(format!("{asset_id}.json"));
        ensure_downloaded(asset_url, &index_path).await?;
        let index_doc: MojangAssetIndexDoc =
            serde_json::from_slice(&std::fs::read(&index_path)?)?;

        // Collect existing local object stores from portable Java instances for instant local copy
        let mut existing_obj_dirs: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(LauncherConfig::instances_dir()) {
            for e in entries.flatten() {
                let obj = e.path().join("assets").join("objects");
                if obj.is_dir() {
                    existing_obj_dirs.push(obj);
                }
            }
        }

        let mut asset_jobs: Vec<(String, PathBuf)> = Vec::new();
        let mut seen_hashes = std::collections::HashSet::new();
        for obj in index_doc.objects.values() {
            if obj.hash.len() < 4 || !seen_hashes.insert(obj.hash.clone()) {
                continue;
            }
            let prefix = &obj.hash[..2];
            let dst = assets_dir.join("objects").join(prefix).join(&obj.hash);
            if dst.is_file() {
                continue;
            }
            if let Some(src) = existing_obj_dirs
                .iter()
                .map(|d| d.join(prefix).join(&obj.hash))
                .find(|p| p.is_file())
            {
                if let Some(parent) = dst.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::copy(&src, &dst).is_ok() {
                    continue;
                }
            }
            let url = format!("https://resources.download.minecraft.net/{prefix}/{}", obj.hash);
            asset_jobs.push((url, dst));
        }

        if !asset_jobs.is_empty() {
            let total_assets = asset_jobs.len();
            if let Ok(mut s) = inner.lock() {
                s.phase = format!("Mengunduh aset suara/tekstur MC {pinned_mc} (0/{total_assets})...");
                s.progress = Some(0.25);
                s.push_log(format!(
                    "[Horizon] Mengunduh {total_assets} file aset MC {pinned_mc}..."
                ));
            }
            emit_inner_snapshot(inner, app);

            let dl_client = Arc::new(http_client(60)?);
            let sem = Arc::new(Semaphore::new(16));
            let done_count = Arc::new(AtomicUsize::new(0));
            let mut handles = Vec::with_capacity(total_assets);
            for (url, dst) in asset_jobs {
                let c = Arc::clone(&dl_client);
                let sm = Arc::clone(&sem);
                let dc = Arc::clone(&done_count);
                let log_inner = Arc::clone(inner);
                let log_app = app.clone();
                let mc_label = pinned_mc.clone();
                handles.push(tokio::spawn(async move {
                    let _permit = sm.acquire().await.ok();
                    if let Some(parent) = dst.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let resp = c.get(&url).send().await?.error_for_status()?;
                    let bytes = resp.bytes().await?;
                    let tmp = dst.with_extension("part");
                    std::fs::write(&tmp, &bytes)?;
                    std::fs::rename(&tmp, &dst)?;
                    let finished = dc.fetch_add(1, Ordering::Relaxed) + 1;
                    if finished % 40 == 0 || finished == total_assets {
                        if let Ok(mut s) = log_inner.lock() {
                            s.phase = format!(
                                "Mengunduh aset MC {mc_label} ({finished}/{total_assets})..."
                            );
                            s.progress =
                                Some(0.25 + (finished as f32 / total_assets as f32) * 0.20);
                        }
                        emit_inner_snapshot(&log_inner, &log_app);
                    }
                    Ok::<(), anyhow::Error>(())
                }));
            }
            for h in handles {
                h.await??;
            }
        }
    }

    let java_home = find_java_home_for_horizon(java_major);

    // 4. Run `horizon-prepare --prepare --output <prepared_dir> --complete --progress json`
    if let Ok(mut s) = inner.lock() {
        s.phase = format!("Membangun resource Horizon MC {pinned_mc}...");
        s.progress = Some(0.46);
        s.push_log("[Horizon] Menjalankan horizon-prepare (hanya sekali, ~1 menit)...");
    }
    emit_inner_snapshot(inner, app);

    let mut prep_cmd = Command::new(prepare_bin);
    prep_cmd
        .current_dir(&prep_dir)
        .args([
            "--prepare",
            "--output",
            &prepared_dir.display().to_string(),
            "--complete",
            "--progress",
            "json",
            "--version-json",
            &version_json_path.display().to_string(),
            "--client-jar",
            &client_jar_path.display().to_string(),
            "--server-jar",
            &server_jar_path.display().to_string(),
            "--libraries-dir",
            &libraries_dir.display().to_string(),
            "--assets-dir",
            &assets_dir.display().to_string(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if let Some(ref jh) = java_home {
        prep_cmd.args(["--java-home", &jh.display().to_string()]);
    }

    apply_no_window(&mut prep_cmd);

    let mut child = prep_cmd
        .spawn()
        .map_err(|e| anyhow::anyhow!("Gagal menjalankan horizon-prepare: {e}"))?;

    let mut last_prepare_error: Option<String> = None;

    if let Some(stderr) = child.stderr.take() {
        let log_inner = Arc::clone(inner);
        let log_app = app.clone();
        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(mut s) = log_inner.lock() {
                    s.push_log(format!("[Horizon/PREP] {line}"));
                }
                emit_inner_snapshot(&log_inner, &log_app);
            }
        });
    }

    if let Some(stdout) = child.stdout.take() {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Ok(ev) = serde_json::from_str::<HorizonPrepareProgressLine>(&line) {
                if let Some(err) = ev.error {
                    last_prepare_error = Some(err.clone());
                    if let Ok(mut s) = inner.lock() {
                        s.push_log(format!("[Horizon/ERR] {err}"));
                    }
                }
                if let Some(msg) = ev.message
                    && let Ok(mut s) = inner.lock()
                {
                    s.phase = format!("Horizon Prepare: {msg}");
                    s.push_log(format!("[Horizon] {msg}"));
                }
                if let Some(frac) = ev.fraction
                    && let Ok(mut s) = inner.lock()
                {
                    s.progress = Some((0.46 + frac.clamp(0.0, 1.0) * 0.53).min(0.99));
                }
                emit_inner_snapshot(inner, app);
            }
        }
    }

    let status = child.wait().await?;
    if !status.success() {
        let detail = last_prepare_error.unwrap_or_else(|| format!("exit code {status}"));
        anyhow::bail!(
            "horizon-prepare gagal menyiapkan resource MC {pinned_mc}: {detail}"
        );
    }

    Ok(prepared_dir)
}

/// Extracts a raw Minecraft access token from a `UserProfile` (handling both in-memory
/// `SecretString` and OS keychain `TokenHandle`).
fn resolve_profile_access_token(profile: &UserProfile) -> Option<String> {
    if let Some(ref secret) = profile.access_token {
        let tok = secret.expose_secret().trim();
        if !tok.is_empty() {
            return Some(tok.to_string());
        }
    }
    if let Some(ref handle) = profile.token_handle
        && let Ok(secret) = handle.read()
    {
        let tok = secret.expose_secret().trim();
        if !tok.is_empty() {
            return Some(tok.to_string());
        }
    }
    None
}

/// Launches a Rust Edition instance as a native process, streaming logs to Live Console.
pub async fn run_rust_launch(
    app: AppHandle,
    config_state: Arc<Mutex<LauncherConfig>>,
    inner: Arc<Mutex<BackendInner>>,
    discord_rpc: Arc<Mutex<Option<Arc<DiscordRpcManager>>>>,
    event_bus: EventBus,
    config: LauncherConfig,
    instance: InstanceProfile,
) {
    if let Ok(mut s) = inner.lock() {
        if s.busy || s.running_pid.is_some() {
            return;
        }
        s.busy = true;
        s.running_instance_id = Some(instance.id.clone());
        s.running_edition = Some(Edition::Rust);
        s.running_native_child = true;
        s.last_error = None;
        s.progress = None;
        s.downloaded_bytes = 0;
        s.total_bytes = 0;
        s.phase = format!("Menyiapkan Rust Edition '{}'...", instance.name);
        s.push_log(format!(
            "[Rust] Memulai instance '{}' [{}] ({:?})...",
            instance.name, instance.id, instance.rust_source
        ));
    }
    emit_inner_snapshot(&inner, &app);
    sync_discord_presence_parts(&config_state, &inner, &discord_rpc);

    let Some(active_account) = config.active_account().cloned() else {
        finish_rust_error(
            &inner,
            &app,
            "Belum ada akun terdaftar. Daftarkan minimal 1 akun terlebih dahulu.",
        );
        sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
        return;
    };

    // Resolve account credentials (refreshing Microsoft token silently if needed)
    let (username, ms_uuid, ms_access_token, ms_xuid) = match active_account.kind {
        AuthMode::Offline => {
            let name = active_account.username.trim();
            if let Err(msg) = validate_offline_username(name) {
                finish_rust_error(&inner, &app, msg);
                sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
                return;
            }
            (name.to_string(), None, None, None)
        }
        AuthMode::Microsoft => {
            let cached = inner
                .lock()
                .ok()
                .and_then(|s| s.ms_profiles.get(&active_account.id).cloned());
            let resolved_profile = if let Some(p) = cached {
                Some(p)
            } else {
                let client_id = config.effective_microsoft_client_id();
                if !client_id.trim().is_empty()
                    && let Some(refresh_secret) = load_ms_refresh_token_for(&active_account.id)
                {
                    let mut auth =
                        MicrosoftAuth::new(client_id.trim()).with_keyring(KEYRING_SERVICE);
                    match auth
                        .authenticate_with_refresh_token(&refresh_secret, Some(&event_bus))
                        .await
                    {
                        Ok(p) => {
                            if let lighty_launcher::prelude::AuthProvider::Microsoft {
                                refresh_token: Some(ref rt),
                                ..
                            } = p.provider
                            {
                                let _ = save_ms_refresh_token_for(&active_account.id, rt);
                            }
                            if let Ok(mut s) = inner.lock() {
                                s.ms_profiles.insert(active_account.id.clone(), p.clone());
                            }
                            Some(p)
                        }
                        Err(err) => {
                            if let Ok(mut s) = inner.lock() {
                                s.push_log(format!(
                                    "[Horizon/AUTH] Gagal refresh sesi Microsoft: {err}"
                                ));
                            }
                            None
                        }
                    }
                } else {
                    None
                }
            };

            match resolved_profile {
                Some(p) => {
                    let tok = resolve_profile_access_token(&p);
                    (p.username, Some(p.uuid), tok, p.xuid)
                }
                None => (active_account.username, active_account.uuid, None, None),
            }
        }
    };

    let instance_dir = LauncherConfig::instance_dir(&instance.id);
    let bin_dir = LauncherConfig::instance_bin_dir(&instance.id);
    let _ = std::fs::create_dir_all(&instance_dir);
    let _ = std::fs::create_dir_all(&bin_dir);

    // Seed default in-game `options.txt` (FOV, GUI Scale, Render Distance, etc.) on fresh instances
    if let Ok(true) =
        crate::config::ensure_default_game_options(&instance_dir, &config.default_game_options)
        && let Ok(mut s) = inner.lock()
    {
        s.push_log(format!(
            "[Options] options.txt default dibuat untuk instances/{} (FOV {}, GUI Scale {})",
            instance.id, config.default_game_options.fov, config.default_game_options.gui_scale
        ));
    }

    let raw_server_addr = {
        let trimmed = instance.server_address.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    };
    let server_target = resolve_minecraft_server_target(&instance.server_address)
        .await
        .map(|r| r.connect_addr());
    if instance.auto_register_server
        && let Some(ref display_addr) = raw_server_addr
    {
        let label = if instance.is_default {
            "PumpkinCraft"
        } else {
            instance.name.as_str()
        };
        if let Ok(true) = ensure_server_registered(&instance_dir, label, display_addr)
            && let Ok(mut s) = inner.lock()
        {
            s.push_log(format!(
                "[Servers] Server '{display_addr}' didaftarkan ke instances/{}/servers.dat",
                instance.id
            ));
        }
    }

    // Locate binary or auto-download if configured for GitHub Releases
    let exe_path = match find_installed_rust_binary(&instance) {
        Some(p) => p,
        None => match instance.rust_source {
            RustClientSource::GitHubRelease => {
                let repo = if instance.rust_github_repo.trim().is_empty() {
                    crate::config::DEFAULT_HORIZON_REPO
                } else {
                    instance.rust_github_repo.trim()
                };
                match download_rust_release(
                    &app,
                    &inner,
                    &instance.id,
                    repo,
                    &instance.rust_release_tag,
                )
                .await
                {
                    Ok(p) => p,
                    Err(err) => {
                        finish_rust_error(&inner, &app, &format!("Gagal unduh Rust client: {err}"));
                        sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
                        return;
                    }
                }
            }
            RustClientSource::Horizon => {
                match download_rust_release(
                    &app,
                    &inner,
                    &instance.id,
                    crate::config::DEFAULT_HORIZON_REPO,
                    crate::config::DEFAULT_HORIZON_TAG,
                )
                .await
                {
                    Ok(p) => p,
                    Err(err) => {
                        finish_rust_error(&inner, &app, &format!("Gagal unduh Horizon: {err}"));
                        sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
                        return;
                    }
                }
            }
            RustClientSource::LocalBinary => {
                finish_rust_error(
                    &inner,
                    &app,
                    &format!(
                        "File executable Rust belum ditemukan. Atur path binary di tab Instances → Edit atau letakkan di instances/{}/bin/.",
                        instance.id
                    ),
                );
                sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
                return;
            }
        },
    };

    let exe_lower = exe_path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let is_horizon_game = exe_lower.contains("horizon") && !exe_lower.contains("launcher");

    // If launching Horizon standalone game client, ensure resources are prepared first
    let prepared_resources_dir = if is_horizon_game
        && let Some(prep_bin) = find_horizon_prepare_binary(&exe_path, &bin_dir)
    {
        match ensure_horizon_resources_prepared(&app, &inner, &prep_bin, &instance.minecraft_version)
            .await
        {
            Ok(dir) => Some(dir),
            Err(err) => {
                finish_rust_error(&inner, &app, &err.to_string());
                sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
                return;
            }
        }
    } else {
        None
    };

    let mut session_stdin_json: Option<String> = None;
    let mut args = build_client_default_args(
        &exe_path,
        &instance,
        &username,
        ms_uuid.as_deref(),
        ms_access_token.as_deref(),
        server_target.as_deref(),
        &instance_dir,
        prepared_resources_dir.as_deref(),
    );

    let horizon_control_file = instance_dir.join(".horizon-control.json");
    if is_horizon_game {
        let _ = std::fs::remove_file(&horizon_control_file);
        args.push("--control".to_string());
        args.push("--control-socket".to_string());
        args.push(horizon_control_file.display().to_string());

        // Seed PumpkinCraft Radial Menu preset (Quick Actions + shortcuts) once for PumpkinCraft instances
        if crate::config::is_pumpkincraft_server_address(&instance.server_address)
            && let Ok(true) = crate::config::ensure_pumpkincraft_horizon_radial(&instance_dir)
            && let Ok(mut s) = inner.lock()
        {
            s.push_log(format!(
                "[Horizon] Preset Radial Menu PumpkinCraft (Quick Actions) diterapkan ke instances/{}/horizon-controller.txt",
                instance.id
            ));
        }

        // Keep Horizon's cached offline player name in sync with the active launcher account
        // so Horizon never falls back to a random generated `PlayerXXXX` name.
        if !username.trim().is_empty() {
            let _ = std::fs::write(
                instance_dir.join("horizon-player.txt"),
                format!("name:{}\n", username.trim()),
            );
        }

        if let (Some(u), Some(tok)) = (ms_uuid.as_deref(), ms_access_token.as_deref()) {
            let mut payload = serde_json::json!({
                "name": username,
                "uuid": u,
                "access_token": tok,
                "user_type": "msa",
            });
            if let Some(ref xuid) = ms_xuid
                && !xuid.trim().is_empty()
            {
                payload["xuid"] = serde_json::Value::String(xuid.clone());
            }
            args.push("--session-stdin".to_string());
            session_stdin_json = Some(payload.to_string());
        } else {
            if !username.trim().is_empty() {
                args.push("--name".to_string());
                args.push(username.trim().to_string());
            }
            if let Ok(mut s) = inner.lock() {
                s.push_log(format!(
                    "[Horizon] Menggunakan username '{username}' (mode offline/cracked). Login akun Microsoft Premium untuk masuk server online-mode."
                ));
            }
        }
    }

    args.extend(parse_launch_args(
        &instance.rust_launch_args,
        &username,
        server_target.as_deref().unwrap_or(""),
        &instance_dir.display().to_string(),
    ));

    if let Ok(mut s) = inner.lock() {
        s.phase = format!(
            "Menjalankan {}...",
            exe_path.file_name().unwrap_or_default().to_string_lossy()
        );
        s.push_log(format!("[Rust] Menjalankan: {} {:?}", exe_path.display(), args));
    }
    emit_inner_snapshot(&inner, &app);

    let mut cmd = Command::new(&exe_path);
    cmd.current_dir(&instance_dir)
        .args(&args)
        .env("PUMPKINCRAFT_USERNAME", &username)
        .env("PUMPKINCRAFT_GAME_DIR", &instance_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    apply_no_window(&mut cmd);

    // Disable Horizon's built-in Discord Rich Presence so Pumpkin Launcher's own
    // Rich Presence remains active on the player's Discord profile.
    if is_horizon_game {
        cmd.env("HORIZON_NO_DISCORD", "1");
    }

    if session_stdin_json.is_some() {
        cmd.stdin(Stdio::piped());
    }

    if let Some(ref addr) = server_target {
        cmd.env("PUMPKINCRAFT_SERVER", addr);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            finish_rust_error(&inner, &app, &format!("Gagal menjalankan binary Rust: {err}"));
            sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
            return;
        }
    };

    // Deliver Microsoft session JSON over stdin and close EOF immediately (Horizon Launch API 0.1.2)
    if let Some(json_payload) = session_stdin_json
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(json_payload.as_bytes()).await;
        let _ = stdin.shutdown().await;
    }

    let pid = child.id().unwrap_or(0);
    let branding_stop = Arc::new(AtomicBool::new(false));
    #[cfg(target_os = "windows")]
    if is_horizon_game && pid > 0 {
        let mc_ver = instance.minecraft_version.trim();
        let win_title = if mc_ver.is_empty() {
            format!("Minecraft — {}", instance.name)
        } else {
            format!("Minecraft {mc_ver} — {}", instance.name)
        };
        let ico_path = ensure_minecraft_ico_from_assets(mc_ver);
        let stop_flag = Arc::clone(&branding_stop);
        std::thread::spawn(move || {
            patch_horizon_window_branding(pid, &win_title, ico_path.as_deref(), &stop_flag);
        });
    }

    // Poll Horizon's official `--control` TCP+token socket for live screen, dimension, and
    // connected server address (works across all Horizon nightly builds without native mods).
    if is_horizon_game {
        let ctrl_file = horizon_control_file.clone();
        let ctrl_stop = Arc::clone(&branding_stop);
        let ctrl_inner = Arc::clone(&inner);
        let ctrl_cfg = Arc::clone(&config_state);
        let ctrl_rpc = Arc::clone(&discord_rpc);
        let inst_srv_addr = instance.server_address.clone();
        let resolved_srv = server_target.clone();
        tauri::async_runtime::spawn(async move {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
            use tokio::net::TcpStream;

            // Wait for Horizon to write `.horizon-control.json`
            let mut endpoint: Option<(u16, String)> = None;
            for _ in 0..80 {
                if ctrl_stop.load(Ordering::Relaxed) {
                    return;
                }
                if let Ok(raw) = std::fs::read_to_string(&ctrl_file)
                    && let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
                    && let (Some(port), Some(token)) = (
                        v.get("port").and_then(|p| p.as_u64()).and_then(|p| u16::try_from(p).ok()),
                        v.get("token").and_then(|t| t.as_str()),
                    )
                {
                    endpoint = Some((port, token.to_string()));
                    break;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            let Some((port, token)) = endpoint else {
                return;
            };

            let Ok(stream) = TcpStream::connect(("127.0.0.1", port)).await else {
                return;
            };
            let (read_half, mut write_half) = stream.into_split();
            let mut reader = BufReader::new(read_half);

            if write_half
                .write_all(format!("auth {token}\n").as_bytes())
                .await
                .is_err()
            {
                return;
            }
            let mut auth_reply = String::new();
            if reader.read_line(&mut auth_reply).await.is_err() || !auth_reply.contains("\"ok\"") {
                return;
            }

            let mut line = String::new();
            while !ctrl_stop.load(Ordering::Relaxed) {
                if write_half.write_all(b"status\n").await.is_err() {
                    break;
                }
                line.clear();
                match tokio::time::timeout(Duration::from_secs(3), reader.read_line(&mut line)).await
                {
                    Ok(Ok(n)) if n > 0 => {
                        if let Some(mut parsed) = parse_horizon_status_json(
                            &line,
                            &inst_srv_addr,
                            resolved_srv.as_deref(),
                        ) {
                            let mut changed = false;
                            if let Ok(mut s) = ctrl_inner.lock() {
                                if let Some(ref prev) = s.live_presence
                                    && !parsed.is_menu()
                                    && prev.dimension == parsed.dimension
                                    && prev.server == parsed.server
                                {
                                    parsed.custom_zone = prev.custom_zone.clone();
                                }
                                if s.live_presence.as_ref() != Some(&parsed) {
                                    s.live_presence = Some(parsed);
                                    changed = true;
                                }
                            }
                            if changed {
                                sync_discord_presence_parts(&ctrl_cfg, &ctrl_inner, &ctrl_rpc);
                            }
                        }
                    }
                    _ => break,
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }

    // Tail Horizon's `logs/latest.log` so chat & dimension transitions (which Horizon writes
    // to latest.log rather than stdout) update Discord Rich Presence live!
    if is_horizon_game {
        let log_path = instance_dir.join("logs").join("latest.log");
        let tail_stop = Arc::clone(&branding_stop);
        let tail_inner = Arc::clone(&inner);
        let tail_cfg = Arc::clone(&config_state);
        let tail_rpc = Arc::clone(&discord_rpc);
        let tail_mc_ver = instance.minecraft_version.clone();
        tauri::async_runtime::spawn(async move {
            use std::io::{BufRead, Seek, SeekFrom};
            let mut offset = std::fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0);
            while !tail_stop.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let Ok(meta) = std::fs::metadata(&log_path) else {
                    continue;
                };
                let len = meta.len();
                if len < offset {
                    // Horizon rotated/truncated latest.log on startup
                    offset = 0;
                }
                if len == offset {
                    continue;
                }
                let Ok(mut file) = std::fs::File::open(&log_path) else {
                    continue;
                };
                if file.seek(SeekFrom::Start(offset)).is_err() {
                    continue;
                }
                let mut reader = std::io::BufReader::new(file);
                let mut line = String::new();
                let mut changed = false;
                while let Ok(n) = reader.read_line(&mut line) {
                    if n == 0 {
                        break;
                    }
                    offset = offset.saturating_add(n as u64);
                    if let Some(next_status) = parse_mc_presence_log(&line, &tail_mc_ver)
                        && let Ok(mut s) = tail_inner.lock()
                        && s.in_game_status.as_deref() != Some(next_status.as_str())
                    {
                        s.in_game_status = Some(next_status);
                        changed = true;
                    }
                    if let Some(zone) = extract_custom_zone_from_log(&line)
                        && let Ok(mut s) = tail_inner.lock()
                        && let Some(ref mut lp) = s.live_presence
                    {
                        let next_zone = if zone == "Berada di Overworld" {
                            None
                        } else {
                            Some(zone)
                        };
                        if lp.custom_zone != next_zone {
                            lp.custom_zone = next_zone;
                            changed = true;
                        }
                    }
                    line.clear();
                }
                if changed {
                    sync_discord_presence_parts(&tail_cfg, &tail_inner, &tail_rpc);
                }
            }
        });
    }

    if let Ok(mut s) = inner.lock() {
        s.busy = false;
        s.progress = None;
        s.running_pid = (pid > 0).then_some(pid);
        s.game_started_at = Some(unix_now_secs());
        s.phase = format!("Rust Edition berjalan (PID {pid})");
        s.push_log(format!("[Rust] Proses berjalan (PID {pid})"));
        if config.close_on_launch {
            app.exit(0);
        } else if config.minimize_on_launch
            && let Some(win) = app.get_webview_window("main")
        {
            if config.minimize_to_tray {
                let _ = win.hide();
            } else {
                let _ = win.minimize();
            }
        }
    }
    emit_inner_snapshot(&inner, &app);
    sync_discord_presence_parts(&config_state, &inner, &discord_rpc);

    if let Some(stdout) = child.stdout.take() {
        let log_inner = Arc::clone(&inner);
        let log_app = app.clone();
        let rpc_cfg = Arc::clone(&config_state);
        let rpc_mgr = Arc::clone(&discord_rpc);
        let mc_ver_for_log = instance.minecraft_version.clone();
        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let mut presence_changed = false;
                if let Ok(mut s) = log_inner.lock() {
                    if let Some(next_status) = parse_mc_presence_log(&line, &mc_ver_for_log)
                        && s.in_game_status.as_deref() != Some(next_status.as_str())
                    {
                        s.in_game_status = Some(next_status);
                        presence_changed = true;
                    }
                    s.push_log(format!("[RUST] {line}"));
                }
                emit_inner_snapshot(&log_inner, &log_app);
                if presence_changed {
                    sync_discord_presence_parts(&rpc_cfg, &log_inner, &rpc_mgr);
                }
            }
        });
    }

    if let Some(stderr) = child.stderr.take() {
        let log_inner = Arc::clone(&inner);
        let log_app = app.clone();
        let rpc_cfg = Arc::clone(&config_state);
        let rpc_mgr = Arc::clone(&discord_rpc);
        let mc_ver_for_log = instance.minecraft_version.clone();
        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let mut presence_changed = false;
                if let Ok(mut s) = log_inner.lock() {
                    if let Some(next_status) = parse_mc_presence_log(&line, &mc_ver_for_log)
                        && s.in_game_status.as_deref() != Some(next_status.as_str())
                    {
                        s.in_game_status = Some(next_status);
                        presence_changed = true;
                    }
                    s.push_log(format!("[RUST/ERR] {line}"));
                }
                emit_inner_snapshot(&log_inner, &log_app);
                if presence_changed {
                    sync_discord_presence_parts(&rpc_cfg, &log_inner, &rpc_mgr);
                }
            }
        });
    }

    let status = child.wait().await;
    branding_stop.store(true, Ordering::Relaxed);
    if is_horizon_game {
        let _ = std::fs::remove_file(&horizon_control_file);
    }
    if let Ok(mut s) = inner.lock() {
        if s.running_pid == Some(pid) || pid == 0 {
            s.running_pid = None;
            s.running_instance_id = None;
            s.running_edition = None;
            s.running_native_child = false;
            s.game_started_at = None;
            s.in_game_status = None;
            s.live_presence = None;
        }
        match status {
            Ok(code) => {
                let code_str = code
                    .code()
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "terminated".to_string());
                s.phase = format!("Rust Edition selesai (exit code: {code_str})");
                s.push_log(format!("[Rust] Proses PID {pid} keluar dengan kode {code_str}"));
            }
            Err(err) => {
                s.phase = "Rust Edition berhenti".to_string();
                s.push_log(format!("[Rust] Error menunggu proses: {err}"));
            }
        }
    }
    emit_inner_snapshot(&inner, &app);
    sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
    crate::backend::restore_main_window(&app);
}

/// Builds a Windows `.ico` file (PNG-encoded Vista+ ICO format) from a list of `(size_px, png_bytes)`.
fn build_png_ico_bytes(entries: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let count = entries.len() as u16;
    let mut out = Vec::new();
    // ICONDIR (6 bytes)
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // type = 1 (ICO)
    out.extend_from_slice(&count.to_le_bytes());

    let mut offset: u32 = 6 + (entries.len() as u32) * 16;
    for (size, bytes) in entries {
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        out.push(dim); // width
        out.push(dim); // height
        out.push(0); // color count
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bit count
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset = offset.saturating_add(bytes.len() as u32);
    }
    for (_, bytes) in entries {
        out.extend_from_slice(bytes);
    }
    out
}

/// Extracts Minecraft's official Grass Block icons (`icons/icon_*.png`) from local Horizon or Java
/// hashed asset caches and saves a multi-resolution `.ico` file for the game window & taskbar.
fn ensure_minecraft_ico_from_assets(mc_version: &str) -> Option<PathBuf> {
    let ico_path = LauncherConfig::horizon_cache_dir().join("minecraft-icon.ico");
    if ico_path.is_file() && ico_path.metadata().map(|m| m.len() > 100).unwrap_or(false) {
        return Some(ico_path);
    }

    let mut candidate_assets_dirs: Vec<PathBuf> = Vec::new();
    if !mc_version.trim().is_empty() {
        candidate_assets_dirs.push(
            LauncherConfig::horizon_cache_dir()
                .join(format!("mc-{}", mc_version.trim()))
                .join("assets"),
        );
    }
    if let Ok(entries) = std::fs::read_dir(LauncherConfig::horizon_cache_dir()) {
        for e in entries.flatten() {
            let p = e.path().join("assets");
            if p.is_dir() && !candidate_assets_dirs.contains(&p) {
                candidate_assets_dirs.push(p);
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(LauncherConfig::instances_dir()) {
        for e in entries.flatten() {
            let p = e.path().join("assets");
            if p.is_dir() {
                candidate_assets_dirs.push(p);
            }
        }
    }

    const ICON_KEYS: &[(u16, &str)] = &[
        (16, "icons/icon_16x16.png"),
        (32, "icons/icon_32x32.png"),
        (48, "icons/icon_48x48.png"),
        (256, "icons/icon_256x256.png"),
    ];

    for assets_dir in candidate_assets_dirs {
        let indexes_dir = assets_dir.join("indexes");
        let Ok(idx_entries) = std::fs::read_dir(&indexes_dir) else {
            continue;
        };
        for idx_file in idx_entries.flatten() {
            if idx_file.path().extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(raw) = std::fs::read(idx_file.path()) else {
                continue;
            };
            let Ok(doc) = serde_json::from_slice::<MojangAssetIndexDoc>(&raw) else {
                continue;
            };
            let mut pngs: Vec<(u16, Vec<u8>)> = Vec::new();
            for (size, key) in ICON_KEYS {
                if let Some(obj) = doc.objects.get(*key)
                    && obj.hash.len() >= 4
                {
                    let obj_path = assets_dir
                        .join("objects")
                        .join(&obj.hash[..2])
                        .join(&obj.hash);
                    if let Ok(bytes) = std::fs::read(&obj_path)
                        && bytes.starts_with(&[0x89, b'P', b'N', b'G'])
                    {
                        pngs.push((*size, bytes));
                    }
                }
            }
            if !pngs.is_empty() {
                let ico_bytes = build_png_ico_bytes(&pngs);
                if let Some(parent) = ico_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::write(&ico_path, ico_bytes).is_ok() {
                    return Some(ico_path);
                }
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn patch_horizon_window_branding(
    target_pid: u32,
    title: &str,
    ico_path: Option<&Path>,
    stop_flag: &AtomicBool,
) {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    type HWND = *mut c_void;
    type HINSTANCE = *mut c_void;
    type HANDLE = *mut c_void;
    type LPARAM = isize;
    type WPARAM = usize;
    type LRESULT = isize;

    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: WPARAM = 0;
    const ICON_BIG: WPARAM = 1;
    const IMAGE_ICON: u32 = 1;
    const LR_LOADFROMFILE: u32 = 0x0000_0010;

    unsafe extern "system" {
        fn EnumWindows(
            cb: unsafe extern "system" fn(HWND, LPARAM) -> i32,
            lparam: LPARAM,
        ) -> i32;
        fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: HWND) -> i32;
        fn SetWindowTextW(hwnd: HWND, text: *const u16) -> i32;
        fn SendMessageW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
        fn LoadImageW(
            hinst: HINSTANCE,
            name: *const u16,
            img_type: u32,
            cx: i32,
            cy: i32,
            fu_load: u32,
        ) -> HANDLE;
        fn DestroyIcon(hicon: HANDLE) -> i32;
    }

    struct SearchCtx {
        target_pid: u32,
        found: HWND,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
        let ctx = unsafe { &mut *(lparam as *mut SearchCtx) };
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        if pid == ctx.target_pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            ctx.found = hwnd;
            return 0; // stop enumerating
        }
        1
    }

    let wide_title: Vec<u16> = std::ffi::OsStr::new(title)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let (small_icon, big_icon): (HANDLE, HANDLE) = if let Some(path) = ico_path {
        let wide_path: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let small = LoadImageW(
                std::ptr::null_mut(),
                wide_path.as_ptr(),
                IMAGE_ICON,
                16,
                16,
                LR_LOADFROMFILE,
            );
            let big = LoadImageW(
                std::ptr::null_mut(),
                wide_path.as_ptr(),
                IMAGE_ICON,
                48,
                48,
                LR_LOADFROMFILE,
            );
            (small, big)
        }
    } else {
        (std::ptr::null_mut(), std::ptr::null_mut())
    };

    let mut applied_once = false;
    let mut stable_ticks = 0u32;

    for _ in 0..160 {
        if stop_flag.load(Ordering::Relaxed) {
            break;
        }
        let mut ctx = SearchCtx {
            target_pid,
            found: std::ptr::null_mut(),
        };
        unsafe {
            EnumWindows(enum_proc, (&mut ctx as *mut SearchCtx) as LPARAM);
        }
        if !ctx.found.is_null() {
            unsafe {
                SetWindowTextW(ctx.found, wide_title.as_ptr());
                if !small_icon.is_null() {
                    SendMessageW(ctx.found, WM_SETICON, ICON_SMALL, small_icon as LPARAM);
                }
                if !big_icon.is_null() {
                    SendMessageW(ctx.found, WM_SETICON, ICON_BIG, big_icon as LPARAM);
                }
            }
            if !applied_once {
                applied_once = true;
            } else {
                stable_ticks += 1;
                if stable_ticks >= 12 {
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    // Keep HICON handles alive until the Horizon process exits so Windows taskbar never loses them.
    while !stop_flag.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(1));
    }

    unsafe {
        if !small_icon.is_null() {
            DestroyIcon(small_icon);
        }
        if !big_icon.is_null() {
            DestroyIcon(big_icon);
        }
    }
}

pub async fn stop_native_process(pid: u32) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        let mut kill_cmd = Command::new("taskkill");
        kill_cmd.args(["/PID", &pid.to_string(), "/T", "/F"]);
        apply_no_window(&mut kill_cmd);
        let status = kill_cmd.status().await?;
        if !status.success() {
            anyhow::bail!("taskkill keluar dengan status {status}");
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let status = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status()
            .await?;
        if !status.success() {
            anyhow::bail!("kill keluar dengan status {status}");
        }
    }
    Ok(())
}

fn finish_rust_error(inner: &Arc<Mutex<BackendInner>>, app: &AppHandle, message: &str) {
    if let Ok(mut s) = inner.lock() {
        s.busy = false;
        s.running_instance_id = None;
        s.running_edition = None;
        s.running_native_child = false;
        s.progress = None;
        s.last_error = Some(message.to_string());
        s.phase = "Gagal memulai Rust Edition".to_string();
        s.push_log(format!("[Error] {message}"));
    }
    emit_inner_snapshot(inner, app);
}

/// Builds native direct-launch CLI arguments for known Rust Minecraft clients:
/// - `horizon-client` (`horizon-rust/horizon`, official Launch API 0.1.2)
/// - `pomme-client` (`PommeMC/Client`)
fn build_client_default_args(
    exe_path: &Path,
    instance: &InstanceProfile,
    username: &str,
    uuid: Option<&str>,
    access_token: Option<&str>,
    server: Option<&str>,
    instance_dir: &Path,
    prepared_resources_dir: Option<&Path>,
) -> Vec<String> {
    let exe_lower = exe_path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let repo_lower = instance.rust_github_repo.to_lowercase();
    let is_pomme = exe_lower.contains("pomme") || repo_lower.contains("pommemc");
    let is_horizon_game = exe_lower.contains("horizon") && !exe_lower.contains("launcher");

    let mut args = Vec::new();
    if is_horizon_game {
        if let Some(res_dir) = prepared_resources_dir {
            args.push("--resources".to_string());
            args.push(res_dir.display().to_string());
        }
        args.push("--game-dir".to_string());
        args.push(instance_dir.display().to_string());
        args.push("--home".to_string());
        args.push(instance_dir.display().to_string());
        args.push("--width".to_string());
        args.push("1280".to_string());
        args.push("--height".to_string());
        args.push("720".to_string());
        if instance.auto_join_server
            && let Some(addr) = server.filter(|s| !s.trim().is_empty())
        {
            args.push("--quickPlayMultiplayer".to_string());
            args.push(addr.to_string());
        }
    } else if is_pomme {
        args.push("--no-update".to_string());
        let mc_ver = instance.minecraft_version.trim();
        if !mc_ver.is_empty() {
            args.push("--version".to_string());
            args.push(mc_ver.to_string());
        }
        args.push("--game-dir".to_string());
        args.push(instance_dir.display().to_string());
        if !username.trim().is_empty() {
            args.push("--username".to_string());
            args.push(username.trim().to_string());
        }
        if let Some(u) = uuid.filter(|s| !s.trim().is_empty()) {
            args.push("--uuid".to_string());
            args.push(u.to_string());
        }
        if let Some(tok) = access_token.filter(|s| !s.trim().is_empty()) {
            args.push("--access-token".to_string());
            args.push(tok.to_string());
        }
        if instance.auto_join_server
            && let Some(addr) = server.filter(|s| !s.trim().is_empty())
        {
            args.push("--quick-access-multiplayer".to_string());
            args.push(addr.to_string());
        }
    }
    args
}

pub fn parse_launch_args(template: &str, username: &str, server: &str, game_dir: &str) -> Vec<String> {
    let expanded = template
        .replace("{username}", username)
        .replace("{server}", server)
        .replace("{game_dir}", game_dir);

    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in expanded.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_launch_args_with_placeholders_and_quotes() {
        let args = parse_launch_args(
            "--username {username} --server {server} --dir \"{game_dir}\"",
            "Steve",
            "mc.pumpkinproject.my.id",
            "D:\\Games\\Pumpkin Craft",
        );
        assert_eq!(
            args,
            vec![
                "--username",
                "Steve",
                "--server",
                "mc.pumpkinproject.my.id",
                "--dir",
                "D:\\Games\\Pumpkin Craft"
            ]
        );
    }

    #[test]
    fn normalizes_github_repo_slugs() {
        assert_eq!(
            normalize_repo_slug("https://github.com/horizon-rust/horizon/").unwrap(),
            "horizon-rust/horizon"
        );
        assert_eq!(
            normalize_repo_slug("horizon-rust/horizon").unwrap(),
            "horizon-rust/horizon"
        );
        assert!(normalize_repo_slug("invalid-slug").is_err());
    }

    #[test]
    fn filters_horizon_non_game_tags() {
        assert!(is_non_game_horizon_tag("launcher@0.2.149"));
        assert!(is_non_game_horizon_tag("sdk-a397cae"));
        assert!(is_non_game_horizon_tag("mod-index-nightly-2026-12-27"));
        assert!(!is_non_game_horizon_tag("nightly"));
        assert!(!is_non_game_horizon_tag("nightly-2026-12-28"));
        assert!(!is_non_game_horizon_tag("v2026.12.28"));
    }

    #[test]
    fn builds_valid_png_ico_container() {
        let fake_png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let ico = build_png_ico_bytes(&[(16, fake_png.clone()), (256, fake_png.clone())]);
        // ICONDIR: 0, 1 (ICO), 2 entries
        assert_eq!(&ico[0..6], &[0, 0, 1, 0, 2, 0]);
        // Entry 0: 16x16, offset 6 + 32 = 38
        assert_eq!(ico[6], 16);
        assert_eq!(ico[7], 16);
        assert_eq!(u32::from_le_bytes(ico[18..22].try_into().unwrap()), 38);
        // Entry 1: 256 encoded as 0, offset 38 + 8 = 46
        assert_eq!(ico[22], 0);
        assert_eq!(ico[23], 0);
        assert_eq!(u32::from_le_bytes(ico[34..38].try_into().unwrap()), 46);
        assert_eq!(&ico[38..46], fake_png.as_slice());
        assert_eq!(&ico[46..54], fake_png.as_slice());
    }
}
