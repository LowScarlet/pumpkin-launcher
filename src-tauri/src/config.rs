//! Persistent launcher configuration, ATLauncher-style portable multi-instance paths
//! (for both Java Edition & Rust Edition), default Fabric mod catalog, and OS keychain helpers.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use keyring::Entry;
use lighty_launcher::prelude::{AppState, JavaDistribution};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};

pub const APP_ID: &str = "PumpkinLauncher";
pub const DEFAULT_INSTANCE_ID: &str = "pumpkincraft";
pub const DEFAULT_INSTANCE_NAME: &str = "PumpkinCraft";
pub const DEFAULT_RUST_INSTANCE_ID: &str = "pumpkincraft-rust";
pub const DEFAULT_RUST_INSTANCE_NAME: &str = "PumpkinCraft";
pub const DEFAULT_MC_VERSION: &str = "26.4.1";
pub const DEFAULT_RUST_MC_VERSION: &str = "26.4.1";
/// Default production Minecraft server address for the official PumpkinCraft instance.
/// Can be overridden at compile time via `PUMPKIN_SERVER_IP` (e.g. GitHub Actions repository variable).
pub const DEFAULT_SERVER_PROD: &str = match option_env!("PUMPKIN_SERVER_IP") {
    Some(addr) if !addr.is_empty() => addr,
    _ => "mc.pumpkinproject.my.id",
};
pub const DEFAULT_HORIZON_REPO: &str = "horizon-rust/horizon";
pub const DEFAULT_HORIZON_TAG: &str = "nightly";
/// Pre-built Horizon (Rust Edition) bundled with Simple Voice Chat native mod (`JKearnsl/voice-chat`),
/// built via GitHub Actions (`build-horizon-voice.yml`) so players get 1-click voice chat without local compilation.
pub const DEFAULT_HORIZON_VOICE_REPO: &str = "LowScarlet/pumpkin-launcher";
pub const DEFAULT_HORIZON_VOICE_TAG: &str = "horizon-nightly";

/// Compile-time Azure App Registration Client ID (Public Client / Device Code Flow).
/// Set `PUMPKIN_MS_CLIENT_ID=<your-client-id>` when running `cargo build --release`
/// so community builds work out of the box without exposing a Settings input box.
/// Safe to embed in public desktop apps because Device Code Flow uses NO Client Secret.
pub const BUILTIN_MS_CLIENT_ID: Option<&str> = option_env!("PUMPKIN_MS_CLIENT_ID");

/// Compile-time Discord Application ID for Rich Presence (Discord IPC).
/// Permanently defaults to the official Pumpkin Launcher Discord Application ID,
/// and can optionally be overridden via `PUMPKIN_DISCORD_APP_ID` at build time.
/// Completely safe to embed in public desktop apps (Application ID is public by design).
pub const BUILTIN_DISCORD_APP_ID: Option<&str> = match option_env!("PUMPKIN_DISCORD_APP_ID") {
    Some(id) => Some(id),
    None => Some("1024709157393268868"),
};

/// Base URL of the Pumpkin Project website used to fetch Official Launcher Backgrounds,
/// Patch Notes, Release updates, and Vote/Store links.
/// Defaults to production (`https://pumpkinproject.my.id`), and can be overridden via
/// compile-time or runtime `PUMPKIN_WEB_URL` (e.g. `http://localhost:3000` for local dev).
pub const BUILTIN_WEB_URL: &str = match option_env!("PUMPKIN_WEB_URL") {
    Some(url) if !url.is_empty() => url,
    _ => "https://pumpkinproject.my.id",
};

pub const KEYRING_SERVICE: &str = "pumpkin-launcher";
const KEYRING_REFRESH_USER: &str = "microsoft_refresh_token";
const CONFIG_FILENAME: &str = "launcher_config.json";
pub const DEFAULT_ACCOUNT_ID: &str = "offline-player";

#[derive(Debug, Clone)]
struct StorageLayout {
    portable: bool,
    root_dir: PathBuf,
    config_dir: PathBuf,
    instances_dir: PathBuf,
    java_dir: PathBuf,
    webview_dir: PathBuf,
    skins_cache_dir: PathBuf,
    official_backgrounds_dir: PathBuf,
    mc_panoramas_dir: PathBuf,
    patch_notes_dir: PathBuf,
}

static STORAGE: OnceLock<StorageLayout> = OnceLock::new();

fn resolve_storage() -> &'static StorageLayout {
    STORAGE.get_or_init(|| {
        if let Some(exe_dir) = portable_exe_dir()
            && is_dir_writable(&exe_dir)
        {
            return StorageLayout {
                portable: true,
                config_dir: exe_dir.join("configs"),
                instances_dir: exe_dir.join("instances"),
                java_dir: exe_dir.join("jre"),
                webview_dir: exe_dir.join("cache").join("webview"),
                skins_cache_dir: exe_dir.join("cache").join("skins"),
                official_backgrounds_dir: exe_dir.join("cache").join("official-backgrounds"),
                mc_panoramas_dir: exe_dir.join("cache").join("mc-panoramas"),
                patch_notes_dir: exe_dir.join("cache").join("patch-notes"),
                root_dir: exe_dir,
            };
        }

        // Fallback when running from read-only install folders (e.g., Program Files) or tests.
        let data_root = AppState::data_dir().to_path_buf();
        let config_root = AppState::config_dir().to_path_buf();
        let cache_root = AppState::cache_dir().to_path_buf();
        StorageLayout {
            portable: false,
            root_dir: data_root.clone(),
            config_dir: config_root.clone(),
            instances_dir: data_root.join("instances"),
            java_dir: config_root.join("jre"),
            webview_dir: cache_root.join("webview"),
            skins_cache_dir: cache_root.join("skins"),
            official_backgrounds_dir: cache_root.join("official-backgrounds"),
            mc_panoramas_dir: cache_root.join("mc-panoramas"),
            patch_notes_dir: cache_root.join("patch-notes"),
        }
    })
}

fn portable_exe_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    Some(dir)
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".pumpkincraft_write_probe_{}", std::process::id()));
    match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Edition {
    #[default]
    Java,
    Rust,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RustClientSource {
    #[default]
    GitHubRelease,
    Horizon,
    LocalBinary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AuthMode {
    #[default]
    Offline,
    Microsoft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LoaderMode {
    Vanilla,
    #[default]
    Fabric,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum JavaDistChoice {
    #[default]
    Temurin,
    Zulu,
    GraalVM,
    Liberica,
}

impl JavaDistChoice {
    pub fn to_distribution(self) -> JavaDistribution {
        match self {
            Self::Temurin => JavaDistribution::Temurin,
            Self::Zulu => JavaDistribution::Zulu,
            Self::GraalVM => JavaDistribution::GraalVM,
            Self::Liberica => JavaDistribution::Liberica,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PendingModDependency {
    pub project_id: String,
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon_url: Option<String>,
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
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModToggleItem {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub enabled: bool,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub version_number: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub previous_version_id: Option<String>,
    #[serde(default)]
    pub previous_version_number: Option<String>,
    #[serde(default)]
    pub previous_filename: Option<String>,
    #[serde(default)]
    pub pending_dependencies: Vec<PendingModDependency>,
    #[serde(default)]
    pub waiting_for_mc_version: Option<String>,
}

/// Curated ATLauncher-style default Fabric mods (performance + essential utilities).
pub fn default_mods_catalog(enable_defaults: bool) -> Vec<ModToggleItem> {
    let mk = |slug: &str, name: &str, desc: &str, cat: &str, enabled: bool| ModToggleItem {
        slug: slug.into(),
        name: name.into(),
        description: desc.into(),
        category: cat.into(),
        enabled,
        icon_url: None,
        version_id: None,
        version_number: None,
        filename: None,
        previous_version_id: None,
        previous_version_number: None,
        previous_filename: None,
        pending_dependencies: Vec::new(),
        waiting_for_mc_version: None,
    };
    vec![
        mk(
            "sodium",
            "Sodium",
            "Rendering engine modern & peningkat FPS paling signifikan untuk Fabric.",
            "Performance",
            enable_defaults,
        ),
        mk(
            "fabric-api",
            "Fabric API",
            "Library inti wajib bagi hampir seluruh mod Fabric.",
            "Library",
            enable_defaults,
        ),
        mk(
            "lithium",
            "Lithium",
            "Optimasi fisika game, AI mob, dan chunk ticking tanpa ubah gameplay.",
            "Performance",
            enable_defaults,
        ),
        mk(
            "ferrite-core",
            "FerriteCore",
            "Mengurangi penggunaan RAM Minecraft secara drastis.",
            "Memory",
            enable_defaults,
        ),
        mk(
            "immediatelyfast",
            "ImmediatelyFast",
            "Mempercepat immediate-mode rendering (HUD, font, block entity).",
            "Performance",
            enable_defaults,
        ),
        mk(
            "entityculling",
            "Entity Culling",
            "Tidak merender entity & block entity yang terhalang tembok.",
            "Performance",
            enable_defaults,
        ),
        mk(
            "modmenu",
            "Mod Menu",
            "Menambahkan daftar mod dan tombol pengaturan mod di dalam game.",
            "Utility",
            enable_defaults,
        ),
        mk(
            "simple-voice-chat",
            "Simple Voice Chat",
            "Proximity voice chat & grup suara in-game khusus PumpkinCraft (tekan V).",
            "Social",
            enable_defaults,
        ),
        mk(
            "iris",
            "Iris Shaders",
            "Mod shader pack modern yang kompatibel penuh dengan Sodium.",
            "Visuals",
            false,
        ),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct InstanceProfile {
    pub id: String,
    pub name: String,
    pub edition: Edition,
    pub is_default: bool,
    pub minecraft_version: String,
    pub loader_mode: LoaderMode,
    pub fabric_loader_version: String,
    pub server_address: String,
    pub auto_join_server: bool,
    pub auto_register_server: bool,
    pub ram_mb: u32,
    pub java_distribution: JavaDistChoice,
    pub default_mods: Vec<ModToggleItem>,
    pub extra_modrinth_mods: Vec<ModToggleItem>,
    // Rust Edition specific settings (ignored for Java Edition)
    pub rust_source: RustClientSource,
    pub rust_github_repo: String,
    pub rust_release_tag: String,
    pub rust_executable_path: String,
    pub rust_launch_args: String,
    // Per-instance multi-background slideshow settings
    pub use_official_backgrounds: bool,
    pub hero_backgrounds: Vec<String>,
    pub hero_bg_interval_secs: u32,
    // Activity tracking & pinning for instance list sorting
    pub last_played_ms: Option<u64>,
    pub pinned: bool,
}

pub fn default_hero_backgrounds() -> Vec<String> {
    // Empty by default: launcher automatically renders official Minecraft version panoramas
    // (or Official PumpkinCraft Backgrounds when enabled) unless user uploads custom images.
    Vec::new()
}

impl Default for InstanceProfile {
    fn default() -> Self {
        Self::default_pumpkincraft()
    }
}

impl InstanceProfile {
    pub fn default_pumpkincraft() -> Self {
        Self {
            id: DEFAULT_INSTANCE_ID.to_string(),
            name: DEFAULT_INSTANCE_NAME.to_string(),
            edition: Edition::Java,
            is_default: true,
            minecraft_version: DEFAULT_MC_VERSION.to_string(),
            loader_mode: LoaderMode::Fabric,
            fabric_loader_version: String::new(),
            server_address: DEFAULT_SERVER_PROD.to_string(),
            auto_join_server: true,
            auto_register_server: true,
            ram_mb: 2048,
            java_distribution: JavaDistChoice::Temurin,
            default_mods: default_mods_catalog(true),
            extra_modrinth_mods: Vec::new(),
            rust_source: RustClientSource::GitHubRelease,
            rust_github_repo: String::new(),
            rust_release_tag: String::new(),
            rust_executable_path: String::new(),
            rust_launch_args: String::new(),
            use_official_backgrounds: true,
            hero_backgrounds: default_hero_backgrounds(),
            hero_bg_interval_secs: 8,
            last_played_ms: None,
            pinned: false,
        }
    }

    pub fn default_rust_pumpkincraft() -> Self {
        Self {
            id: DEFAULT_RUST_INSTANCE_ID.to_string(),
            name: DEFAULT_RUST_INSTANCE_NAME.to_string(),
            edition: Edition::Rust,
            is_default: true,
            minecraft_version: DEFAULT_RUST_MC_VERSION.to_string(),
            loader_mode: LoaderMode::Vanilla,
            fabric_loader_version: String::new(),
            server_address: DEFAULT_SERVER_PROD.to_string(),
            auto_join_server: true,
            auto_register_server: true,
            ram_mb: 2048,
            java_distribution: JavaDistChoice::Temurin,
            default_mods: Vec::new(),
            extra_modrinth_mods: Vec::new(),
            rust_source: RustClientSource::GitHubRelease,
            rust_github_repo: DEFAULT_HORIZON_VOICE_REPO.to_string(),
            rust_release_tag: DEFAULT_HORIZON_VOICE_TAG.to_string(),
            rust_executable_path: String::new(),
            rust_launch_args: String::new(),
            use_official_backgrounds: true,
            hero_backgrounds: default_hero_backgrounds(),
            hero_bg_interval_secs: 8,
            last_played_ms: None,
            pinned: false,
        }
    }

    pub fn normalize(&mut self) {
        self.id = sanitize_instance_id(&self.id);
        if self.id == DEFAULT_INSTANCE_ID {
            self.is_default = true;
            self.edition = Edition::Java;
        } else if self.id == DEFAULT_RUST_INSTANCE_ID {
            self.is_default = true;
            self.edition = Edition::Rust;
        } else if self.is_default {
            self.id = match self.edition {
                Edition::Java => DEFAULT_INSTANCE_ID.to_string(),
                Edition::Rust => DEFAULT_RUST_INSTANCE_ID.to_string(),
            };
        }

        if self.name.trim().is_empty()
            || (self.id == DEFAULT_INSTANCE_ID
                && self.name.trim().eq_ignore_ascii_case("PumpkinCraft Official"))
            || (self.id == DEFAULT_RUST_INSTANCE_ID
                && (self.name.trim().eq_ignore_ascii_case("PumpkinCraft Rust Edition")
                    || self.name.trim().eq_ignore_ascii_case("PumpkinCraft Rust")))
        {
            self.name = if self.is_default {
                match self.edition {
                    Edition::Java => DEFAULT_INSTANCE_NAME.to_string(),
                    Edition::Rust => DEFAULT_RUST_INSTANCE_NAME.to_string(),
                }
            } else {
                self.id.clone()
            };
        } else {
            self.name = self.name.trim().to_string();
        }

        if self.minecraft_version.trim().is_empty() {
            self.minecraft_version = DEFAULT_MC_VERSION.to_string();
        } else {
            self.minecraft_version = self.minecraft_version.trim().to_string();
        }
        self.fabric_loader_version = self.fabric_loader_version.trim().to_string();
        self.server_address = self.server_address.trim().to_string();
        if self.is_default
            && (self.server_address.is_empty()
                || self
                    .server_address
                    .eq_ignore_ascii_case("play.pumpkincraft.net")
                || self
                    .server_address
                    .eq_ignore_ascii_case("play.pumpkincraft.net:25565"))
        {
            self.server_address = DEFAULT_SERVER_PROD.to_string();
        }
        // Always auto-register configured server into instances/<id>/servers.dat.
        self.auto_register_server = true;
        self.ram_mb = self.ram_mb.clamp(1024, 16384);

        self.rust_github_repo = self.rust_github_repo.trim().to_string();
        self.rust_release_tag = self.rust_release_tag.trim().to_string();
        self.rust_executable_path = self.rust_executable_path.trim().to_string();
        self.rust_launch_args = self.rust_launch_args.trim().to_string();

        // Remove deprecated static local presets so instances automatically use MC version panoramas
        // unless the user explicitly uploaded custom local:* images.
        self.hero_backgrounds.retain(|b| {
            let t = b.trim();
            !t.is_empty()
                && t != "builtin:hero_minecraft.png"
                && t != "builtin:levi_basecamp.png"
        });
        if self.hero_bg_interval_secs == 0 {
            self.hero_bg_interval_secs = 8;
        } else {
            self.hero_bg_interval_secs = self.hero_bg_interval_secs.clamp(2, 120);
        }

        if self.edition == Edition::Java {
            if self.default_mods.is_empty() {
                self.default_mods = default_mods_catalog(self.is_default);
            } else {
                for mut item in default_mods_catalog(false) {
                    if !self.default_mods.iter().any(|m| m.slug == item.slug) {
                        if self.is_default && item.slug == "simple-voice-chat" {
                            item.enabled = true;
                        }
                        self.default_mods.push(item);
                    }
                }
            }
        } else if self.is_default
            && self.rust_executable_path.is_empty()
            && (self.rust_source == RustClientSource::Horizon
                || self.rust_github_repo.is_empty()
                || self.rust_github_repo.eq_ignore_ascii_case("PommeMC/Client")
                || (self.rust_github_repo.eq_ignore_ascii_case(DEFAULT_HORIZON_REPO)
                    && (self.rust_release_tag.is_empty()
                        || self.rust_release_tag.eq_ignore_ascii_case(DEFAULT_HORIZON_TAG))))
        {
            // Upgrade default Rust instance to PumpkinCraft's pre-built Horizon + Simple Voice Chat
            // release (`horizon-voice-nightly`, falls back automatically to upstream `horizon-rust/horizon`
            // if the pre-built release is not yet published).
            self.rust_source = RustClientSource::GitHubRelease;
            self.rust_github_repo = DEFAULT_HORIZON_VOICE_REPO.to_string();
            self.rust_release_tag = DEFAULT_HORIZON_VOICE_TAG.to_string();
            if self.minecraft_version == DEFAULT_MC_VERSION {
                self.minecraft_version = DEFAULT_RUST_MC_VERSION.to_string();
            }
            self.auto_join_server = true;
        } else if self.rust_source == RustClientSource::GitHubRelease
            && self.rust_github_repo.is_empty()
        {
            self.rust_github_repo = DEFAULT_HORIZON_VOICE_REPO.to_string();
            if self.rust_release_tag.is_empty() {
                self.rust_release_tag = DEFAULT_HORIZON_VOICE_TAG.to_string();
            }
        }
    }

    pub fn enabled_modrinth_slugs(&self) -> Vec<String> {
        let mut out = Vec::new();
        for item in self.default_mods.iter().chain(&self.extra_modrinth_mods) {
            if item.enabled && !out.iter().any(|s| s == &item.slug) {
                out.push(item.slug.clone());
            }
        }
        out
    }

    pub fn enabled_modrinth_items(&self) -> Vec<ModToggleItem> {
        let mut out: Vec<ModToggleItem> = Vec::new();
        for item in self.default_mods.iter().chain(&self.extra_modrinth_mods) {
            if item.enabled && !out.iter().any(|existing| existing.slug == item.slug) {
                out.push(item.clone());
            }
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AccountProfile {
    pub id: String,
    pub kind: AuthMode,
    pub username: String,
    pub uuid: Option<String>,
    pub skin_variant: String,
    pub accent_color: String,
    pub cape: String,
}

impl Default for AccountProfile {
    fn default() -> Self {
        Self::default_offline("Player")
    }
}

impl AccountProfile {
    pub fn default_offline(username: &str) -> Self {
        let name = if username.trim().is_empty() {
            "Player"
        } else {
            username.trim()
        };
        Self {
            id: DEFAULT_ACCOUNT_ID.to_string(),
            kind: AuthMode::Offline,
            username: name.to_string(),
            uuid: None,
            skin_variant: "classic".to_string(),
            accent_color: "#f97316".to_string(),
            cape: "auto".to_string(),
        }
    }

    pub fn new_microsoft(id: String, username: String, uuid: String) -> Self {
        Self {
            id,
            kind: AuthMode::Microsoft,
            username,
            uuid: Some(uuid),
            skin_variant: "classic".to_string(),
            accent_color: "#38bdf8".to_string(),
            cape: "auto".to_string(),
        }
    }

    pub fn normalize(&mut self) {
        self.id = sanitize_instance_id(&self.id);
        if self.username.trim().is_empty() {
            self.username = "Player".to_string();
        } else {
            self.username = self.username.trim().to_string();
        }
        if self.skin_variant != "slim" {
            self.skin_variant = "classic".to_string();
        }
        if !self.accent_color.starts_with('#') || self.accent_color.len() < 4 {
            self.accent_color = match self.kind {
                AuthMode::Offline => "#f97316".to_string(),
                AuthMode::Microsoft => "#38bdf8".to_string(),
            };
        }
        // Capes strictly follow the player's official Mojang profile (non-editable).
        self.cape = "auto".to_string();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GameOptionsDefaults {
    /// Field of View in degrees (30..=110; Minecraft `options.txt` stores `(fov - 70) / 40`).
    pub fov: u16,
    /// GUI Scale (0 = Auto, 1..=4).
    pub gui_scale: u8,
    /// Render distance in chunks (2..=32).
    pub render_distance: u8,
    /// Max FPS cap (30..=260; 260 = Unlimited).
    pub max_fps: u16,
    /// Brightness percentage (0..=100; `options.txt` stores `0.0..=1.0`).
    pub gamma: u8,
    /// Auto-Jump (`false` by default).
    pub auto_jump: bool,
    /// Skip vanilla tutorial toast (`tutorialStep:none`).
    pub skip_tutorial: bool,
}

impl Default for GameOptionsDefaults {
    fn default() -> Self {
        Self {
            fov: 110,
            gui_scale: 3,
            render_distance: 12,
            max_fps: 120,
            gamma: 100,
            auto_jump: false,
            skip_tutorial: true,
        }
    }
}

impl GameOptionsDefaults {
    pub fn normalize(&mut self) {
        self.fov = self.fov.clamp(30, 110);
        self.gui_scale = self.gui_scale.min(4);
        self.render_distance = self.render_distance.clamp(2, 32);
        self.max_fps = self.max_fps.clamp(30, 260);
        self.gamma = self.gamma.min(100);
    }

    pub fn to_option_pairs(&self) -> Vec<(&'static str, String)> {
        let mut norm = self.clone();
        norm.normalize();
        // Minecraft `options.txt` stores FOV as `(degrees - 70.0) / 40.0`
        let fov_raw = (norm.fov as f64 - 70.0) / 40.0;
        let fov_str = format!("{fov_raw:.4}")
            .trim_end_matches('0')
            .to_string();
        let fov_str = if fov_str.ends_with('.') {
            format!("{fov_str}0")
        } else {
            fov_str
        };
        let gamma_raw = norm.gamma as f64 / 100.0;
        let gamma_str = format!("{gamma_raw:.2}")
            .trim_end_matches('0')
            .to_string();
        let gamma_str = if gamma_str.ends_with('.') {
            format!("{gamma_str}0")
        } else {
            gamma_str
        };

        let mut pairs = vec![
            ("fov", fov_str),
            ("guiScale", norm.gui_scale.to_string()),
            ("renderDistance", norm.render_distance.to_string()),
            ("maxFps", norm.max_fps.to_string()),
            ("gamma", gamma_str),
            ("autoJump", norm.auto_jump.to_string()),
        ];
        if norm.skip_tutorial {
            pairs.push(("tutorialStep", "none".to_string()));
        }
        pairs
    }
}

/// Seeds `<game_dir>/options.txt` with `defaults` ONLY if `options.txt` does not exist yet,
/// so both Java Edition and Rust Edition (Horizon) start with preferred FOV/GUI Scale/etc.
/// without ever overwriting settings the player customized in-game.
pub fn ensure_default_game_options(
    game_dir: &Path,
    defaults: &GameOptionsDefaults,
) -> std::io::Result<bool> {
    let path = game_dir.join("options.txt");
    if path.exists() {
        return Ok(false);
    }
    std::fs::create_dir_all(game_dir)?;
    let mut content = String::new();
    for (k, v) in defaults.to_option_pairs() {
        content.push_str(k);
        content.push(':');
        content.push_str(&v);
        content.push('\n');
    }
    let tmp = game_dir.join("options.txt.tmp");
    std::fs::write(&tmp, content)?;
    std::fs::rename(tmp, path)?;
    Ok(true)
}

/// Applies `defaults` into `<game_dir>/options.txt`, updating only the managed keys while
/// preserving all other existing keybinds, audio, resource pack, and video lines.
pub fn apply_default_game_options(
    game_dir: &Path,
    defaults: &GameOptionsDefaults,
) -> std::io::Result<()> {
    std::fs::create_dir_all(game_dir)?;
    let path = game_dir.join("options.txt");
    let pairs = defaults.to_option_pairs();

    let mut lines: Vec<String> = if path.is_file() {
        std::fs::read_to_string(&path)
            .unwrap_or_default()
            .lines()
            .map(ToString::to_string)
            .collect()
    } else {
        Vec::new()
    };

    for (key, val) in pairs {
        let prefix = format!("{key}:");
        let replacement = format!("{key}:{val}");
        if let Some(slot) = lines.iter_mut().find(|l| l.starts_with(&prefix)) {
            *slot = replacement;
        } else {
            lines.push(replacement);
        }
    }

    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    let tmp = game_dir.join("options.txt.tmp");
    std::fs::write(&tmp, out)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// Returns true when a server address points to an official PumpkinCraft server
/// (`mc.pumpkinproject.my.id`, `*.pumpkinproject.my.id`, `play.pumpkincraft.net`, `*.pumpkincraft.net`,
/// or the compile-time `DEFAULT_SERVER_PROD`).
pub fn is_pumpkincraft_server_address(raw: &str) -> bool {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return false;
    }
    let host = if trimmed.starts_with('[') {
        trimmed
            .find(']')
            .map(|end| &trimmed[1..end])
            .unwrap_or(trimmed.as_str())
    } else {
        trimmed
            .rsplit_once(':')
            .map(|(h, _)| h)
            .unwrap_or(trimmed.as_str())
    };
    let prod_host = DEFAULT_SERVER_PROD
        .trim()
        .to_ascii_lowercase();
    let prod_host = prod_host
        .rsplit_once(':')
        .map(|(h, _)| h)
        .unwrap_or(prod_host.as_str());

    host == "mc.pumpkinproject.my.id"
        || host == "pumpkinproject.my.id"
        || host.ends_with(".pumpkinproject.my.id")
        || host == "play.pumpkincraft.net"
        || host == "pumpkincraft.net"
        || host.ends_with(".pumpkincraft.net")
        || (!prod_host.is_empty() && host == prod_host)
}

const PUMPKINCRAFT_RADIAL_SLOTS: &str = "key.quickActions,key.inventory,key.chat,key.advancements,key.otherPlayers,key.togglePerspective,key.screenshot,key.swapOffhand";
const PUMPKINCRAFT_RADIAL_MARKER: &str = ".pumpkincraft_radial_seeded";

/// Safely seeds a PumpkinCraft Radial Menu page at index 0 of Horizon's `horizon-controller.txt`
/// (once per instance via `.pumpkincraft_radial_seeded`), preserving any existing controller
/// sensitivity, deadzone, rumble, and button bindings.
pub fn ensure_pumpkincraft_horizon_radial(game_dir: &Path) -> std::io::Result<bool> {
    let marker = game_dir.join(PUMPKINCRAFT_RADIAL_MARKER);
    if marker.exists() {
        return Ok(false);
    }

    std::fs::create_dir_all(game_dir)?;
    let path = game_dir.join("horizon-controller.txt");

    if !path.is_file() {
        let content = format!(
            "radialLayout:1\n\
             radial_0_label:PumpkinCraft\n\
             radial_0_slots:{PUMPKINCRAFT_RADIAL_SLOTS}\n\
             radial_1_preset:general\n\
             radial_2_preset:camera\n"
        );
        let tmp = game_dir.join("horizon-controller.txt.tmp");
        std::fs::write(&tmp, content)?;
        std::fs::rename(tmp, &path)?;
        let _ = std::fs::write(&marker, "v1\n");
        return Ok(true);
    }

    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let already_has_pumpkincraft = existing.lines().any(|line| {
        if let Some((k, v)) = line.split_once(':') {
            k.starts_with("radial_")
                && k.ends_with("_label")
                && v.trim().eq_ignore_ascii_case("PumpkinCraft")
        } else {
            false
        }
    });
    if already_has_pumpkincraft {
        let _ = std::fs::write(&marker, "v1\n");
        return Ok(false);
    }

    let mut non_radial_lines: Vec<String> = Vec::new();
    let mut shifted_radial_lines: Vec<String> = Vec::new();
    let mut has_radial_layout = false;
    let mut has_numbered_pages = false;

    for raw_line in existing.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some((key, val)) = line.split_once(':') {
            if key == "radialLayout" {
                has_radial_layout = true;
                non_radial_lines.push(line.to_string());
                continue;
            }
            if let Some(rest) = key.strip_prefix("radial_")
                && let Some((idx_str, field)) = rest.split_once('_')
                && let Ok(idx) = idx_str.parse::<usize>()
            {
                has_numbered_pages = true;
                shifted_radial_lines.push(format!("radial_{}_{field}:{val}", idx + 1));
                continue;
            }
        }
        non_radial_lines.push(line.to_string());
    }

    let mut out_lines = non_radial_lines;
    if !has_radial_layout {
        out_lines.push("radialLayout:1".to_string());
    }
    out_lines.push("radial_0_label:PumpkinCraft".to_string());
    out_lines.push(format!("radial_0_slots:{PUMPKINCRAFT_RADIAL_SLOTS}"));
    if has_numbered_pages {
        out_lines.extend(shifted_radial_lines);
    } else {
        out_lines.push("radial_1_preset:general".to_string());
        out_lines.push("radial_2_preset:camera".to_string());
    }

    let mut content = out_lines.join("\n");
    content.push('\n');
    let tmp = game_dir.join("horizon-controller.txt.tmp");
    std::fs::write(&tmp, content)?;
    std::fs::rename(tmp, &path)?;
    let _ = std::fs::write(&marker, "v1\n");
    Ok(true)
}

fn default_ui_scale() -> f64 {
    1.0
}

pub fn clamp_ui_scale(scale: f64) -> f64 {
    if !scale.is_finite() || scale <= 0.0 {
        return 1.0;
    }
    ((scale * 20.0).round() / 20.0).clamp(0.75, 1.50)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    pub auth_mode: AuthMode,
    pub offline_username: String,
    pub microsoft_client_id: String,
    pub microsoft_cached_username: Option<String>,
    pub microsoft_cached_uuid: Option<String>,
    pub selected_account_id: String,
    pub accounts: Vec<AccountProfile>,
    pub minimize_on_launch: bool,
    pub minimize_to_tray: bool,
    pub close_on_launch: bool,
    pub sound_effects: bool,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f64,
    #[serde(default)]
    pub default_game_options: GameOptionsDefaults,
    pub discord_rpc: bool,
    pub discord_app_id: String,
    pub selected_instance_id: String,
    pub selected_rust_instance_id: String,
    pub last_seen_patch_note_id: String,
    pub instances: Vec<InstanceProfile>,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            auth_mode: AuthMode::Offline,
            offline_username: String::new(),
            microsoft_client_id: std::env::var("PUMPKINCRAFT_MS_CLIENT_ID").unwrap_or_default(),
            microsoft_cached_username: None,
            microsoft_cached_uuid: None,
            selected_account_id: String::new(),
            accounts: Vec::new(),
            minimize_on_launch: false,
            minimize_to_tray: true,
            close_on_launch: false,
            sound_effects: true,
            ui_scale: 1.0,
            default_game_options: GameOptionsDefaults::default(),
            discord_rpc: true,
            discord_app_id: std::env::var("PUMPKIN_DISCORD_APP_ID").unwrap_or_default(),
            selected_instance_id: DEFAULT_INSTANCE_ID.to_string(),
            selected_rust_instance_id: DEFAULT_RUST_INSTANCE_ID.to_string(),
            last_seen_patch_note_id: String::new(),
            instances: vec![
                InstanceProfile::default_pumpkincraft(),
                InstanceProfile::default_rust_pumpkincraft(),
            ],
        }
    }
}

/// Legacy single-instance config schema used for seamless migration into `instances[]`.
#[derive(Debug, Deserialize)]
struct LegacyLauncherConfig {
    #[serde(default)]
    auth_mode: AuthMode,
    #[serde(default)]
    offline_username: Option<String>,
    #[serde(default)]
    microsoft_client_id: Option<String>,
    #[serde(default)]
    microsoft_cached_username: Option<String>,
    #[serde(default)]
    microsoft_cached_uuid: Option<String>,
    #[serde(default)]
    minecraft_version: Option<String>,
    #[serde(default)]
    loader_mode: Option<LoaderMode>,
    #[serde(default)]
    fabric_loader_version: Option<String>,
    #[serde(default)]
    server_address: Option<String>,
    #[serde(default)]
    auto_join_server: Option<bool>,
    #[serde(default)]
    auto_register_server: Option<bool>,
    #[serde(default)]
    ram_mb: Option<u32>,
    #[serde(default)]
    java_distribution: Option<JavaDistChoice>,
    #[serde(default)]
    minimize_on_launch: Option<bool>,
    #[serde(default)]
    default_mods: Option<Vec<ModToggleItem>>,
    #[serde(default)]
    extra_modrinth_mods: Option<Vec<ModToggleItem>>,
}

impl LauncherConfig {
    pub fn is_portable() -> bool {
        resolve_storage().portable
    }

    pub fn root_dir() -> PathBuf {
        resolve_storage().root_dir.clone()
    }

    pub fn config_path() -> PathBuf {
        resolve_storage().config_dir.join(CONFIG_FILENAME)
    }

    pub fn instances_dir() -> PathBuf {
        resolve_storage().instances_dir.clone()
    }

    pub fn instance_dir(instance_id: &str) -> PathBuf {
        let safe = sanitize_instance_id(instance_id);
        Self::instances_dir().join(safe)
    }

    pub fn instance_mods_dir(instance_id: &str) -> PathBuf {
        Self::instance_dir(instance_id).join("mods")
    }

    pub fn instance_horizon_mods_dir(instance_id: &str) -> PathBuf {
        Self::instance_dir(instance_id).join("horizon-mods")
    }

    pub fn instance_bin_dir(instance_id: &str) -> PathBuf {
        Self::instance_dir(instance_id).join("bin")
    }

    pub fn instance_screenshots_dir(instance_id: &str) -> PathBuf {
        Self::instance_dir(instance_id).join("screenshots")
    }

    pub fn instance_backgrounds_dir(instance_id: &str) -> PathBuf {
        Self::instance_dir(instance_id).join("backgrounds")
    }

    pub fn instance_logs_dir(instance_id: &str) -> PathBuf {
        Self::instance_dir(instance_id).join("logs")
    }

    pub fn java_dir() -> PathBuf {
        resolve_storage().java_dir.clone()
    }

    pub fn webview_dir() -> PathBuf {
        resolve_storage().webview_dir.clone()
    }

    pub fn skins_cache_dir() -> PathBuf {
        resolve_storage().skins_cache_dir.clone()
    }

    pub fn official_backgrounds_dir() -> PathBuf {
        resolve_storage().official_backgrounds_dir.clone()
    }

    pub fn mc_panoramas_dir() -> PathBuf {
        resolve_storage().mc_panoramas_dir.clone()
    }

    pub fn patch_notes_dir() -> PathBuf {
        resolve_storage().patch_notes_dir.clone()
    }

    pub fn horizon_cache_dir() -> PathBuf {
        resolve_storage()
            .mc_panoramas_dir
            .parent()
            .map(|p| p.join("horizon"))
            .unwrap_or_else(|| resolve_storage().root_dir.join("cache").join("horizon"))
    }

    pub fn effective_web_url() -> String {
        if let Ok(val) = std::env::var("PUMPKIN_WEB_URL") {
            let trimmed = val.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        BUILTIN_WEB_URL.trim().trim_end_matches('/').to_string()
    }

    /// Resolves the effective Azure OAuth Public Client ID from backend configuration:
    /// 1) Compile-time `PUMPKIN_MS_CLIENT_ID` embedded during release build
    /// 2) Runtime env `PUMPKIN_MS_CLIENT_ID` or `PUMPKINCRAFT_MS_CLIENT_ID`
    /// 3) Optional fallback in `launcher_config.json`
    pub fn effective_microsoft_client_id(&self) -> String {
        if let Some(id) = BUILTIN_MS_CLIENT_ID {
            let trimmed = id.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        for key in ["PUMPKIN_MS_CLIENT_ID", "PUMPKINCRAFT_MS_CLIENT_ID"] {
            if let Ok(val) = std::env::var(key) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
        self.microsoft_client_id.trim().to_string()
    }

    /// Resolves the effective Discord Application ID for Rich Presence:
    /// 1) Compile-time `PUMPKIN_DISCORD_APP_ID` embedded during release build
    /// 2) Runtime env `PUMPKIN_DISCORD_APP_ID`
    /// 3) Optional fallback in `launcher_config.json` (`discord_app_id`)
    pub fn effective_discord_app_id(&self) -> String {
        if let Some(id) = BUILTIN_DISCORD_APP_ID {
            let trimmed = id.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        if let Ok(val) = std::env::var("PUMPKIN_DISCORD_APP_ID") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        self.discord_app_id.trim().to_string()
    }

    pub fn normalize(&mut self) {
        self.ui_scale = clamp_ui_scale(self.ui_scale);
        self.default_game_options.normalize();
        if self.microsoft_client_id.trim().is_empty()
            && let Ok(env_id) = std::env::var("PUMPKINCRAFT_MS_CLIENT_ID")
        {
            self.microsoft_client_id = env_id;
        }

        // Normalize multi-account list. Do NOT auto-create a dummy account so fresh installs
        // prompt the user to register at least 1 account first.
        let mut seen_acc = Vec::new();
        let mut clean_accounts = Vec::new();
        for mut acc in self.accounts.drain(..) {
            acc.normalize();
            if seen_acc.iter().any(|s| s == &acc.id) {
                continue;
            }
            seen_acc.push(acc.id.clone());
            clean_accounts.push(acc);
        }
        self.accounts = clean_accounts;

        if self.accounts.is_empty() {
            self.selected_account_id.clear();
        } else if !self.accounts.iter().any(|a| a.id == self.selected_account_id) {
            self.selected_account_id = self.accounts[0].id.clone();
        }

        // Sync legacy top-level auth fields with the active account.
        if let Some(active) = self.accounts.iter().find(|a| a.id == self.selected_account_id) {
            self.auth_mode = active.kind;
            match active.kind {
                AuthMode::Offline => {
                    self.offline_username = active.username.clone();
                }
                AuthMode::Microsoft => {
                    self.microsoft_cached_username = Some(active.username.clone());
                    self.microsoft_cached_uuid = active.uuid.clone();
                }
            }
        }

        // Deduplicate & normalize all instances; ensure protected Java & Rust defaults always exist.
        let mut seen = Vec::new();
        let mut normalized = Vec::new();
        for mut inst in self.instances.drain(..) {
            inst.normalize();
            if seen.iter().any(|s| s == &inst.id) {
                continue;
            }
            seen.push(inst.id.clone());
            normalized.push(inst);
        }

        // Ensure default Java instance at front
        if let Some(pos) = normalized
            .iter()
            .position(|i| i.id == DEFAULT_INSTANCE_ID || (i.edition == Edition::Java && i.is_default))
        {
            let mut def = normalized.remove(pos);
            def.id = DEFAULT_INSTANCE_ID.to_string();
            def.edition = Edition::Java;
            def.is_default = true;
            normalized.insert(0, def);
        } else {
            normalized.insert(0, InstanceProfile::default_pumpkincraft());
        }

        // Ensure default Rust Edition instance exists
        if let Some(pos) = normalized.iter().position(|i| {
            i.id == DEFAULT_RUST_INSTANCE_ID || (i.edition == Edition::Rust && i.is_default)
        }) {
            let mut def = normalized.remove(pos);
            def.id = DEFAULT_RUST_INSTANCE_ID.to_string();
            def.edition = Edition::Rust;
            def.is_default = true;
            normalized.insert(1, def);
        } else {
            normalized.insert(1, InstanceProfile::default_rust_pumpkincraft());
        }

        self.instances = normalized;

        if !self
            .instances
            .iter()
            .any(|i| i.id == self.selected_instance_id && i.edition == Edition::Java)
        {
            self.selected_instance_id = DEFAULT_INSTANCE_ID.to_string();
        }

        if !self
            .instances
            .iter()
            .any(|i| i.id == self.selected_rust_instance_id && i.edition == Edition::Rust)
        {
            self.selected_rust_instance_id = DEFAULT_RUST_INSTANCE_ID.to_string();
        }
    }

    pub fn active_account(&self) -> Option<&AccountProfile> {
        self.accounts
            .iter()
            .find(|a| a.id == self.selected_account_id)
            .or_else(|| self.accounts.first())
    }

    pub fn find_account(&self, id: &str) -> Option<&AccountProfile> {
        self.accounts.iter().find(|a| a.id == id)
    }

    pub fn unique_account_id(&self, kind: AuthMode, username: &str) -> String {
        let prefix = match kind {
            AuthMode::Offline => "cracked",
            AuthMode::Microsoft => "ms",
        };
        let base = format!("{prefix}-{}", sanitize_instance_id(username));
        if !self.accounts.iter().any(|a| a.id == base) {
            return base;
        }
        for idx in 2..10_000 {
            let candidate = format!("{base}-{idx}");
            if !self.accounts.iter().any(|a| a.id == candidate) {
                return candidate;
            }
        }
        format!("{base}-{}", std::process::id())
    }

    pub fn active_instance(&self) -> &InstanceProfile {
        self.active_instance_for(Edition::Java)
    }

    pub fn active_instance_for(&self, edition: Edition) -> &InstanceProfile {
        let target_id = match edition {
            Edition::Java => &self.selected_instance_id,
            Edition::Rust => &self.selected_rust_instance_id,
        };
        self.instances
            .iter()
            .find(|i| &i.id == target_id && i.edition == edition)
            .or_else(|| self.instances.iter().find(|i| i.edition == edition))
            .or_else(|| self.instances.first())
            .expect("LauncherConfig always keeps default instances")
    }

    pub fn find_instance(&self, id: &str) -> Option<&InstanceProfile> {
        self.instances.iter().find(|i| i.id == id)
    }

    pub fn unique_instance_id(&self, name: &str) -> String {
        let base = sanitize_instance_id(name);
        if !self.instances.iter().any(|i| i.id == base)
            && base != DEFAULT_INSTANCE_ID
            && base != DEFAULT_RUST_INSTANCE_ID
        {
            return base;
        }
        for idx in 2..10_000 {
            let candidate = format!("{base}-{idx}");
            if !self.instances.iter().any(|i| i.id == candidate) {
                return candidate;
            }
        }
        format!("{base}-{}", std::process::id())
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };

        let mut cfg = if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
            && val.get("instances").is_none()
            && val.get("minecraft_version").is_some()
        {
            migrate_legacy_config(&raw)
        } else {
            serde_json::from_str::<Self>(&raw).unwrap_or_default()
        };

        cfg.normalize();
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, body)
    }
}

fn migrate_legacy_config(raw: &str) -> LauncherConfig {
    let Ok(old) = serde_json::from_str::<LegacyLauncherConfig>(raw) else {
        return LauncherConfig::default();
    };
    let mut def_inst = InstanceProfile::default_pumpkincraft();
    if let Some(v) = old.minecraft_version {
        def_inst.minecraft_version = v;
    }
    if let Some(l) = old.loader_mode {
        def_inst.loader_mode = l;
    }
    if let Some(fv) = old.fabric_loader_version {
        def_inst.fabric_loader_version = fv;
    }
    if let Some(addr) = old.server_address {
        def_inst.server_address = addr;
    }
    if let Some(aj) = old.auto_join_server {
        def_inst.auto_join_server = aj;
    }
    if let Some(ar) = old.auto_register_server {
        def_inst.auto_register_server = ar;
    }
    if let Some(ram) = old.ram_mb {
        def_inst.ram_mb = ram;
    }
    if let Some(java) = old.java_distribution {
        def_inst.java_distribution = java;
    }
    if let Some(dm) = old.default_mods {
        def_inst.default_mods = dm;
    }
    if let Some(em) = old.extra_modrinth_mods {
        def_inst.extra_modrinth_mods = em;
    }
    def_inst.normalize();

    LauncherConfig {
        auth_mode: old.auth_mode,
        offline_username: old.offline_username.unwrap_or_else(|| "Player".to_string()),
        microsoft_client_id: old.microsoft_client_id.unwrap_or_default(),
        microsoft_cached_username: old.microsoft_cached_username,
        microsoft_cached_uuid: old.microsoft_cached_uuid,
        selected_account_id: DEFAULT_ACCOUNT_ID.to_string(),
        accounts: Vec::new(),
        minimize_on_launch: old.minimize_on_launch.unwrap_or(false),
        minimize_to_tray: true,
        close_on_launch: false,
        sound_effects: true,
        ui_scale: 1.0,
        default_game_options: GameOptionsDefaults::default(),
        discord_rpc: true,
        discord_app_id: String::new(),
        selected_instance_id: DEFAULT_INSTANCE_ID.to_string(),
        selected_rust_instance_id: DEFAULT_RUST_INSTANCE_ID.to_string(),
        last_seen_patch_note_id: String::new(),
        instances: vec![def_inst, InstanceProfile::default_rust_pumpkincraft()],
    }
}

/// Converts a display name into a filesystem-safe lowercase instance directory ID.
pub fn sanitize_instance_id(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            prev_dash = false;
        } else if (lower == '-' || lower == '_' || lower.is_whitespace())
            && !prev_dash
            && !out.is_empty()
        {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "instance".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

/// Validates offline usernames against Minecraft / SkyCore-Auth rules (3-16 chars, `[A-Za-z0-9_]`).
pub fn validate_offline_username(name: &str) -> Result<(), &'static str> {
    if name.len() < 3 || name.len() > 16 {
        return Err("Username harus 3–16 karakter.");
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Username hanya boleh huruf, angka, dan underscore (_).");
    }
    Ok(())
}

fn keyring_user_for(account_id: &str) -> String {
    format!("ms_refresh_{}", sanitize_instance_id(account_id))
}

pub fn save_ms_refresh_token_for(account_id: &str, token: &SecretString) -> Result<(), String> {
    let user = keyring_user_for(account_id);
    let entry = Entry::new(KEYRING_SERVICE, &user).map_err(|e| e.to_string())?;
    entry
        .set_password(token.expose_secret())
        .map_err(|e| e.to_string())
}

pub fn load_ms_refresh_token_for(account_id: &str) -> Option<SecretString> {
    let user = keyring_user_for(account_id);
    if let Ok(entry) = Entry::new(KEYRING_SERVICE, &user)
        && let Ok(pw) = entry.get_password()
    {
        return Some(SecretString::from(pw));
    }
    // Fallback to legacy single-account keyring slot.
    let legacy = Entry::new(KEYRING_SERVICE, KEYRING_REFRESH_USER).ok()?;
    legacy.get_password().ok().map(SecretString::from)
}

pub fn clear_ms_refresh_token_for(account_id: &str) {
    let user = keyring_user_for(account_id);
    if let Ok(entry) = Entry::new(KEYRING_SERVICE, &user) {
        let _ = entry.delete_credential();
    }
    if account_id == "ms-default"
        && let Ok(entry) = Entry::new(KEYRING_SERVICE, KEYRING_REFRESH_USER)
    {
        let _ = entry.delete_credential();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_offline_usernames() {
        assert!(validate_offline_username("Steve").is_ok());
        assert!(validate_offline_username("Player_123").is_ok());
        assert!(validate_offline_username("ab").is_err());
        assert!(validate_offline_username("TooLongPlayerName17").is_err());
        assert!(validate_offline_username("bad name!").is_err());
    }

    #[test]
    fn sanitizes_and_deduplicates_instance_ids() {
        assert_eq!(sanitize_instance_id("Survival 1.21.4!"), "survival-1214");
        assert_eq!(sanitize_instance_id("   "), "instance");

        let mut cfg = LauncherConfig::default();
        assert_eq!(cfg.unique_instance_id("PumpkinCraft"), "pumpkincraft-2");
        assert_eq!(cfg.unique_instance_id("My Modpack"), "my-modpack");
        let mut custom = InstanceProfile::default_pumpkincraft();
        custom.id = "my-modpack".into();
        custom.name = "My Modpack".into();
        custom.is_default = false;
        cfg.instances.push(custom);
        assert_eq!(cfg.unique_instance_id("My Modpack"), "my-modpack-2");
    }

    #[test]
    fn config_roundtrip_preserves_java_and_rust_instances() {
        let mut cfg = LauncherConfig::default();
        let mut custom_rust = InstanceProfile::default_rust_pumpkincraft();
        custom_rust.id = "pomme-test".into();
        custom_rust.name = "Pomme Test".into();
        custom_rust.is_default = false;
        custom_rust.rust_source = RustClientSource::GitHubRelease;
        custom_rust.rust_github_repo = "PommeMC/Client".into();
        cfg.instances.push(custom_rust);
        cfg.selected_rust_instance_id = "pomme-test".into();

        let json = serde_json::to_string(&cfg).expect("serialize");
        let mut parsed: LauncherConfig = serde_json::from_str(&json).expect("deserialize");
        parsed.normalize();

        assert_eq!(parsed.instances.len(), 3);
        assert_eq!(parsed.active_instance_for(Edition::Java).id, DEFAULT_INSTANCE_ID);
        assert_eq!(parsed.active_instance_for(Edition::Rust).id, "pomme-test");
        assert_eq!(
            parsed.active_instance_for(Edition::Rust).rust_github_repo,
            "PommeMC/Client"
        );
        assert!(parsed
            .instances
            .iter()
            .any(|i| i.id == DEFAULT_RUST_INSTANCE_ID && i.is_default && i.edition == Edition::Rust));
    }

    #[test]
    fn default_pumpkincraft_includes_simple_voice_chat() {
        let inst = InstanceProfile::default_pumpkincraft();
        assert!(inst
            .default_mods
            .iter()
            .any(|m| m.slug == "simple-voice-chat" && m.enabled));

        // Existing default instance config without simple-voice-chat migrates with it enabled.
        let mut legacy = InstanceProfile::default_pumpkincraft();
        legacy.default_mods.retain(|m| m.slug != "simple-voice-chat");
        legacy.normalize();
        assert!(legacy
            .default_mods
            .iter()
            .any(|m| m.slug == "simple-voice-chat" && m.enabled));
    }

    #[test]
    fn default_instance_title_has_no_official_suffix_and_ui_scale_clamps() {
        let mut inst = InstanceProfile::default_pumpkincraft();
        assert_eq!(inst.name, "PumpkinCraft");

        inst.name = "PumpkinCraft Official".to_string();
        inst.server_address = "play.pumpkincraft.net:25565".to_string();
        inst.normalize();
        assert_eq!(inst.name, "PumpkinCraft");
        assert_eq!(inst.server_address, DEFAULT_SERVER_PROD);

        let mut rust_inst = InstanceProfile::default_rust_pumpkincraft();
        assert_eq!(rust_inst.name, "PumpkinCraft");
        rust_inst.name = "PumpkinCraft Rust Edition".to_string();
        rust_inst.server_address = "play.pumpkincraft.net".to_string();
        rust_inst.normalize();
        assert_eq!(rust_inst.name, "PumpkinCraft");
        assert_eq!(rust_inst.server_address, DEFAULT_SERVER_PROD);

        assert_eq!(clamp_ui_scale(0.1), 0.75);
        assert_eq!(clamp_ui_scale(2.5), 1.50);
        assert_eq!(clamp_ui_scale(1.13), 1.15);
        assert_eq!(clamp_ui_scale(f64::NAN), 1.0);

        let legacy_mod_json = r#"{"slug":"sodium","name":"Sodium","description":"desc","category":"Performance","enabled":true}"#;
        let parsed: ModToggleItem = serde_json::from_str(legacy_mod_json).expect("legacy mod");
        assert_eq!(parsed.version_id, None);
        assert_eq!(parsed.icon_url, None);
    }

    #[test]
    fn seeds_and_applies_default_game_options_without_clobbering() {
        let dir = std::env::temp_dir().join(format!(
            "pumpkincraft_options_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let defaults = GameOptionsDefaults::default();
        assert_eq!(defaults.fov, 110);
        assert_eq!(defaults.gui_scale, 3);

        // Fresh directory gets seeded with fov:1.0 and guiScale:3
        assert!(ensure_default_game_options(&dir, &defaults).unwrap());
        let seeded = std::fs::read_to_string(dir.join("options.txt")).unwrap();
        assert!(seeded.contains("fov:1.0\n"));
        assert!(seeded.contains("guiScale:3\n"));
        assert!(seeded.contains("autoJump:false\n"));
        assert!(seeded.contains("tutorialStep:none\n"));

        // Second call must NOT overwrite user edits
        std::fs::write(dir.join("options.txt"), "fov:0.5\nkey_jump:key.keyboard.space\n").unwrap();
        assert!(!ensure_default_game_options(&dir, &defaults).unwrap());
        let kept = std::fs::read_to_string(dir.join("options.txt")).unwrap();
        assert!(kept.contains("fov:0.5\n"));

        // Explicit apply updates managed keys while preserving other lines
        apply_default_game_options(&dir, &defaults).unwrap();
        let merged = std::fs::read_to_string(dir.join("options.txt")).unwrap();
        assert!(merged.contains("fov:1.0\n"));
        assert!(merged.contains("guiScale:3\n"));
        assert!(merged.contains("key_jump:key.keyboard.space\n"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn seeds_pumpkincraft_horizon_radial_safely_and_idempotently() {
        assert!(is_pumpkincraft_server_address("mc.pumpkinproject.my.id"));
        assert!(is_pumpkincraft_server_address("MC.PUMPKINPROJECT.MY.ID:25565"));
        assert!(is_pumpkincraft_server_address("play.pumpkincraft.net"));
        assert!(!is_pumpkincraft_server_address("mc.hypixel.net"));
        assert!(!is_pumpkincraft_server_address(""));

        let dir = std::env::temp_dir().join(format!(
            "pumpkincraft_radial_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        // 1. Fresh instance creates 3 pages: PumpkinCraft + general + camera
        assert!(ensure_pumpkincraft_horizon_radial(&dir).unwrap());
        let fresh = std::fs::read_to_string(dir.join("horizon-controller.txt")).unwrap();
        assert!(fresh.contains("radial_0_label:PumpkinCraft\n"));
        assert!(fresh.contains("radial_0_slots:key.quickActions,"));
        assert!(fresh.contains("radial_1_preset:general\n"));
        assert!(fresh.contains("radial_2_preset:camera\n"));

        // 2. Second call is a no-op because marker exists (even if user deletes the page)
        std::fs::write(dir.join("horizon-controller.txt"), "lookDeadzone:0.18\n").unwrap();
        assert!(!ensure_pumpkincraft_horizon_radial(&dir).unwrap());

        // 3. Existing controller settings without marker preserve deadzone & shift existing radial pages
        let _ = std::fs::remove_file(dir.join(PUMPKINCRAFT_RADIAL_MARKER));
        std::fs::write(
            dir.join("horizon-controller.txt"),
            "lookDeadzone:0.18\nradialLayout:1\nradial_0_preset:general\nradial_1_preset:camera\n",
        )
        .unwrap();
        assert!(ensure_pumpkincraft_horizon_radial(&dir).unwrap());
        let merged = std::fs::read_to_string(dir.join("horizon-controller.txt")).unwrap();
        assert!(merged.contains("lookDeadzone:0.18\n"));
        assert!(merged.contains("radial_0_label:PumpkinCraft\n"));
        assert!(merged.contains("radial_1_preset:general\n"));
        assert!(merged.contains("radial_2_preset:camera\n"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
