//! Fabric Meta loader lookup, Modrinth search/compatibility checks, and local mods folder management.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

const MOJANG_MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const FABRIC_META_BASE: &str = "https://meta.fabricmc.net/v2/versions/loader";
const MODRINTH_API_BASE: &str = "https://api.modrinth.com/v2";
const USER_AGENT: &str = "PumpkinLauncher/0.3.0 (https://pumpkinproject.my.id)";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FabricLoaderOption {
    pub version: String,
    pub stable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModrinthSearchItem {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub author: String,
    #[serde(default)]
    pub category: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModrinthSearchPage {
    pub hits: Vec<ModrinthSearchItem>,
    pub total_hits: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModCompatInfo {
    pub slug: String,
    pub compatible: bool,
    pub version_id: Option<String>,
    pub version_number: Option<String>,
    pub filename: Option<String>,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModrinthVersionItem {
    pub id: String,
    pub name: String,
    pub version_number: String,
    pub version_type: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub date_published: String,
    pub downloads: u64,
    pub filename: Option<String>,
    pub file_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledModFile {
    pub filename: String,
    pub enabled: bool,
    pub size_bytes: u64,
    #[serde(default)]
    pub icon_data_url: Option<String>,
    #[serde(default)]
    pub mod_id: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModUpdateInfo {
    pub slug: String,
    pub installed_filename: Option<String>,
    pub current_version_id: Option<String>,
    pub current_version_number: Option<String>,
    pub latest_version_id: String,
    pub latest_version_number: String,
    pub latest_filename: String,
    pub latest_download_url: String,
    pub has_update: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedModDependency {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub version_number: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub download_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledPackFile {
    pub filename: String,
    pub enabled: bool,
    pub size_bytes: u64,
    pub is_dir: bool,
    #[serde(default)]
    pub icon_data_url: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportPresetResult {
    pub path: String,
    pub filename: String,
    pub mods_count: usize,
    pub files_count: usize,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportPresetResult {
    pub config: crate::config::LauncherConfig,
    pub instance_id: String,
    pub instance_name: String,
    pub imported_mods: usize,
    pub extracted_overrides: usize,
}

#[derive(Debug, Deserialize)]
struct MojangVersionManifest {
    versions: Vec<MojangVersionEntry>,
}

#[derive(Debug, Deserialize)]
struct MojangVersionEntry {
    id: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Debug, Deserialize)]
struct FabricMetaEntry {
    loader: FabricLoaderMeta,
}

#[derive(Debug, Deserialize)]
struct FabricLoaderMeta {
    version: String,
    stable: bool,
}

#[derive(Debug, Deserialize)]
struct ModrinthSearchResponse {
    hits: Vec<ModrinthSearchHitRaw>,
    #[serde(default)]
    total_hits: u64,
}

#[derive(Debug, Deserialize)]
struct ModrinthSearchHitRaw {
    project_id: String,
    slug: String,
    title: String,
    description: String,
    icon_url: Option<String>,
    downloads: u64,
    author: String,
    #[serde(default)]
    display_categories: Vec<String>,
    #[serde(default)]
    categories: Vec<String>,
}

const LOADER_OR_PLATFORM_TAGS: &[&str] = &[
    "fabric",
    "forge",
    "neoforge",
    "quilt",
    "liteloader",
    "modloader",
    "rift",
    "datapack",
    "minecraft",
    "bukkit",
    "spigot",
    "paper",
    "purpur",
    "folia",
    "velocity",
    "bungeecord",
    "waterfall",
    "sponge",
    "risugami",
    "babric",
    "bta-babric",
    "java-agent",
    "legacy-fabric",
    "ornithe",
    "niloader",
];

fn format_category_label(raw: &str) -> String {
    raw.trim()
        .split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn pick_primary_category(display_categories: &[String], all_categories: &[String]) -> Option<String> {
    let pick_from = |list: &[String]| {
        list.iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .find(|s| !s.is_empty() && !LOADER_OR_PLATFORM_TAGS.contains(&s.as_str()))
            .map(|s| format_category_label(&s))
    };
    pick_from(display_categories).or_else(|| pick_from(all_categories))
}

#[derive(Debug, Deserialize)]
struct ModrinthProjectSummaryRaw {
    #[serde(default)]
    id: String,
    #[serde(default)]
    slug: String,
    icon_url: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ModrinthProjectDetailRaw {
    id: String,
    slug: String,
    title: String,
    description: String,
    icon_url: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ModrinthDependencyRaw {
    project_id: Option<String>,
    dependency_type: String,
}

#[derive(Debug, Deserialize)]
struct ModrinthVersionRaw {
    id: String,
    #[serde(default)]
    name: String,
    version_number: String,
    #[serde(default)]
    version_type: String,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    date_published: String,
    #[serde(default)]
    downloads: u64,
    files: Vec<ModrinthFileRaw>,
    #[serde(default)]
    dependencies: Vec<ModrinthDependencyRaw>,
}

#[derive(Debug, Deserialize)]
struct ModrinthFileRaw {
    filename: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    size: u64,
}

fn http_client() -> anyhow::Result<Client> {
    Ok(Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(12))
        .build()?)
}

/// Fetches official Minecraft release versions from Mojang's version manifest (newest first).
pub async fn fetch_mojang_release_versions() -> anyhow::Result<Vec<String>> {
    let resp = http_client()?.get(MOJANG_MANIFEST_URL).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("Mojang Manifest HTTP {}", resp.status());
    }
    let manifest: MojangVersionManifest = resp.json().await?;
    let versions: Vec<String> = manifest
        .versions
        .into_iter()
        .filter(|v| v.kind == "release")
        .map(|v| v.id)
        .take(60)
        .collect();
    Ok(versions)
}

/// Fetches available Fabric Loader versions compatible with `mc_version` from meta.fabricmc.net.
pub async fn fetch_fabric_versions(mc_version: &str) -> anyhow::Result<Vec<FabricLoaderOption>> {
    let mc = mc_version.trim();
    if mc.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!("{FABRIC_META_BASE}/{mc}");
    let resp = http_client()?.get(&url).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("Fabric Meta HTTP {}", resp.status());
    }
    let entries: Vec<FabricMetaEntry> = resp.json().await?;
    let mut out: Vec<FabricLoaderOption> = entries
        .into_iter()
        .map(|e| FabricLoaderOption {
            version: e.loader.version,
            stable: e.loader.stable,
        })
        .collect();
    out.sort_by(|a, b| b.stable.cmp(&a.stable));
    Ok(out)
}

/// Searches Modrinth for mods compatible with `mc_version`, `loader`, and optional `category`, supporting `offset` pagination.
pub async fn search_modrinth_mods(
    query: &str,
    mc_version: &str,
    loader: &str,
    category: Option<&str>,
    offset: u32,
) -> anyhow::Result<ModrinthSearchPage> {
    let mc = mc_version.trim();
    let mut facet_parts = vec![
        "[\"project_type:mod\"]".to_string(),
        format!("[\"categories:{loader}\"]"),
    ];
    if let Some(cat) = category.map(str::trim).filter(|c| !c.is_empty() && *c != "all") {
        facet_parts.push(format!("[\"categories:{cat}\"]"));
    }
    if !mc.is_empty() {
        facet_parts.push(format!("[\"versions:{mc}\"]"));
    }
    let facets = format!("[{}]", facet_parts.join(","));
    let offset_str = offset.to_string();

    let resp = http_client()?
        .get(format!("{MODRINTH_API_BASE}/search"))
        .query(&[
            ("query", query.trim()),
            ("facets", facets.as_str()),
            ("limit", "24"),
            ("offset", offset_str.as_str()),
            ("index", "downloads"),
        ])
        .send()
        .await?;

    if !resp.status().is_success() {
        anyhow::bail!("Modrinth search HTTP {}", resp.status());
    }

    let parsed: ModrinthSearchResponse = resp.json().await?;
    let hits = parsed
        .hits
        .into_iter()
        .map(|h| {
            let category = pick_primary_category(&h.display_categories, &h.categories);
            ModrinthSearchItem {
                project_id: h.project_id,
                slug: h.slug,
                title: h.title,
                description: h.description,
                icon_url: h.icon_url,
                downloads: h.downloads,
                author: h.author,
                category,
            }
        })
        .collect();
    Ok(ModrinthSearchPage {
        hits,
        total_hits: parsed.total_hits,
    })
}

/// Batch-fetches primary Modrinth category labels for a list of project slugs via `/v2/projects?ids=[...]`.
pub async fn fetch_modrinth_categories(slugs: &[String]) -> anyhow::Result<HashMap<String, String>> {
    let clean: Vec<String> = slugs
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if clean.is_empty() {
        return Ok(HashMap::new());
    }
    let client = http_client()?;
    let mut map = HashMap::new();
    for chunk in clean.chunks(50) {
        let ids_json = serde_json::to_string(chunk)?;
        let resp = client
            .get(format!("{MODRINTH_API_BASE}/projects"))
            .query(&[("ids", ids_json.as_str())])
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Modrinth projects HTTP {}", resp.status());
        }
        let items: Vec<ModrinthProjectSummaryRaw> = resp.json().await?;
        for item in items {
            if let Some(cat) = pick_primary_category(&[], &item.categories)
                && !item.slug.is_empty()
            {
                map.insert(item.slug, cat);
            }
        }
    }
    Ok(map)
}

/// Resolves transitive `required` Modrinth dependencies for `slug` on (`mc_version`, `loader`),
/// including direct version download metadata for manual download support.
pub async fn resolve_modrinth_dependencies(
    slug: &str,
    mc_version: &str,
    loader: &str,
) -> anyhow::Result<Vec<ResolvedModDependency>> {
    let client = http_client()?;
    let loaders_json = format!("[\"{loader}\"]");
    let versions_json = format!("[\"{}\"]", mc_version.trim());

    let mut visited = std::collections::HashSet::<String>::new();
    visited.insert(slug.trim().to_string());
    let mut queue = std::collections::VecDeque::<String>::new();
    queue.push_back(slug.trim().to_string());
    let mut dep_ids = Vec::<String>::new();
    let mut dep_ver_meta: HashMap<
        String,
        (Option<String>, Option<String>, Option<String>, Option<String>),
    > = HashMap::new();

    while let Some(current) = queue.pop_front() {
        if dep_ids.len() >= 15 && current != slug.trim() {
            continue;
        }
        let url = format!("{MODRINTH_API_BASE}/project/{current}/version");
        let Ok(resp) = client
            .get(&url)
            .query(&[
                ("loaders", loaders_json.as_str()),
                ("game_versions", versions_json.as_str()),
            ])
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(versions) = resp.json::<Vec<ModrinthVersionRaw>>().await else {
            continue;
        };
        let Some(first) = versions.into_iter().next() else {
            continue;
        };

        if current != slug.trim() {
            let primary = first
                .files
                .iter()
                .find(|f| f.primary)
                .or_else(|| first.files.first());
            dep_ver_meta.insert(
                current.clone(),
                (
                    Some(first.id.clone()),
                    Some(first.version_number.clone()),
                    primary.map(|f| f.filename.clone()),
                    primary
                        .map(|f| f.url.clone())
                        .filter(|u| !u.trim().is_empty()),
                ),
            );
        }

        if dep_ids.len() >= 15 {
            continue;
        }
        for dep in first.dependencies {
            if dep.dependency_type != "required" {
                continue;
            }
            if let Some(pid) = dep.project_id
                && visited.insert(pid.clone())
            {
                dep_ids.push(pid.clone());
                queue.push_back(pid);
                if dep_ids.len() >= 15 {
                    break;
                }
            }
        }
    }

    if dep_ids.is_empty() {
        return Ok(Vec::new());
    }

    let ids_json = serde_json::to_string(&dep_ids)?;
    let resp = client
        .get(format!("{MODRINTH_API_BASE}/projects"))
        .query(&[("ids", ids_json.as_str())])
        .send()
        .await?;
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    let details: Vec<ModrinthProjectDetailRaw> = resp.json().await?;
    let loader_lower = loader.trim().to_ascii_lowercase();
    Ok(details
        .into_iter()
        .filter(|d| {
            // Skip dependencies whose project metadata declares loaders that exclude the active loader
            // (e.g. combined [fabric, neoforge] releases listing `kotlin-lang-forge` as required).
            if !d.loaders.is_empty()
                && !d.loaders.iter().any(|l| l.eq_ignore_ascii_case(&loader_lower))
            {
                return false;
            }
            true
        })
        .map(|d| {
            let category = pick_primary_category(&[], &d.categories);
            let (version_id, version_number, filename, download_url) = dep_ver_meta
                .remove(&d.id)
                .or_else(|| dep_ver_meta.remove(&d.slug))
                .unwrap_or((None, None, None, None));
            ResolvedModDependency {
                project_id: d.id,
                slug: d.slug,
                title: d.title,
                description: d.description,
                icon_url: d.icon_url,
                downloads: d.downloads,
                category,
                version_id,
                version_number,
                filename,
                download_url,
            }
        })
        .collect())
}

fn project_supports_loader(loaders: &[String], loader_lower: &str) -> bool {
    loaders.is_empty() || loaders.iter().any(|l| l.eq_ignore_ascii_case(loader_lower))
}

/// Inspects `mods_to_launch` before handing them to `lighty-modsloader`.
/// Some multi-loader Modrinth releases (e.g. `[fabric, neoforge]`) mistakenly mark
/// Forge/NeoForge-only libraries (like `kotlin-lang-forge`) as `required` dependencies,
/// which makes `lighty-modsloader` abort the entire Fabric launch.
/// Any such mod is downloaded directly into `mods_dir` (reusing an existing valid `.jar`),
/// its incompatible non-loader dependencies are skipped, and its loader-compatible required
/// dependencies are kept in the returned launch queue.
pub async fn resolve_multiloader_dep_bypasses(
    mods_dir: &Path,
    mods_to_launch: Vec<(String, Option<String>)>,
    mc_version: &str,
    loader: &str,
) -> (Vec<(String, Option<String>)>, Vec<String>) {
    if mods_to_launch.is_empty() {
        return (mods_to_launch, Vec::new());
    }
    let Ok(client) = http_client() else {
        return (mods_to_launch, Vec::new());
    };
    let client = Arc::new(client);
    let sem = Arc::new(Semaphore::new(8));
    let loader_lower = loader.trim().to_ascii_lowercase();
    let loaders_json = format!("[\"{loader_lower}\"]");
    let versions_json = format!("[\"{}\"]", mc_version.trim());

    let mut handles = Vec::with_capacity(mods_to_launch.len());
    for (idx, (slug, opt_vid)) in mods_to_launch.iter().cloned().enumerate() {
        let client = Arc::clone(&client);
        let sem = Arc::clone(&sem);
        let loaders_json = loaders_json.clone();
        let versions_json = versions_json.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire().await.ok();
            let ver: Option<ModrinthVersionRaw> = if let Some(vid) = opt_vid {
                let url = format!("{MODRINTH_API_BASE}/version/{vid}");
                match client.get(&url).send().await {
                    Ok(r) if r.status().is_success() => r.json().await.ok(),
                    _ => None,
                }
            } else {
                let url = format!("{MODRINTH_API_BASE}/project/{slug}/version");
                match client
                    .get(&url)
                    .query(&[
                        ("loaders", loaders_json.as_str()),
                        ("game_versions", versions_json.as_str()),
                    ])
                    .send()
                    .await
                {
                    Ok(r) if r.status().is_success() => r
                        .json::<Vec<ModrinthVersionRaw>>()
                        .await
                        .ok()
                        .and_then(|v| v.into_iter().next()),
                    _ => None,
                }
            };
            (idx, ver)
        }));
    }

    let mut resolved_versions: HashMap<usize, ModrinthVersionRaw> = HashMap::new();
    let mut all_dep_ids: Vec<String> = Vec::new();
    let mut seen_dep_ids = std::collections::HashSet::<String>::new();

    for h in handles {
        if let Ok((idx, Some(ver))) = h.await {
            for dep in &ver.dependencies {
                if dep.dependency_type == "required"
                    && let Some(ref pid) = dep.project_id
                    && seen_dep_ids.insert(pid.clone())
                {
                    all_dep_ids.push(pid.clone());
                }
            }
            resolved_versions.insert(idx, ver);
        }
    }

    if all_dep_ids.is_empty() {
        return (mods_to_launch, Vec::new());
    }

    let mut dep_projects: HashMap<String, ModrinthProjectDetailRaw> = HashMap::new();
    for chunk in all_dep_ids.chunks(50) {
        let Ok(ids_json) = serde_json::to_string(chunk) else {
            continue;
        };
        let Ok(resp) = client
            .get(format!("{MODRINTH_API_BASE}/projects"))
            .query(&[("ids", ids_json.as_str())])
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        if let Ok(items) = resp.json::<Vec<ModrinthProjectDetailRaw>>().await {
            for item in items {
                dep_projects.insert(item.id.clone(), item);
            }
        }
    }

    let existing_slugs: std::collections::HashSet<String> = mods_to_launch
        .iter()
        .map(|(s, _)| s.to_ascii_lowercase())
        .collect();
    let mut queued_lower = existing_slugs;
    let mut kept_mods: Vec<(String, Option<String>)> = Vec::new();
    let mut logs: Vec<String> = Vec::new();

    for (idx, (slug, opt_vid)) in mods_to_launch.into_iter().enumerate() {
        let Some(ver) = resolved_versions.get(&idx) else {
            kept_mods.push((slug, opt_vid));
            continue;
        };

        let mut incompatible_deps: Vec<String> = Vec::new();
        let mut compatible_deps: Vec<(String, String)> = Vec::new();
        for dep in &ver.dependencies {
            if dep.dependency_type != "required" {
                continue;
            }
            let Some(ref pid) = dep.project_id else {
                continue;
            };
            if let Some(proj) = dep_projects.get(pid) {
                if !project_supports_loader(&proj.loaders, &loader_lower) {
                    incompatible_deps.push(proj.slug.clone());
                } else {
                    compatible_deps.push((proj.id.clone(), proj.slug.clone()));
                }
            }
        }

        if incompatible_deps.is_empty() {
            kept_mods.push((slug, opt_vid));
            continue;
        }

        // Download this mod directly into `mods_dir` so `lighty-modsloader` won't fail on non-loader deps.
        let primary = ver
            .files
            .iter()
            .find(|f| f.primary)
            .or_else(|| ver.files.first());
        let Some(file) = primary.filter(|f| !f.url.trim().is_empty()) else {
            kept_mods.push((slug, opt_vid));
            continue;
        };
        if validate_safe_filename(&file.filename).is_err() {
            kept_mods.push((slug, opt_vid));
            continue;
        }

        let target_path = mods_dir.join(&file.filename);
        let already_valid = std::fs::File::open(&target_path)
            .ok()
            .and_then(|f| zip::ZipArchive::new(f).ok())
            .is_some();

        let installed_ok = if already_valid {
            true
        } else {
            match client.get(&file.url).send().await {
                Ok(r) if r.status().is_success() => match r.bytes().await {
                    Ok(bytes) => {
                        let is_zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).is_ok();
                        if is_zip && std::fs::create_dir_all(mods_dir).is_ok() {
                            let tmp_path = mods_dir.join(format!("{}.tmp", file.filename));
                            if std::fs::write(&tmp_path, &bytes).is_ok() {
                                std::fs::rename(&tmp_path, &target_path).is_ok()
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    }
                    Err(_) => false,
                },
                _ => false,
            }
        };

        if installed_ok {
            logs.push(format!(
                "[Mods] Install langsung '{}' ({}) — melewati dependency non-{loader}: {}",
                slug,
                ver.version_number,
                incompatible_deps.join(", ")
            ));
            for (dep_id, dep_slug) in compatible_deps {
                let id_l = dep_id.to_ascii_lowercase();
                let slug_l = dep_slug.to_ascii_lowercase();
                if !queued_lower.contains(&id_l) && !queued_lower.contains(&slug_l) {
                    queued_lower.insert(slug_l);
                    kept_mods.push((dep_slug, None));
                }
            }
        } else {
            kept_mods.push((slug, opt_vid));
        }
    }

    (kept_mods, logs)
}

/// Checks Modrinth for newer compatible versions of each tracked mod `(slug, version_id, version_number, filename)`.
pub async fn check_modrinth_updates(
    mods_dir: &Path,
    items: &[(String, Option<String>, Option<String>, Option<String>)],
    mc_version: &str,
    loader: &str,
) -> anyhow::Result<Vec<ModUpdateInfo>> {
    let client = Arc::new(http_client()?);
    let sem = Arc::new(Semaphore::new(6));
    let loaders_json = format!("[\"{loader}\"]");
    let versions_json = format!("[\"{}\"]", mc_version.trim());

    let disk_files: Vec<String> = std::fs::read_dir(mods_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".jar") || n.ends_with(".jar.disabled"))
        .collect();
    let disk_files = Arc::new(disk_files);

    let mut handles = Vec::with_capacity(items.len());
    for (slug, pinned_id, pinned_num, tracked_filename) in items.iter().cloned() {
        let client = Arc::clone(&client);
        let sem = Arc::clone(&sem);
        let disk_files = Arc::clone(&disk_files);
        let loaders_json = loaders_json.clone();
        let versions_json = versions_json.clone();

        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire().await.ok();
            let url = format!("{MODRINTH_API_BASE}/project/{slug}/version");
            let resp = client
                .get(&url)
                .query(&[
                    ("loaders", loaders_json.as_str()),
                    ("game_versions", versions_json.as_str()),
                ])
                .send()
                .await
                .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let versions = resp.json::<Vec<ModrinthVersionRaw>>().await.ok()?;
            let latest = versions.first()?;
            let latest_file = latest
                .files
                .iter()
                .find(|f| f.primary)
                .or_else(|| latest.files.first())?;
            if latest_file.url.is_empty() {
                return None;
            }

            let mut matched_filename: Option<String> = None;
            let mut current_id = pinned_id.clone();
            let mut current_num = pinned_num.clone();

            if let Some(ref tracked_name) = tracked_filename {
                let clean_tracked = tracked_name
                    .strip_suffix(".disabled")
                    .unwrap_or(tracked_name)
                    .to_ascii_lowercase();
                matched_filename = disk_files
                    .iter()
                    .find(|n| {
                        let clean = n.strip_suffix(".disabled").unwrap_or(n).to_ascii_lowercase();
                        clean == clean_tracked
                    })
                    .cloned();
            }

            for disk_name in disk_files.iter() {
                let clean_disk = disk_name.strip_suffix(".disabled").unwrap_or(disk_name);
                if let Some(found_ver) = versions
                    .iter()
                    .find(|v| v.files.iter().any(|f| f.filename == clean_disk))
                {
                    if matched_filename.is_none() {
                        matched_filename = Some(disk_name.clone());
                    }
                    if current_id.is_none() {
                        current_id = Some(found_ver.id.clone());
                    }
                    if current_num.is_none() {
                        current_num = Some(found_ver.version_number.clone());
                    }
                    break;
                }
            }
            if matched_filename.is_none() {
                matched_filename = disk_files
                    .iter()
                    .find(|n| matches_mod_slug(&n.to_lowercase(), &slug))
                    .cloned();
            }

            let has_update = if let Some(ref cur_id) = current_id {
                cur_id != &latest.id
            } else if let Some(ref cur_num) = current_num {
                cur_num != &latest.version_number
            } else {
                false
            };

            Some(ModUpdateInfo {
                slug,
                installed_filename: matched_filename,
                current_version_id: current_id,
                current_version_number: current_num,
                latest_version_id: latest.id.clone(),
                latest_version_number: latest.version_number.clone(),
                latest_filename: latest_file.filename.clone(),
                latest_download_url: latest_file.url.clone(),
                has_update,
            })
        }));
    }

    let mut out = Vec::new();
    for h in handles {
        if let Ok(Some(info)) = h.await {
            out.push(info);
        }
    }
    Ok(out)
}

/// Backs up the existing mod `.jar` (if present) into `mods/.backup/` and downloads the updated `.jar`.
/// Returns the backed-up clean `.jar` filename if an existing file was backed up.
pub async fn apply_mod_update(
    mods_dir: &Path,
    current_filename: Option<&str>,
    download_url: &str,
    new_filename: &str,
    enabled: bool,
) -> anyhow::Result<Option<String>> {
    validate_safe_filename(new_filename)?;
    std::fs::create_dir_all(mods_dir)?;

    let bytes = http_client()?
        .get(download_url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    {
        let cursor = std::io::Cursor::new(&bytes);
        zip::ZipArchive::new(cursor)
            .map_err(|_| anyhow::anyhow!("File mod yang diunduh bukan arsip .jar yang valid."))?;
    }

    let mut backed_up_name: Option<String> = None;
    if let Some(cur) = current_filename {
        validate_safe_filename(cur)?;
        let cur_path = mods_dir.join(cur);
        if cur_path.is_file() {
            let backup_dir = mods_dir.join(".backup");
            std::fs::create_dir_all(&backup_dir)?;
            let clean_cur = cur.strip_suffix(".disabled").unwrap_or(cur);
            let backup_path = backup_dir.join(clean_cur);
            std::fs::copy(&cur_path, &backup_path)?;
            backed_up_name = Some(clean_cur.to_string());
        }
    }

    let target_name = if enabled {
        new_filename.to_string()
    } else {
        format!("{new_filename}.disabled")
    };
    let target_path = mods_dir.join(&target_name);
    let tmp_path = mods_dir.join(format!("{target_name}.tmp"));
    std::fs::write(&tmp_path, &bytes)?;
    std::fs::rename(&tmp_path, &target_path)?;

    if let Some(cur) = current_filename
        && cur != target_name
    {
        let old_path = mods_dir.join(cur);
        if old_path.is_file() {
            let _ = std::fs::remove_file(old_path);
        }
    }

    Ok(backed_up_name)
}

/// Restores a mod to its previous version from `mods/.backup/` (offline-capable) or by fetching `previous_version_id`.
pub async fn rollback_mod_file(
    mods_dir: &Path,
    slug: &str,
    current_filename: Option<&str>,
    previous_filename: Option<&str>,
    previous_version_id: Option<&str>,
    enabled: bool,
) -> anyhow::Result<String> {
    std::fs::create_dir_all(mods_dir)?;

    if let Some(cur) = current_filename {
        let base = cur.trim().strip_suffix(".disabled").unwrap_or(cur.trim());
        if !base.is_empty() && validate_safe_filename(base).is_ok() {
            for candidate in [base.to_string(), format!("{base}.disabled")] {
                let p = mods_dir.join(&candidate);
                if p.is_file() {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
    }

    if let Ok(entries) = std::fs::read_dir(mods_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if (name.ends_with(".jar") || name.ends_with(".jar.disabled"))
                && matches_mod_slug(&name.to_lowercase(), slug)
            {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    if let Some(prev_name) = previous_filename {
        validate_safe_filename(prev_name)?;
        let backup_path = mods_dir.join(".backup").join(prev_name);
        if backup_path.is_file() {
            let dst_name = if enabled {
                prev_name.to_string()
            } else {
                format!("{prev_name}.disabled")
            };
            let dst_path = mods_dir.join(&dst_name);
            std::fs::copy(&backup_path, &dst_path)?;
            return Ok(dst_name);
        }
    }

    let Some(ver_id) = previous_version_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        anyhow::bail!("Backup lokal maupun ID versi sebelumnya tidak ditemukan untuk '{slug}'.");
    };
    let url = format!("{MODRINTH_API_BASE}/version/{ver_id}");
    let ver: ModrinthVersionRaw = http_client()?
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let file = ver
        .files
        .iter()
        .find(|f| f.primary)
        .or_else(|| ver.files.first())
        .ok_or_else(|| anyhow::anyhow!("File Modrinth untuk versi '{ver_id}' tidak ditemukan."))?;
    validate_safe_filename(&file.filename)?;

    let bytes = http_client()?
        .get(&file.url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    {
        let cursor = std::io::Cursor::new(&bytes);
        zip::ZipArchive::new(cursor)
            .map_err(|_| anyhow::anyhow!("File rollback bukan arsip .jar yang valid."))?;
    }
    let dst_name = if enabled {
        file.filename.clone()
    } else {
        format!("{}.disabled", file.filename)
    };
    std::fs::write(mods_dir.join(&dst_name), &bytes)?;
    Ok(dst_name)
}

/// Scans `downloads_dir` for a finished, valid `.jar` matching `expected_filename` or `slug` / `mod_id`,
/// then moves it into `mods_dir` (copy+delete fallback for cross-drive moves).
/// Returns `Ok(Some(dest_filename))` when imported, or `Ok(None)` when not present yet.
pub fn import_dependency_from_downloads(
    downloads_dir: &Path,
    mods_dir: &Path,
    slug: &str,
    expected_filename: Option<&str>,
    enable: bool,
) -> anyhow::Result<Option<String>> {
    if !downloads_dir.exists() {
        return Ok(None);
    }

    let expected_lower = expected_filename
        .map(|s| {
            s.trim()
                .strip_suffix(".disabled")
                .unwrap_or(s.trim())
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty());
    let slug_norm = slug
        .to_ascii_lowercase()
        .replace(|c: char| !c.is_ascii_alphanumeric(), "");

    let mut exact_match: Option<(std::path::PathBuf, String)> = None;
    let mut fuzzy_match: Option<(std::path::PathBuf, String)> = None;

    for entry in std::fs::read_dir(downloads_dir)?.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".jar") {
            continue;
        }
        if validate_safe_filename(&name).is_err() {
            continue;
        }

        if let Some(ref exp) = expected_lower
            && lower == *exp
        {
            exact_match = Some((path, name));
            break;
        }

        if fuzzy_match.is_none() {
            let matches_prefix = matches_mod_slug(&lower, slug)
                && !lower.starts_with(&format!("{}-extra", slug.to_ascii_lowercase()))
                && !lower.starts_with(&format!("{}_extra", slug.to_ascii_lowercase()));
            if matches_prefix {
                fuzzy_match = Some((path, name));
            } else if !slug_norm.is_empty() {
                let meta = extract_jar_metadata(&path);
                if let Some(id) = meta.mod_id {
                    let id_norm = id
                        .to_ascii_lowercase()
                        .replace(|c: char| !c.is_ascii_alphanumeric(), "");
                    if !id_norm.is_empty() && id_norm == slug_norm {
                        fuzzy_match = Some((path, name));
                    }
                }
            }
        }
    }

    let Some((src_path, src_name)) = exact_match.or(fuzzy_match) else {
        return Ok(None);
    };

    // Verify archive integrity so partially downloaded files are never imported prematurely.
    let valid_zip = std::fs::File::open(&src_path)
        .ok()
        .and_then(|f| zip::ZipArchive::new(f).ok())
        .is_some();
    if !valid_zip {
        return Ok(None);
    }

    std::fs::create_dir_all(mods_dir)?;
    let dst_name = if enable {
        src_name.clone()
    } else {
        format!("{src_name}.disabled")
    };
    let dst_path = mods_dir.join(&dst_name);
    if dst_path.exists() {
        let _ = std::fs::remove_file(&dst_path);
    }
    if std::fs::rename(&src_path, &dst_path).is_err() {
        std::fs::copy(&src_path, &dst_path)?;
        let _ = std::fs::remove_file(&src_path);
    }
    Ok(Some(dst_name))
}

/// Batch-fetches Modrinth project icon URLs for multiple slugs in a single API call.
async fn fetch_modrinth_project_icons(client: &Client, slugs: &[String]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if slugs.is_empty() {
        return map;
    }
    let Ok(ids_json) = serde_json::to_string(slugs) else {
        return map;
    };
    let Ok(resp) = client
        .get(format!("{MODRINTH_API_BASE}/projects"))
        .query(&[("ids", ids_json.as_str())])
        .send()
        .await
    else {
        return map;
    };
    if !resp.status().is_success() {
        return map;
    }
    let Ok(projects) = resp.json::<Vec<ModrinthProjectSummaryRaw>>().await else {
        return map;
    };
    for p in projects {
        if let Some(icon) = p.icon_url.filter(|u| !u.trim().is_empty()) {
            if !p.slug.is_empty() {
                map.insert(p.slug.to_ascii_lowercase(), icon.clone());
            }
            if !p.id.is_empty() {
                map.insert(p.id.to_ascii_lowercase(), icon);
            }
        }
    }
    map
}

/// Fetches available Modrinth versions for a given project slug & loader (optionally filtered by MC version).
pub async fn fetch_modrinth_versions(
    slug: &str,
    mc_version: &str,
    loader: &str,
    filter_mc_version: bool,
) -> anyhow::Result<Vec<ModrinthVersionItem>> {
    let clean_slug = slug.trim();
    if clean_slug.is_empty() {
        return Ok(Vec::new());
    }
    let loaders_json = format!("[\"{loader}\"]");
    let mc = mc_version.trim();
    let versions_json = format!("[\"{mc}\"]");

    let url = format!("{MODRINTH_API_BASE}/project/{clean_slug}/version");
    let mut req = http_client()?.get(&url).query(&[("loaders", loaders_json.as_str())]);
    if filter_mc_version && !mc.is_empty() {
        req = req.query(&[("game_versions", versions_json.as_str())]);
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("Modrinth versions HTTP {}", resp.status());
    }

    let raw: Vec<ModrinthVersionRaw> = resp.json().await?;
    Ok(raw
        .into_iter()
        .take(80)
        .map(|v| {
            let primary = v
                .files
                .iter()
                .find(|f| f.primary)
                .or_else(|| v.files.first());
            ModrinthVersionItem {
                id: v.id,
                name: if v.name.trim().is_empty() {
                    v.version_number.clone()
                } else {
                    v.name
                },
                version_number: v.version_number,
                version_type: if v.version_type.trim().is_empty() {
                    "release".to_string()
                } else {
                    v.version_type
                },
                game_versions: v.game_versions,
                loaders: v.loaders,
                date_published: v.date_published,
                downloads: v.downloads,
                filename: primary.map(|f| f.filename.clone()),
                file_size: primary.map(|f| f.size).unwrap_or(0),
            }
        })
        .collect())
}

/// Concurrently checks whether each Modrinth slug has a release matching `mc_version` + `loader`,
/// and batch-resolves project icons so every default & extra mod displays its official Modrinth icon.
pub async fn check_modrinth_compat(
    slugs: &[String],
    mc_version: &str,
    loader: &str,
) -> anyhow::Result<Vec<ModCompatInfo>> {
    let client = Arc::new(http_client()?);
    let sem = Arc::new(Semaphore::new(6));
    let loaders_json = format!("[\"{loader}\"]");
    let versions_json = format!("[\"{}\"]", mc_version.trim());

    let icons_client = Arc::clone(&client);
    let icons_slugs = slugs.to_vec();
    let icons_handle = tokio::spawn(async move {
        fetch_modrinth_project_icons(&icons_client, &icons_slugs).await
    });

    let mut handles = Vec::with_capacity(slugs.len());
    for slug in slugs.iter().cloned() {
        let client = Arc::clone(&client);
        let sem = Arc::clone(&sem);
        let loaders_json = loaders_json.clone();
        let versions_json = versions_json.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire().await.ok();
            let url = format!("{MODRINTH_API_BASE}/project/{slug}/version");
            let res = client
                .get(&url)
                .query(&[
                    ("loaders", loaders_json.as_str()),
                    ("game_versions", versions_json.as_str()),
                ])
                .send()
                .await;

            match res {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(versions) = resp.json::<Vec<ModrinthVersionRaw>>().await
                        && let Some(first) = versions.into_iter().next()
                    {
                        let filename = first
                            .files
                            .iter()
                            .find(|f| f.primary)
                            .or_else(|| first.files.first())
                            .map(|f| f.filename.clone());
                        return ModCompatInfo {
                            slug,
                            compatible: true,
                            version_id: Some(first.id),
                            version_number: Some(first.version_number),
                            filename,
                            icon_url: None,
                        };
                    }
                    ModCompatInfo {
                        slug,
                        compatible: false,
                        version_id: None,
                        version_number: None,
                        filename: None,
                        icon_url: None,
                    }
                }
                _ => ModCompatInfo {
                    slug,
                    compatible: false,
                    version_id: None,
                    version_number: None,
                    filename: None,
                    icon_url: None,
                },
            }
        }));
    }

    let icons_map = icons_handle.await.unwrap_or_default();
    let mut out = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(mut info) = h.await {
            info.icon_url = icons_map.get(&info.slug.to_ascii_lowercase()).cloned();
            out.push(info);
        }
    }
    Ok(out)
}

#[derive(Default)]
struct JarMetadata {
    icon_data_url: Option<String>,
    mod_id: Option<String>,
    version: Option<String>,
}

/// Extracts embedded icon, mod id, and version from a `.jar` (or `.jar.disabled`) archive in a single pass.
fn extract_jar_metadata(jar_path: &Path) -> JarMetadata {
    use std::io::Read;
    let mut meta = JarMetadata::default();
    let Ok(file) = std::fs::File::open(jar_path) else {
        return meta;
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return meta;
    };

    let mut icon_path: Option<String> = None;

    // 1. Try Fabric: `fabric.mod.json` -> id, version, icon
    if let Ok(f) = archive.by_name("fabric.mod.json") {
        let mut raw = String::new();
        if f.take(64 * 1024).read_to_string(&mut raw).is_ok()
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            if let Some(id) = val.get("id").and_then(|v| v.as_str()).map(str::trim)
                && !id.is_empty()
            {
                meta.mod_id = Some(id.to_string());
            }
            if let Some(ver) = val.get("version").and_then(|v| v.as_str()).map(str::trim)
                && !ver.is_empty()
                && !ver.contains("${")
            {
                meta.version = Some(ver.to_string());
            }
            if let Some(s) = val.get("icon").and_then(|v| v.as_str()) {
                icon_path = Some(s.to_string());
            } else if let Some(obj) = val.get("icon").and_then(|v| v.as_object()) {
                icon_path = obj
                    .values()
                    .filter_map(|v| v.as_str())
                    .next()
                    .map(|s| s.to_string());
            }
        }
    }

    // 2. Try Quilt: `quilt.mod.json` -> quilt_loader.{id, version, metadata.icon}
    if (icon_path.is_none() || meta.mod_id.is_none() || meta.version.is_none())
        && let Ok(f) = archive.by_name("quilt.mod.json")
    {
        let mut raw = String::new();
        if f.take(64 * 1024).read_to_string(&mut raw).is_ok()
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            if meta.mod_id.is_none()
                && let Some(id) = val
                    .pointer("/quilt_loader/id")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                && !id.is_empty()
            {
                meta.mod_id = Some(id.to_string());
            }
            if meta.version.is_none()
                && let Some(ver) = val
                    .pointer("/quilt_loader/version")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                && !ver.is_empty()
                && !ver.contains("${")
            {
                meta.version = Some(ver.to_string());
            }
            if icon_path.is_none() {
                let icon_val = val.pointer("/quilt_loader/metadata/icon");
                if let Some(s) = icon_val.and_then(|v| v.as_str()) {
                    icon_path = Some(s.to_string());
                } else if let Some(obj) = icon_val.and_then(|v| v.as_object()) {
                    icon_path = obj
                        .values()
                        .filter_map(|v| v.as_str())
                        .next()
                        .map(|s| s.to_string());
                }
            }
        }
    }

    // 3. Try Forge / NeoForge: `META-INF/neoforge.mods.toml` or `META-INF/mods.toml`
    if icon_path.is_none() || meta.mod_id.is_none() || meta.version.is_none() {
        for toml_name in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
            if let Ok(f) = archive.by_name(toml_name) {
                let mut raw = String::new();
                if f.take(64 * 1024).read_to_string(&mut raw).is_ok() {
                    for line in raw.lines() {
                        let trimmed = line.trim();
                        if let Some((lhs, rhs)) = trimmed.split_once('=') {
                            let key = lhs.trim();
                            let cleaned = rhs.trim().trim_matches('"').trim_matches('\'');
                            if cleaned.is_empty() {
                                continue;
                            }
                            if key == "logoFile" && icon_path.is_none() {
                                icon_path = Some(cleaned.to_string());
                            } else if key == "modId" && meta.mod_id.is_none() {
                                meta.mod_id = Some(cleaned.to_string());
                            } else if key == "version"
                                && meta.version.is_none()
                                && !cleaned.contains("${")
                            {
                                meta.version = Some(cleaned.to_string());
                            }
                        }
                    }
                }
                if icon_path.is_some() && meta.mod_id.is_some() && meta.version.is_some() {
                    break;
                }
            }
        }
    }

    if let Some(raw_path) = icon_path {
        let candidate = raw_path.trim_start_matches('/').to_string();
        if !candidate.is_empty()
            && let Ok(mut img_entry) = archive.by_name(&candidate)
            && img_entry.size() <= 256 * 1024
        {
            let mut bytes = Vec::with_capacity(img_entry.size() as usize);
            if img_entry.read_to_end(&mut bytes).is_ok() {
                let mime = if candidate.to_ascii_lowercase().ends_with(".webp") {
                    "image/webp"
                } else if candidate.to_ascii_lowercase().ends_with(".jpg")
                    || candidate.to_ascii_lowercase().ends_with(".jpeg")
                {
                    "image/jpeg"
                } else {
                    "image/png"
                };
                meta.icon_data_url = Some(format!(
                    "data:{mime};base64,{}",
                    crate::screenshots::encode_base64(&bytes)
                ));
            }
        }
    }

    meta
}

/// Lists all `.jar` and `.jar.disabled` mods inside `<game_dir>/mods`.
pub fn list_installed_mods(mods_dir: &Path) -> anyhow::Result<Vec<InstalledModFile>> {
    if !mods_dir.exists() {
        return Ok(Vec::new());
    }
    let mut list = Vec::new();
    for entry in std::fs::read_dir(mods_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let enabled = if name.ends_with(".jar") {
            true
        } else if name.ends_with(".jar.disabled") {
            false
        } else {
            continue;
        };
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let meta = extract_jar_metadata(&path);
        list.push(InstalledModFile {
            filename: name,
            enabled,
            size_bytes,
            icon_data_url: meta.icon_data_url,
            mod_id: meta.mod_id,
            version: meta.version,
        });
    }
    list.sort_by(|a, b| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()));
    Ok(list)
}

/// Renames a local mod between `.jar` and `.jar.disabled` (ATLauncher style toggle).
pub fn toggle_installed_mod(
    mods_dir: &Path,
    filename: &str,
    enable: bool,
) -> anyhow::Result<String> {
    validate_safe_filename(filename)?;
    let src = mods_dir.join(filename);
    if !src.exists() {
        anyhow::bail!("File mod tidak ditemukan: {filename}");
    }

    let new_name = if enable {
        filename
            .strip_suffix(".disabled")
            .unwrap_or(filename)
            .to_string()
    } else if filename.ends_with(".jar") {
        format!("{filename}.disabled")
    } else {
        filename.to_string()
    };

    if new_name != filename {
        let dst = mods_dir.join(&new_name);
        std::fs::rename(src, dst)?;
    }
    Ok(new_name)
}

pub fn delete_installed_mod(mods_dir: &Path, filename: &str) -> anyhow::Result<()> {
    validate_safe_filename(filename)?;
    let path = mods_dir.join(filename);
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// Surgically removes exact stale `.jar` / `.jar.disabled` files belonging to a specific Modrinth
/// project when switching a mod's pinned version, without touching unrelated mods.
pub fn cleanup_mod_files(
    mods_dir: &Path,
    stale_filenames: &[String],
    keep_filename: Option<&str>,
) -> anyhow::Result<usize> {
    if !mods_dir.exists() {
        return Ok(0);
    }
    let keep_lower = keep_filename
        .map(|s| s.trim().strip_suffix(".disabled").unwrap_or(s.trim()).to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut removed = 0usize;
    for raw in stale_filenames {
        let base = raw.trim().strip_suffix(".disabled").unwrap_or(raw.trim());
        if base.is_empty() || validate_safe_filename(base).is_err() {
            continue;
        }
        if keep_lower.as_deref() == Some(base.to_ascii_lowercase().as_str()) {
            continue;
        }
        for candidate in [base.to_string(), format!("{base}.disabled")] {
            let path = mods_dir.join(&candidate);
            if path.is_file() && std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    Ok(removed)
}

/// Disables any `.jar` on disk matching disabled default mod slugs (or re-enables `.jar.disabled`).
pub fn sync_mod_toggles_on_disk(
    mods_dir: &Path,
    enabled_slugs: &[String],
    disabled_slugs: &[String],
) -> anyhow::Result<()> {
    if !mods_dir.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(mods_dir)? {
        let entry = entry?;
        if !entry.path().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_lowercase();

        if lower.ends_with(".jar")
            && disabled_slugs
                .iter()
                .any(|slug| matches_mod_slug(&lower, slug))
        {
            let _ = toggle_installed_mod(mods_dir, &name, false);
        } else if lower.ends_with(".jar.disabled")
            && enabled_slugs
                .iter()
                .any(|slug| matches_mod_slug(&lower, slug))
        {
            let _ = toggle_installed_mod(mods_dir, &name, true);
        }
    }
    Ok(())
}

fn matches_mod_slug(filename_lower: &str, slug: &str) -> bool {
    let s = slug.to_lowercase();
    let s_compact = s.replace('-', "");
    filename_lower.starts_with(&format!("{s}-"))
        || filename_lower.starts_with(&format!("{s}_"))
        || filename_lower.starts_with(&format!("{s_compact}-"))
        || filename_lower.starts_with(&format!("{s_compact}_"))
        || filename_lower == format!("{s}.jar")
        || filename_lower == format!("{s}.jar.disabled")
}

fn validate_safe_filename(filename: &str) -> anyhow::Result<()> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        anyhow::bail!("Nama file tidak valid");
    }
    Ok(())
}

// ============================================================================
// Resource Packs & Shader Packs Manager (Modrinth + Local Folder)
// ============================================================================

fn strip_mc_color_codes(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            let _ = chars.next();
            continue;
        }
        out.push(c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_mcmeta_description(val: &serde_json::Value) -> Option<String> {
    fn collect_text(v: &serde_json::Value, out: &mut String) {
        match v {
            serde_json::Value::String(s) => out.push_str(s),
            serde_json::Value::Object(map) => {
                if let Some(t) = map.get("text").and_then(|x| x.as_str()) {
                    out.push_str(t);
                }
                if let Some(extra) = map.get("extra") {
                    collect_text(extra, out);
                }
            }
            serde_json::Value::Array(arr) => {
                for item in arr {
                    collect_text(item, out);
                }
            }
            _ => {}
        }
    }
    let desc_val = val.pointer("/pack/description")?;
    let mut buf = String::new();
    collect_text(desc_val, &mut buf);
    let cleaned = strip_mc_color_codes(&buf);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn extract_pack_metadata(pack_path: &Path) -> (Option<String>, Option<String>) {
    use std::io::Read;
    if pack_path.is_dir() {
        let icon = std::fs::read(pack_path.join("pack.png"))
            .ok()
            .filter(|b| !b.is_empty() && b.len() <= 256 * 1024)
            .map(|b| format!("data:image/png;base64,{}", crate::screenshots::encode_base64(&b)));
        let desc = std::fs::read_to_string(pack_path.join("pack.mcmeta"))
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| extract_mcmeta_description(&v));
        return (icon, desc);
    }

    let Ok(file) = std::fs::File::open(pack_path) else {
        return (None, None);
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return (None, None);
    };

    let mut icon_data_url = None;
    if let Ok(mut img) = archive.by_name("pack.png")
        && img.size() <= 256 * 1024
    {
        let mut bytes = Vec::with_capacity(img.size() as usize);
        if img.read_to_end(&mut bytes).is_ok() && !bytes.is_empty() {
            icon_data_url = Some(format!(
                "data:image/png;base64,{}",
                crate::screenshots::encode_base64(&bytes)
            ));
        }
    }

    let mut description = None;
    if let Ok(meta_file) = archive.by_name("pack.mcmeta") {
        let mut raw = String::new();
        if meta_file.take(64 * 1024).read_to_string(&mut raw).is_ok()
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            description = extract_mcmeta_description(&val);
        }
    }

    (icon_data_url, description)
}

/// Lists `.zip`, `.zip.disabled`, and unzipped folder packs inside `resourcepacks/` or `shaderpacks/`.
pub fn list_installed_packs(packs_dir: &Path) -> anyhow::Result<Vec<InstalledPackFile>> {
    if !packs_dir.exists() {
        return Ok(Vec::new());
    }
    let mut list = Vec::new();
    for entry in std::fs::read_dir(packs_dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            let (icon_data_url, description) = extract_pack_metadata(&path);
            list.push(InstalledPackFile {
                filename: name,
                enabled: true,
                size_bytes: 0,
                is_dir: true,
                icon_data_url,
                description,
            });
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let enabled = if lower.ends_with(".zip") {
            true
        } else if lower.ends_with(".zip.disabled") {
            false
        } else {
            continue;
        };
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let (icon_data_url, description) = extract_pack_metadata(&path);
        list.push(InstalledPackFile {
            filename: name,
            enabled,
            size_bytes,
            is_dir: false,
            icon_data_url,
            description,
        });
    }
    list.sort_by(|a, b| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()));
    Ok(list)
}

/// Renames a local pack between `.zip` and `.zip.disabled`.
pub fn toggle_installed_pack(
    packs_dir: &Path,
    filename: &str,
    enable: bool,
) -> anyhow::Result<String> {
    validate_safe_filename(filename)?;
    let src = packs_dir.join(filename);
    if !src.is_file() {
        anyhow::bail!("File pack tidak ditemukan: {filename}");
    }
    let lower = filename.to_ascii_lowercase();
    let new_name = if enable {
        if lower.ends_with(".disabled") {
            filename[..filename.len() - ".disabled".len()].to_string()
        } else {
            filename.to_string()
        }
    } else if lower.ends_with(".zip") {
        format!("{filename}.disabled")
    } else {
        filename.to_string()
    };

    if new_name != filename {
        std::fs::rename(src, packs_dir.join(&new_name))?;
    }
    Ok(new_name)
}

/// Deletes a local pack `.zip`, `.zip.disabled`, or unzipped pack folder.
pub fn delete_installed_pack(packs_dir: &Path, filename: &str) -> anyhow::Result<()> {
    validate_safe_filename(filename)?;
    let path = packs_dir.join(filename);
    if path.is_file() {
        std::fs::remove_file(path)?;
    } else if path.is_dir() {
        std::fs::remove_dir_all(path)?;
    }
    Ok(())
}

/// Searches Modrinth for `resourcepack` or `shader` projects compatible with `mc_version`.
pub async fn search_modrinth_packs(
    query: &str,
    mc_version: &str,
    project_type: &str,
    category: Option<&str>,
    offset: u32,
    filter_mc_version: bool,
) -> anyhow::Result<ModrinthSearchPage> {
    let ptype = match project_type.trim().to_ascii_lowercase().as_str() {
        "shader" | "shaders" | "shaderpack" => "shader",
        _ => "resourcepack",
    };
    let mc = mc_version.trim();
    let mut facet_parts = vec![format!("[\"project_type:{ptype}\"]")];
    if ptype == "shader" {
        facet_parts.push("[\"categories:iris\"]".to_string());
    }
    if let Some(cat) = category.map(str::trim).filter(|c| !c.is_empty() && *c != "all") {
        facet_parts.push(format!("[\"categories:{cat}\"]"));
    }
    if filter_mc_version && !mc.is_empty() {
        facet_parts.push(format!("[\"versions:{mc}\"]"));
    }
    let facets = format!("[{}]", facet_parts.join(","));
    let offset_str = offset.to_string();

    let resp = http_client()?
        .get(format!("{MODRINTH_API_BASE}/search"))
        .query(&[
            ("query", query.trim()),
            ("facets", facets.as_str()),
            ("limit", "24"),
            ("offset", offset_str.as_str()),
            ("index", "downloads"),
        ])
        .send()
        .await?;

    if !resp.status().is_success() {
        anyhow::bail!("Modrinth pack search HTTP {}", resp.status());
    }

    let parsed: ModrinthSearchResponse = resp.json().await?;
    let hits = parsed
        .hits
        .into_iter()
        .map(|h| {
            let category = pick_primary_category(&h.display_categories, &h.categories);
            ModrinthSearchItem {
                project_id: h.project_id,
                slug: h.slug,
                title: h.title,
                description: h.description,
                icon_url: h.icon_url,
                downloads: h.downloads,
                author: h.author,
                category,
            }
        })
        .collect();
    Ok(ModrinthSearchPage {
        hits,
        total_hits: parsed.total_hits,
    })
}

/// Downloads and installs the best matching Modrinth version for a Resource Pack or Shader Pack
/// into `packs_dir` (validating that it is a valid `.zip` archive).
pub async fn install_modrinth_pack(
    packs_dir: &Path,
    slug: &str,
    mc_version: &str,
    project_type: &str,
) -> anyhow::Result<String> {
    let clean_slug = slug.trim();
    if clean_slug.is_empty() {
        anyhow::bail!("Slug pack tidak valid.");
    }
    let client = http_client()?;
    let url = format!("{MODRINTH_API_BASE}/project/{clean_slug}/version");
    let mc = mc_version.trim();

    let mut versions: Vec<ModrinthVersionRaw> = Vec::new();
    if !mc.is_empty() {
        let versions_json = format!("[\"{mc}\"]");
        if let Ok(resp) = client
            .get(&url)
            .query(&[("game_versions", versions_json.as_str())])
            .send()
            .await
            && resp.status().is_success()
            && let Ok(list) = resp.json::<Vec<ModrinthVersionRaw>>().await
        {
            versions = list;
        }
    }

    // Fallback to latest available version when exact MC tag isn't listed (very common for shaders/resource packs).
    if versions.is_empty() {
        let resp = client.get(&url).send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("Modrinth versions HTTP {}", resp.status());
        }
        versions = resp.json().await?;
    }

    let prefer_iris = project_type.eq_ignore_ascii_case("shader");
    let chosen = if prefer_iris {
        versions
            .iter()
            .find(|v| v.loaders.iter().any(|l| l.eq_ignore_ascii_case("iris")))
            .or_else(|| versions.first())
    } else {
        versions.first()
    }
    .ok_or_else(|| anyhow::anyhow!("Tidak ditemukan file unduhan untuk '{clean_slug}'."))?;

    let file = chosen
        .files
        .iter()
        .find(|f| f.primary)
        .or_else(|| chosen.files.first())
        .ok_or_else(|| anyhow::anyhow!("Versi '{clean_slug}' tidak memiliki file arsip."))?;
    validate_safe_filename(&file.filename)?;
    if file.url.trim().is_empty() {
        anyhow::bail!("URL unduhan tidak tersedia untuk '{}'.", file.filename);
    }

    let bytes = client
        .get(&file.url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    {
        let cursor = std::io::Cursor::new(&bytes);
        zip::ZipArchive::new(cursor)
            .map_err(|_| anyhow::anyhow!("File yang diunduh bukan arsip .zip yang valid."))?;
    }

    std::fs::create_dir_all(packs_dir)?;
    let target = packs_dir.join(&file.filename);
    let tmp = packs_dir.join(format!("{}.tmp", file.filename));
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &target)?;

    // If a disabled copy with the same name existed, remove it so there's no duplicate.
    let disabled_dup = packs_dir.join(format!("{}.disabled", file.filename));
    if disabled_dup.is_file() {
        let _ = std::fs::remove_file(disabled_dup);
    }

    Ok(file.filename.clone())
}

// ============================================================================
// Export / Import Instance Preset (.mrpack / .zip)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PumpkinPresetManifest {
    pub format_version: u32,
    pub name: String,
    pub minecraft_version: String,
    pub loader_mode: crate::config::LoaderMode,
    #[serde(default)]
    pub fabric_loader_version: String,
    #[serde(default = "default_preset_ram")]
    pub ram_mb: u32,
    #[serde(default)]
    pub server_address: String,
    #[serde(default)]
    pub auto_join_server: bool,
    #[serde(default)]
    pub default_mods: Vec<crate::config::ModToggleItem>,
    #[serde(default)]
    pub extra_modrinth_mods: Vec<crate::config::ModToggleItem>,
}

fn default_preset_ram() -> u32 {
    2048
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ModrinthPackIndex {
    #[serde(rename = "formatVersion")]
    pub format_version: u32,
    pub game: String,
    #[serde(rename = "versionId")]
    pub version_id: String,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub files: Vec<ModrinthPackFile>,
    #[serde(default)]
    pub dependencies: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ModrinthPackFile {
    pub path: String,
    #[serde(default)]
    pub hashes: HashMap<String, String>,
    #[serde(default)]
    pub downloads: Vec<String>,
    #[serde(rename = "fileSize", default)]
    pub file_size: u64,
}

fn sanitize_relative_zip_path(raw: &str) -> Option<std::path::PathBuf> {
    let norm = raw.replace('\\', "/");
    let mut out = std::path::PathBuf::new();
    for part in norm.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') {
            return None;
        }
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn add_dir_to_zip_overrides<W: std::io::Write + std::io::Seek>(
    zw: &mut zip::ZipWriter<W>,
    src_dir: &Path,
    zip_prefix: &str,
    budget_bytes: &mut u64,
    files_added: &mut usize,
) -> anyhow::Result<()> {
    use std::io::Write;
    if !src_dir.is_dir() {
        return Ok(());
    }
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let mut stack = vec![(src_dir.to_path_buf(), zip_prefix.to_string())];
    while let Some((dir, prefix)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let rel = format!("{prefix}/{name}");
            if path.is_dir() {
                stack.push((path, rel));
            } else if path.is_file() {
                let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                if len == 0 || len > *budget_bytes {
                    continue;
                }
                if let Ok(bytes) = std::fs::read(&path) {
                    zw.start_file(&rel, opts)?;
                    zw.write_all(&bytes)?;
                    *budget_bytes = budget_bytes.saturating_sub(len);
                    *files_added += 1;
                }
            }
        }
    }
    Ok(())
}

/// Exports a Java `InstanceProfile` into a Modrinth-compatible `.mrpack` archive inside `out_dir`,
/// embedding both `modrinth.index.json` (for Modrinth/Prism/ATLauncher compatibility) and
/// `pumpkin_preset.json` (for exact Pumpkin Launcher import), plus optional `config/` overrides.
pub fn export_instance_preset_to_dir(
    inst: &crate::config::InstanceProfile,
    instance_dir: &Path,
    out_dir: &Path,
    include_configs: bool,
) -> anyhow::Result<ExportPresetResult> {
    use std::io::Write;

    std::fs::create_dir_all(out_dir)?;
    let safe_base: String = inst
        .name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let safe_base = if safe_base.is_empty() {
        inst.id.clone()
    } else {
        safe_base
    };
    let safe_mc: String = inst
        .minecraft_version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
        .collect();
    let filename = format!("{safe_base}-mc{safe_mc}.mrpack");
    let out_path = out_dir.join(&filename);

    let preset = PumpkinPresetManifest {
        format_version: 1,
        name: inst.name.clone(),
        minecraft_version: inst.minecraft_version.clone(),
        loader_mode: inst.loader_mode,
        fabric_loader_version: inst.fabric_loader_version.clone(),
        ram_mb: inst.ram_mb,
        server_address: inst.server_address.clone(),
        auto_join_server: inst.auto_join_server,
        default_mods: inst.default_mods.clone(),
        extra_modrinth_mods: inst.extra_modrinth_mods.clone(),
    };

    let mut deps = HashMap::new();
    deps.insert("minecraft".to_string(), inst.minecraft_version.clone());
    if inst.loader_mode == crate::config::LoaderMode::Fabric {
        let fabric_ver = if inst.fabric_loader_version.trim().is_empty() {
            "0.16.10".to_string()
        } else {
            inst.fabric_loader_version.clone()
        };
        deps.insert("fabric-loader".to_string(), fabric_ver);
    }

    let enabled_mods_count = inst
        .default_mods
        .iter()
        .chain(&inst.extra_modrinth_mods)
        .filter(|m| m.enabled)
        .count();

    let mrpack_index = ModrinthPackIndex {
        format_version: 1,
        game: "minecraft".to_string(),
        version_id: "1.0.0".to_string(),
        name: inst.name.clone(),
        summary: format!(
            "Exported from Pumpkin Launcher (MC {}, {:?}, {} enabled mods)",
            inst.minecraft_version, inst.loader_mode, enabled_mods_count
        ),
        files: Vec::new(),
        dependencies: deps,
    };

    let file = std::fs::File::create(&out_path)?;
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let index_json = serde_json::to_vec_pretty(&mrpack_index)?;
    zw.start_file("modrinth.index.json", opts)?;
    zw.write_all(&index_json)?;

    let preset_json = serde_json::to_vec_pretty(&preset)?;
    zw.start_file("pumpkin_preset.json", opts)?;
    zw.write_all(&preset_json)?;

    let mut files_count = 2usize;
    if include_configs {
        let mut budget: u64 = 40 * 1024 * 1024; // cap overrides at 40 MB
        add_dir_to_zip_overrides(
            &mut zw,
            &instance_dir.join("config"),
            "overrides/config",
            &mut budget,
            &mut files_count,
        )?;
    }

    zw.finish()?;
    let size_bytes = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);

    Ok(ExportPresetResult {
        path: out_path.to_string_lossy().into_owned(),
        filename,
        mods_count: enabled_mods_count,
        files_count,
        size_bytes,
    })
}

/// Imports a `.mrpack` or `.zip` preset into `cfg` + `instances_root`, creating a new Java instance.
/// Supports both native Pumpkin presets (`pumpkin_preset.json`) and standard Modrinth `.mrpack` archives.
pub async fn import_instance_preset_bytes(
    cfg: &mut crate::config::LauncherConfig,
    instances_root: &Path,
    archive_bytes: &[u8],
    fallback_name: &str,
) -> anyhow::Result<(String, String, usize, usize)> {
    use std::io::Read;

    let cursor = std::io::Cursor::new(archive_bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|_| anyhow::anyhow!("File preset bukan arsip .mrpack / .zip yang valid."))?;

    let mut pumpkin_preset: Option<PumpkinPresetManifest> = None;
    if let Ok(mut f) = archive.by_name("pumpkin_preset.json") {
        let mut raw = String::new();
        if f.read_to_string(&mut raw).is_ok() {
            pumpkin_preset = serde_json::from_str(&raw).ok();
        }
    }

    let mut mrpack_index: Option<ModrinthPackIndex> = None;
    if let Ok(mut f) = archive.by_name("modrinth.index.json") {
        let mut raw = String::new();
        if f.read_to_string(&mut raw).is_ok() {
            mrpack_index = serde_json::from_str(&raw).ok();
        }
    }

    if pumpkin_preset.is_none() && mrpack_index.is_none() {
        anyhow::bail!(
            "Arsip tidak berisi pumpkin_preset.json maupun modrinth.index.json."
        );
    }

    let mut new_inst = crate::config::InstanceProfile::default_pumpkincraft();
    new_inst.is_default = false;
    new_inst.pinned = false;
    new_inst.last_played_ms = None;

    let mut imported_mods_count = 0usize;

    if let Some(p) = pumpkin_preset {
        let base_name = if p.name.trim().is_empty() {
            fallback_name.trim().to_string()
        } else {
            p.name.trim().to_string()
        };
        new_inst.name = if base_name.is_empty() {
            "Imported Preset".to_string()
        } else {
            base_name
        };
        if !p.minecraft_version.trim().is_empty() {
            new_inst.minecraft_version = p.minecraft_version;
        }
        new_inst.loader_mode = p.loader_mode;
        new_inst.fabric_loader_version = p.fabric_loader_version;
        new_inst.ram_mb = p.ram_mb.clamp(1024, 32768);
        new_inst.server_address = p.server_address;
        new_inst.auto_join_server = p.auto_join_server;
        new_inst.auto_register_server = !new_inst.server_address.trim().is_empty();
        if !p.default_mods.is_empty() {
            new_inst.default_mods = p.default_mods;
        }
        new_inst.extra_modrinth_mods = p.extra_modrinth_mods;
        imported_mods_count = new_inst
            .default_mods
            .iter()
            .chain(&new_inst.extra_modrinth_mods)
            .filter(|m| m.enabled)
            .count();
    } else if let Some(ref idx) = mrpack_index {
        let base_name = if idx.name.trim().is_empty() {
            fallback_name.trim().to_string()
        } else {
            idx.name.trim().to_string()
        };
        new_inst.name = if base_name.is_empty() {
            "Imported Modpack".to_string()
        } else {
            base_name
        };
        if let Some(mc) = idx.dependencies.get("minecraft").filter(|s| !s.trim().is_empty()) {
            new_inst.minecraft_version = mc.clone();
        }
        if let Some(fl) = idx
            .dependencies
            .get("fabric-loader")
            .filter(|s| !s.trim().is_empty())
        {
            new_inst.loader_mode = crate::config::LoaderMode::Fabric;
            new_inst.fabric_loader_version = fl.clone();
        } else {
            new_inst.loader_mode = crate::config::LoaderMode::Fabric;
            new_inst.fabric_loader_version = String::new();
        }
        new_inst.server_address = String::new();
        new_inst.auto_join_server = false;
        new_inst.auto_register_server = false;
        new_inst.default_mods = crate::config::default_mods_catalog(false);
        new_inst.extra_modrinth_mods = Vec::new();
    }

    let base_id = crate::config::sanitize_instance_id(&new_inst.name);
    let mut final_id = base_id.clone();
    let mut suffix = 2usize;
    while cfg.instances.iter().any(|i| i.id == final_id) {
        final_id = format!("{base_id}-{suffix}");
        suffix += 1;
    }
    new_inst.id = final_id.clone();

    let target_dir = instances_root.join(&final_id);
    std::fs::create_dir_all(&target_dir)?;

    // Safely extract `overrides/` and `client-overrides/`
    let mut extracted_overrides = 0usize;
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry.name().replace('\\', "/");
        let rel_str = if let Some(rest) = raw_name.strip_prefix("overrides/") {
            rest
        } else if let Some(rest) = raw_name.strip_prefix("client-overrides/") {
            rest
        } else {
            continue;
        };
        let Some(safe_rel) = sanitize_relative_zip_path(rel_str) else {
            continue;
        };
        let dest = target_dir.join(&safe_rel);
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut bytes = Vec::with_capacity(entry.size().min(32 * 1024 * 1024) as usize);
        if entry.read_to_end(&mut bytes).is_ok() && std::fs::write(&dest, &bytes).is_ok() {
            extracted_overrides += 1;
        }
    }

    // Download files referenced in external Modrinth `modrinth.index.json`
    if let Some(idx) = mrpack_index
        && !idx.files.is_empty()
    {
        let client = Arc::new(http_client()?);
        let sem = Arc::new(Semaphore::new(6));
        let mut handles = Vec::new();
        for f in idx.files {
            let Some(safe_rel) = sanitize_relative_zip_path(&f.path) else {
                continue;
            };
            let Some(url) = f
                .downloads
                .into_iter()
                .find(|u| u.starts_with("https://"))
            else {
                continue;
            };
            let dest = target_dir.join(&safe_rel);
            let client = Arc::clone(&client);
            let sem = Arc::clone(&sem);
            let is_mod = safe_rel.starts_with("mods");
            handles.push(tokio::spawn(async move {
                let _permit = sem.acquire().await.ok();
                if let Ok(resp) = client.get(&url).send().await
                    && resp.status().is_success()
                    && let Ok(bytes) = resp.bytes().await
                {
                    if let Some(parent) = dest.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if std::fs::write(&dest, &bytes).is_ok() {
                        return (true, is_mod);
                    }
                }
                (false, is_mod)
            }));
        }
        for h in handles {
            if let Ok((ok, is_mod)) = h.await
                && ok
            {
                if is_mod {
                    imported_mods_count += 1;
                } else {
                    extracted_overrides += 1;
                }
            }
        }
    }

    let final_name = new_inst.name.clone();
    cfg.instances.push(new_inst);
    cfg.selected_instance_id = final_id.clone();
    cfg.normalize();

    Ok((final_id, final_name, imported_mods_count, extracted_overrides))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_mod_files_removes_only_exact_stale_versions() {
        let dir = std::env::temp_dir().join(format!(
            "pumpkin_mods_cleanup_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        std::fs::write(dir.join("sodium-fabric-0.6.13.jar"), b"old").unwrap();
        std::fs::write(dir.join("sodium-fabric-0.6.10.jar"), b"target").unwrap();
        std::fs::write(dir.join("sodium-extra-0.6.0.jar"), b"unrelated").unwrap();

        let removed = cleanup_mod_files(
            &dir,
            &[
                "sodium-fabric-0.6.13.jar".into(),
                "sodium-fabric-0.6.10.jar".into(),
            ],
            Some("sodium-fabric-0.6.10.jar"),
        )
        .unwrap();

        assert_eq!(removed, 1);
        assert!(!dir.join("sodium-fabric-0.6.13.jar").exists());
        assert!(dir.join("sodium-fabric-0.6.10.jar").exists());
        assert!(dir.join("sodium-extra-0.6.0.jar").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_dependency_from_downloads_moves_valid_jar_only() {
        use std::io::Write;
        let base = std::env::temp_dir().join(format!(
            "pumpkin_mods_dl_import_test_{}",
            std::process::id()
        ));
        let dl_dir = base.join("downloads");
        let mods_dir = base.join("mods");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&dl_dir).unwrap();

        // Corrupt jar should be ignored.
        std::fs::write(dl_dir.join("fabric-api-0.1.0.jar"), b"not a zip").unwrap();
        let skipped = import_dependency_from_downloads(
            &dl_dir,
            &mods_dir,
            "fabric-api",
            Some("fabric-api-0.1.0.jar"),
            true,
        )
        .unwrap();
        assert_eq!(skipped, None);

        // Partial chrome download should be ignored.
        std::fs::write(dl_dir.join("fabric-api-0.2.0.jar.crdownload"), b"partial").unwrap();

        // Valid zip jar should be imported and removed from Downloads.
        let jar_path = dl_dir.join("fabric-api-0.2.0.jar");
        let f = std::fs::File::create(&jar_path).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        zw.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zw.write_all(br#"{"id":"fabric-api","version":"0.2.0"}"#)
            .unwrap();
        zw.finish().unwrap();

        let imported = import_dependency_from_downloads(
            &dl_dir,
            &mods_dir,
            "fabric-api",
            Some("fabric-api-0.2.0.jar"),
            true,
        )
        .unwrap();
        assert_eq!(imported.as_deref(), Some("fabric-api-0.2.0.jar"));
        assert!(!jar_path.exists());
        assert!(mods_dir.join("fabric-api-0.2.0.jar").is_file());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn project_supports_loader_filters_forge_only_deps() {
        let forge_only = vec!["forge".to_string(), "neoforge".to_string()];
        let fabric_multi = vec!["fabric".to_string(), "neoforge".to_string()];
        let unknown: Vec<String> = Vec::new();

        assert!(!project_supports_loader(&forge_only, "fabric"));
        assert!(project_supports_loader(&forge_only, "neoforge"));
        assert!(project_supports_loader(&fabric_multi, "fabric"));
        assert!(project_supports_loader(&unknown, "fabric"));
    }

    #[test]
    fn list_toggle_and_delete_installed_packs_roundtrip() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!(
            "pumpkin_packs_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let pack_path = dir.join("Faithful.zip");
        let f = std::fs::File::create(&pack_path).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        zw.start_file("pack.mcmeta", zip::write::SimpleFileOptions::default())
            .unwrap();
        zw.write_all(r#"{"pack":{"pack_format":34,"description":"§aClassic 32x pack"}}"#.as_bytes())
            .unwrap();
        zw.finish().unwrap();

        let list = list_installed_packs(&dir).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].filename, "Faithful.zip");
        assert!(list[0].enabled);
        assert_eq!(list[0].description.as_deref(), Some("Classic 32x pack"));

        let disabled = toggle_installed_pack(&dir, "Faithful.zip", false).unwrap();
        assert_eq!(disabled, "Faithful.zip.disabled");
        let list2 = list_installed_packs(&dir).unwrap();
        assert!(!list2[0].enabled);

        delete_installed_pack(&dir, "Faithful.zip.disabled").unwrap();
        assert!(list_installed_packs(&dir).unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn export_and_import_preset_roundtrip() {
        let base = std::env::temp_dir().join(format!(
            "pumpkin_preset_roundtrip_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let inst_dir = base.join("instances").join("demo");
        let out_dir = base.join("out");
        std::fs::create_dir_all(inst_dir.join("config")).unwrap();
        std::fs::write(inst_dir.join("config").join("sodium.json"), b"{\"fps\":true}").unwrap();

        let mut inst = crate::config::InstanceProfile::default_pumpkincraft();
        inst.id = "demo".to_string();
        inst.name = "My Survival Pack".to_string();
        inst.minecraft_version = "1.21.4".to_string();

        let exported = export_instance_preset_to_dir(&inst, &inst_dir, &out_dir, true).unwrap();
        assert!(exported.filename.ends_with(".mrpack"));
        assert!(std::path::Path::new(&exported.path).is_file());

        let archive_bytes = std::fs::read(&exported.path).unwrap();
        let mut cfg = crate::config::LauncherConfig::default();
        let (new_id, new_name, mods_cnt, overrides_cnt) =
            import_instance_preset_bytes(&mut cfg, &base.join("imported"), &archive_bytes, "fallback")
                .await
                .unwrap();

        assert_eq!(new_name, "My Survival Pack");
        assert!(mods_cnt > 0);
        assert_eq!(overrides_cnt, 1);
        assert!(base.join("imported").join(&new_id).join("config").join("sodium.json").is_file());

        let _ = std::fs::remove_dir_all(&base);
    }
}
