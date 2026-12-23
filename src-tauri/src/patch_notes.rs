//! Patch Notes & Launcher Release checker synchronization with persistent disk cache
//! (`cache/patch-notes/`). Fetches from `<PUMPKIN_WEB_URL>/api/launcher/patch-notes` when online,
//! caches manifest JSON + optional banner images locally for offline reading, and compares semver.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::{DEFAULT_SERVER_PROD, LauncherConfig};
use crate::screenshots::encode_base64;

const MANIFEST_FILENAME: &str = "manifest.json";
const SERVER_HUB_FILENAME: &str = "server_hub.json";
const MAX_BANNER_BYTES: usize = 8 * 1024 * 1024;
pub const CURRENT_LAUNCHER_VERSION: &str = env!("CARGO_PKG_VERSION");

fn default_true() -> bool {
    true
}

fn default_donation_title() -> String {
    "Like this Launcher?".to_string()
}

fn default_donation_subtitle() -> String {
    "Buy us a coffee to support Pumpkin Project!".to_string()
}

fn default_donation_button() -> String {
    "Give us a Coffee".to_string()
}

fn default_donation_url() -> String {
    format!("{}/store", LauncherConfig::effective_web_url())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LauncherReleaseInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub download_url: String,
    #[serde(default)]
    pub download_sha256: String,
    pub release_notes: String,
    pub mandatory: bool,
    #[serde(default = "default_true")]
    pub donation_enabled: bool,
    #[serde(default = "default_donation_title")]
    pub donation_title: String,
    #[serde(default = "default_donation_subtitle")]
    pub donation_subtitle: String,
    #[serde(default = "default_donation_button")]
    pub donation_button_text: String,
    #[serde(default = "default_donation_url")]
    pub donation_url: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatchNoteEntry {
    pub id: String,
    pub title: String,
    pub version: String,
    pub category: String,
    pub summary: String,
    pub content: String,
    pub banner_filename: Option<String>,
    pub banner_url: Option<String>,
    pub pinned: bool,
    pub author_name: String,
    pub published_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatchNotesFeed {
    pub release: LauncherReleaseInfo,
    pub notes: Vec<PatchNoteEntry>,
    pub from_cache: bool,
    pub synced_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VoteSiteInfo {
    pub name: String,
    pub href: String,
    #[serde(default)]
    pub icon: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PumpkinServerHub {
    pub server_ip: String,
    pub store_url: String,
    #[serde(default)]
    pub vote_sites: Vec<VoteSiteInfo>,
    pub from_cache: bool,
}

#[derive(Debug, Deserialize)]
struct RemoteServerHubResp {
    #[serde(default, rename = "serverIp")]
    server_ip: String,
    #[serde(default, rename = "storeUrl")]
    store_url: String,
    #[serde(default, rename = "voteSites")]
    vote_sites: Vec<VoteSiteInfo>,
}

#[derive(Debug, Deserialize)]
struct RemoteFeedResp {
    release: Option<RemoteRelease>,
    #[serde(default)]
    notes: Vec<RemotePatchNote>,
}

#[derive(Debug, Deserialize)]
struct RemoteRelease {
    #[serde(default, rename = "latestVersion")]
    latest_version: String,
    #[serde(default, rename = "downloadUrl")]
    download_url: String,
    #[serde(default, rename = "downloadSha256")]
    download_sha256: String,
    #[serde(default, rename = "releaseNotes")]
    release_notes: String,
    #[serde(default)]
    mandatory: bool,
    #[serde(default = "default_true", rename = "donationEnabled")]
    donation_enabled: bool,
    #[serde(default, rename = "donationTitle")]
    donation_title: String,
    #[serde(default, rename = "donationSubtitle")]
    donation_subtitle: String,
    #[serde(default, rename = "donationButtonText")]
    donation_button_text: String,
    #[serde(default, rename = "donationUrl")]
    donation_url: String,
    #[serde(default, rename = "updatedAt")]
    updated_at: String,
}

#[derive(Debug, Deserialize)]
struct RemotePatchNote {
    id: String,
    title: String,
    version: String,
    category: String,
    summary: String,
    content: String,
    #[serde(default, rename = "bannerUrl")]
    banner_url: Option<String>,
    #[serde(default)]
    pinned: bool,
    #[serde(default, rename = "authorName")]
    author_name: String,
    #[serde(default, rename = "publishedAt")]
    published_at: String,
    #[serde(default, rename = "updatedAt")]
    updated_at: String,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    let core = cleaned.split(['-', '+']).next().unwrap_or(cleaned);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let Some(cur) = parse_semver_tuple(current) else {
        return false;
    };
    let Some(lat) = parse_semver_tuple(latest) else {
        return false;
    };
    lat > cur
}

fn sanitize_id(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(48)
        .collect();
    if cleaned.is_empty() {
        "note".to_string()
    } else {
        cleaned
    }
}

fn short_hash(input: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in input.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn ext_from_content_type_or_url(ct: Option<&str>, url: &str) -> &'static str {
    if let Some(c) = ct {
        let lower = c.to_ascii_lowercase();
        if lower.contains("image/png") {
            return "png";
        }
        if lower.contains("image/webp") {
            return "webp";
        }
        if lower.contains("image/jpeg") || lower.contains("image/jpg") {
            return "jpg";
        }
    }
    let path_part = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    if path_part.ends_with(".png") {
        "png"
    } else if path_part.ends_with(".webp") {
        "webp"
    } else {
        "jpg"
    }
}

fn mime_for_filename(filename: &str) -> &'static str {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

fn is_safe_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn default_empty_feed(from_cache: bool) -> PatchNotesFeed {
    PatchNotesFeed {
        release: LauncherReleaseInfo {
            current_version: CURRENT_LAUNCHER_VERSION.to_string(),
            latest_version: CURRENT_LAUNCHER_VERSION.to_string(),
            update_available: false,
            download_url: String::new(),
            download_sha256: String::new(),
            release_notes: String::new(),
            mandatory: false,
            donation_enabled: true,
            donation_title: default_donation_title(),
            donation_subtitle: default_donation_subtitle(),
            donation_button_text: default_donation_button(),
            donation_url: default_donation_url(),
            updated_at: String::new(),
        },
        notes: Vec::new(),
        from_cache,
        synced_at_ms: 0,
    }
}

fn load_cached_feed_in(dir: &Path) -> PatchNotesFeed {
    let manifest_path = dir.join(MANIFEST_FILENAME);
    let Ok(raw) = std::fs::read_to_string(&manifest_path) else {
        return default_empty_feed(true);
    };
    let Ok(mut feed) = serde_json::from_str::<PatchNotesFeed>(&raw) else {
        return default_empty_feed(true);
    };
    feed.from_cache = true;
    feed.release.current_version = CURRENT_LAUNCHER_VERSION.to_string();
    feed.release.update_available =
        is_newer_version(CURRENT_LAUNCHER_VERSION, &feed.release.latest_version);
    for note in &mut feed.notes {
        if let Some(ref fname) = note.banner_filename
            && (!is_safe_filename(fname) || !dir.join(fname).is_file())
        {
            note.banner_filename = None;
        }
    }
    feed
}

fn save_cached_feed_in(dir: &Path, feed: &PatchNotesFeed) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    let json = serde_json::to_string_pretty(feed)?;
    std::fs::write(dir.join(MANIFEST_FILENAME), json)?;

    // Prune stale banner images no longer referenced by any cached patch note
    let keep: HashSet<&str> = feed
        .notes
        .iter()
        .filter_map(|n| n.banner_filename.as_deref())
        .collect();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if name_str == MANIFEST_FILENAME
                || name_str == SERVER_HUB_FILENAME
                || keep.contains(name_str)
            {
                continue;
            }
            if entry.path().is_file() {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(())
}

fn current_os_query() -> &'static str {
    if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "windows"
    }
}

pub async fn sync_patch_notes(is_online: bool) -> PatchNotesFeed {
    let cache_dir = LauncherConfig::patch_notes_dir();
    if !is_online {
        return load_cached_feed_in(&cache_dir);
    }

    let base_url = LauncherConfig::effective_web_url();
    let endpoint = format!(
        "{base_url}/api/launcher/patch-notes?os={}",
        current_os_query()
    );

    let Ok(client) = reqwest::Client::builder()
        .user_agent(format!("PumpkinLauncher/{CURRENT_LAUNCHER_VERSION}"))
        .timeout(Duration::from_secs(10))
        .build()
    else {
        return load_cached_feed_in(&cache_dir);
    };

    let Ok(resp) = client.get(&endpoint).send().await else {
        return load_cached_feed_in(&cache_dir);
    };
    if !resp.status().is_success() {
        return load_cached_feed_in(&cache_dir);
    }
    let Ok(parsed) = resp.json::<RemoteFeedResp>().await else {
        return load_cached_feed_in(&cache_dir);
    };

    let _ = std::fs::create_dir_all(&cache_dir);

    let release = match parsed.release {
        Some(r) => {
            let latest = if r.latest_version.trim().is_empty() {
                CURRENT_LAUNCHER_VERSION.to_string()
            } else {
                r.latest_version.trim().trim_start_matches(['v', 'V']).to_string()
            };
            LauncherReleaseInfo {
                current_version: CURRENT_LAUNCHER_VERSION.to_string(),
                update_available: is_newer_version(CURRENT_LAUNCHER_VERSION, &latest),
                latest_version: latest,
                download_url: r.download_url,
                download_sha256: r.download_sha256.trim().to_ascii_lowercase(),
                release_notes: r.release_notes,
                mandatory: r.mandatory,
                donation_enabled: r.donation_enabled,
                donation_title: if r.donation_title.trim().is_empty() {
                    default_donation_title()
                } else {
                    r.donation_title.trim().to_string()
                },
                donation_subtitle: if r.donation_subtitle.trim().is_empty() {
                    default_donation_subtitle()
                } else {
                    r.donation_subtitle.trim().to_string()
                },
                donation_button_text: if r.donation_button_text.trim().is_empty() {
                    default_donation_button()
                } else {
                    r.donation_button_text.trim().to_string()
                },
                donation_url: if r.donation_url.trim().is_empty() {
                    default_donation_url()
                } else {
                    r.donation_url.trim().to_string()
                },
                updated_at: r.updated_at,
            }
        }
        None => default_empty_feed(false).release,
    };

    let mut notes = Vec::with_capacity(parsed.notes.len());
    for entry in parsed.notes {
        let full_banner_url = entry.banner_url.as_deref().and_then(|u| {
            let trimmed = u.trim();
            if trimmed.is_empty() {
                return None;
            }
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                Some(trimmed.to_string())
            } else {
                Some(format!("{base_url}/{}", trimmed.trim_start_matches('/')))
            }
        });

        let mut banner_filename: Option<String> = None;
        if let Some(ref url) = full_banner_url {
            let fp = short_hash(&format!("{url}|{}", entry.updated_at));
            let prefix = format!("{}_{}", sanitize_id(&entry.id), &fp[..10]);

            let existing = ["png", "jpg", "webp"]
                .iter()
                .map(|ext| format!("{prefix}.{ext}"))
                .find(|fname| cache_dir.join(fname).is_file());

            if let Some(fname) = existing {
                banner_filename = Some(fname);
            } else if let Ok(img_resp) = client.get(url).send().await
                && img_resp.status().is_success()
            {
                let ct = img_resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.to_string());
                if let Ok(bytes) = img_resp.bytes().await
                    && !bytes.is_empty()
                    && bytes.len() <= MAX_BANNER_BYTES
                {
                    let ext = ext_from_content_type_or_url(ct.as_deref(), url);
                    let fname = format!("{prefix}.{ext}");
                    if std::fs::write(cache_dir.join(&fname), &bytes).is_ok() {
                        banner_filename = Some(fname);
                    }
                }
            }
        }

        notes.push(PatchNoteEntry {
            id: entry.id,
            title: entry.title,
            version: entry.version,
            category: entry.category,
            summary: entry.summary,
            content: entry.content,
            banner_filename,
            banner_url: full_banner_url,
            pinned: entry.pinned,
            author_name: entry.author_name,
            published_at: entry.published_at,
            updated_at: entry.updated_at,
        });
    }

    let feed = PatchNotesFeed {
        release,
        notes,
        from_cache: false,
        synced_at_ms: now_ms(),
    };
    let _ = save_cached_feed_in(&cache_dir, &feed);
    feed
}

pub fn read_patch_banner_data_url(filename: &str) -> anyhow::Result<String> {
    if !is_safe_filename(filename) {
        anyhow::bail!("Nama file banner patch note tidak valid.");
    }
    let path: PathBuf = LauncherConfig::patch_notes_dir().join(filename);
    let bytes = std::fs::read(&path)?;
    if bytes.is_empty() {
        anyhow::bail!("File banner patch note kosong.");
    }
    let mime = mime_for_filename(filename);
    Ok(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn default_server_hub(from_cache: bool) -> PumpkinServerHub {
    PumpkinServerHub {
        server_ip: DEFAULT_SERVER_PROD.to_string(),
        store_url: format!("{}/store", LauncherConfig::effective_web_url()),
        vote_sites: Vec::new(),
        from_cache,
    }
}

fn load_cached_server_hub_in(dir: &Path) -> PumpkinServerHub {
    let path = dir.join(SERVER_HUB_FILENAME);
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return default_server_hub(true);
    };
    let Ok(mut hub) = serde_json::from_str::<PumpkinServerHub>(&raw) else {
        return default_server_hub(true);
    };
    hub.from_cache = true;
    if hub.server_ip.trim().is_empty() {
        hub.server_ip = DEFAULT_SERVER_PROD.to_string();
    }
    if hub.store_url.trim().is_empty() {
        hub.store_url = format!("{}/store", LauncherConfig::effective_web_url());
    }
    hub
}

pub async fn sync_server_hub(is_online: bool) -> PumpkinServerHub {
    let cache_dir = LauncherConfig::patch_notes_dir();
    if !is_online {
        return load_cached_server_hub_in(&cache_dir);
    }

    let base_url = LauncherConfig::effective_web_url();
    let endpoint = format!("{base_url}/api/launcher/server-hub");

    let Ok(client) = reqwest::Client::builder()
        .user_agent(format!("PumpkinLauncher/{CURRENT_LAUNCHER_VERSION}"))
        .timeout(Duration::from_secs(8))
        .build()
    else {
        return load_cached_server_hub_in(&cache_dir);
    };

    let Ok(resp) = client.get(&endpoint).send().await else {
        return load_cached_server_hub_in(&cache_dir);
    };
    if !resp.status().is_success() {
        return load_cached_server_hub_in(&cache_dir);
    }
    let Ok(parsed) = resp.json::<RemoteServerHubResp>().await else {
        return load_cached_server_hub_in(&cache_dir);
    };

    let vote_sites: Vec<VoteSiteInfo> = parsed
        .vote_sites
        .into_iter()
        .filter(|v| {
            let href = v.href.trim();
            !v.name.trim().is_empty()
                && (href.starts_with("https://") || href.starts_with("http://"))
        })
        .map(|v| VoteSiteInfo {
            name: v.name.trim().to_string(),
            href: v.href.trim().to_string(),
            icon: v.icon.trim().to_string(),
        })
        .collect();

    let hub = PumpkinServerHub {
        server_ip: if parsed.server_ip.trim().is_empty() {
            DEFAULT_SERVER_PROD.to_string()
        } else {
            parsed.server_ip.trim().to_string()
        },
        store_url: if parsed.store_url.trim().is_empty() {
            format!("{base_url}/store")
        } else {
            parsed.store_url.trim().to_string()
        },
        vote_sites,
        from_cache: false,
    };

    let _ = std::fs::create_dir_all(&cache_dir);
    if let Ok(json) = serde_json::to_string_pretty(&hub) {
        let _ = std::fs::write(cache_dir.join(SERVER_HUB_FILENAME), json);
    }

    hub
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_detects_newer_releases() {
        assert!(is_newer_version("0.2.0", "0.3.0"));
        assert!(is_newer_version("0.2.0", "v0.2.1"));
        assert!(is_newer_version("0.2.9", "0.2.10"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("0.2.0", "0.2.0"));
        assert!(!is_newer_version("0.3.0", "0.2.9"));
        assert!(!is_newer_version("0.2.0", "invalid"));
    }

    #[test]
    fn patch_notes_cache_roundtrip_and_stale_banner_pruning() {
        let root = std::env::temp_dir().join(format!(
            "pumpkin_patch_notes_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        std::fs::write(root.join("note1_abcd.png"), b"PNGDATA").unwrap();
        std::fs::write(root.join("stale_9999.jpg"), b"OLD").unwrap();

        let feed = PatchNotesFeed {
            release: LauncherReleaseInfo {
                current_version: CURRENT_LAUNCHER_VERSION.to_string(),
                latest_version: "9.9.9".to_string(),
                update_available: true,
                download_url: "https://pumpkincraft.net/dl".to_string(),
                download_sha256: String::new(),
                release_notes: "Big update".to_string(),
                mandatory: false,
                donation_enabled: true,
                donation_title: default_donation_title(),
                donation_subtitle: default_donation_subtitle(),
                donation_button_text: default_donation_button(),
                donation_url: "https://pumpkincraft.net/store".to_string(),
                updated_at: "2026-12-12T00:00:00Z".to_string(),
            },
            notes: vec![PatchNoteEntry {
                id: "note1".into(),
                title: "Season 4 Update".into(),
                version: "v4.0.0".into(),
                category: "SERVER".into(),
                summary: "Reset map & boss baru".into(),
                content: "## Ditambahkan\n- Boss baru".into(),
                banner_filename: Some("note1_abcd.png".into()),
                banner_url: Some("https://pumpkincraft.net/b.png".into()),
                pinned: true,
                author_name: "Admin".into(),
                published_at: "2026-12-12T00:00:00Z".into(),
                updated_at: "2026-12-12T00:00:00Z".into(),
            }],
            from_cache: false,
            synced_at_ms: 1234567,
        };

        save_cached_feed_in(&root, &feed).unwrap();
        assert!(root.join("note1_abcd.png").exists());
        assert!(!root.join("stale_9999.jpg").exists());

        let loaded = load_cached_feed_in(&root);
        assert!(loaded.from_cache);
        assert!(loaded.release.update_available);
        assert_eq!(loaded.notes.len(), 1);
        assert_eq!(loaded.notes[0].banner_filename.as_deref(), Some("note1_abcd.png"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
