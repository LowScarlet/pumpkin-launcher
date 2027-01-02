//! Official Horizon Mod Registry (`https://horizon-rust.github.io/horizon-mods/index.json`)
//! browser, SHA-256 verified `.hmod` installer, and local `horizon-mods/` folder manager
//! for Rust Edition (Horizon) instances.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::mods::InstalledModFile;
use crate::updater::sha256_bytes;

pub const HORIZON_MOD_INDEX_URL: &str = "https://horizon-rust.github.io/horizon-mods/index.json";
const USER_AGENT: &str = "PumpkinLauncher/1.0 (https://pumpkinproject.my.id)";
const INDEX_CACHE_TTL: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HorizonModVersion {
    pub version: String,
    pub published: String,
    pub game: String,
    pub changelog: String,
    pub filename: String,
    pub url: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HorizonModItem {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub summary: String,
    pub authors: Vec<String>,
    pub icon_url: Option<String>,
    pub categories: Vec<String>,
    pub tags: Vec<String>,
    pub downloads: u64,
    pub source_url: Option<String>,
    pub instant_installable: bool,
    pub versions: Vec<HorizonModVersion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HorizonInstalledSummary {
    pub files: Vec<InstalledModFile>,
    pub native_voice_bundled: bool,
    pub native_mod_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawIndex {
    #[serde(default)]
    projects: Vec<RawProject>,
}

#[derive(Debug, Deserialize)]
struct RawProject {
    id: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    versions: Vec<RawVersion>,
}

#[derive(Debug, Deserialize)]
struct RawVersion {
    #[serde(default)]
    version: String,
    #[serde(default)]
    published: String,
    #[serde(default)]
    game: String,
    #[serde(default)]
    changelog: String,
    file: Option<RawFile>,
}

#[derive(Debug, Deserialize)]
struct RawFile {
    #[serde(default)]
    name: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    sha256: String,
}

struct CachedIndex {
    fetched_at: Instant,
    items: Arc<Vec<HorizonModItem>>,
}

static INDEX_CACHE: OnceLock<Mutex<Option<CachedIndex>>> = OnceLock::new();

fn http_client(timeout_secs: u64) -> anyhow::Result<Client> {
    Ok(Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(timeout_secs))
        .build()?)
}

pub fn parse_horizon_index_json(raw_json: &str) -> anyhow::Result<Vec<HorizonModItem>> {
    let parsed: RawIndex = serde_json::from_str(raw_json)?;
    let mut items = Vec::with_capacity(parsed.projects.len());
    for p in parsed.projects {
        if p.id.trim().is_empty() {
            continue;
        }
        let kind = p.kind.trim().to_ascii_lowercase();
        let versions: Vec<HorizonModVersion> = p
            .versions
            .into_iter()
            .filter_map(|v| {
                let file = v.file?;
                if file.name.trim().is_empty() || file.url.trim().is_empty() {
                    return None;
                }
                Some(HorizonModVersion {
                    version: v.version,
                    published: v.published,
                    game: v.game,
                    changelog: v.changelog,
                    filename: file.name,
                    url: file.url,
                    size_bytes: file.size,
                    sha256: file.sha256.to_ascii_lowercase(),
                })
            })
            .collect();

        if versions.is_empty() {
            continue;
        }

        // Content & WebAssembly `.hmod` mods (`kind == "mod"`) drop straight into `horizon-mods/`
        // without requiring a local Rust compiler.
        let instant_installable = kind == "mod";
        items.push(HorizonModItem {
            id: p.id,
            kind,
            name: if p.name.trim().is_empty() {
                "Unnamed Mod".to_string()
            } else {
                p.name
            },
            summary: p.summary,
            authors: p.authors,
            icon_url: p.icon.filter(|s| !s.trim().is_empty()),
            categories: p.categories,
            tags: p.tags,
            downloads: p.downloads,
            source_url: p.source.filter(|s| !s.trim().is_empty()),
            instant_installable,
            versions,
        });
    }
    items.sort_by(|a, b| b.downloads.cmp(&a.downloads).then_with(|| a.name.cmp(&b.name)));
    Ok(items)
}

async fn load_index_cached(force_refresh: bool) -> anyhow::Result<Arc<Vec<HorizonModItem>>> {
    let slot = INDEX_CACHE.get_or_init(|| Mutex::new(None));
    if !force_refresh
        && let Ok(guard) = slot.lock()
        && let Some(cached) = guard.as_ref()
        && cached.fetched_at.elapsed() < INDEX_CACHE_TTL
    {
        return Ok(Arc::clone(&cached.items));
    }

    let resp = http_client(25)?.get(HORIZON_MOD_INDEX_URL).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("Horizon Mod Registry HTTP {}", resp.status());
    }
    let text = resp.text().await?;
    let items = Arc::new(parse_horizon_index_json(&text)?);

    if let Ok(mut guard) = slot.lock() {
        *guard = Some(CachedIndex {
            fetched_at: Instant::now(),
            items: Arc::clone(&items),
        });
    }
    Ok(items)
}

pub async fn search_horizon_mods(
    query: &str,
    kind_filter: &str,
    limit: usize,
    force_refresh: bool,
) -> anyhow::Result<Vec<HorizonModItem>> {
    let all = load_index_cached(force_refresh).await?;
    let q = query.trim().to_ascii_lowercase();
    let kf = kind_filter.trim().to_ascii_lowercase();

    let filtered: Vec<HorizonModItem> = all
        .iter()
        .filter(|m| {
            let kind_ok = match kf.as_str() {
                "" | "mod" | "instant" => m.instant_installable,
                "native-mod" | "native" => m.kind == "native-mod",
                "all" => m.kind == "mod" || m.kind == "native-mod",
                other => m.kind == other,
            };
            if !kind_ok {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            m.id.to_ascii_lowercase().contains(&q)
                || m.name.to_ascii_lowercase().contains(&q)
                || m.summary.to_ascii_lowercase().contains(&q)
                || m.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q))
                || m.categories
                    .iter()
                    .any(|c| c.to_ascii_lowercase().contains(&q))
        })
        .take(limit.clamp(1, 200))
        .cloned()
        .collect();

    Ok(filtered)
}

pub async fn install_horizon_mod_file(
    horizon_mods_dir: &Path,
    mod_id: &str,
    requested_version: Option<&str>,
) -> anyhow::Result<HorizonModVersion> {
    let all = load_index_cached(false).await?;
    let item = all
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(mod_id.trim()))
        .ok_or_else(|| anyhow::anyhow!("Mod Horizon '{}' tidak ditemukan di registry.", mod_id))?;

    if !item.instant_installable {
        anyhow::bail!(
            "'{}' adalah Native Mod (butuh compile SDK Horizon). Gunakan rilis pre-built PumpkinCraft atau Horizon Launcher.",
            item.name
        );
    }

    let ver = match requested_version.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => item
            .versions
            .iter()
            .find(|x| x.version == v)
            .ok_or_else(|| anyhow::anyhow!("Versi '{}' untuk mod '{}' tidak ditemukan.", v, item.name))?,
        None => item
            .versions
            .first()
            .ok_or_else(|| anyhow::anyhow!("Tidak ada versi tersedia untuk mod '{}'.", item.name))?,
    };

    let safe_name = sanitize_hmod_filename(&ver.filename)?;
    std::fs::create_dir_all(horizon_mods_dir)?;

    let resp = http_client(120)?.get(&ver.url).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("Gagal mengunduh {} (HTTP {})", safe_name, resp.status());
    }
    let bytes = resp.bytes().await?;

    if !ver.sha256.is_empty() {
        let digest = sha256_bytes(&bytes);
        let actual_hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        if !actual_hex.eq_ignore_ascii_case(&ver.sha256) {
            anyhow::bail!(
                "Checksum SHA-256 {} tidak cocok (diharapkan {}, didapat {}).",
                safe_name,
                ver.sha256,
                actual_hex
            );
        }
    }

    // Remove older versions of the same mod_id (both `.hmod` and `.hmod.disabled`)
    let prefix = format!("{}-", item.id.to_ascii_lowercase());
    let exact_base = format!("{}.hmod", item.id.to_ascii_lowercase());
    if let Ok(entries) = std::fs::read_dir(horizon_mods_dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_string();
            let lower = fname.to_ascii_lowercase();
            let stripped = lower.strip_suffix(".disabled").unwrap_or(&lower);
            if (stripped.starts_with(&prefix) || stripped == exact_base)
                && stripped.ends_with(".hmod")
                && fname != safe_name
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    let dst = horizon_mods_dir.join(&safe_name);
    let tmp = horizon_mods_dir.join(format!("{safe_name}.part"));
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &dst)?;

    // Also remove disabled counterpart if reinstalling same version
    let disabled_same = horizon_mods_dir.join(format!("{safe_name}.disabled"));
    if disabled_same.is_file() {
        let _ = std::fs::remove_file(disabled_same);
    }

    Ok(ver.clone())
}

fn sanitize_hmod_filename(raw: &str) -> anyhow::Result<String> {
    let base = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .unwrap_or("");
    if base.is_empty()
        || base.contains('/')
        || base.contains('\\')
        || base.contains("..")
        || !base.to_ascii_lowercase().ends_with(".hmod")
    {
        anyhow::bail!("Nama file mod Horizon tidak valid: '{raw}'");
    }
    Ok(base.to_string())
}

pub fn list_installed_horizon_mod_files(horizon_mods_dir: &Path) -> Vec<InstalledModFile> {
    let Ok(entries) = std::fs::read_dir(horizon_mods_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let filename = entry.file_name().to_string_lossy().to_string();
        let lower = filename.to_ascii_lowercase();
        let enabled = if lower.ends_with(".hmod") {
            true
        } else if lower.ends_with(".hmod.disabled") {
            false
        } else {
            continue;
        };
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        out.push(InstalledModFile {
            filename,
            enabled,
            size_bytes,
            icon_data_url: None,
            mod_id: None,
            version: None,
        });
    }
    out.sort_by(|a, b| a.filename.to_ascii_lowercase().cmp(&b.filename.to_ascii_lowercase()));
    out
}

pub fn toggle_horizon_mod_file(
    horizon_mods_dir: &Path,
    filename: &str,
    enable: bool,
) -> anyhow::Result<Vec<InstalledModFile>> {
    let safe = Path::new(filename)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow::anyhow!("Nama file mod tidak valid."))?;
    let src = horizon_mods_dir.join(safe);
    if !src.is_file() {
        anyhow::bail!("File mod '{safe}' tidak ditemukan.");
    }
    let dst: PathBuf = if enable {
        let stripped = safe.strip_suffix(".disabled").unwrap_or(safe);
        horizon_mods_dir.join(stripped)
    } else if safe.ends_with(".disabled") {
        src.clone()
    } else {
        horizon_mods_dir.join(format!("{safe}.disabled"))
    };
    if src != dst {
        std::fs::rename(&src, &dst)?;
    }
    Ok(list_installed_horizon_mod_files(horizon_mods_dir))
}

pub fn delete_horizon_mod_file(
    horizon_mods_dir: &Path,
    filename: &str,
) -> anyhow::Result<Vec<InstalledModFile>> {
    let safe = Path::new(filename)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow::anyhow!("Nama file mod tidak valid."))?;
    let target = horizon_mods_dir.join(safe);
    if target.is_file() {
        std::fs::remove_file(&target)?;
    }
    Ok(list_installed_horizon_mod_files(horizon_mods_dir))
}

/// Inspects `instances/<id>/bin/` for `native-mods.json` (produced by Horizon's `native-build`)
/// so the UI can display whether Simple Voice Chat (or other bundled native mods) is active.
pub fn inspect_bundled_native_mods(bin_dir: &Path) -> (bool, Vec<String>) {
    let mut ids = Vec::new();
    let mut found_voice = false;

    let mut stack = vec![bin_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("horizon-native-mods"))
                {
                    if let Ok(sub) = std::fs::read_dir(&path) {
                        for m in sub.flatten() {
                            if m.path().is_dir() {
                                let id = m.file_name().to_string_lossy().to_string();
                                if id.to_ascii_lowercase().contains("voice") {
                                    found_voice = true;
                                }
                                if !ids.contains(&id) {
                                    ids.push(id);
                                }
                            }
                        }
                    }
                } else {
                    stack.push(path);
                }
            } else if path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("native-mods.json"))
                && let Ok(text) = std::fs::read_to_string(&path)
                && text.to_ascii_lowercase().contains("voice")
            {
                found_voice = true;
            }
        }
    }
    ids.sort();
    (found_voice, ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_horizon_index_and_sorts_by_downloads() {
        let sample = r#"{
          "projects": [
            {
              "id": "voice_chat",
              "kind": "native-mod",
              "name": "Voice Chat",
              "summary": "Simple Voice Chat client",
              "authors": ["JKearnsl"],
              "icon": "https://horizon-rust.github.io/horizon-mods/icons/voice_chat.png",
              "categories": ["social"],
              "tags": ["voice"],
              "downloads": 5000,
              "versions": [
                {
                  "version": "1.1.3",
                  "published": "2026-12-26",
                  "game": "26.3",
                  "file": {
                    "name": "voice_chat.hmod",
                    "url": "https://example.com/voice_chat.hmod",
                    "size": 557821,
                    "sha256": "abc"
                  }
                }
              ]
            },
            {
              "id": "zoom",
              "kind": "mod",
              "name": "Zoom",
              "summary": "Hold Z to zoom",
              "authors": ["Horizon"],
              "icon": "https://horizon-rust.github.io/horizon-mods/icons/zoom.png",
              "categories": ["utility"],
              "tags": ["zoom"],
              "downloads": 132255,
              "versions": [
                {
                  "version": "3.0.5",
                  "published": "2026-12-21",
                  "game": "26.3",
                  "file": {
                    "name": "zoom-3.0.5.hmod",
                    "url": "https://example.com/zoom-3.0.5.hmod",
                    "size": 3803008,
                    "sha256": "def"
                  }
                }
              ]
            }
          ]
        }"#;

        let items = parse_horizon_index_json(sample).expect("parse sample");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "zoom");
        assert!(items[0].instant_installable);
        assert_eq!(items[1].id, "voice_chat");
        assert!(!items[1].instant_installable);
    }

    #[test]
    fn lists_toggles_and_deletes_hmod_files() {
        let dir = std::env::temp_dir().join(format!(
            "pumpkin-hmods-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("zoom-3.0.5.hmod"), b"zip").unwrap();
        std::fs::write(dir.join("readme.txt"), b"ignore").unwrap();

        let listed = list_installed_horizon_mod_files(&dir);
        assert_eq!(listed.len(), 1);
        assert!(listed[0].enabled);

        let disabled = toggle_horizon_mod_file(&dir, "zoom-3.0.5.hmod", false).unwrap();
        assert_eq!(disabled.len(), 1);
        assert!(!disabled[0].enabled);
        assert_eq!(disabled[0].filename, "zoom-3.0.5.hmod.disabled");

        let reenabled = toggle_horizon_mod_file(&dir, "zoom-3.0.5.hmod.disabled", true).unwrap();
        assert_eq!(reenabled.len(), 1);
        assert!(reenabled[0].enabled);

        let after_del = delete_horizon_mod_file(&dir, "zoom-3.0.5.hmod").unwrap();
        assert!(after_del.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
