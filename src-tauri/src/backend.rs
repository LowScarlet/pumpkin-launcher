//! Asynchronous Tauri backend managing auth, independent multi-instance Fabric/Vanilla launch,
//! Modrinth mods, and live logs.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use lighty_launcher::_event::ModloaderEvent;
use lighty_launcher::loaders::{Version, VersionMetaData};
use lighty_launcher::prelude::*;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::config::{
    AccountProfile, AuthMode, Edition, InstanceProfile, KEYRING_SERVICE, LauncherConfig,
    LoaderMode, clear_ms_refresh_token_for, load_ms_refresh_token_for, save_ms_refresh_token_for,
    validate_offline_username,
};
use crate::discord_rpc::{
    DiscordRpcManager, DiscordRpcStatus, LiveGamePresence, PresencePayload,
    extract_custom_zone_from_log, parse_mc_presence_log, unix_now_secs,
};
use crate::mods::{
    check_modrinth_compat, fetch_fabric_versions, resolve_multiloader_dep_bypasses,
    sync_mod_toggles_on_disk,
};
use crate::ms_pkce::authenticate_microsoft_pkce;
use crate::servers_dat::ensure_server_registered;
use crate::skins::sync_offline_skin_resource_pack;

const MAX_LOG_LINES: usize = 600;
const EVENT_SNAPSHOT: &str = "launcher://snapshot";
pub const EVENT_CONFIG: &str = "launcher://config";
const PUMPKIN_PRESENCE_MOD_JAR: &[u8] = include_bytes!("../resources/pumpkin-presence.jar");
const PUMPKIN_PRESENCE_MOD_FILENAME: &str = "pumpkin-presence.jar";
const PUMPKIN_PRESENCE_STATE_FILE: &str = ".pumpkin-presence.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCodePrompt {
    pub user_code: String,
    pub verification_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsAccountSummary {
    pub username: String,
    pub uuid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinecraftTextures {
    pub username: String,
    pub skin_data_url: Option<String>,
    pub cape_data_url: Option<String>,
    pub is_slim: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OnlinePlayerInfo {
    pub name: String,
    pub uuid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerReachability {
    Unknown,
    Checking,
    Online {
        latency_ms: u64,
        motd: Option<String>,
        players_online: Option<u32>,
        players_max: Option<u32>,
        players_sample: Vec<OnlinePlayerInfo>,
        favicon: Option<String>,
        server_version: Option<String>,
    },
    Offline { error: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeSnapshot {
    pub is_online: bool,
    pub discord_rpc_status: DiscordRpcStatus,
    pub busy: bool,
    pub phase: String,
    pub progress: Option<f32>,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub running_pid: Option<u32>,
    pub running_instance_id: Option<String>,
    pub running_edition: Option<Edition>,
    pub device_code: Option<DeviceCodePrompt>,
    pub ms_account: Option<MsAccountSummary>,
    pub authenticated_account_ids: Vec<String>,
    pub server_status: ServerReachability,
    pub last_error: Option<String>,
    pub logs: Vec<String>,
}

pub struct BackendState {
    pub config: Arc<Mutex<LauncherConfig>>,
    pub inner: Arc<Mutex<BackendInner>>,
    pub event_bus: EventBus,
    /// In-memory session caches (automatically reset on every launcher restart).
    pub server_icon_cache: Arc<Mutex<HashMap<String, Option<String>>>>,
    pub textures_cache: Arc<Mutex<HashMap<String, MinecraftTextures>>>,
    pub discord_rpc: Arc<Mutex<Option<Arc<DiscordRpcManager>>>>,
}

pub struct BackendInner {
    pub is_online: bool,
    pub discord_rpc_status: DiscordRpcStatus,
    pub launcher_started_at: u64,
    pub game_started_at: Option<u64>,
    pub active_screen: String,
    pub in_game_status: Option<String>,
    pub live_presence: Option<LiveGamePresence>,
    pub busy: bool,
    pub phase: String,
    pub progress: Option<f32>,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub running_pid: Option<u32>,
    pub running_instance_id: Option<String>,
    pub running_edition: Option<Edition>,
    pub running_native_child: bool,
    pub device_code: Option<DeviceCodePrompt>,
    pub ms_profiles: HashMap<String, UserProfile>,
    pub server_status: ServerReachability,
    pub last_error: Option<String>,
    pub logs: VecDeque<String>,
}

impl Default for BackendInner {
    fn default() -> Self {
        Self {
            is_online: true,
            discord_rpc_status: DiscordRpcStatus::Disabled,
            launcher_started_at: unix_now_secs(),
            game_started_at: None,
            active_screen: "play".to_string(),
            in_game_status: None,
            live_presence: None,
            busy: false,
            phase: "Siap dijalankan".to_string(),
            progress: None,
            downloaded_bytes: 0,
            total_bytes: 0,
            running_pid: None,
            running_instance_id: None,
            running_edition: None,
            running_native_child: false,
            device_code: None,
            ms_profiles: HashMap::new(),
            server_status: ServerReachability::Unknown,
            last_error: None,
            logs: VecDeque::with_capacity(MAX_LOG_LINES),
        }
    }
}

impl BackendInner {
    pub fn push_log(&mut self, line: impl Into<String>) {
        if self.logs.len() >= MAX_LOG_LINES {
            self.logs.pop_front();
        }
        self.logs.push_back(line.into());
    }

    pub fn snapshot(&self) -> RuntimeSnapshot {
        let mut auth_ids: Vec<String> = self.ms_profiles.keys().cloned().collect();
        auth_ids.sort();
        let first_ms = self.ms_profiles.values().next().map(|p| MsAccountSummary {
            username: p.username.clone(),
            uuid: p.uuid.clone(),
        });
        RuntimeSnapshot {
            is_online: self.is_online,
            discord_rpc_status: self.discord_rpc_status.clone(),
            busy: self.busy,
            phase: self.phase.clone(),
            progress: self.progress,
            downloaded_bytes: self.downloaded_bytes,
            total_bytes: self.total_bytes,
            running_pid: self.running_pid,
            running_instance_id: self.running_instance_id.clone(),
            running_edition: self.running_edition,
            device_code: self.device_code.clone(),
            ms_account: first_ms,
            authenticated_account_ids: auth_ids,
            server_status: self.server_status.clone(),
            last_error: self.last_error.clone(),
            logs: self.logs.iter().cloned().collect(),
        }
    }
}

impl BackendState {
    pub fn new(config: LauncherConfig) -> Self {
        Self {
            config: Arc::new(Mutex::new(config)),
            inner: Arc::new(Mutex::new(BackendInner::default())),
            event_bus: EventBus::new(1024),
            server_icon_cache: Arc::new(Mutex::new(HashMap::new())),
            textures_cache: Arc::new(Mutex::new(HashMap::new())),
            discord_rpc: Arc::new(Mutex::new(None)),
        }
    }

    pub fn emit_snapshot(&self, app: &AppHandle) {
        emit_inner_snapshot(&self.inner, app);
    }

    pub fn sync_discord_presence(&self) {
        sync_discord_presence_parts(&self.config, &self.inner, &self.discord_rpc);
    }
}

pub fn sync_discord_presence_parts(
    config: &Arc<Mutex<LauncherConfig>>,
    inner: &Arc<Mutex<BackendInner>>,
    rpc_slot: &Arc<Mutex<Option<Arc<DiscordRpcManager>>>>,
) {
    let Some(rpc) = rpc_slot.lock().ok().and_then(|g| g.clone()) else {
        return;
    };
    let Ok(cfg) = config.lock() else {
        return;
    };
    let Ok(st) = inner.lock() else {
        return;
    };

    let app_id = cfg.effective_discord_app_id();
    let enabled = cfg.discord_rpc;
    let active_inst = st
        .running_instance_id
        .as_deref()
        .and_then(|id| cfg.find_instance(id))
        .unwrap_or_else(|| cfg.active_instance());
    let username = cfg
        .active_account()
        .map(|a| a.username.as_str())
        .unwrap_or("Player");
    let java_count = cfg
        .instances
        .iter()
        .filter(|i| i.edition == Edition::Java)
        .count();
    let loader_label = match active_inst.loader_mode {
        LoaderMode::Fabric => "Fabric",
        LoaderMode::Vanilla => "Vanilla",
    };

    let web_base = LauncherConfig::effective_web_url();
    let config_server_short = active_inst
        .server_address
        .trim()
        .strip_suffix(":25565")
        .unwrap_or(active_inst.server_address.trim());

    // When playing, prefer live server reported by Fabric mod / Horizon control socket
    // so Discord IP & server icon update dynamically even if the player switches servers in-game.
    let effective_server: String = if st.running_pid.is_some() {
        if let Some(ref lp) = st.live_presence {
            lp.clean_server().unwrap_or_default()
        } else if st.in_game_status.as_deref() == Some("Di Main Menu") {
            String::new()
        } else {
            config_server_short.to_string()
        }
    } else {
        config_server_short.to_string()
    };

    let is_pumpkin_server =
        crate::config::is_pumpkincraft_server_address(&effective_server);

    // Large image: official server icon (PumpkinCraft branding icon, or public mcsrvstat icon
    // which automatically falls back to Minecraft's default "no server icon" if a server has none).
    let large_image = if is_pumpkin_server || effective_server.is_empty() {
        format!("{web_base}/api/server/branding/server-icon.png")
    } else {
        format!("https://api.mcsrvstat.us/icon/{effective_server}")
    };
    let large_text = if !effective_server.is_empty() {
        format!("{} • {effective_server}", active_inst.name)
    } else {
        format!("Pumpkin Launcher • {}", active_inst.name)
    };

    // Small image: player's Minecraft skin head (PumpkinCraft uses custom `/skin` endpoint with fallback)
    let player_head_url = if is_pumpkin_server {
        format!("{web_base}/api/launcher/skin-head/{username}")
    } else {
        format!("https://mc-heads.net/avatar/{username}/128")
    };
    let player_head_text = format!("{username} • MC {}", active_inst.minecraft_version);

    let (details, state, start_timestamp, small_image, small_text) = if st.running_pid.is_some() {
        let (playing_details, base_state) = if let Some(ref lp) = st.live_presence {
            let det = if !effective_server.is_empty() {
                effective_server.clone()
            } else if let Some(ref w) = lp.world
                && !w.trim().is_empty()
                && !lp.is_menu()
            {
                w.trim().to_string()
            } else {
                active_inst.name.clone()
            };
            (det, lp.format_state())
        } else {
            let sta = if let Some(ref live) = st.in_game_status {
                live.clone()
            } else if st.is_online && active_inst.auto_join_server && !effective_server.is_empty() {
                "Berada di Overworld".to_string()
            } else {
                "Di Main Menu".to_string()
            };
            let det = if !effective_server.is_empty() {
                effective_server.clone()
            } else {
                active_inst.name.clone()
            };
            (det, sta)
        };
        (
            playing_details,
            base_state,
            st.game_started_at.unwrap_or(st.launcher_started_at),
            Some(player_head_url),
            Some(player_head_text),
        )
    } else if st.busy {
        (
            if !effective_server.is_empty() {
                effective_server.clone()
            } else {
                active_inst.name.clone()
            },
            st.phase.clone(),
            st.launcher_started_at,
            Some(player_head_url),
            Some(player_head_text),
        )
    } else {
        let (det, sta) = match st.active_screen.as_str() {
            "onboarding" => (
                "Menyiapkan Akun Baru".to_string(),
                "Pumpkin Launcher".to_string(),
            ),
            "accounts" => (
                "Di Dressing Room".to_string(),
                format!("Akun: {username}"),
            ),
            "instances" => (
                "Mengelola Instances".to_string(),
                format!("{java_count} Instance • MC {}", active_inst.minecraft_version),
            ),
            "mods" => (
                format!("Mengelola Mods • {}", active_inst.name),
                format!("MC {} • {loader_label}", active_inst.minecraft_version),
            ),
            "screenshots" => (
                "Melihat Galeri Screenshot".to_string(),
                active_inst.name.clone(),
            ),
            "community" => (
                "Di Pumpkin Community".to_string(),
                "Discord & Hub".to_string(),
            ),
            "patch_notes" => (
                "Membaca Patch Notes".to_string(),
                "Pumpkin Launcher".to_string(),
            ),
            "settings" => (
                "Mengatur Launcher".to_string(),
                "Pumpkin Launcher".to_string(),
            ),
            _ => (
                if !effective_server.is_empty() {
                    effective_server.clone()
                } else {
                    "Di Pumpkin Launcher".to_string()
                },
                if !st.is_online {
                    format!("Mode Offline • {}", active_inst.name)
                } else {
                    format!(
                        "Siap main • {} (MC {})",
                        active_inst.name, active_inst.minecraft_version
                    )
                },
            ),
        };
        (
            det,
            sta,
            st.launcher_started_at,
            Some(player_head_url),
            Some(player_head_text),
        )
    };

    rpc.update(PresencePayload {
        enabled,
        app_id,
        details,
        state,
        start_timestamp,
        large_image,
        large_text,
        small_image,
        small_text,
    });
}

pub fn emit_inner_snapshot(inner: &Arc<Mutex<BackendInner>>, app: &AppHandle) {
    if let Ok(guard) = inner.lock() {
        let _ = app.emit(EVENT_SNAPSHOT, guard.snapshot());
    }
}

pub fn restore_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

pub fn start_event_forwarder(
    app: AppHandle,
    config: Arc<Mutex<LauncherConfig>>,
    inner: Arc<Mutex<BackendInner>>,
    discord_rpc: Arc<Mutex<Option<Arc<DiscordRpcManager>>>>,
    event_bus: &EventBus,
) {
    let mut rx = event_bus.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.next().await {
                Ok(event) => {
                    let game_exited = matches!(event, Event::InstanceExited(_));
                    let presence_changed = handle_library_event(&config, &inner, event);
                    emit_inner_snapshot(&inner, &app);
                    if presence_changed {
                        sync_discord_presence_parts(&config, &inner, &discord_rpc);
                    }
                    if game_exited {
                        restore_main_window(&app);
                    }
                }
                Err(lighty_launcher::event::EventReceiveError::Lagged { skipped }) => {
                    if let Ok(mut s) = inner.lock() {
                        s.push_log(format!("[Launcher] Melewati {skipped} event cepat"));
                    }
                    emit_inner_snapshot(&inner, &app);
                }
                Err(lighty_launcher::event::EventReceiveError::BusDropped) => break,
            }
        }
    });
}

pub async fn run_silent_ms_refresh(
    app: AppHandle,
    config_state: Arc<Mutex<LauncherConfig>>,
    inner: Arc<Mutex<BackendInner>>,
    event_bus: EventBus,
    client_id: String,
    account_id: String,
) {
    let client_id = client_id.trim();
    if client_id.is_empty() {
        return;
    }
    let Some(refresh_secret) = load_ms_refresh_token_for(&account_id) else {
        return;
    };

    if let Ok(mut s) = inner.lock() {
        s.busy = true;
        s.last_error = None;
        s.phase = "Memulihkan sesi Microsoft...".to_string();
    }
    emit_inner_snapshot(&inner, &app);

    let mut auth = MicrosoftAuth::new(client_id).with_keyring(KEYRING_SERVICE);
    let result = auth
        .authenticate_with_refresh_token(&refresh_secret, Some(&event_bus))
        .await;

    match result {
        Ok(profile) => {
            persist_refresh_token(&account_id, &profile);
            if let Ok(mut cfg) = config_state.lock() {
                if let Some(acc) = cfg.accounts.iter_mut().find(|a| a.id == account_id) {
                    acc.username = profile.username.clone();
                    acc.uuid = Some(profile.uuid.clone());
                }
                cfg.normalize();
                let _ = cfg.save();
                let _ = app.emit(EVENT_CONFIG, cfg.clone());
            }
            if let Ok(mut s) = inner.lock() {
                s.busy = false;
                s.phase = format!("Login Microsoft: {}", profile.username);
                s.push_log(format!(
                    "[Auth] Sesi Microsoft aktif untuk {}",
                    profile.username
                ));
                s.ms_profiles.insert(account_id, profile);
            }
        }
        Err(err) => {
            clear_ms_refresh_token_for(&account_id);
            if let Ok(mut s) = inner.lock() {
                s.busy = false;
                s.ms_profiles.remove(&account_id);
                s.phase = "Sesi Microsoft kedaluwarsa, silakan login ulang".to_string();
                s.push_log(format!("[Auth] Gagal refresh token Microsoft: {err}"));
            }
        }
    }
    emit_inner_snapshot(&inner, &app);
}

pub async fn run_ms_device_login(
    app: AppHandle,
    config_state: Arc<Mutex<LauncherConfig>>,
    inner: Arc<Mutex<BackendInner>>,
    event_bus: EventBus,
    client_id: String,
    target_account_id: Option<String>,
) {
    let client_id = client_id.trim();
    if client_id.is_empty() {
        if let Ok(mut s) = inner.lock() {
            s.last_error = Some(
                "Login Microsoft belum diaktifkan pada build launcher ini (Azure Client ID belum diset di backend)."
                    .to_string(),
            );
        }
        emit_inner_snapshot(&inner, &app);
        return;
    }

    if let Ok(mut s) = inner.lock() {
        s.busy = true;
        s.last_error = None;
        s.device_code = None;
        s.phase = "Membuka browser untuk login Microsoft...".to_string();
        s.push_log("[Auth] Memulai Microsoft OAuth 2.0 PKCE (1-klik browser login)...");
    }
    emit_inner_snapshot(&inner, &app);

    let pkce_inner = Arc::clone(&inner);
    let pkce_app = app.clone();
    let refresh_res = authenticate_microsoft_pkce(client_id, move |auth_url| {
        if let Ok(mut s) = pkce_inner.lock() {
            s.phase = "Menunggu konfirmasi login di browser Microsoft...".to_string();
            s.push_log("[Auth] Browser dibuka — silakan selesaikan login Microsoft di browser.");
        }
        emit_inner_snapshot(&pkce_inner, &pkce_app);
        open_url_in_browser(auth_url);
    })
    .await;

    let refresh_secret = match refresh_res {
        Ok(secret) => {
            restore_main_window(&app);
            if let Ok(mut s) = inner.lock() {
                s.phase = "Memverifikasi profil Xbox & Minecraft...".to_string();
                s.push_log("[Auth] Callback browser diterima, menukar token Xbox & Minecraft...");
            }
            emit_inner_snapshot(&inner, &app);
            secret
        }
        Err(err) => {
            if let Ok(mut s) = inner.lock() {
                s.busy = false;
                s.device_code = None;
                s.last_error = Some(format!("Login Microsoft gagal: {err}"));
                s.phase = "Login Microsoft gagal".to_string();
                s.push_log(format!("[Auth] Error PKCE: {err}"));
            }
            emit_inner_snapshot(&inner, &app);
            return;
        }
    };

    let mut auth = MicrosoftAuth::new(client_id).with_keyring(KEYRING_SERVICE);
    let result = auth
        .authenticate_with_refresh_token(&refresh_secret, Some(&event_bus))
        .await;
    match result {
        Ok(profile) => {
            let assigned_id = if let Ok(mut cfg) = config_state.lock() {
                let existing_id = target_account_id
                    .as_deref()
                    .and_then(|tid| cfg.accounts.iter().find(|a| a.id == tid).map(|a| a.id.clone()))
                    .or_else(|| {
                        cfg.accounts
                            .iter()
                            .find(|a| {
                                a.kind == AuthMode::Microsoft
                                    && a.uuid.as_deref() == Some(profile.uuid.as_str())
                            })
                            .map(|a| a.id.clone())
                    });

                let final_id = if let Some(eid) = existing_id {
                    if let Some(acc) = cfg.accounts.iter_mut().find(|a| a.id == eid) {
                        acc.username = profile.username.clone();
                        acc.uuid = Some(profile.uuid.clone());
                    }
                    eid
                } else {
                    let new_id = cfg.unique_account_id(AuthMode::Microsoft, &profile.username);
                    let acc = AccountProfile::new_microsoft(
                        new_id.clone(),
                        profile.username.clone(),
                        profile.uuid.clone(),
                    );
                    cfg.accounts.push(acc);
                    new_id
                };

                cfg.selected_account_id = final_id.clone();
                cfg.normalize();
                let _ = cfg.save();
                let _ = app.emit(EVENT_CONFIG, cfg.clone());
                final_id
            } else {
                "ms-default".to_string()
            };

            persist_refresh_token(&assigned_id, &profile);
            if let Ok(mut s) = inner.lock() {
                s.busy = false;
                s.device_code = None;
                s.phase = format!("Login Microsoft berhasil: {}", profile.username);
                s.push_log(format!("[Auth] Berhasil login sebagai {}", profile.username));
                s.ms_profiles.insert(assigned_id, profile);
            }
        }
        Err(err) => {
            if let Ok(mut s) = inner.lock() {
                s.busy = false;
                s.device_code = None;
                s.last_error = Some(format!("Login Microsoft gagal: {err}"));
                s.phase = "Login Microsoft gagal".to_string();
                s.push_log(format!("[Auth] Error: {err}"));
            }
        }
    }
    emit_inner_snapshot(&inner, &app);
}

pub async fn run_server_ping(
    app: AppHandle,
    inner: Arc<Mutex<BackendInner>>,
    icon_cache: Arc<Mutex<HashMap<String, Option<String>>>>,
    address: String,
) {
    let Some(cache_key) = normalize_server_addr(&address).map(|s| s.to_ascii_lowercase()) else {
        if let Ok(mut s) = inner.lock() {
            s.server_status = ServerReachability::Offline {
                error: "Alamat kosong".into(),
            };
        }
        emit_inner_snapshot(&inner, &app);
        return;
    };

    if let Ok(mut s) = inner.lock() {
        s.server_status = ServerReachability::Checking;
    }
    emit_inner_snapshot(&inner, &app);

    let Some(resolved) = resolve_minecraft_server_target(&address).await else {
        if let Ok(mut s) = inner.lock() {
            s.server_status = ServerReachability::Offline {
                error: "Alamat tidak valid".into(),
            };
        }
        emit_inner_snapshot(&inner, &app);
        return;
    };
    let connect_addr = resolved.connect_addr();

    let started = Instant::now();
    let res = tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(&connect_addr)).await;
    let status = match res {
        Ok(Ok(mut stream)) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            let slp = tokio::time::timeout(
                Duration::from_secs(3),
                query_minecraft_slp(&mut stream, &resolved.connect_host, resolved.connect_port),
            )
            .await
            .ok()
            .and_then(|r| r.ok());
            let favicon = slp.as_ref().and_then(|info| info.favicon.clone());
            let players_online = slp.as_ref().and_then(|info| info.players_online);
            let players_sample = slp
                .as_ref()
                .map(|info| info.players_sample.clone())
                .unwrap_or_default();
            if let Ok(mut cache) = icon_cache.lock() {
                cache.insert(cache_key.clone(), favicon.clone());
                let resolved_key = connect_addr.to_ascii_lowercase();
                if resolved_key != cache_key {
                    cache.insert(resolved_key, favicon.clone());
                }
            }
            ServerReachability::Online {
                latency_ms,
                motd: slp.as_ref().and_then(|info| info.motd.clone()),
                players_online,
                players_max: slp.as_ref().and_then(|info| info.players_max),
                players_sample,
                favicon,
                server_version: slp.as_ref().and_then(|info| info.server_version.clone()),
            }
        }
        Ok(Err(err)) => {
            if resolved.via_srv {
                evict_minecraft_srv_cache(&resolved.original_host);
            }
            ServerReachability::Offline {
                error: err.to_string(),
            }
        }
        Err(_) => {
            if resolved.via_srv {
                evict_minecraft_srv_cache(&resolved.original_host);
            }
            ServerReachability::Offline {
                error: "Timeout".into(),
            }
        }
    };

    let needs_fallback = match &status {
        ServerReachability::Online {
            players_online,
            players_sample,
            ..
        } => {
            let online = players_online.unwrap_or(0) as usize;
            online > 0 && players_sample.len() < online.min(6)
        }
        _ => false,
    };

    if let Ok(mut s) = inner.lock() {
        s.server_status = status;
    }
    emit_inner_snapshot(&inner, &app);

    // Fallback to mcsrvstat.us when server has players online but SLP omitted/truncated sample
    // (e.g. server exposes full player list via UDP Query instead of TCP SLP sample).
    if needs_fallback {
        let extra_players = fetch_mcsrvstat_players(&connect_addr).await;
        if !extra_players.is_empty() {
            let mut updated = false;
            if let Ok(mut s) = inner.lock()
                && let ServerReachability::Online {
                    ref mut players_sample,
                    ..
                } = s.server_status
                && extra_players.len() > players_sample.len()
            {
                *players_sample = extra_players;
                updated = true;
            }
            if updated {
                emit_inner_snapshot(&inner, &app);
            }
        }
    }
}

/// Fetches a server's 64x64 SLP favicon and caches it in memory for the current launcher session
/// (cache is automatically reset on every launcher restart).
pub async fn fetch_or_get_cached_server_icon(
    icon_cache: &Arc<Mutex<HashMap<String, Option<String>>>>,
    address: &str,
) -> Option<String> {
    let key = normalize_server_addr(address)?.to_ascii_lowercase();
    if let Ok(cache) = icon_cache.lock()
        && let Some(cached) = cache.get(&key)
    {
        return cached.clone();
    }

    let resolved = resolve_minecraft_server_target(address).await?;
    let connect_addr = resolved.connect_addr();

    let favicon = match tokio::time::timeout(
        Duration::from_secs(3),
        TcpStream::connect(&connect_addr),
    )
    .await
    {
        Ok(Ok(mut stream)) => tokio::time::timeout(
            Duration::from_secs(3),
            query_minecraft_slp(&mut stream, &resolved.connect_host, resolved.connect_port),
        )
        .await
        .ok()
        .and_then(|r| r.ok())
        .and_then(|info| info.favicon),
        _ => None,
    };

    if let Ok(mut cache) = icon_cache.lock() {
        cache.insert(key, favicon.clone());
    }
    favicon
}

pub async fn run_launch(
    app: AppHandle,
    config_state: Arc<Mutex<LauncherConfig>>,
    inner: Arc<Mutex<BackendInner>>,
    discord_rpc: Arc<Mutex<Option<Arc<DiscordRpcManager>>>>,
    event_bus: EventBus,
    config: LauncherConfig,
    instance: InstanceProfile,
) {
    let mc_version = instance.minecraft_version.trim();
    if mc_version.is_empty() {
        finish_launch_error(&inner, &app, "Versi Minecraft tidak boleh kosong.");
        sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
        return;
    }

    if let Ok(mut s) = inner.lock() {
        if s.busy || s.running_pid.is_some() {
            return;
        }
        s.busy = true;
        s.running_instance_id = Some(instance.id.clone());
        s.running_edition = Some(Edition::Java);
        s.in_game_status = None;
        s.game_started_at = None;
        s.last_error = None;
        s.progress = None;
        s.downloaded_bytes = 0;
        s.total_bytes = 0;
        s.phase = format!("Menyiapkan instance '{}'...", instance.name);
        s.push_log(format!(
            "[Launcher] Memulai instance '{}' [{}] (MC {mc_version}, {:?})...",
            instance.name, instance.id, instance.loader_mode
        ));
    }
    emit_inner_snapshot(&inner, &app);
    sync_discord_presence_parts(&config_state, &inner, &discord_rpc);

    // 1. Check live connectivity & authenticate active account
    let is_online = check_internet_connectivity().await;
    if let Ok(mut s) = inner.lock() {
        s.is_online = is_online;
    }

    let Some(active_account) = config.active_account().cloned() else {
        finish_launch_error(
            &inner,
            &app,
            "Belum ada akun terdaftar. Daftarkan minimal 1 akun terlebih dahulu.",
        );
        return;
    };
    let profile: UserProfile = match active_account.kind {
        AuthMode::Offline => {
            let username = active_account.username.trim();
            if let Err(msg) = validate_offline_username(username) {
                finish_launch_error(&inner, &app, msg);
                return;
            }
            let mut auth = OfflineAuth::new(username);
            match auth.authenticate(Some(&event_bus)).await {
                Ok(p) => p,
                Err(err) => {
                    finish_launch_error(&inner, &app, &format!("Autentikasi offline gagal: {err}"));
                    return;
                }
            }
        }
        AuthMode::Microsoft => {
            if !is_online {
                // Allow cached Microsoft account to play Singleplayer offline using its username
                let mut auth = OfflineAuth::new(active_account.username.trim());
                match auth.authenticate(Some(&event_bus)).await {
                    Ok(p) => p,
                    Err(err) => {
                        finish_launch_error(
                            &inner,
                            &app,
                            &format!("Gagal memulai sesi offline: {err}"),
                        );
                        return;
                    }
                }
            } else {
                let cached = inner
                    .lock()
                    .ok()
                    .and_then(|s| s.ms_profiles.get(&active_account.id).cloned());
                if let Some(p) = cached {
                    p
                } else {
                    let effective_client_id = config.effective_microsoft_client_id();
                    let client_id = effective_client_id.trim();
                    let Some(refresh_secret) = (!client_id.is_empty())
                        .then(|| load_ms_refresh_token_for(&active_account.id))
                        .flatten()
                    else {
                        finish_launch_error(
                            &inner,
                            &app,
                            "Belum login akun Microsoft ini. Masuk dulu lewat halaman Accounts.",
                        );
                        return;
                    };
                    let mut auth = MicrosoftAuth::new(client_id).with_keyring(KEYRING_SERVICE);
                    match auth
                        .authenticate_with_refresh_token(&refresh_secret, Some(&event_bus))
                        .await
                    {
                        Ok(p) => {
                            persist_refresh_token(&active_account.id, &p);
                            if let Ok(mut s) = inner.lock() {
                                s.ms_profiles.insert(active_account.id.clone(), p.clone());
                            }
                            p
                        }
                        Err(err) => {
                            finish_launch_error(
                                &inner,
                                &app,
                                &format!("Sesi Microsoft habis ({err}). Silakan login ulang."),
                            );
                            return;
                        }
                    }
                }
            }
        }
    };

    // 2. Ensure configured server exists inside `instances/<id>/servers.dat`
    let instance_dir = LauncherConfig::instance_dir(&instance.id);
    let mods_dir = LauncherConfig::instance_mods_dir(&instance.id);
    // Keep original trimmed address (without forcing `:25565`) for Minecraft `servers.dat` and
    // `--quickPlayMultiplayer` so Minecraft can resolve `_minecraft._tcp` SRV records natively.
    let raw_server_addr = {
        let trimmed = instance.server_address.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    };
    let server_target = normalize_server_addr(&instance.server_address);

    // 2a. Seed default in-game `options.txt` (FOV, GUI Scale, Render Distance, etc.) on fresh instances
    if let Ok(true) =
        crate::config::ensure_default_game_options(&instance_dir, &config.default_game_options)
        && let Ok(mut s) = inner.lock()
    {
        s.push_log(format!(
            "[Options] options.txt default dibuat untuk instances/{} (FOV {}, GUI Scale {})",
            instance.id, config.default_game_options.fov, config.default_game_options.gui_scale
        ));
    }

    // 2a-bis. Auto-bundle `pumpkin-presence.jar` into Fabric instances & start live presence poller
    let _ = std::fs::remove_file(instance_dir.join(PUMPKIN_PRESENCE_STATE_FILE));
    if instance.loader_mode == LoaderMode::Fabric {
        let _ = std::fs::create_dir_all(&mods_dir);
        let target_mod = mods_dir.join(PUMPKIN_PRESENCE_MOD_FILENAME);
        let needs_write = std::fs::metadata(&target_mod)
            .map(|m| m.len() != PUMPKIN_PRESENCE_MOD_JAR.len() as u64)
            .unwrap_or(true);
        if needs_write {
            let _ = std::fs::write(&target_mod, PUMPKIN_PRESENCE_MOD_JAR);
        }
        spawn_java_presence_poller(
            instance_dir.join(PUMPKIN_PRESENCE_STATE_FILE),
            instance.id.clone(),
            Arc::clone(&config_state),
            Arc::clone(&inner),
            Arc::clone(&discord_rpc),
        );
    }

    // 2b. Sync offline skin Resource Pack (`PumpkinSkinCache.zip`):
    // Enable ONLY when offline (No Internet) OR Singleplayer (no server address);
    // automatically unload from options.txt for Online Multiplayer.
    let enable_offline_skin_pack = !is_online || server_target.is_none();
    match sync_offline_skin_resource_pack(
        &instance_dir,
        &active_account.username,
        enable_offline_skin_pack,
    ) {
        Ok(true) => {
            if let Ok(mut s) = inner.lock() {
                s.push_log(format!(
                    "[Skins] PumpkinSkinCache.zip diaktifkan untuk skin '{}' (Mode Offline/Singleplayer)",
                    active_account.username
                ));
            }
        }
        Ok(false) => {}
        Err(err) => {
            if let Ok(mut s) = inner.lock() {
                s.push_log(format!("[Skins] Peringatan gagal sync skin pack: {err}"));
            }
        }
    }

    if instance.auto_register_server
        && let Some(ref addr) = raw_server_addr
    {
        let label = if instance.is_default {
            "PumpkinCraft"
        } else {
            instance.name.as_str()
        };
        match ensure_server_registered(&instance_dir, label, addr) {
            Ok(true) => {
                if let Ok(mut s) = inner.lock() {
                    s.push_log(format!(
                        "[Servers] Server '{addr}' didaftarkan otomatis ke instances/{}/servers.dat",
                        instance.id
                    ));
                }
            }
            Ok(false) => {}
            Err(err) => {
                if let Ok(mut s) = inner.lock() {
                    s.push_log(format!("[Servers] Gagal update servers.dat: {err}"));
                }
            }
        }
    }

    // 2c. Offline launch path (zero network calls; uses already-installed files & portable JRE)
    if !is_online {
        run_offline_java_launch(app, config_state, inner, discord_rpc, config, instance, profile)
            .await;
        return;
    }

    // 3. Configure VersionBuilder isolated to `instances/<id>/`
    let mut version = match instance.loader_mode {
        LoaderMode::Vanilla => new_portable_builder(&instance.id, Loader::Vanilla, "", mc_version),
        LoaderMode::Fabric => {
            if let Ok(mut s) = inner.lock() {
                s.phase = format!("Memeriksa Fabric Loader untuk MC {mc_version}...");
            }
            emit_inner_snapshot(&inner, &app);

            let loader_ver = match resolve_fabric_version(
                mc_version,
                instance.fabric_loader_version.trim(),
            )
            .await
            {
                Ok(v) => v,
                Err(err) => {
                    finish_launch_error(
                        &inner,
                        &app,
                        &format!(
                            "Fabric tidak tersedia untuk MC {mc_version} ({err}). Ubah loader ke Vanilla atau gunakan versi MC yang didukung Fabric."
                        ),
                    );
                    return;
                }
            };

            if let Ok(mut s) = inner.lock() {
                s.push_log(format!("[Fabric] Menggunakan Fabric Loader {loader_ver}"));
            }

            // Sync disabled mods on disk for THIS instance only.
            let enabled_items = instance.enabled_modrinth_items();
            let enabled_slugs: Vec<String> = enabled_items.iter().map(|m| m.slug.clone()).collect();
            let disabled_slugs: Vec<String> = instance
                .default_mods
                .iter()
                .chain(&instance.extra_modrinth_mods)
                .filter(|m| !m.enabled)
                .map(|m| m.slug.clone())
                .collect();
            let _ = sync_mod_toggles_on_disk(&mods_dir, &enabled_slugs, &disabled_slugs);

            let mut compatible_mods: Vec<(String, Option<String>)> = Vec::new();
            let mut auto_slugs: Vec<String> = Vec::new();
            for item in &enabled_items {
                if let Some(vid) = item
                    .version_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if let Some(fname) = item
                        .filename
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        let disabled_path = mods_dir.join(format!("{fname}.disabled"));
                        if disabled_path.is_file() {
                            let _ = std::fs::rename(&disabled_path, mods_dir.join(fname));
                        }
                    }
                    if let Ok(mut s) = inner.lock() {
                        let ver_label = item
                            .version_number
                            .as_deref()
                            .filter(|v| !v.trim().is_empty())
                            .unwrap_or(vid);
                        s.push_log(format!(
                            "[Mods] Menggunakan versi terpin '{}' ({ver_label})",
                            item.slug
                        ));
                    }
                    compatible_mods.push((item.slug.clone(), Some(vid.to_string())));
                } else {
                    auto_slugs.push(item.slug.clone());
                }
            }

            if !auto_slugs.is_empty() {
                if let Ok(mut s) = inner.lock() {
                    s.phase = format!(
                        "Memeriksa kompatibilitas {} mod di Modrinth...",
                        auto_slugs.len()
                    );
                }
                emit_inner_snapshot(&inner, &app);

                match check_modrinth_compat(&auto_slugs, mc_version, "fabric").await {
                    Ok(results) => {
                        for info in results {
                            if info.compatible {
                                compatible_mods.push((info.slug, None));
                            } else if let Ok(mut s) = inner.lock() {
                                s.push_log(format!(
                                    "[Mods] Melewati '{}' — belum tersedia untuk MC {mc_version} (Fabric)",
                                    info.slug
                                ));
                            }
                        }
                    }
                    Err(err) => {
                        if let Ok(mut s) = inner.lock() {
                            s.push_log(format!(
                                "[Mods] Peringatan cek kompatibilitas gagal ({err}), mencoba install langsung..."
                            ));
                        }
                        for slug in auto_slugs {
                            compatible_mods.push((slug, None));
                        }
                    }
                }
            }

            if !compatible_mods.is_empty() {
                let (sanitized_mods, bypass_logs) = resolve_multiloader_dep_bypasses(
                    &mods_dir,
                    compatible_mods,
                    mc_version,
                    "fabric",
                )
                .await;
                if !bypass_logs.is_empty()
                    && let Ok(mut s) = inner.lock()
                {
                    for line in bypass_logs {
                        s.push_log(line);
                    }
                }
                compatible_mods = sanitized_mods;
            }

            let builder =
                new_portable_builder(&instance.id, Loader::Fabric, &loader_ver, mc_version);
            if compatible_mods.is_empty() {
                builder
            } else {
                builder.with_mod().with_modrinth_mods(compatible_mods).done()
            }
        }
    };

    // 3b. Snapshot resolved launch metadata onto disk so future Offline launches work seamlessly
    if let Ok(meta) = version.get_metadata().await
        && let VersionMetaData::Version(ref v) = *meta
    {
        save_offline_launch_spec(&instance_dir, &instance, v);
    }

    // 4. Launch Minecraft with JVM & QuickPlay flags
    let xms_mb = instance.ram_mb.min(1024);
    let java_dist = instance.java_distribution.to_distribution();

    let mut launch_builder = version
        .launch(&profile, java_dist)
        .with_event_bus(&event_bus)
        .with_jvm_options()
        .set("Xms", format!("{xms_mb}M"))
        .set("Xmx", format!("{}M", instance.ram_mb))
        .set("XX:+UseG1GC", "")
        .done()
        .with_arguments()
        .set(KEY_LAUNCHER_NAME, "Pumpkin Launcher")
        .set(KEY_LAUNCHER_VERSION, env!("CARGO_PKG_VERSION"));

    if instance.auto_join_server
        && let Some(addr) = raw_server_addr
    {
        launch_builder = launch_builder.set("quickPlayMultiplayer", addr);
    }

    let result = launch_builder.done().run().await;

    if let Ok(mut s) = inner.lock() {
        s.busy = false;
        s.progress = None;
        match result {
            Ok(()) => {
                s.phase = format!("Instance '{}' sedang berjalan!", instance.name);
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
            Err(err) => {
                s.running_instance_id = None;
                s.running_edition = None;
                s.last_error = Some(format!("Gagal launch Minecraft: {err}"));
                s.phase = "Launch gagal".to_string();
                s.push_log(format!("[Error] {err}"));
            }
        }
    }
    emit_inner_snapshot(&inner, &app);
    sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
}

pub fn new_portable_builder(
    instance_id: &str,
    loader: Loader,
    loader_version: &str,
    mc_version: &str,
) -> VersionBuilder<Loader> {
    let mut vb = VersionBuilder::new(instance_id, loader, loader_version, mc_version);
    let game_dir = LauncherConfig::instance_dir(instance_id);
    vb.game_dirs = game_dir.clone();
    vb.runtime_dir = game_dir;
    vb.java_dirs = LauncherConfig::java_dir();
    vb
}

/// Lightweight, reliable internet connectivity check using parallel TCP probes to public HTTPS ports.
pub async fn check_internet_connectivity() -> bool {
    let p1 = tokio::time::timeout(Duration::from_millis(2200), TcpStream::connect("1.1.1.1:443"));
    let p2 = tokio::time::timeout(Duration::from_millis(2200), TcpStream::connect("8.8.8.8:443"));
    let p3 = tokio::time::timeout(
        Duration::from_millis(2500),
        TcpStream::connect("piston-meta.mojang.com:443"),
    );
    let (r1, r2, r3) = tokio::join!(p1, p2, p3);
    matches!(r1, Ok(Ok(_))) || matches!(r2, Ok(Ok(_))) || matches!(r3, Ok(Ok(_)))
}

/// Periodic background connectivity monitor (checks immediately on startup, then every 15s while idle).
pub fn start_connectivity_monitor(
    app: AppHandle,
    config: Arc<Mutex<LauncherConfig>>,
    inner: Arc<Mutex<BackendInner>>,
    icon_cache: Arc<Mutex<HashMap<String, Option<String>>>>,
    discord_rpc: Arc<Mutex<Option<Arc<DiscordRpcManager>>>>,
) {
    tauri::async_runtime::spawn(async move {
        let mut first = true;
        loop {
            if !first {
                tokio::time::sleep(Duration::from_secs(15)).await;
            }
            first = false;

            // Pause background probing while Minecraft is actively running
            let is_running = inner
                .lock()
                .ok()
                .is_some_and(|s| s.running_pid.is_some());
            if is_running {
                continue;
            }

            let online = check_internet_connectivity().await;
            let (changed, was_offline) = if let Ok(mut s) = inner.lock() {
                let prev = s.is_online;
                s.is_online = online;
                if !online {
                    s.server_status = ServerReachability::Offline {
                        error: "Tidak ada koneksi internet".into(),
                    };
                }
                (prev != online, !prev && online)
            } else {
                (false, false)
            };

            if changed {
                emit_inner_snapshot(&inner, &app);
                sync_discord_presence_parts(&config, &inner, &discord_rpc);
            }

            // When connection returns, refresh active server MOTD & status automatically
            if was_offline {
                let addr = config
                    .lock()
                    .ok()
                    .map(|c| c.active_instance().server_address.clone())
                    .unwrap_or_default();
                if !addr.trim().is_empty() {
                    let ping_app = app.clone();
                    let ping_inner = Arc::clone(&inner);
                    let ping_icons = Arc::clone(&icon_cache);
                    tauri::async_runtime::spawn(async move {
                        run_server_ping(ping_app, ping_inner, ping_icons, addr).await;
                    });
                }
            }
        }
    });
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct OfflineLaunchSpec {
    minecraft_version: String,
    loader_mode: LoaderMode,
    main_class: String,
    java_major: u8,
    asset_index_id: Option<String>,
    library_paths: Vec<String>,
}

const OFFLINE_SPEC_FILE: &str = ".pumpkin_offline_launch.json";

fn save_offline_launch_spec(
    instance_dir: &Path,
    instance: &InstanceProfile,
    version: &Version,
) {
    let spec = OfflineLaunchSpec {
        minecraft_version: instance.minecraft_version.clone(),
        loader_mode: instance.loader_mode,
        main_class: version.main_class.main_class.clone(),
        java_major: version.java_version.major_version,
        asset_index_id: version.assets_index.as_ref().map(|a| a.id.clone()),
        library_paths: version
            .libraries
            .iter()
            .filter_map(|lib| lib.path.clone())
            .collect(),
    };
    if let Ok(raw) = serde_json::to_string_pretty(&spec) {
        let _ = std::fs::write(instance_dir.join(OFFLINE_SPEC_FILE), raw);
    }
}

/// Returns true if an instance already has its client JAR, libraries, and a portable JRE on disk
/// so it can be launched completely offline without downloading anything.
pub fn is_instance_installed(instance_id: &str) -> bool {
    let dir = LauncherConfig::instance_dir(instance_id);
    let client_jar = dir.join(format!("{}.jar", crate::config::sanitize_instance_id(instance_id)));
    let has_jar = client_jar
        .metadata()
        .map(|m| m.is_file() && m.len() > 100_000)
        .unwrap_or(false);
    let libs_dir = dir.join("libraries");
    let has_libs = libs_dir.is_dir()
        && std::fs::read_dir(&libs_dir)
            .ok()
            .and_then(|mut it| it.next())
            .is_some();
    has_jar && has_libs && find_portable_java_exe(&LauncherConfig::java_dir(), None).is_some()
}

pub fn list_installed_instance_ids(instances: &[InstanceProfile]) -> Vec<String> {
    instances
        .iter()
        .filter(|i| i.edition == Edition::Java && is_instance_installed(&i.id))
        .map(|i| i.id.clone())
        .collect()
}

fn find_portable_java_exe(java_root: &Path, preferred_major: Option<u8>) -> Option<PathBuf> {
    let exe_name = if cfg!(target_os = "windows") {
        "java.exe"
    } else {
        "java"
    };
    let mut candidates = Vec::new();
    collect_files_named(java_root, exe_name, 4, &mut candidates);
    if let Some(major) = preferred_major {
        let needle = format!("_{major}");
        let needle_alt = format!("jdk-{major}");
        if let Some(found) = candidates.iter().find(|p| {
            let s = p.to_string_lossy().to_ascii_lowercase();
            s.contains(&needle) || s.contains(&needle_alt)
        }) {
            return Some(found.clone());
        }
    }
    candidates.sort();
    candidates.pop()
}

fn collect_files_named(dir: &Path, target_name: &str, max_depth: usize, out: &mut Vec<PathBuf>) {
    if max_depth == 0 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files_named(&path, target_name, max_depth - 1, out);
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(target_name))
        {
            out.push(path);
        }
    }
}

fn collect_all_jars(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_all_jars(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jar"))
        {
            out.push(path);
        }
    }
}

fn detect_latest_asset_index(assets_dir: &Path) -> String {
    let indexes_dir = assets_dir.join("indexes");
    let mut best: Option<(std::time::SystemTime, String)> = None;
    if let Ok(entries) = std::fs::read_dir(&indexes_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                let mtime = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
                    best = Some((mtime, stem.to_string()));
                }
            }
        }
    }
    best.map(|(_, s)| s).unwrap_or_else(|| "legacy".to_string())
}

async fn run_offline_java_launch(
    app: AppHandle,
    config_state: Arc<Mutex<LauncherConfig>>,
    inner: Arc<Mutex<BackendInner>>,
    discord_rpc: Arc<Mutex<Option<Arc<DiscordRpcManager>>>>,
    config: LauncherConfig,
    instance: InstanceProfile,
    profile: UserProfile,
) {
    if !is_instance_installed(&instance.id) {
        finish_launch_error(
            &inner,
            &app,
            "Mode Offline: File game instance ini belum terinstall. Hubungkan ke internet dulu untuk mengunduh pertama kali.",
        );
        sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
        return;
    }

    let instance_dir = LauncherConfig::instance_dir(&instance.id);
    let libs_dir = instance_dir.join("libraries");
    let assets_dir = instance_dir.join("assets");
    let natives_dir = instance_dir.join("natives");
    let client_jar = instance_dir.join(format!(
        "{}.jar",
        crate::config::sanitize_instance_id(&instance.id)
    ));

    let spec = std::fs::read_to_string(instance_dir.join(OFFLINE_SPEC_FILE))
        .ok()
        .and_then(|raw| serde_json::from_str::<OfflineLaunchSpec>(&raw).ok());

    let java_major = spec.as_ref().map(|s| s.java_major);
    let Some(java_exe) = find_portable_java_exe(&LauncherConfig::java_dir(), java_major) else {
        finish_launch_error(
            &inner,
            &app,
            "Mode Offline: Runtime Java belum ditemukan di folder jre/. Hubungkan ke internet untuk mengunduh Java.",
        );
        return;
    };

    let main_class = spec
        .as_ref()
        .map(|s| s.main_class.clone())
        .unwrap_or_else(|| match instance.loader_mode {
            LoaderMode::Fabric => "net.fabricmc.loader.impl.launch.knot.KnotClient".to_string(),
            LoaderMode::Vanilla => "net.minecraft.client.main.Main".to_string(),
        });

    let asset_index = spec
        .as_ref()
        .and_then(|s| s.asset_index_id.clone())
        .unwrap_or_else(|| detect_latest_asset_index(&assets_dir));

    let mut cp_entries: Vec<PathBuf> = Vec::new();
    if let Some(ref s) = spec
        && !s.library_paths.is_empty()
    {
        for rel in &s.library_paths {
            let p = libs_dir.join(rel);
            if p.is_file() {
                cp_entries.push(p);
            }
        }
    }
    if cp_entries.is_empty() {
        collect_all_jars(&libs_dir, &mut cp_entries);
    }
    if client_jar.is_file() {
        cp_entries.push(client_jar);
    }

    let cp_sep = if cfg!(target_os = "windows") { ";" } else { ":" };
    let classpath = cp_entries
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(cp_sep);

    // Sync local mod toggles on disk before launching offline
    let mods_dir = LauncherConfig::instance_mods_dir(&instance.id);
    let enabled_slugs = instance.enabled_modrinth_slugs();
    let disabled_slugs: Vec<String> = instance
        .default_mods
        .iter()
        .chain(&instance.extra_modrinth_mods)
        .filter(|m| !m.enabled)
        .map(|m| m.slug.clone())
        .collect();
    let _ = sync_mod_toggles_on_disk(&mods_dir, &enabled_slugs, &disabled_slugs);

    let xms_mb = instance.ram_mb.min(1024);
    let mut cmd = tokio::process::Command::new(&java_exe);
    cmd.current_dir(&instance_dir)
        .arg(format!("-Xms{xms_mb}M"))
        .arg(format!("-Xmx{}M", instance.ram_mb))
        .arg("-XX:+UseG1GC")
        .arg(format!("-Djava.library.path={}", natives_dir.display()))
        .arg("-Dminecraft.launcher.brand=Pumpkin Launcher")
        .arg(format!(
            "-Dminecraft.launcher.version={}",
            env!("CARGO_PKG_VERSION")
        ))
        .arg("-cp")
        .arg(&classpath)
        .arg(&main_class)
        .arg("--username")
        .arg(&profile.username)
        .arg("--version")
        .arg(&instance.minecraft_version)
        .arg("--gameDir")
        .arg(&instance_dir)
        .arg("--assetsDir")
        .arg(&assets_dir)
        .arg("--assetIndex")
        .arg(&asset_index)
        .arg("--uuid")
        .arg(&profile.uuid)
        .arg("--accessToken")
        .arg("0")
        .arg("--userType")
        .arg("legacy")
        .arg("--versionType")
        .arg("Pumpkin Launcher")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW for console wrapper
    }

    if let Ok(mut s) = inner.lock() {
        s.phase = format!("Menjalankan '{}' (Mode Offline)...", instance.name);
        s.push_log(format!(
            "[Offline] Menjalankan MC {} secara offline (tanpa Auto-Join server)...",
            instance.minecraft_version
        ));
    }
    emit_inner_snapshot(&inner, &app);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            finish_launch_error(
                &inner,
                &app,
                &format!("Gagal menjalankan Minecraft offline: {err}"),
            );
            return;
        }
    };

    let pid = child.id().unwrap_or(0);
    if let Ok(mut s) = inner.lock() {
        s.busy = false;
        s.progress = None;
        s.running_pid = Some(pid);
        s.running_native_child = true;
        s.game_started_at = Some(unix_now_secs());
        s.in_game_status = None;
        s.phase = format!("Minecraft Offline berjalan (PID {pid})");
        s.push_log(format!(
            "[Game] Diluncurkan offline sebagai {} (PID {pid})",
            profile.username
        ));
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
        let out_inner = Arc::clone(&inner);
        let out_cfg = Arc::clone(&config_state);
        let out_rpc = Arc::clone(&discord_rpc);
        let out_app = app.clone();
        let mc_ver = instance.minecraft_version.clone();
        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let mut rpc_dirty = false;
                if let Ok(mut s) = out_inner.lock() {
                    if let Some(status) = parse_mc_presence_log(&line, &mc_ver)
                        && s.in_game_status.as_deref() != Some(status.as_str())
                    {
                        s.in_game_status = Some(status);
                        rpc_dirty = true;
                    }
                    s.push_log(format!("[MC] {line}"));
                }
                emit_inner_snapshot(&out_inner, &out_app);
                if rpc_dirty {
                    sync_discord_presence_parts(&out_cfg, &out_inner, &out_rpc);
                }
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        let err_inner = Arc::clone(&inner);
        let err_app = app.clone();
        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(mut s) = err_inner.lock() {
                    s.push_log(format!("[MC/ERR] {line}"));
                }
                emit_inner_snapshot(&err_inner, &err_app);
            }
        });
    }

    let exit_status = child.wait().await;
    if let Ok(mut s) = inner.lock() {
        if s.running_pid == Some(pid) {
            s.running_pid = None;
            s.running_instance_id = None;
            s.running_edition = None;
            s.running_native_child = false;
            s.game_started_at = None;
            s.in_game_status = None;
        }
        let code_label = exit_status
            .ok()
            .and_then(|st| st.code())
            .map(|c| c.to_string())
            .unwrap_or_else(|| "unknown".to_string());
        s.phase = format!("Game selesai (exit code: {code_label})");
        s.push_log(format!(
            "[Game] Proses offline PID {pid} keluar dengan kode {code_label}"
        ));
    }
    emit_inner_snapshot(&inner, &app);
    sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
    restore_main_window(&app);
}

async fn resolve_fabric_version(mc_version: &str, requested: &str) -> anyhow::Result<String> {
    if !requested.is_empty() && requested != "auto" {
        return Ok(requested.to_string());
    }
    let options = fetch_fabric_versions(mc_version).await?;
    options
        .into_iter()
        .next()
        .map(|o| o.version)
        .ok_or_else(|| anyhow::anyhow!("Tidak ada versi Fabric Loader untuk MC {mc_version}"))
}

fn finish_launch_error(inner: &Arc<Mutex<BackendInner>>, app: &AppHandle, message: &str) {
    if let Ok(mut s) = inner.lock() {
        s.busy = false;
        s.running_instance_id = None;
        s.running_edition = None;
        s.progress = None;
        s.last_error = Some(message.to_string());
        s.phase = "Gagal memulai".to_string();
        s.push_log(format!("[Error] {message}"));
    }
    emit_inner_snapshot(inner, app);
}

fn persist_refresh_token(account_id: &str, profile: &UserProfile) {
    if let AuthProvider::Microsoft {
        refresh_token: Some(token),
        ..
    } = &profile.provider
    {
        let _ = save_ms_refresh_token_for(account_id, token);
    }
}

pub fn normalize_server_addr(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains(':') {
        Some(trimmed.to_string())
    } else {
        Some(format!("{trimmed}:25565"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedServerTarget {
    pub original_host: String,
    pub connect_host: String,
    pub connect_port: u16,
    pub via_srv: bool,
}

impl ResolvedServerTarget {
    pub fn connect_addr(&self) -> String {
        if self.connect_host.contains(':') && !self.connect_host.starts_with('[') {
            format!("[{}]:{}", self.connect_host, self.connect_port)
        } else {
            format!("{}:{}", self.connect_host, self.connect_port)
        }
    }
}

static SRV_CACHE: OnceLock<Mutex<HashMap<String, (Instant, Option<(String, u16)>)>>> =
    OnceLock::new();

fn srv_cache() -> &'static Mutex<HashMap<String, (Instant, Option<(String, u16)>)>> {
    SRV_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn evict_minecraft_srv_cache(host: &str) {
    if let Ok(mut cache) = srv_cache().lock() {
        cache.remove(&host.to_ascii_lowercase());
    }
}

fn parse_raw_server_addr(raw: &str) -> Option<(String, Option<u16>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some((host, port_str)) = rest.split_once("]:") {
            let port = port_str.trim().parse::<u16>().ok()?;
            return Some((host.trim().to_string(), Some(port)));
        }
        let host = rest.strip_suffix(']').unwrap_or(rest).trim();
        if host.is_empty() {
            return None;
        }
        return Some((host.to_string(), None));
    }
    let colon_count = trimmed.matches(':').count();
    if colon_count == 1
        && let Some((host, port_str)) = trimmed.rsplit_once(':')
    {
        let h = host.trim().trim_end_matches('.');
        if h.is_empty() {
            return None;
        }
        if let Ok(port) = port_str.trim().parse::<u16>() {
            return Some((h.to_string(), Some(port)));
        }
        return None;
    }
    if colon_count > 1 {
        return Some((trimmed.to_string(), None));
    }
    let host = trimmed.trim_end_matches('.');
    if host.is_empty() {
        return None;
    }
    Some((host.to_string(), None))
}

fn should_lookup_minecraft_srv(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.');
    if h.is_empty() || h.eq_ignore_ascii_case("localhost") || !h.contains('.') {
        return false;
    }
    if h.parse::<IpAddr>().is_ok() {
        return false;
    }
    !h.chars()
        .any(|c| c.is_whitespace() || matches!(c, '/' | '?' | '#' | '@' | ':'))
}

fn parse_doh_srv_json(root: &serde_json::Value) -> Option<(String, u16)> {
    let answers = root.get("Answer")?.as_array()?;
    let mut best: Option<(u16, u16, u16, String)> = None;
    for entry in answers {
        if entry.get("type").and_then(|v| v.as_u64()) != Some(33) {
            continue;
        }
        let Some(data) = entry.get("data").and_then(|v| v.as_str()) else {
            continue;
        };
        let parts: Vec<&str> = data.split_whitespace().collect();
        if parts.len() < 4 {
            continue;
        }
        let (Ok(priority), Ok(weight), Ok(port)) = (
            parts[0].parse::<u16>(),
            parts[1].parse::<u16>(),
            parts[2].parse::<u16>(),
        ) else {
            continue;
        };
        let target = parts[3].trim().trim_end_matches('.');
        if port == 0 || target.is_empty() {
            continue;
        }
        let better = match &best {
            None => true,
            Some((bp, bw, _, _)) => priority < *bp || (priority == *bp && weight > *bw),
        };
        if better {
            best = Some((priority, weight, port, target.to_string()));
        }
    }
    best.map(|(_, _, port, target)| (target, port))
}

async fn query_doh_srv_endpoint(
    client: &reqwest::Client,
    url: &str,
    accept_dns_json: bool,
) -> Option<(String, u16)> {
    let mut req = client.get(url);
    if accept_dns_json {
        req = req.header("Accept", "application/dns-json");
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let root = resp.json::<serde_json::Value>().await.ok()?;
    parse_doh_srv_json(&root)
}

async fn lookup_minecraft_srv(host: &str) -> Option<(String, u16)> {
    let key = host.to_ascii_lowercase();
    if let Ok(cache) = srv_cache().lock()
        && let Some((saved_at, cached)) = cache.get(&key)
    {
        let ttl = if cached.is_some() {
            Duration::from_secs(60)
        } else {
            Duration::from_secs(20)
        };
        if saved_at.elapsed() < ttl {
            return cached.clone();
        }
    }

    let client = reqwest::Client::builder()
        .user_agent("PumpkinLauncher/0.2.0 (https://pumpkinproject.my.id)")
        .timeout(Duration::from_millis(2500))
        .build()
        .ok()?;

    let qname = format!("_minecraft._tcp.{key}");
    let cf_url = format!("https://cloudflare-dns.com/dns-query?name={qname}&type=SRV");
    let gg_url = format!("https://dns.google/resolve?name={qname}&type=SRV");

    let cf_fut = query_doh_srv_endpoint(&client, &cf_url, true);
    let gg_fut = query_doh_srv_endpoint(&client, &gg_url, false);
    tokio::pin!(cf_fut);
    tokio::pin!(gg_fut);

    let resolved = tokio::select! {
        r1 = &mut cf_fut => match r1 {
            Some(hit) => Some(hit),
            None => gg_fut.await,
        },
        r2 = &mut gg_fut => match r2 {
            Some(hit) => Some(hit),
            None => cf_fut.await,
        },
    };

    if let Ok(mut cache) = srv_cache().lock() {
        if cache.len() > 128 {
            cache.clear();
        }
        cache.insert(key, (Instant::now(), resolved.clone()));
    }
    resolved
}

/// Resolves a Minecraft Java server address into its actual TCP host & port,
/// performing RFC 2782 `_minecraft._tcp.<host>` DNS SRV lookup when no explicit
/// port was specified (matching native Minecraft Java client behavior).
pub async fn resolve_minecraft_server_target(raw: &str) -> Option<ResolvedServerTarget> {
    let (host, explicit_port) = parse_raw_server_addr(raw)?;
    if let Some(port) = explicit_port {
        return Some(ResolvedServerTarget {
            original_host: host.clone(),
            connect_host: host,
            connect_port: port,
            via_srv: false,
        });
    }
    if should_lookup_minecraft_srv(&host)
        && let Some((srv_host, srv_port)) = lookup_minecraft_srv(&host).await
    {
        return Some(ResolvedServerTarget {
            original_host: host,
            connect_host: srv_host,
            connect_port: srv_port,
            via_srv: true,
        });
    }
    Some(ResolvedServerTarget {
        original_host: host.clone(),
        connect_host: host,
        connect_port: 25565,
        via_srv: false,
    })
}

#[derive(Debug, Clone)]
struct MinecraftSlpInfo {
    motd: Option<String>,
    players_online: Option<u32>,
    players_max: Option<u32>,
    players_sample: Vec<OnlinePlayerInfo>,
    favicon: Option<String>,
    server_version: Option<String>,
}

/// Extracts a single concrete Minecraft release version (e.g. `"26.4.1"` from `"Paper 26.4.1"`
/// or `"1.21.4"` from `"Purpur 1.21.4"`). Returns `None` for multi-version proxies/ranges
/// like `"1.8-1.21"` or `"Velocity 1.7.2-1.21.4"` so multi-version hubs never nag players.
fn extract_single_mc_version(raw: &str) -> Option<String> {
    let cleaned = strip_legacy_mc_codes(raw);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Reject obvious multi-version ranges (e.g. "1.8-1.21", "1.8.x - 1.21.x", "1.20/1.21")
    if trimmed.contains('-')
        || trimmed.contains('~')
        || trimmed.contains('/')
        || trimmed.contains('x')
        || trimmed.contains('X')
        || trimmed.contains('*')
    {
        return None;
    }
    let mut found: Vec<String> = Vec::new();
    for token in trimmed.split(|c: char| !c.is_ascii_digit() && c != '.') {
        let t = token.trim_matches('.');
        if t.is_empty() || !t.contains('.') {
            continue;
        }
        let parts: Vec<&str> = t.split('.').collect();
        if (parts.len() == 2 || parts.len() == 3)
            && parts.iter().all(|p| !p.is_empty() && p.len() <= 4 && p.chars().all(|c| c.is_ascii_digit()))
        {
            found.push(t.to_string());
        }
    }
    if found.len() == 1 {
        found.into_iter().next()
    } else {
        None
    }
}

fn strip_legacy_mc_codes(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            let _ = chars.next();
            continue;
        }
        out.push(c);
    }
    out
}

fn is_valid_online_player_name(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 24 || trimmed.contains('§') {
        return false;
    }
    // Allow standard Java names (A-Z, 0-9, _) and Bedrock/Floodgate prefix (leading '.')
    let body = trimmed.strip_prefix('.').unwrap_or(trimmed);
    if body.len() < 2 || body.len() > 20 {
        return false;
    }
    body.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn is_zero_uuid(uuid: &str) -> bool {
    let hex: String = uuid.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    !hex.is_empty() && hex.chars().all(|c| c == '0')
}

fn extract_slp_players_sample(root: &serde_json::Value) -> Vec<OnlinePlayerInfo> {
    let Some(sample) = root
        .get("players")
        .and_then(|p| p.get("sample"))
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in sample {
        let Some(name) = entry.get("name").and_then(|v| v.as_str()).map(str::trim) else {
            continue;
        };
        let uuid = entry
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        if uuid.as_deref().is_some_and(is_zero_uuid) {
            continue;
        }
        if !is_valid_online_player_name(name) {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(OnlinePlayerInfo {
                name: name.to_string(),
                uuid,
            });
        }
    }
    out
}

async fn fetch_mcsrvstat_players(target: &str) -> Vec<OnlinePlayerInfo> {
    let (host, port) = split_host_port(target);
    let lower_host = host.to_ascii_lowercase();
    if lower_host == "localhost"
        || lower_host.starts_with("127.")
        || lower_host.starts_with("192.168.")
        || lower_host.starts_with("10.")
        || lower_host == "::1"
    {
        return Vec::new();
    }

    let addr_param = if port == 25565 {
        host
    } else {
        format!("{host}:{port}")
    };
    let url = format!("https://api.mcsrvstat.us/3/{addr_param}");

    let Ok(client) = reqwest::Client::builder()
        .user_agent("PumpkinLauncher/0.2.0 (https://pumpkinproject.my.id)")
        .timeout(Duration::from_secs(4))
        .build()
    else {
        return Vec::new();
    };

    let Ok(resp) = client.get(&url).send().await else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(root) = resp.json::<serde_json::Value>().await else {
        return Vec::new();
    };
    let Some(list) = root
        .get("players")
        .and_then(|p| p.get("list"))
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in list {
        let (name_opt, uuid) = if let Some(s) = entry.as_str() {
            (Some(s.trim()), None)
        } else {
            (
                entry.get("name").and_then(|v| v.as_str()).map(str::trim),
                entry
                    .get("uuid")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string()),
            )
        };
        let Some(name) = name_opt else {
            continue;
        };
        if uuid.as_deref().is_some_and(is_zero_uuid) {
            continue;
        }
        if !is_valid_online_player_name(name) {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(OnlinePlayerInfo {
                name: name.to_string(),
                uuid,
            });
        }
    }
    out
}

fn sanitize_server_favicon(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n'))
        .collect();
    if cleaned.len() > 256 * 1024 {
        return None;
    }
    if cleaned.starts_with("data:image/png;base64,")
        || cleaned.starts_with("data:image/jpeg;base64,")
        || cleaned.starts_with("data:image/webp;base64,")
    {
        Some(cleaned)
    } else {
        None
    }
}

fn split_host_port(target: &str) -> (String, u16) {
    if let Some(rest) = target.strip_prefix('[')
        && let Some((host, port_str)) = rest.split_once("]:")
    {
        return (host.to_string(), port_str.parse().unwrap_or(25565));
    }
    if let Some((host, port_str)) = target.rsplit_once(':')
        && let Ok(port) = port_str.parse::<u16>()
    {
        return (host.to_string(), port);
    }
    (target.to_string(), 25565)
}

fn write_varint(buf: &mut Vec<u8>, mut value: i32) {
    let mut v = value as u32;
    loop {
        if (v & !0x7F) == 0 {
            buf.push(v as u8);
            return;
        }
        buf.push(((v & 0x7F) | 0x80) as u8);
        v >>= 7;
        let _ = &mut value;
    }
}

async fn read_varint_async<R: AsyncReadExt + Unpin>(reader: &mut R) -> std::io::Result<i32> {
    let mut num_read = 0u32;
    let mut result = 0i32;
    loop {
        let byte = reader.read_u8().await?;
        let val = (byte & 0x7F) as i32;
        result |= val << (7 * num_read);
        num_read += 1;
        if num_read > 5 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "VarInt too big",
            ));
        }
        if (byte & 0x80) == 0 {
            return Ok(result);
        }
    }
}

fn read_varint_slice(slice: &[u8]) -> Option<(i32, usize)> {
    let mut result = 0i32;
    for (idx, &byte) in slice.iter().take(5).enumerate() {
        result |= ((byte & 0x7F) as i32) << (7 * idx);
        if (byte & 0x80) == 0 {
            return Some((result, idx + 1));
        }
    }
    None
}

async fn query_minecraft_slp(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
) -> std::io::Result<MinecraftSlpInfo> {
    // 1. Handshake packet (ID 0x00, protocol 0, host, port, next state = 1 Status)
    let mut handshake_body = Vec::with_capacity(host.len() + 16);
    write_varint(&mut handshake_body, 0x00);
    write_varint(&mut handshake_body, 0);
    write_varint(&mut handshake_body, host.len() as i32);
    handshake_body.extend_from_slice(host.as_bytes());
    handshake_body.extend_from_slice(&port.to_be_bytes());
    write_varint(&mut handshake_body, 1);

    let mut packet = Vec::with_capacity(handshake_body.len() + 8);
    write_varint(&mut packet, handshake_body.len() as i32);
    packet.extend_from_slice(&handshake_body);
    // 2. Status Request packet (length 1, ID 0x00)
    packet.extend_from_slice(&[0x01, 0x00]);

    stream.write_all(&packet).await?;
    stream.flush().await?;

    // 3. Read Status Response packet
    let pkt_len = read_varint_async(stream).await?;
    if pkt_len <= 0 || pkt_len > 512 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Invalid SLP packet length",
        ));
    }
    let mut payload = vec![0u8; pkt_len as usize];
    stream.read_exact(&mut payload).await?;

    let (pkt_id, id_len) = read_varint_slice(&payload).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid SLP packet id")
    })?;
    if pkt_id != 0x00 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Unexpected SLP packet id",
        ));
    }
    let (json_len, jl_len) = read_varint_slice(&payload[id_len..]).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid SLP json length")
    })?;
    let start = id_len + jl_len;
    let end = start.saturating_add(json_len.max(0) as usize);
    if end > payload.len() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Truncated SLP json",
        ));
    }
    let json_str = std::str::from_utf8(&payload[start..end])
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let root: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

    let motd = root.get("description").and_then(extract_motd_text);
    let players_online = root
        .get("players")
        .and_then(|p| p.get("online"))
        .and_then(|v| v.as_u64())
        .map(|v| v as u32);
    let players_max = root
        .get("players")
        .and_then(|p| p.get("max"))
        .and_then(|v| v.as_u64())
        .map(|v| v as u32);
    let players_sample = extract_slp_players_sample(&root);
    let favicon = root
        .get("favicon")
        .and_then(|v| v.as_str())
        .and_then(sanitize_server_favicon);
    let server_version = root
        .get("version")
        .and_then(|v| v.get("name"))
        .and_then(|n| n.as_str())
        .and_then(extract_single_mc_version);

    Ok(MinecraftSlpInfo {
        motd,
        players_online,
        players_max,
        players_sample,
        favicon,
        server_version,
    })
}

fn collect_chat_component(val: &serde_json::Value, out: &mut String) {
    match val {
        serde_json::Value::String(s) => out.push_str(s),
        serde_json::Value::Array(arr) => {
            for item in arr {
                collect_chat_component(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::String(text)) = map.get("text") {
                out.push_str(text);
            }
            if let Some(extra) = map.get("extra") {
                collect_chat_component(extra, out);
            }
        }
        _ => {}
    }
}

fn strip_mc_formatting(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            // Skip the formatting code character (works for §6, §l, and §x§r§r§g§g§b§b hex sequences)
            let _ = chars.next();
            continue;
        }
        out.push(ch);
    }
    out
}

pub fn extract_motd_text(val: &serde_json::Value) -> Option<String> {
    let mut raw = String::new();
    collect_chat_component(val, &mut raw);
    let cleaned = strip_mc_formatting(&raw).replace('\r', "");
    let lines: Vec<String> = cleaned
        .lines()
        .map(|line| {
            line.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|line| !line.is_empty())
        .take(2)
        .collect();
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

pub fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        // Use rundll32 url.dll,FileProtocolHandler instead of `cmd /c start` so `&` query
        // separators in OAuth URLs are never truncated by cmd.exe.
        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

fn handle_library_event(
    config: &Arc<Mutex<LauncherConfig>>,
    inner: &Arc<Mutex<BackendInner>>,
    event: Event,
) -> bool {
    let Ok(mut s) = inner.lock() else {
        return false;
    };
    let mut presence_changed = false;

    match event {
        Event::Auth(ev) => match ev {
            AuthEvent::AuthenticationStarted { provider } => {
                s.phase = format!("Autentikasi {provider}...");
            }
            AuthEvent::AuthenticationInProgress { step, .. } => {
                s.phase = step;
            }
            AuthEvent::AuthenticationSuccess { username, .. } => {
                s.push_log(format!("[Auth] Login sukses: {username}"));
            }
            AuthEvent::AuthenticationFailed { error, .. } => {
                s.push_log(format!("[Auth] Gagal: {error}"));
            }
            AuthEvent::AlreadyAuthenticated { username, .. } => {
                s.push_log(format!("[Auth] Sudah login: {username}"));
            }
        },
        Event::Loader(ev) => match ev {
            LoaderEvent::FetchingData {
                loader,
                minecraft_version,
                ..
            } => {
                s.phase = format!("Mengambil manifest {loader} {minecraft_version}...");
                s.push_log(format!(
                    "[Loader] Mengambil metadata {loader} MC {minecraft_version}"
                ));
            }
            LoaderEvent::DataFetched {
                loader,
                minecraft_version,
                ..
            } => {
                s.push_log(format!("[Loader] Metadata {loader} MC {minecraft_version} siap"));
            }
            LoaderEvent::ManifestNotFound { error, .. } => {
                s.push_log(format!("[Loader] Manifest tidak ditemukan: {error}"));
            }
            _ => {}
        },
        Event::Modloader(ev) => match ev {
            ModloaderEvent::ResolveStarted { request_count } => {
                s.phase = format!("Memeriksa {request_count} mod di Modrinth...");
            }
            ModloaderEvent::ResolveFetching { identifier, .. } => {
                s.phase = format!("Mengambil metadata mod: {identifier}...");
            }
            ModloaderEvent::ResolveDependency { parent, dependency } => {
                s.push_log(format!("[Mods] Dependency: {parent} -> {dependency}"));
            }
            ModloaderEvent::ResolveCompleted { total_mods } => {
                s.push_log(format!("[Mods] Total {total_mods} file mod/dependency siap"));
            }
            _ => {}
        },
        Event::Java(ev) => match ev {
            JavaEvent::JavaAlreadyInstalled {
                distribution,
                version,
                ..
            } => {
                s.phase = format!("Java {version} ({distribution}) siap");
                s.push_log(format!("[Java] Menggunakan {distribution} Java {version}"));
            }
            JavaEvent::JavaNotFound {
                distribution,
                version,
            } => {
                s.phase = format!("Mengunduh Java {version} ({distribution})...");
                s.downloaded_bytes = 0;
                s.total_bytes = 0;
                s.progress = Some(0.0);
                s.push_log(format!("[Java] Mengunduh {distribution} JRE {version}..."));
            }
            JavaEvent::JavaDownloadStarted { total_bytes, .. } => {
                s.total_bytes = total_bytes;
                s.downloaded_bytes = 0;
                s.progress = (total_bytes > 0).then_some(0.0);
            }
            JavaEvent::JavaDownloadProgress { bytes } => {
                s.downloaded_bytes = bytes;
                if s.total_bytes > 0 {
                    s.progress = Some((bytes as f32 / s.total_bytes as f32).clamp(0.0, 1.0));
                }
            }
            JavaEvent::JavaExtractionStarted { version, .. } => {
                s.phase = format!("Mengekstrak Java {version}...");
                s.progress = None;
            }
            JavaEvent::JavaExtractionProgress {
                files_extracted,
                total_files,
            } => {
                if total_files > 0 {
                    s.progress = Some((files_extracted as f32 / total_files as f32).clamp(0.0, 1.0));
                }
            }
            JavaEvent::JavaExtractionCompleted { version, .. } => {
                s.push_log(format!("[Java] Java {version} siap digunakan"));
                s.progress = None;
            }
            _ => {}
        },
        Event::Launch(ev) => match ev {
            LaunchEvent::IsInstalled { version } => {
                s.phase = format!("File {version} lengkap, menjalankan game...");
                s.push_log("[Installer] Semua file sudah terpasang.");
            }
            LaunchEvent::InstallStarted {
                version,
                total_bytes,
            } => {
                s.phase = format!("Mengunduh file & mod {version}...");
                s.downloaded_bytes = 0;
                s.total_bytes = total_bytes;
                s.progress = (total_bytes > 0).then_some(0.0);
                s.push_log(format!(
                    "[Installer] Mengunduh {:.1} MB file game & mod...",
                    total_bytes as f64 / (1024.0 * 1024.0)
                ));
            }
            LaunchEvent::InstallProgress { bytes } => {
                s.downloaded_bytes = s.downloaded_bytes.saturating_add(bytes);
                if s.total_bytes > 0 {
                    s.progress =
                        Some((s.downloaded_bytes as f32 / s.total_bytes as f32).clamp(0.0, 1.0));
                }
            }
            LaunchEvent::InstallCompleted { .. } => {
                s.phase = "Unduhan selesai, memulai JVM...".to_string();
                s.progress = Some(1.0);
                s.push_log("[Installer] Unduhan selesai.");
            }
            LaunchEvent::Launching { version } => {
                s.phase = format!("Memulai {version}...");
            }
            LaunchEvent::NotLaunched { error, .. } => {
                s.last_error = Some(error.clone());
                s.push_log(format!("[Launch] Gagal: {error}"));
            }
            _ => {}
        },
        Event::InstanceLaunched(ev) => {
            s.running_pid = Some(ev.pid);
            s.progress = None;
            s.game_started_at = Some(unix_now_secs());
            s.in_game_status = None;
            s.phase = format!("Minecraft berjalan (PID {})", ev.pid);
            s.push_log(format!(
                "[Game] Diluncurkan sebagai {} (PID {})",
                ev.username, ev.pid
            ));
            presence_changed = true;
        }
        Event::InstanceWindowAppeared(ev) => {
            s.progress = None;
            s.phase = format!("Minecraft aktif (PID {})", ev.pid);
            s.push_log(format!("[Game] Jendela game muncul (PID {})", ev.pid));
        }
        Event::InstanceExited(ev) => {
            if s.running_pid == Some(ev.pid) {
                s.running_pid = None;
                s.running_instance_id = None;
                s.running_edition = None;
                s.game_started_at = None;
                s.in_game_status = None;
                s.live_presence = None;
                presence_changed = true;
            }
            let code_label = ev
                .exit_code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "unknown".to_string());
            s.phase = format!("Game selesai (exit code: {code_label})");
            s.push_log(format!(
                "[Game] Proses PID {} keluar dengan kode {}",
                ev.pid, code_label
            ));
        }
        Event::ConsoleOutput(ev) => {
            let prefix = match ev.stream {
                ConsoleStream::Stdout => "[MC]",
                ConsoleStream::Stderr => "[MC/ERR]",
            };
            if matches!(ev.stream, ConsoleStream::Stdout) {
                let mc_ver = config
                    .lock()
                    .ok()
                    .map(|c| {
                        s.running_instance_id
                            .as_deref()
                            .and_then(|id| c.find_instance(id))
                            .unwrap_or_else(|| c.active_instance())
                            .minecraft_version
                            .clone()
                    })
                    .unwrap_or_else(|| "26.3".to_string());
                if let Some(live_status) = parse_mc_presence_log(&ev.line, &mc_ver)
                    && s.in_game_status.as_deref() != Some(live_status.as_str())
                {
                    s.in_game_status = Some(live_status);
                    presence_changed = true;
                }
                if let Some(zone) = extract_custom_zone_from_log(&ev.line)
                    && let Some(ref mut lp) = s.live_presence
                {
                    let next_zone = if zone == "Berada di Overworld" {
                        None
                    } else {
                        Some(zone)
                    };
                    if lp.custom_zone != next_zone {
                        lp.custom_zone = next_zone;
                        presence_changed = true;
                    }
                }
            }
            s.push_log(format!("{prefix} {}", ev.line));
        }
        _ => {}
    }
    presence_changed
}

fn spawn_java_presence_poller(
    state_file: PathBuf,
    instance_id: String,
    config_state: Arc<Mutex<LauncherConfig>>,
    inner: Arc<Mutex<BackendInner>>,
    discord_rpc: Arc<Mutex<Option<Arc<DiscordRpcManager>>>>,
) {
    tauri::async_runtime::spawn(async move {
        let mut last_raw = String::new();
        // Wait up to 90s for game to launch, then keep polling while this instance is running.
        for _ in 0..60 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let active = inner
                .lock()
                .map(|s| s.running_instance_id.as_deref() == Some(instance_id.as_str()))
                .unwrap_or(false);
            if !active {
                return;
            }
            if inner.lock().map(|s| s.running_pid.is_some()).unwrap_or(false) {
                break;
            }
        }

        loop {
            let still_running = inner
                .lock()
                .map(|s| {
                    s.running_pid.is_some()
                        && s.running_instance_id.as_deref() == Some(instance_id.as_str())
                })
                .unwrap_or(false);
            if !still_running {
                let _ = std::fs::remove_file(&state_file);
                return;
            }

            if let Ok(raw) = std::fs::read_to_string(&state_file)
                && raw != last_raw
                && let Ok(mut parsed) = serde_json::from_str::<LiveGamePresence>(&raw)
            {
                last_raw = raw;
                let mut changed = false;
                if let Ok(mut s) = inner.lock() {
                    // Preserve PumpkinCraft custom chat zone while staying in the same dimension & server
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
                    sync_discord_presence_parts(&config_state, &inner, &discord_rpc);
                }
            }

            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{
        extract_motd_text, extract_single_mc_version, extract_slp_players_sample,
        normalize_server_addr, parse_doh_srv_json, parse_raw_server_addr, read_varint_slice,
        should_lookup_minecraft_srv, split_host_port, write_varint,
    };

    #[test]
    fn extracts_single_server_mc_version_and_ignores_ranges() {
        assert_eq!(extract_single_mc_version("Paper 26.4.1").as_deref(), Some("26.4.1"));
        assert_eq!(extract_single_mc_version("26.4.1").as_deref(), Some("26.4.1"));
        assert_eq!(extract_single_mc_version("§aPurpur 1.21.4").as_deref(), Some("1.21.4"));
        assert_eq!(extract_single_mc_version("Requires MC 1.8 / 1.21"), None);
        assert_eq!(extract_single_mc_version("Velocity 1.7.2-1.21.4"), None);
        assert_eq!(extract_single_mc_version("BungeeCord 1.8.x-1.21.x"), None);
    }

    #[test]
    fn parses_doh_srv_json_with_priority_weight_and_trailing_dot() {
        let cf_json = serde_json::json!({
            "Status": 0,
            "Answer": [
                { "name": "_minecraft._tcp.mc.pumpkinproject.my.id", "type": 33, "TTL": 300, "data": "10 5 25565 backup.example.com." },
                { "name": "_minecraft._tcp.mc.pumpkinproject.my.id", "type": 33, "TTL": 300, "data": "0 5 19195 basic-4.mineidhost.com." },
                { "name": "_minecraft._tcp.mc.pumpkinproject.my.id", "type": 33, "TTL": 300, "data": "0 1 19196 slower.mineidhost.com" }
            ]
        });
        assert_eq!(
            parse_doh_srv_json(&cf_json),
            Some(("basic-4.mineidhost.com".to_string(), 19195))
        );

        let no_srv = serde_json::json!({
            "Status": 0,
            "Answer": [{ "name": "mc.pumpkinproject.my.id", "type": 1, "data": "207.148.119.31" }]
        });
        assert_eq!(parse_doh_srv_json(&no_srv), None);

        assert_eq!(
            parse_raw_server_addr("mc.pumpkinproject.my.id"),
            Some(("mc.pumpkinproject.my.id".to_string(), None))
        );
        assert_eq!(
            parse_raw_server_addr("mc.pumpkinproject.my.id:19195"),
            Some(("mc.pumpkinproject.my.id".to_string(), Some(19195)))
        );
        assert!(should_lookup_minecraft_srv("mc.pumpkinproject.my.id"));
        assert!(!should_lookup_minecraft_srv("localhost"));
        assert!(!should_lookup_minecraft_srv("207.148.119.31"));
        assert!(!should_lookup_minecraft_srv("::1"));
    }

    #[test]
    fn normalizes_server_address_with_default_port() {
        assert_eq!(
            normalize_server_addr("play.pumpkincraft.net").as_deref(),
            Some("play.pumpkincraft.net:25565")
        );
        assert_eq!(
            normalize_server_addr("localhost:25577").as_deref(),
            Some("localhost:25577")
        );
        assert_eq!(normalize_server_addr("   "), None);
        assert_eq!(split_host_port("play.pumpkincraft.net:25565"), ("play.pumpkincraft.net".into(), 25565));
    }

    #[test]
    fn roundtrips_minecraft_varint() {
        for n in [0, 1, 127, 128, 767, 25565] {
            let mut buf = Vec::new();
            write_varint(&mut buf, n);
            let (decoded, len) = read_varint_slice(&buf).expect("decode varint");
            assert_eq!(decoded, n);
            assert_eq!(len, buf.len());
        }
    }

    #[test]
    fn extracts_legacy_and_json_motd() {
        let legacy = serde_json::json!("§6§lPumpkinCraft §r§7- §aSurvival\n   §eSkyBlock & Mix   ");
        assert_eq!(
            extract_motd_text(&legacy).as_deref(),
            Some("PumpkinCraft - Survival\nSkyBlock & Mix")
        );

        let component = serde_json::json!({
            "text": "",
            "extra": [
                { "text": "§x§f§f§8§8§0§0PumpkinCraft ", "bold": true },
                { "text": "Season 4" },
                { "text": "\n  Survival • SkyBlock  " }
            ]
        });
        assert_eq!(
            extract_motd_text(&component).as_deref(),
            Some("PumpkinCraft Season 4\nSurvival • SkyBlock")
        );
    }

    #[test]
    fn extracts_real_slp_players_and_filters_fake_hover_text() {
        let root = serde_json::json!({
            "players": {
                "online": 4,
                "max": 20,
                "sample": [
                    { "name": "§6--- PumpkinCraft ---", "id": "00000000-0000-0000-0000-000000000000" },
                    { "name": "Welcome to Server!", "id": "11111111-1111-1111-1111-111111111111" },
                    { "name": "LowScarlet", "id": "22222222-2222-2222-2222-222222222222" },
                    { "name": ".BedrockSteve", "id": "00000000-0000-0000-0009-01f123456789" },
                    { "name": "lowscarlet", "id": "22222222-2222-2222-2222-222222222222" }
                ]
            }
        });
        let players = extract_slp_players_sample(&root);
        assert_eq!(players.len(), 2);
        assert_eq!(players[0].name, "LowScarlet");
        assert_eq!(players[1].name, ".BedrockSteve");
    }
}
