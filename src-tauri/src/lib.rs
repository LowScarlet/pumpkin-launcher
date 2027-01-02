//! Tauri command surface and portable multi-instance bootstrap (Java Edition & Rust Edition).

mod backend;
mod config;
mod discord_rpc;
mod horizon_mods;
mod mods;
mod ms_pkce;
mod official_bg;
mod patch_notes;
mod rust_edition;
mod screenshots;
mod servers_dat;
mod skins;
mod updater;

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use backend::{
    BackendState, EVENT_CONFIG, MinecraftTextures, RuntimeSnapshot, check_internet_connectivity,
    emit_inner_snapshot, fetch_or_get_cached_server_icon, list_installed_instance_ids,
    new_portable_builder, open_url_in_browser, run_launch, run_ms_device_login, run_server_ping,
    run_silent_ms_refresh, start_connectivity_monitor, start_event_forwarder,
};
use discord_rpc::DiscordRpcManager;
use config::{
    APP_ID, AccountProfile, AuthMode, DEFAULT_INSTANCE_ID, DEFAULT_RUST_INSTANCE_ID, Edition,
    InstanceProfile, JavaDistChoice, LauncherConfig, LoaderMode, RustClientSource, clamp_ui_scale,
    clear_ms_refresh_token_for, default_hero_backgrounds, default_mods_catalog,
    validate_offline_username,
};
use horizon_mods::{HorizonInstalledSummary, HorizonModItem, HorizonModVersion};
use lighty_launcher::prelude::{AppState, InstanceControl, Loader};
use mods::{
    ExportPresetResult, FabricLoaderOption, ImportPresetResult, InstalledModFile,
    InstalledPackFile, ModCompatInfo, ModUpdateInfo, ModrinthSearchPage, ModrinthVersionItem,
    ResolvedModDependency,
};
use rust_edition::{RustBinaryStatus, RustReleaseOption, stop_native_process};
use screenshots::ScreenshotGroup;
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

#[derive(Debug, Serialize)]
pub struct AppPaths {
    pub portable: bool,
    pub root_dir: String,
    pub instances_dir: String,
    pub game_dir: String,
    pub mods_dir: String,
    pub java_dir: String,
    pub config_path: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateInstanceRequest {
    pub name: String,
    #[serde(default)]
    pub edition: Edition,
    pub minecraft_version: String,
    #[serde(default)]
    pub loader_mode: LoaderMode,
    #[serde(default)]
    pub fabric_loader_version: String,
    #[serde(default)]
    pub server_address: String,
    #[serde(default)]
    pub auto_join_server: bool,
    #[serde(default = "default_true")]
    pub auto_register_server: bool,
    #[serde(default = "default_ram")]
    pub ram_mb: u32,
    #[serde(default)]
    pub java_distribution: JavaDistChoice,
    #[serde(default)]
    pub enable_default_mods: bool,
    #[serde(default)]
    pub rust_source: RustClientSource,
    #[serde(default)]
    pub rust_github_repo: String,
    #[serde(default)]
    pub rust_release_tag: String,
    #[serde(default)]
    pub rust_executable_path: String,
    #[serde(default)]
    pub rust_launch_args: String,
}

fn default_true() -> bool {
    true
}

fn default_ram() -> u32 {
    2048
}

#[tauri::command]
fn get_config(state: State<'_, BackendState>) -> Result<LauncherConfig, String> {
    state
        .config
        .lock()
        .map(|g| g.clone())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_config(
    app: AppHandle,
    state: State<'_, BackendState>,
    config: LauncherConfig,
) -> Result<LauncherConfig, String> {
    let mut cleaned = config;
    cleaned.normalize();
    cleaned.save().map_err(|e| e.to_string())?;
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    let scale_changed = (guard.ui_scale - cleaned.ui_scale).abs() > f64::EPSILON;
    *guard = cleaned.clone();
    drop(guard);
    if scale_changed && let Some(win) = app.get_webview_window("main") {
        let _ = win.set_zoom(cleaned.ui_scale);
    }
    state.sync_discord_presence();
    Ok(cleaned)
}

#[tauri::command]
fn set_ui_scale(
    app: AppHandle,
    state: State<'_, BackendState>,
    scale: f64,
) -> Result<LauncherConfig, String> {
    let clamped = clamp_ui_scale(scale);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_zoom(clamped);
    }
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    guard.ui_scale = clamped;
    guard.save().map_err(|e| e.to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
fn set_discord_screen(state: State<'_, BackendState>, screen: String) -> Result<(), String> {
    if let Ok(mut s) = state.inner.lock() {
        s.active_screen = screen;
    }
    state.sync_discord_presence();
    Ok(())
}

#[tauri::command]
fn apply_default_game_options_to_instance(
    state: State<'_, BackendState>,
    instance_id: String,
) -> Result<(), String> {
    let defaults = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .default_game_options
        .clone();
    let dir = LauncherConfig::instance_dir(&instance_id);
    crate::config::apply_default_game_options(&dir, &defaults)
        .map_err(|e| format!("Gagal menerapkan options.txt: {e}"))
}

#[tauri::command]
fn reset_config(app: AppHandle, state: State<'_, BackendState>) -> Result<LauncherConfig, String> {
    let fresh = LauncherConfig::default();
    fresh.save().map_err(|e| e.to_string())?;
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_zoom(fresh.ui_scale);
    }
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    *guard = fresh.clone();
    Ok(fresh)
}

#[tauri::command]
fn create_instance(
    state: State<'_, BackendState>,
    req: CreateInstanceRequest,
) -> Result<LauncherConfig, String> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err("Nama instance tidak boleh kosong.".to_string());
    }
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    let id = guard.unique_instance_id(name);
    let mut profile = InstanceProfile {
        id: id.clone(),
        name: name.to_string(),
        edition: req.edition,
        is_default: false,
        minecraft_version: req.minecraft_version,
        loader_mode: if req.edition == Edition::Java {
            req.loader_mode
        } else {
            LoaderMode::Vanilla
        },
        fabric_loader_version: req.fabric_loader_version,
        server_address: req.server_address,
        auto_join_server: req.auto_join_server,
        auto_register_server: true,
        ram_mb: req.ram_mb,
        java_distribution: req.java_distribution,
        default_mods: if req.edition == Edition::Java {
            default_mods_catalog(req.enable_default_mods)
        } else {
            Vec::new()
        },
        extra_modrinth_mods: Vec::new(),
        rust_source: req.rust_source,
        rust_github_repo: req.rust_github_repo,
        rust_release_tag: req.rust_release_tag,
        rust_executable_path: req.rust_executable_path,
        rust_launch_args: req.rust_launch_args,
        use_official_backgrounds: false,
        hero_backgrounds: default_hero_backgrounds(),
        hero_bg_interval_secs: 8,
        last_played_ms: None,
        pinned: false,
    };
    profile.normalize();
    let _ = std::fs::create_dir_all(LauncherConfig::instance_dir(&profile.id));
    if profile.edition == Edition::Rust {
        let _ = std::fs::create_dir_all(LauncherConfig::instance_bin_dir(&profile.id));
    }

    let edition = profile.edition;
    guard.instances.push(profile);
    match edition {
        Edition::Java => guard.selected_instance_id = id,
        Edition::Rust => guard.selected_rust_instance_id = id,
    }
    guard.save().map_err(|e| e.to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
fn duplicate_instance(
    state: State<'_, BackendState>,
    source_id: String,
    new_name: String,
) -> Result<LauncherConfig, String> {
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    let Some(src) = guard.find_instance(&source_id).cloned() else {
        return Err(format!("Instance '{source_id}' tidak ditemukan."));
    };
    let name = if new_name.trim().is_empty() {
        format!("{} Copy", src.name)
    } else {
        new_name.trim().to_string()
    };
    let id = guard.unique_instance_id(&name);
    let edition = src.edition;
    let mut cloned = src;
    cloned.id = id.clone();
    cloned.name = name;
    cloned.is_default = false;
    cloned.last_played_ms = None;
    cloned.pinned = false;
    cloned.normalize();

    let _ = std::fs::create_dir_all(LauncherConfig::instance_dir(&cloned.id));
    if edition == Edition::Rust {
        let _ = std::fs::create_dir_all(LauncherConfig::instance_bin_dir(&cloned.id));
    }
    guard.instances.push(cloned);
    match edition {
        Edition::Java => guard.selected_instance_id = id,
        Edition::Rust => guard.selected_rust_instance_id = id,
    }
    guard.save().map_err(|e| e.to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
fn delete_instance(
    state: State<'_, BackendState>,
    instance_id: String,
    delete_files: bool,
) -> Result<LauncherConfig, String> {
    if instance_id == DEFAULT_INSTANCE_ID || instance_id == DEFAULT_RUST_INSTANCE_ID {
        return Err("Instance default PumpkinCraft tidak dapat dihapus.".to_string());
    }
    if let Ok(inner) = state.inner.lock()
        && inner.running_instance_id.as_deref() == Some(instance_id.as_str())
    {
        return Err("Hentikan dulu game yang sedang berjalan pada instance ini.".to_string());
    }

    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    let before = guard.instances.len();
    guard
        .instances
        .retain(|i| i.is_default || i.id != instance_id);
    if guard.instances.len() == before {
        return Err(format!("Instance '{instance_id}' tidak ditemukan."));
    }
    if guard.selected_instance_id == instance_id {
        guard.selected_instance_id = DEFAULT_INSTANCE_ID.to_string();
    }
    if guard.selected_rust_instance_id == instance_id {
        guard.selected_rust_instance_id = DEFAULT_RUST_INSTANCE_ID.to_string();
    }
    guard.save().map_err(|e| e.to_string())?;

    if delete_files {
        let dir = LauncherConfig::instance_dir(&instance_id);
        if dir.exists() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    Ok(guard.clone())
}

#[tauri::command]
fn get_snapshot(state: State<'_, BackendState>) -> Result<RuntimeSnapshot, String> {
    state
        .inner
        .lock()
        .map(|g| g.snapshot())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_paths(
    state: State<'_, BackendState>,
    instance_id: Option<String>,
) -> Result<AppPaths, String> {
    let target_id = match instance_id {
        Some(id) if !id.trim().is_empty() => id,
        _ => state
            .config
            .lock()
            .map(|c| c.active_instance().id.clone())
            .unwrap_or_else(|_| DEFAULT_INSTANCE_ID.to_string()),
    };
    Ok(AppPaths {
        portable: LauncherConfig::is_portable(),
        root_dir: LauncherConfig::root_dir().display().to_string(),
        instances_dir: LauncherConfig::instances_dir().display().to_string(),
        game_dir: LauncherConfig::instance_dir(&target_id)
            .display()
            .to_string(),
        mods_dir: LauncherConfig::instance_mods_dir(&target_id)
            .display()
            .to_string(),
        java_dir: LauncherConfig::java_dir().display().to_string(),
        config_path: LauncherConfig::config_path().display().to_string(),
    })
}

#[tauri::command]
async fn ping_server(
    app: AppHandle,
    state: State<'_, BackendState>,
    address: String,
) -> Result<(), String> {
    let inner = Arc::clone(&state.inner);
    let icon_cache = Arc::clone(&state.server_icon_cache);
    tauri::async_runtime::spawn(async move {
        run_server_ping(app, inner, icon_cache, address).await;
    });
    Ok(())
}

#[tauri::command]
async fn fetch_server_icon(
    state: State<'_, BackendState>,
    address: String,
) -> Result<Option<String>, String> {
    let is_online = state.inner.lock().map(|s| s.is_online).unwrap_or(true);
    if !is_online {
        return Ok(None);
    }
    let icon_cache = Arc::clone(&state.server_icon_cache);
    Ok(fetch_or_get_cached_server_icon(&icon_cache, &address).await)
}

#[tauri::command]
async fn check_connectivity(
    app: AppHandle,
    state: State<'_, BackendState>,
) -> Result<bool, String> {
    let online = check_internet_connectivity().await;
    if let Ok(mut s) = state.inner.lock() {
        s.is_online = online;
        if !online {
            s.server_status = backend::ServerReachability::Offline {
                error: "Tidak ada koneksi internet".into(),
            };
        }
    }
    state.emit_snapshot(&app);

    if online {
        let addr = state
            .config
            .lock()
            .ok()
            .map(|c| c.active_instance().server_address.clone())
            .unwrap_or_default();
        if !addr.trim().is_empty() {
            let ping_inner = Arc::clone(&state.inner);
            let ping_icons = Arc::clone(&state.server_icon_cache);
            tauri::async_runtime::spawn(async move {
                run_server_ping(app, ping_inner, ping_icons, addr).await;
            });
        }
    }
    Ok(online)
}

#[tauri::command]
fn get_installed_instances(state: State<'_, BackendState>) -> Result<Vec<String>, String> {
    let guard = state.config.lock().map_err(|e| e.to_string())?;
    Ok(list_installed_instance_ids(&guard.instances))
}

#[tauri::command]
fn add_offline_account(
    state: State<'_, BackendState>,
    username: String,
    skin_variant: Option<String>,
    accent_color: Option<String>,
    cape: Option<String>,
) -> Result<LauncherConfig, String> {
    let trimmed = username.trim();
    validate_offline_username(trimmed).map_err(|e| e.to_string())?;
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    let id = guard.unique_account_id(AuthMode::Offline, trimmed);
    let _ = cape;
    let mut profile = AccountProfile {
        id: id.clone(),
        kind: AuthMode::Offline,
        username: trimmed.to_string(),
        uuid: None,
        skin_variant: skin_variant.unwrap_or_else(|| "classic".to_string()),
        accent_color: accent_color.unwrap_or_else(|| "#f97316".to_string()),
        cape: "auto".to_string(),
    };
    profile.normalize();
    guard.accounts.push(profile);
    guard.selected_account_id = id;
    guard.normalize();
    guard.save().map_err(|e| e.to_string())?;
    let updated = guard.clone();
    drop(guard);
    state.sync_discord_presence();
    Ok(updated)
}

#[tauri::command]
fn select_account(
    state: State<'_, BackendState>,
    account_id: String,
) -> Result<LauncherConfig, String> {
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    if guard.find_account(&account_id).is_none() {
        return Err(format!("Akun '{account_id}' tidak ditemukan."));
    }
    guard.selected_account_id = account_id;
    guard.normalize();
    guard.save().map_err(|e| e.to_string())?;
    let updated = guard.clone();
    drop(guard);
    state.sync_discord_presence();
    Ok(updated)
}

#[tauri::command]
fn update_account(
    state: State<'_, BackendState>,
    account_id: String,
    username: Option<String>,
    skin_variant: Option<String>,
    accent_color: Option<String>,
    cape: Option<String>,
) -> Result<LauncherConfig, String> {
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    let Some(acc) = guard.accounts.iter_mut().find(|a| a.id == account_id) else {
        return Err(format!("Akun '{account_id}' tidak ditemukan."));
    };
    if let Some(name) = username {
        let trimmed = name.trim();
        if acc.kind == AuthMode::Offline {
            validate_offline_username(trimmed).map_err(|e| e.to_string())?;
            acc.username = trimmed.to_string();
        }
    }
    if let Some(sv) = skin_variant {
        acc.skin_variant = sv;
    }
    if let Some(ac) = accent_color {
        acc.accent_color = ac;
    }
    let _ = cape;
    acc.cape = "auto".to_string();
    acc.normalize();
    guard.normalize();
    guard.save().map_err(|e| e.to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
fn delete_account(
    app: AppHandle,
    state: State<'_, BackendState>,
    account_id: String,
) -> Result<LauncherConfig, String> {
    let mut guard = state.config.lock().map_err(|e| e.to_string())?;
    if guard.accounts.len() <= 1 {
        return Err("Minimal harus ada 1 akun di launcher.".to_string());
    }
    let was_ms = guard
        .find_account(&account_id)
        .is_some_and(|a| a.kind == AuthMode::Microsoft);
    let before = guard.accounts.len();
    guard.accounts.retain(|a| a.id != account_id);
    if guard.accounts.len() == before {
        return Err(format!("Akun '{account_id}' tidak ditemukan."));
    }
    guard.normalize();
    guard.save().map_err(|e| e.to_string())?;
    let updated = guard.clone();
    drop(guard);

    if was_ms {
        clear_ms_refresh_token_for(&account_id);
        if let Ok(mut s) = state.inner.lock() {
            s.ms_profiles.remove(&account_id);
        }
        state.emit_snapshot(&app);
    }

    Ok(updated)
}

#[tauri::command]
async fn login_microsoft(
    app: AppHandle,
    state: State<'_, BackendState>,
    account_id: Option<String>,
) -> Result<(), String> {
    let client_id = state
        .config
        .lock()
        .map(|c| c.effective_microsoft_client_id())
        .map_err(|e| e.to_string())?;
    let cfg_state = Arc::clone(&state.config);
    let inner = Arc::clone(&state.inner);
    let bus = state.event_bus.clone();
    tauri::async_runtime::spawn(async move {
        run_ms_device_login(app, cfg_state, inner, bus, client_id, account_id).await;
    });
    Ok(())
}

#[tauri::command]
fn logout_microsoft(
    app: AppHandle,
    state: State<'_, BackendState>,
    account_id: Option<String>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().map_err(|e| e.to_string())?;
    let Some(target_id) = account_id.or_else(|| cfg.active_account().map(|a| a.id.clone())) else {
        return Ok(cfg.clone());
    };
    clear_ms_refresh_token_for(&target_id);
    if let Ok(mut s) = state.inner.lock() {
        s.ms_profiles.remove(&target_id);
        s.device_code = None;
        s.last_error = None;
        s.phase = "Sesi Microsoft dikeluarkan".to_string();
        s.push_log(format!("[Auth] Sesi Microsoft '{target_id}' logout."));
    }
    cfg.normalize();
    let _ = cfg.save();
    let out = cfg.clone();
    drop(cfg);
    state.emit_snapshot(&app);
    Ok(out)
}

#[tauri::command]
async fn launch_game(
    app: AppHandle,
    state: State<'_, BackendState>,
    instance_id: Option<String>,
) -> Result<(), String> {
    let (cfg, instance) = {
        let mut guard = state.config.lock().map_err(|e| e.to_string())?;
        let chosen_id = if let Some(ref id) = instance_id
            && guard.find_instance(id).is_some()
        {
            id.clone()
        } else {
            guard.active_instance().id.clone()
        };

        let chosen_edition = guard
            .find_instance(&chosen_id)
            .map(|i| i.edition)
            .unwrap_or(Edition::Java);

        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        if let Some(inst) = guard.instances.iter_mut().find(|i| i.id == chosen_id) {
            inst.last_played_ms = Some(now_ms);
        }
        match chosen_edition {
            Edition::Java => guard.selected_instance_id = chosen_id.clone(),
            Edition::Rust => guard.selected_rust_instance_id = chosen_id.clone(),
        }
        let chosen = guard
            .find_instance(&chosen_id)
            .cloned()
            .unwrap_or_else(|| guard.active_instance_for(chosen_edition).clone());
        let _ = guard.save();
        let _ = app.emit(EVENT_CONFIG, guard.clone());
        (guard.clone(), chosen)
    };

    let cfg_state = Arc::clone(&state.config);
    let inner = Arc::clone(&state.inner);
    let rpc = Arc::clone(&state.discord_rpc);
    let bus = state.event_bus.clone();
    tauri::async_runtime::spawn(async move {
        if instance.edition == Edition::Rust {
            rust_edition::run_rust_launch(app, cfg_state, inner, rpc, bus, cfg, instance).await;
        } else {
            run_launch(app, cfg_state, inner, rpc, bus, cfg, instance).await;
        }
    });
    Ok(())
}

#[tauri::command]
async fn stop_game(
    app: AppHandle,
    state: State<'_, BackendState>,
    pid: u32,
    instance_id: Option<String>,
) -> Result<(), String> {
    let (target_id, running_edition, is_native_child) = {
        let s = state.inner.lock().ok();
        let id = instance_id
            .or_else(|| s.as_ref().and_then(|g| g.running_instance_id.clone()))
            .unwrap_or_else(|| DEFAULT_INSTANCE_ID.to_string());
        let ed = s
            .as_ref()
            .and_then(|g| g.running_edition)
            .unwrap_or(Edition::Java);
        let native = s.as_ref().is_some_and(|g| g.running_native_child);
        (id, ed, native)
    };

    let stop_res = if is_native_child || running_edition == Edition::Rust {
        stop_native_process(pid).await.map_err(|e| e.to_string())
    } else {
        let dummy = new_portable_builder(&target_id, Loader::Vanilla, "", "26.3");
        dummy.close_instance(pid).await.map_err(|e| e.to_string())
    };

    match stop_res {
        Ok(()) => {
            if let Ok(mut s) = state.inner.lock() {
                s.running_pid = None;
                s.running_instance_id = None;
                s.running_edition = None;
                s.running_native_child = false;
                s.game_started_at = None;
                s.in_game_status = None;
                s.phase = format!("Menghentikan game (PID {pid})...");
                s.push_log(format!("[Launcher] Menghentikan PID {pid}"));
            }
        }
        Err(err) => {
            if let Ok(mut s) = state.inner.lock() {
                s.last_error = Some(format!("Gagal menghentikan game: {err}"));
            }
        }
    }
    state.emit_snapshot(&app);
    state.sync_discord_presence();
    Ok(())
}

#[tauri::command]
fn clear_logs(app: AppHandle, state: State<'_, BackendState>) -> Result<(), String> {
    if let Ok(mut s) = state.inner.lock() {
        s.logs.clear();
    }
    state.emit_snapshot(&app);
    Ok(())
}

#[tauri::command]
async fn fetch_minecraft_versions() -> Result<Vec<String>, String> {
    mods::fetch_mojang_release_versions()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn fetch_fabric_loader_versions(mc_version: String) -> Result<Vec<FabricLoaderOption>, String> {
    mods::fetch_fabric_versions(&mc_version)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn search_modrinth(
    query: String,
    mc_version: String,
    category: Option<String>,
    offset: Option<u32>,
) -> Result<ModrinthSearchPage, String> {
    mods::search_modrinth_mods(
        &query,
        &mc_version,
        "fabric",
        category.as_deref(),
        offset.unwrap_or(0),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn fetch_mod_categories(
    slugs: Vec<String>,
) -> Result<std::collections::HashMap<String, String>, String> {
    mods::fetch_modrinth_categories(&slugs)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn resolve_mod_dependencies(
    slug: String,
    mc_version: String,
) -> Result<Vec<ResolvedModDependency>, String> {
    mods::resolve_modrinth_dependencies(&slug, &mc_version, "fabric")
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_mod_updates(
    state: State<'_, BackendState>,
    instance_id: String,
) -> Result<Vec<ModUpdateInfo>, String> {
    let (mc_version, tracked) = {
        let cfg = state.config.lock().map_err(|e| e.to_string())?;
        let inst = cfg
            .find_instance(&instance_id)
            .ok_or_else(|| "Instance tidak ditemukan.".to_string())?;
        if inst.loader_mode != LoaderMode::Fabric {
            return Ok(Vec::new());
        }
        let items: Vec<(String, Option<String>, Option<String>, Option<String>)> = inst
            .default_mods
            .iter()
            .chain(&inst.extra_modrinth_mods)
            .map(|m| {
                (
                    m.slug.clone(),
                    m.version_id.clone(),
                    m.version_number.clone(),
                    m.filename.clone(),
                )
            })
            .collect();
        (inst.minecraft_version.clone(), items)
    };
    let mods_dir = LauncherConfig::instance_mods_dir(&instance_id);
    mods::check_modrinth_updates(&mods_dir, &tracked, &mc_version, "fabric")
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_instance_mods(
    app: AppHandle,
    state: State<'_, BackendState>,
    instance_id: String,
    slugs: Vec<String>,
) -> Result<LauncherConfig, String> {
    let (mc_version, tracked) = {
        let cfg = state.config.lock().map_err(|e| e.to_string())?;
        let inst = cfg
            .find_instance(&instance_id)
            .ok_or_else(|| "Instance tidak ditemukan.".to_string())?;
        let want: std::collections::HashSet<&str> = slugs.iter().map(|s| s.as_str()).collect();
        let items: Vec<(String, Option<String>, Option<String>, Option<String>, bool)> = inst
            .default_mods
            .iter()
            .chain(&inst.extra_modrinth_mods)
            .filter(|m| want.is_empty() || want.contains(m.slug.as_str()))
            .map(|m| {
                (
                    m.slug.clone(),
                    m.version_id.clone(),
                    m.version_number.clone(),
                    m.filename.clone(),
                    m.enabled,
                )
            })
            .collect();
        (inst.minecraft_version.clone(), items)
    };

    let mods_dir = LauncherConfig::instance_mods_dir(&instance_id);
    let check_input: Vec<(String, Option<String>, Option<String>, Option<String>)> = tracked
        .iter()
        .map(|(s, vid, vnum, fname, _)| (s.clone(), vid.clone(), vnum.clone(), fname.clone()))
        .collect();
    let updates = mods::check_modrinth_updates(&mods_dir, &check_input, &mc_version, "fabric")
        .await
        .map_err(|e| e.to_string())?;

    let mut applied: Vec<(ModUpdateInfo, Option<String>)> = Vec::new();
    for info in updates.into_iter().filter(|u| u.has_update) {
        let enabled = tracked
            .iter()
            .find(|(s, _, _, _, _)| s == &info.slug)
            .map(|(_, _, _, _, e)| *e)
            .unwrap_or(true);
        let backed_up = mods::apply_mod_update(
            &mods_dir,
            info.installed_filename.as_deref(),
            &info.latest_download_url,
            &info.latest_filename,
            enabled,
        )
        .await
        .map_err(|e| format!("Gagal update '{}': {e}", info.slug))?;
        applied.push((info, backed_up));
    }

    let updated_cfg = {
        let mut cfg = state.config.lock().map_err(|e| e.to_string())?;
        if let Some(inst) = cfg.instances.iter_mut().find(|i| i.id == instance_id) {
            for (info, backed_up) in &applied {
                for item in inst
                    .default_mods
                    .iter_mut()
                    .chain(inst.extra_modrinth_mods.iter_mut())
                {
                    if item.slug == info.slug {
                        item.previous_version_id = info
                            .current_version_id
                            .clone()
                            .or_else(|| item.version_id.clone());
                        item.previous_version_number = info
                            .current_version_number
                            .clone()
                            .or_else(|| item.version_number.clone());
                        item.previous_filename = backed_up.clone().or_else(|| {
                            info.installed_filename
                                .as_deref()
                                .map(|f| f.strip_suffix(".disabled").unwrap_or(f).to_string())
                        });
                        item.version_id = Some(info.latest_version_id.clone());
                        item.version_number = Some(info.latest_version_number.clone());
                        item.filename = Some(info.latest_filename.clone());
                    }
                }
            }
        }
        cfg.normalize();
        cfg.save().map_err(|e| e.to_string())?;
        let cloned = cfg.clone();
        let _ = app.emit(EVENT_CONFIG, &cloned);
        cloned
    };

    if !applied.is_empty() {
        let names: Vec<String> = applied
            .iter()
            .map(|(info, _)| format!("{} ({})", info.slug, info.latest_version_number))
            .collect();
        if let Ok(mut inner) = state.inner.lock() {
            inner.push_log(format!(
                "[Mods] Berhasil update {} mod: {}",
                names.len(),
                names.join(", ")
            ));
        }
        state.emit_snapshot(&app);
    }

    Ok(updated_cfg)
}

#[tauri::command]
async fn rollback_instance_mods(
    app: AppHandle,
    state: State<'_, BackendState>,
    instance_id: String,
    slugs: Vec<String>,
) -> Result<LauncherConfig, String> {
    let targets: Vec<(
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        bool,
    )> = {
        let cfg = state.config.lock().map_err(|e| e.to_string())?;
        let inst = cfg
            .find_instance(&instance_id)
            .ok_or_else(|| "Instance tidak ditemukan.".to_string())?;
        let want: std::collections::HashSet<&str> = slugs.iter().map(|s| s.as_str()).collect();
        inst.default_mods
            .iter()
            .chain(&inst.extra_modrinth_mods)
            .filter(|m| {
                (want.is_empty() || want.contains(m.slug.as_str()))
                    && (m.previous_filename.is_some() || m.previous_version_id.is_some())
            })
            .map(|m| {
                (
                    m.slug.clone(),
                    m.filename.clone(),
                    m.previous_filename.clone(),
                    m.previous_version_id.clone(),
                    m.previous_version_number.clone(),
                    m.enabled,
                )
            })
            .collect()
    };

    if targets.is_empty() {
        return Err("Tidak ada mod dengan versi sebelumnya untuk dikembalikan.".to_string());
    }

    let mods_dir = LauncherConfig::instance_mods_dir(&instance_id);
    let mut rolled_back: Vec<(String, String)> = Vec::new();
    for (slug, cur_file, prev_file, prev_id, _, enabled) in &targets {
        let restored_name = mods::rollback_mod_file(
            &mods_dir,
            slug,
            cur_file.as_deref(),
            prev_file.as_deref(),
            prev_id.as_deref(),
            *enabled,
        )
        .await
        .map_err(|e| format!("Gagal mengembalikan '{slug}': {e}"))?;
        let clean = restored_name
            .strip_suffix(".disabled")
            .unwrap_or(&restored_name)
            .to_string();
        rolled_back.push((slug.clone(), clean));
    }

    let updated_cfg = {
        let mut cfg = state.config.lock().map_err(|e| e.to_string())?;
        if let Some(inst) = cfg.instances.iter_mut().find(|i| i.id == instance_id) {
            for (slug, restored_clean) in &rolled_back {
                for item in inst
                    .default_mods
                    .iter_mut()
                    .chain(inst.extra_modrinth_mods.iter_mut())
                {
                    if item.slug == *slug {
                        item.version_id = item.previous_version_id.take();
                        item.version_number = item.previous_version_number.take();
                        item.previous_filename = None;
                        item.filename = Some(restored_clean.clone());
                    }
                }
            }
        }
        cfg.normalize();
        cfg.save().map_err(|e| e.to_string())?;
        let cloned = cfg.clone();
        let _ = app.emit(EVENT_CONFIG, &cloned);
        cloned
    };

    let names: Vec<String> = rolled_back.iter().map(|(s, _)| s.clone()).collect();
    if let Ok(mut inner) = state.inner.lock() {
        inner.push_log(format!(
            "[Mods] Mengembalikan {} mod ke versi sebelum update: {}",
            names.len(),
            names.join(", ")
        ));
    }
    state.emit_snapshot(&app);
    Ok(updated_cfg)
}

#[tauri::command]
fn get_downloads_dir(app: AppHandle) -> Result<String, String> {
    let dir = app
        .path()
        .download_dir()
        .map_err(|e| format!("Tidak dapat menemukan folder Downloads: {e}"))?;
    Ok(dir.to_string_lossy().into_owned())
}

#[tauri::command]
fn open_downloads_folder(app: AppHandle) -> Result<(), String> {
    let dir = app
        .path()
        .download_dir()
        .map_err(|e| format!("Tidak dapat menemukan folder Downloads: {e}"))?;
    open_path(&dir);
    Ok(())
}

#[tauri::command]
fn import_mod_from_downloads(
    app: AppHandle,
    instance_id: String,
    slug: String,
    expected_filename: Option<String>,
    enable: Option<bool>,
) -> Result<Option<String>, String> {
    let downloads_dir = app
        .path()
        .download_dir()
        .map_err(|e| format!("Tidak dapat menemukan folder Downloads: {e}"))?;
    let mods_dir = LauncherConfig::instance_mods_dir(&instance_id);
    mods::import_dependency_from_downloads(
        &downloads_dir,
        &mods_dir,
        &slug,
        expected_filename.as_deref(),
        enable.unwrap_or(true),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_mods_compat(
    slugs: Vec<String>,
    mc_version: String,
) -> Result<Vec<ModCompatInfo>, String> {
    mods::check_modrinth_compat(&slugs, &mc_version, "fabric")
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn fetch_modrinth_versions(
    slug: String,
    mc_version: String,
    filter_mc_version: Option<bool>,
) -> Result<Vec<ModrinthVersionItem>, String> {
    mods::fetch_modrinth_versions(&slug, &mc_version, "fabric", filter_mc_version.unwrap_or(true))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cleanup_mod_files(
    instance_id: String,
    stale_filenames: Vec<String>,
    keep_filename: Option<String>,
) -> Result<Vec<InstalledModFile>, String> {
    let dir = LauncherConfig::instance_mods_dir(&instance_id);
    mods::cleanup_mod_files(&dir, &stale_filenames, keep_filename.as_deref())
        .map_err(|e| e.to_string())?;
    mods::list_installed_mods(&dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_installed_mods(instance_id: String) -> Result<Vec<InstalledModFile>, String> {
    mods::list_installed_mods(&LauncherConfig::instance_mods_dir(&instance_id))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_installed_mod(
    instance_id: String,
    filename: String,
    enable: bool,
) -> Result<Vec<InstalledModFile>, String> {
    let dir = LauncherConfig::instance_mods_dir(&instance_id);
    mods::toggle_installed_mod(&dir, &filename, enable).map_err(|e| e.to_string())?;
    mods::list_installed_mods(&dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_installed_mod(
    instance_id: String,
    filename: String,
) -> Result<Vec<InstalledModFile>, String> {
    let dir = LauncherConfig::instance_mods_dir(&instance_id);
    mods::delete_installed_mod(&dir, &filename).map_err(|e| e.to_string())?;
    mods::list_installed_mods(&dir).map_err(|e| e.to_string())
}

fn resolve_instance_packs_dir(instance_id: &str, kind: &str) -> Result<std::path::PathBuf, String> {
    let sub = match kind {
        "resourcepacks" | "resourcepack" => "resourcepacks",
        "shaderpacks" | "shaderpack" | "shader" | "shaders" => "shaderpacks",
        _ => return Err("Jenis pack tidak dikenal.".to_string()),
    };
    Ok(LauncherConfig::instance_dir(instance_id).join(sub))
}

#[tauri::command]
async fn search_modrinth_packs(
    query: String,
    mc_version: String,
    project_type: String,
    category: Option<String>,
    offset: Option<u32>,
    filter_mc_version: Option<bool>,
) -> Result<ModrinthSearchPage, String> {
    mods::search_modrinth_packs(
        &query,
        &mc_version,
        &project_type,
        category.as_deref(),
        offset.unwrap_or(0),
        filter_mc_version.unwrap_or(true),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn install_modrinth_pack(
    instance_id: String,
    slug: String,
    mc_version: String,
    project_type: String,
) -> Result<Vec<InstalledPackFile>, String> {
    let dir = resolve_instance_packs_dir(&instance_id, &project_type)?;
    mods::install_modrinth_pack(&dir, &slug, &mc_version, &project_type)
        .await
        .map_err(|e| e.to_string())?;
    mods::list_installed_packs(&dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_installed_packs(
    instance_id: String,
    kind: String,
) -> Result<Vec<InstalledPackFile>, String> {
    let dir = resolve_instance_packs_dir(&instance_id, &kind)?;
    mods::list_installed_packs(&dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_installed_pack(
    instance_id: String,
    kind: String,
    filename: String,
    enable: bool,
) -> Result<Vec<InstalledPackFile>, String> {
    let dir = resolve_instance_packs_dir(&instance_id, &kind)?;
    mods::toggle_installed_pack(&dir, &filename, enable).map_err(|e| e.to_string())?;
    mods::list_installed_packs(&dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_installed_pack(
    instance_id: String,
    kind: String,
    filename: String,
) -> Result<Vec<InstalledPackFile>, String> {
    let dir = resolve_instance_packs_dir(&instance_id, &kind)?;
    mods::delete_installed_pack(&dir, &filename).map_err(|e| e.to_string())?;
    mods::list_installed_packs(&dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn export_instance_preset(
    state: State<'_, BackendState>,
    instance_id: String,
    include_configs: Option<bool>,
) -> Result<ExportPresetResult, String> {
    let inst = {
        let cfg = state.config.lock().map_err(|e| e.to_string())?;
        cfg.find_instance(&instance_id)
            .cloned()
            .ok_or_else(|| "Instance tidak ditemukan.".to_string())?
    };
    let out_dir = LauncherConfig::root_dir().join("presets");
    let inst_dir = LauncherConfig::instance_dir(&instance_id);
    mods::export_instance_preset_to_dir(&inst, &inst_dir, &out_dir, include_configs.unwrap_or(true))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn import_instance_preset(
    app: AppHandle,
    state: State<'_, BackendState>,
    filename: String,
    base64_data: String,
) -> Result<ImportPresetResult, String> {
    let bytes = screenshots::decode_base64(&base64_data)
        .map_err(|e| format!("Gagal membaca data file preset: {e}"))?;
    let fallback_name = filename
        .trim()
        .trim_end_matches(".mrpack")
        .trim_end_matches(".zip")
        .to_string();

    let mut cfg_snapshot = {
        let guard = state.config.lock().map_err(|e| e.to_string())?;
        guard.clone()
    };
    let instances_root = LauncherConfig::instances_dir();
    let (instance_id, instance_name, imported_mods, extracted_overrides) =
        mods::import_instance_preset_bytes(&mut cfg_snapshot, &instances_root, &bytes, &fallback_name)
            .await
            .map_err(|e| e.to_string())?;

    cfg_snapshot.save().map_err(|e| e.to_string())?;
    {
        let mut guard = state.config.lock().map_err(|e| e.to_string())?;
        *guard = cfg_snapshot.clone();
    }
    let _ = app.emit(EVENT_CONFIG, &cfg_snapshot);
    Ok(ImportPresetResult {
        config: cfg_snapshot,
        instance_id,
        instance_name,
        imported_mods,
        extracted_overrides,
    })
}

#[tauri::command]
async fn fetch_horizon_mod_catalog(
    query: Option<String>,
    kind_filter: Option<String>,
    limit: Option<usize>,
    force_refresh: Option<bool>,
) -> Result<Vec<HorizonModItem>, String> {
    horizon_mods::search_horizon_mods(
        query.as_deref().unwrap_or(""),
        kind_filter.as_deref().unwrap_or("instant"),
        limit.unwrap_or(150),
        force_refresh.unwrap_or(false),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn install_horizon_mod(
    instance_id: String,
    mod_id: String,
    version: Option<String>,
) -> Result<HorizonModVersion, String> {
    let dir = LauncherConfig::instance_horizon_mods_dir(&instance_id);
    horizon_mods::install_horizon_mod_file(&dir, &mod_id, version.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_installed_horizon_mods(instance_id: String) -> Result<HorizonInstalledSummary, String> {
    let mods_dir = LauncherConfig::instance_horizon_mods_dir(&instance_id);
    let bin_dir = LauncherConfig::instance_bin_dir(&instance_id);
    let files = horizon_mods::list_installed_horizon_mod_files(&mods_dir);
    let (native_voice_bundled, native_mod_ids) = horizon_mods::inspect_bundled_native_mods(&bin_dir);
    Ok(HorizonInstalledSummary {
        files,
        native_voice_bundled,
        native_mod_ids,
    })
}

#[tauri::command]
fn toggle_installed_horizon_mod(
    instance_id: String,
    filename: String,
    enable: bool,
) -> Result<Vec<InstalledModFile>, String> {
    let dir = LauncherConfig::instance_horizon_mods_dir(&instance_id);
    horizon_mods::toggle_horizon_mod_file(&dir, &filename, enable).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_installed_horizon_mod(
    instance_id: String,
    filename: String,
) -> Result<Vec<InstalledModFile>, String> {
    let dir = LauncherConfig::instance_horizon_mods_dir(&instance_id);
    horizon_mods::delete_horizon_mod_file(&dir, &filename).map_err(|e| e.to_string())
}

#[tauri::command]
async fn fetch_rust_releases(repo: String) -> Result<Vec<RustReleaseOption>, String> {
    rust_edition::fetch_github_releases(&repo)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn inspect_rust_binary(
    state: State<'_, BackendState>,
    instance_id: String,
) -> Result<RustBinaryStatus, String> {
    let guard = state.config.lock().map_err(|e| e.to_string())?;
    let Some(inst) = guard.find_instance(&instance_id) else {
        return Err(format!("Instance '{instance_id}' tidak ditemukan."));
    };
    Ok(rust_edition::inspect_rust_binary(inst))
}

#[tauri::command]
async fn download_rust_release(
    app: AppHandle,
    state: State<'_, BackendState>,
    instance_id: String,
    repo: Option<String>,
    tag: Option<String>,
) -> Result<RustBinaryStatus, String> {
    let inst = {
        let guard = state.config.lock().map_err(|e| e.to_string())?;
        guard
            .find_instance(&instance_id)
            .cloned()
            .ok_or_else(|| format!("Instance '{instance_id}' tidak ditemukan."))?
    };

    let target_repo = repo
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| inst.rust_github_repo.clone());
    let target_tag = tag
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| inst.rust_release_tag.clone());

    if let Ok(mut s) = state.inner.lock() {
        s.busy = true;
        s.last_error = None;
    }
    state.emit_snapshot(&app);

    let res = rust_edition::download_rust_release(
        &app,
        &state.inner,
        &inst.id,
        &target_repo,
        &target_tag,
    )
    .await;

    if let Ok(mut s) = state.inner.lock() {
        s.busy = false;
        s.progress = None;
        if let Err(ref err) = res {
            s.last_error = Some(err.to_string());
        }
    }
    state.emit_snapshot(&app);

    res.map_err(|e| e.to_string())?;
    Ok(rust_edition::inspect_rust_binary(&inst))
}

#[tauri::command]
fn list_screenshots(
    state: State<'_, BackendState>,
    edition: Option<Edition>,
) -> Result<Vec<ScreenshotGroup>, String> {
    let guard = state.config.lock().map_err(|e| e.to_string())?;
    Ok(screenshots::list_grouped_screenshots(
        &guard.instances,
        edition,
    ))
}

#[tauri::command]
fn read_screenshot_data_url(instance_id: String, filename: String) -> Result<String, String> {
    screenshots::read_screenshot_data_url(&instance_id, &filename).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_screenshot(instance_id: String, filename: String) -> Result<(), String> {
    screenshots::delete_screenshot(&instance_id, &filename).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_screenshot_file(instance_id: String, filename: String) -> Result<(), String> {
    let path = screenshots::screenshot_file_path(&instance_id, &filename).map_err(|e| e.to_string())?;
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("cmd")
            .args(["/c", "start", "", &path.display().to_string()])
            .spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("xdg-open").arg(&path).spawn();
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscordWidgetChannel {
    pub id: String,
    pub name: String,
    pub position: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscordWidgetGame {
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscordWidgetMember {
    pub id: String,
    pub username: String,
    pub status: String,
    pub avatar_url: Option<String>,
    pub is_bot: bool,
    pub voice_channel_name: Option<String>,
    pub game_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscordWidgetData {
    pub id: String,
    pub name: String,
    pub instant_invite: String,
    pub presence_count: usize,
    pub channels: Vec<DiscordWidgetChannel>,
    pub members: Vec<DiscordWidgetMember>,
}

#[derive(Debug, Deserialize)]
struct RawDiscordWidget {
    id: Option<String>,
    name: Option<String>,
    instant_invite: Option<String>,
    presence_count: Option<usize>,
    #[serde(default)]
    channels: Vec<DiscordWidgetChannel>,
    #[serde(default)]
    members: Vec<RawDiscordMember>,
}

#[derive(Debug, Deserialize)]
struct RawDiscordMember {
    id: String,
    username: String,
    status: String,
    avatar_url: Option<String>,
    channel_id: Option<String>,
    game: Option<DiscordWidgetGame>,
}

const DISCORD_GUILD_ID: &str = "637896558435893248";
const DISCORD_FALLBACK_INVITE: &str = "https://discord.com/invite/re4WNZVY";

fn guess_is_discord_bot(username: &str) -> bool {
    const PATTERNS: &[&str] = &[
        "mudae",
        "owo",
        "idle miner",
        "jockie music",
        "lofi radio",
        "top.gg",
        "sakura miko",
        "uno",
        "mee6",
        "carl-bot",
        "dyno",
        "probot",
        "dank memer",
        "rythm",
        "fredboat",
        "bot",
    ];
    let lower = username.to_lowercase();
    PATTERNS.iter().any(|p| lower.contains(p))
}

fn discord_status_rank(status: &str) -> u8 {
    match status {
        "online" => 0,
        "idle" => 1,
        "dnd" => 2,
        _ => 3,
    }
}

#[tauri::command]
async fn fetch_discord_widget() -> DiscordWidgetData {
    let fallback = DiscordWidgetData {
        id: DISCORD_GUILD_ID.to_string(),
        name: "Pumpkin Project Community".to_string(),
        instant_invite: DISCORD_FALLBACK_INVITE.to_string(),
        presence_count: 0,
        channels: Vec::new(),
        members: Vec::new(),
    };

    let Ok(client) = reqwest::Client::builder()
        .user_agent("PumpkinLauncher/0.5.0")
        .timeout(std::time::Duration::from_secs(6))
        .build()
    else {
        return fallback;
    };

    let url = format!("https://discord.com/api/guilds/{DISCORD_GUILD_ID}/widget.json");
    let Ok(resp) = client.get(&url).send().await else {
        return fallback;
    };
    if !resp.status().is_success() {
        return fallback;
    }
    let Ok(raw) = resp.json::<RawDiscordWidget>().await else {
        return fallback;
    };

    let mut channels = raw.channels;
    channels.sort_by_key(|c| c.position);

    let channel_map: std::collections::HashMap<String, String> = channels
        .iter()
        .map(|c| (c.id.clone(), c.name.clone()))
        .collect();

    let mut members: Vec<DiscordWidgetMember> = raw
        .members
        .into_iter()
        .map(|m| {
            let is_bot = guess_is_discord_bot(&m.username);
            let voice_channel_name = m
                .channel_id
                .as_ref()
                .and_then(|cid| channel_map.get(cid).cloned());
            let game_name = m.game.and_then(|g| g.name);
            DiscordWidgetMember {
                id: m.id,
                username: m.username,
                status: m.status,
                avatar_url: m.avatar_url,
                is_bot,
                voice_channel_name,
                game_name,
            }
        })
        .collect();

    members.sort_by(|a, b| {
        a.is_bot
            .cmp(&b.is_bot)
            .then_with(|| discord_status_rank(&a.status).cmp(&discord_status_rank(&b.status)))
            .then_with(|| a.username.to_lowercase().cmp(&b.username.to_lowercase()))
    });

    let presence_count = raw.presence_count.unwrap_or(members.len());
    DiscordWidgetData {
        id: raw.id.unwrap_or_else(|| DISCORD_GUILD_ID.to_string()),
        name: raw
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Pumpkin Project Community".to_string()),
        instant_invite: raw
            .instant_invite
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DISCORD_FALLBACK_INVITE.to_string()),
        presence_count,
        channels,
        members,
    }
}

#[derive(Debug, Deserialize)]
struct MojangProfileIdResp {
    id: String,
}

#[derive(Debug, Deserialize)]
struct MojangSessionProfile {
    #[serde(default)]
    properties: Vec<MojangSessionProperty>,
}

#[derive(Debug, Deserialize)]
struct MojangSessionProperty {
    name: String,
    value: String,
}

#[derive(Debug, Deserialize)]
struct MojangTexturesPayload {
    #[serde(default)]
    textures: MojangTexturesMap,
}

#[derive(Debug, Default, Deserialize)]
struct MojangTexturesMap {
    #[serde(rename = "SKIN")]
    skin: Option<MojangSkinEntry>,
    #[serde(rename = "CAPE")]
    cape: Option<MojangCapeEntry>,
}

#[derive(Debug, Deserialize)]
struct MojangSkinEntry {
    url: String,
    metadata: Option<MojangSkinMeta>,
}

#[derive(Debug, Deserialize)]
struct MojangSkinMeta {
    model: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MojangCapeEntry {
    url: String,
}

async fn fetch_png_bytes(client: &reqwest::Client, raw_url: &str) -> Option<Vec<u8>> {
    let url = raw_url.replace("http://textures.minecraft.net", "https://textures.minecraft.net");
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes.to_vec())
    }
}

async fn fetch_mojang_textures_online(username: &str) -> Option<MinecraftTextures> {
    let client = reqwest::Client::builder()
        .user_agent("PumpkinLauncher/0.7.0")
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .ok()?;

    let id_url = format!("https://api.mojang.com/users/profiles/minecraft/{username}");
    let id_resp = client.get(&id_url).send().await.ok()?;
    if !id_resp.status().is_success() {
        return None;
    }
    let id_data = id_resp.json::<MojangProfileIdResp>().await.ok()?;

    let session_url = format!(
        "https://sessionserver.mojang.com/session/minecraft/profile/{}",
        id_data.id
    );
    let sess_resp = client.get(&session_url).send().await.ok()?;
    if !sess_resp.status().is_success() {
        return None;
    }
    let sess = sess_resp.json::<MojangSessionProfile>().await.ok()?;

    let tex_prop = sess.properties.into_iter().find(|p| p.name == "textures")?;
    let decoded_bytes = screenshots::decode_base64(&tex_prop.value).ok()?;
    let payload = serde_json::from_slice::<MojangTexturesPayload>(&decoded_bytes).ok()?;

    let is_slim = payload
        .textures
        .skin
        .as_ref()
        .and_then(|s| s.metadata.as_ref())
        .and_then(|m| m.model.as_deref())
        .is_some_and(|m| m.eq_ignore_ascii_case("slim"));

    let skin_fut = async {
        match payload.textures.skin.as_ref() {
            Some(s) => fetch_png_bytes(&client, &s.url).await,
            None => None,
        }
    };
    let cape_fut = async {
        match payload.textures.cape.as_ref() {
            Some(c) => fetch_png_bytes(&client, &c.url).await,
            None => None,
        }
    };

    let (skin_bytes, cape_bytes) = tokio::join!(skin_fut, cape_fut);
    let _ = skins::save_cached_textures(
        username,
        skin_bytes.as_deref(),
        cape_bytes.as_deref(),
        is_slim,
    );

    Some(MinecraftTextures {
        username: username.to_string(),
        skin_data_url: skin_bytes
            .as_deref()
            .map(|b| format!("data:image/png;base64,{}", screenshots::encode_base64(b))),
        cape_data_url: cape_bytes
            .as_deref()
            .map(|b| format!("data:image/png;base64,{}", screenshots::encode_base64(b))),
        is_slim,
    })
}

#[tauri::command]
async fn fetch_minecraft_textures(
    state: State<'_, BackendState>,
    username: String,
    force_refresh: Option<bool>,
) -> Result<MinecraftTextures, String> {
    let trimmed = username.trim().to_string();
    let empty = MinecraftTextures {
        username: trimmed.clone(),
        skin_data_url: None,
        cape_data_url: None,
        is_slim: false,
    };
    if trimmed.is_empty() || !trimmed.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Ok(empty);
    }

    let force = force_refresh.unwrap_or(false);
    let cache_key = trimmed.to_ascii_lowercase();
    let textures_cache = Arc::clone(&state.textures_cache);
    let is_online = state.inner.lock().map(|s| s.is_online).unwrap_or(true);

    // 1. RAM session cache hit (when not force-refreshing)
    if !force
        && let Ok(cache) = textures_cache.lock()
        && let Some(hit) = cache.get(&cache_key)
    {
        return Ok(hit.clone());
    }

    // 2. Persistent disk cache (`cache/skins/`) — instant render offline & online!
    if !force
        && let Some(disk_hit) = skins::load_cached_textures(&trimmed)
    {
        if let Ok(mut cache) = textures_cache.lock() {
            cache.insert(cache_key.clone(), disk_hit.clone());
        }
        // Silently refresh from Mojang in background when online so updated skins stay fresh
        if is_online {
            let bg_name = trimmed.clone();
            let bg_key = cache_key.clone();
            let bg_cache = Arc::clone(&textures_cache);
            tauri::async_runtime::spawn(async move {
                if let Some(fresh) = fetch_mojang_textures_online(&bg_name).await
                    && let Ok(mut cache) = bg_cache.lock()
                {
                    cache.insert(bg_key, fresh);
                }
            });
        }
        return Ok(disk_hit);
    }

    // 3. Offline & not in disk cache: return empty immediately without blocking on network
    if !is_online {
        return Ok(skins::load_cached_textures(&trimmed).unwrap_or(empty));
    }

    // 4. Fetch fresh from Mojang & save to persistent disk cache (`cache/skins/`)
    if let Some(fresh) = fetch_mojang_textures_online(&trimmed).await {
        if let Ok(mut cache) = textures_cache.lock() {
            cache.insert(cache_key, fresh.clone());
        }
        return Ok(fresh);
    }

    // Fallback to disk cache if Mojang request failed transiently
    Ok(skins::load_cached_textures(&trimmed).unwrap_or(empty))
}

#[tauri::command]
fn upload_instance_background(
    instance_id: String,
    filename: String,
    base64_data: String,
) -> Result<String, String> {
    screenshots::save_instance_background(&instance_id, &filename, &base64_data)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn read_instance_background_data_url(
    instance_id: String,
    filename: String,
) -> Result<String, String> {
    screenshots::read_instance_background_data_url(&instance_id, &filename)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_instance_background(instance_id: String, filename: String) -> Result<(), String> {
    screenshots::delete_instance_background_file(&instance_id, &filename)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn fetch_official_backgrounds(
    state: State<'_, BackendState>,
) -> Result<Vec<official_bg::OfficialBackgroundItem>, String> {
    let is_online = state.inner.lock().map(|s| s.is_online).unwrap_or(true);
    Ok(official_bg::sync_official_backgrounds(is_online).await)
}

#[tauri::command]
fn read_official_background_data_url(filename: String) -> Result<String, String> {
    official_bg::read_official_background_data_url(&filename).map_err(|e| e.to_string())
}

#[tauri::command]
async fn fetch_mc_version_panoramas(
    state: State<'_, BackendState>,
    instance_id: String,
    mc_version: String,
) -> Result<Vec<official_bg::McPanoramaItem>, String> {
    let is_online = state.inner.lock().map(|s| s.is_online).unwrap_or(true);
    Ok(official_bg::sync_mc_version_panoramas(&instance_id, &mc_version, is_online).await)
}

#[tauri::command]
fn read_mc_panorama_data_url(mc_version: String, filename: String) -> Result<String, String> {
    official_bg::read_mc_panorama_data_url(&mc_version, &filename).map_err(|e| e.to_string())
}

#[tauri::command]
async fn fetch_patch_notes(
    state: State<'_, BackendState>,
) -> Result<patch_notes::PatchNotesFeed, String> {
    let is_online = state.inner.lock().map(|s| s.is_online).unwrap_or(true);
    Ok(patch_notes::sync_patch_notes(is_online).await)
}

#[tauri::command]
fn read_patch_banner_data_url(filename: String) -> Result<String, String> {
    patch_notes::read_patch_banner_data_url(&filename).map_err(|e| e.to_string())
}

#[tauri::command]
async fn fetch_server_hub(
    state: State<'_, BackendState>,
) -> Result<patch_notes::PumpkinServerHub, String> {
    let is_online = state.inner.lock().map(|s| s.is_online).unwrap_or(true);
    Ok(patch_notes::sync_server_hub(is_online).await)
}

#[tauri::command]
async fn install_launcher_update(
    app: AppHandle,
    state: State<'_, BackendState>,
    download_url: String,
    expected_sha256: Option<String>,
) -> Result<(), String> {
    updater::perform_self_update(
        app,
        Arc::clone(&state.inner),
        download_url,
        expected_sha256,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_folder(
    state: State<'_, BackendState>,
    kind: String,
    instance_id: Option<String>,
) -> Result<(), String> {
    let active_id = instance_id.unwrap_or_else(|| {
        state
            .config
            .lock()
            .map(|c| c.active_instance().id.clone())
            .unwrap_or_else(|_| DEFAULT_INSTANCE_ID.to_string())
    });
    let target = match kind.as_str() {
        "root" => LauncherConfig::root_dir(),
        "presets" => LauncherConfig::root_dir().join("presets"),
        "instances" => LauncherConfig::instances_dir(),
        "mods" => LauncherConfig::instance_mods_dir(&active_id),
        "resourcepacks" => LauncherConfig::instance_dir(&active_id).join("resourcepacks"),
        "shaderpacks" => LauncherConfig::instance_dir(&active_id).join("shaderpacks"),
        "crash-reports" => LauncherConfig::instance_dir(&active_id).join("crash-reports"),
        "horizon-mods" => LauncherConfig::instance_horizon_mods_dir(&active_id),
        "bin" => LauncherConfig::instance_bin_dir(&active_id),
        "screenshots" => LauncherConfig::instance_screenshots_dir(&active_id),
        "backgrounds" => LauncherConfig::instance_backgrounds_dir(&active_id),
        "logs" => LauncherConfig::instance_logs_dir(&active_id),
        "java" => LauncherConfig::java_dir(),
        _ => LauncherConfig::instance_dir(&active_id),
    };
    open_path(&target);
    Ok(())
}

#[tauri::command]
fn open_external_url(url: String) {
    if url.starts_with("https://") || url.starts_with("http://") {
        open_url_in_browser(&url);
    }
}

fn open_path(path: &Path) {
    let _ = std::fs::create_dir_all(path);
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("explorer").arg(path).spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("xdg-open").arg(path).spawn();
    }
}

#[cfg(target_os = "windows")]
const WINDOWS_WEBVIEW_ARGS: &str = "--disable-background-networking --disable-features=msSmartScreenProtection,Translate,OptimizationHints,MediaRouter --renderer-process-limit=1 --js-flags=--max-old-space-size=160";

const ATLAS_LOGIN_URL: &str = "https://www.pumpkinproject.my.id/auth/login?next=/map";
const ATLAS_MAP_URL: &str = "https://map.pumpkinproject.my.id/";
const EVENT_ATLAS_LOGIN_UPDATED: &str = "launcher://atlas-login-updated";

#[cfg(any(target_os = "windows", test))]
fn is_allowed_main_window_url(url: &tauri::Url) -> bool {
    match url.scheme() {
        "tauri" | "about" => true,
        "http" | "https" => {
            if url.host_str() == Some("tauri.localhost") {
                return true;
            }
            #[cfg(debug_assertions)]
            if matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
                && url.port() == Some(1420)
            {
                return true;
            }
            false
        }
        _ => false,
    }
}

#[cfg(any(target_os = "windows", test))]
fn is_pumpkin_atlas_url(url: &tauri::Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    match url.host_str().map(|h| h.to_ascii_lowercase()) {
        Some(host) => host == "pumpkinproject.my.id" || host.ends_with(".pumpkinproject.my.id"),
        None => false,
    }
}

fn open_atlas_window(app: &AppHandle, target_url: tauri::Url) {
    if let Some(existing) = app.get_webview_window("atlas-login") {
        let _ = existing.navigate(target_url);
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        return;
    }

    let webview_dir = LauncherConfig::webview_dir();
    let _ = std::fs::create_dir_all(&webview_dir);
    let saw_oauth = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let saw_oauth_nav = Arc::clone(&saw_oauth);
    let nav_app = app.clone();

    let mut builder =
        WebviewWindowBuilder::new(app, "atlas-login", WebviewUrl::External(target_url))
            .title("World Atlas — Pumpkin Project")
            .inner_size(980.0, 700.0)
            .min_inner_size(480.0, 560.0)
            .center()
            .resizable(true)
            .data_directory(webview_dir)
            .on_navigation(move |url| {
                let host = url.host_str().unwrap_or("").to_ascii_lowercase();
                let path = url.path();
                if host.ends_with("discord.com")
                    || host.ends_with("discordapp.com")
                    || ((host == "pumpkinproject.my.id"
                        || host.ends_with(".pumpkinproject.my.id"))
                        && path.starts_with("/auth"))
                {
                    saw_oauth_nav.store(true, std::sync::atomic::Ordering::Relaxed);
                } else if saw_oauth_nav.load(std::sync::atomic::Ordering::Relaxed)
                    && (host == "pumpkinproject.my.id" || host == "www.pumpkinproject.my.id")
                    && (path.is_empty() || path == "/")
                {
                    saw_oauth_nav.store(false, std::sync::atomic::Ordering::Relaxed);
                    let redirect_app = nav_app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Some(w) = redirect_app.get_webview_window("atlas-login")
                            && let Ok(map_url) = tauri::Url::parse(ATLAS_MAP_URL)
                        {
                            let _ = w.navigate(map_url);
                        }
                    });
                    return false;
                }
                true
            });

    #[cfg(target_os = "windows")]
    {
        builder = builder.additional_browser_args(WINDOWS_WEBVIEW_ARGS);
    }

    if let Ok(win) = builder.build() {
        let emit_app = app.clone();
        win.on_window_event(move |ev| {
            if matches!(ev, tauri::WindowEvent::Destroyed) {
                let _ = emit_app.emit(EVENT_ATLAS_LOGIN_UPDATED, ());
            }
        });
    }
}

#[tauri::command]
fn open_atlas_login(app: AppHandle) -> Result<(), String> {
    let url = tauri::Url::parse(ATLAS_LOGIN_URL).map_err(|e| e.to_string())?;
    open_atlas_window(&app, url);
    Ok(())
}

pub fn run() {
    if let Err(err) = AppState::init(APP_ID) {
        eprintln!("Failed to initialize AppState: {err}");
    }

    let config = LauncherConfig::load();
    let backend = BackendState::new(config.clone());

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
            }
        }))
        .manage(backend)
        .setup(move |app| {
            let webview_dir = LauncherConfig::webview_dir();
            let _ = std::fs::create_dir_all(&webview_dir);
            let nav_handle = app.handle().clone();
            let mut win_builder =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title("Pumpkin Launcher")
                    .inner_size(1100.0, 690.0)
                    .min_inner_size(900.0, 580.0)
                    .center()
                    .resizable(true)
                    .data_directory(webview_dir)
                    .on_new_window(|url, _features| {
                        if matches!(url.scheme(), "http" | "https") {
                            open_url_in_browser(url.as_str());
                        }
                        tauri::webview::NewWindowResponse::Deny
                    });
            #[cfg(target_os = "windows")]
            {
                win_builder = win_builder
                    .on_navigation(move |url| {
                        if is_allowed_main_window_url(url) {
                            true
                        } else if is_pumpkin_atlas_url(url) {
                            let app_clone = nav_handle.clone();
                            let target = url.clone();
                            tauri::async_runtime::spawn(async move {
                                open_atlas_window(&app_clone, target);
                            });
                            false
                        } else {
                            if matches!(url.scheme(), "http" | "https") {
                                open_url_in_browser(url.as_str());
                            }
                            false
                        }
                    })
                    .additional_browser_args(WINDOWS_WEBVIEW_ARGS);
            }
            let main_win = win_builder.build()?;
            let _ = main_win.set_zoom(config.ui_scale);

            let state = app.state::<BackendState>();
            let handle = app.handle().clone();

            // Start pure-Rust Discord Rich Presence IPC worker (non-blocking, auto-reconnects)
            let rpc_inner = Arc::clone(&state.inner);
            let rpc_handle = handle.clone();
            let rpc_mgr = Arc::new(DiscordRpcManager::start(move |status| {
                if let Ok(mut s) = rpc_inner.lock() {
                    s.discord_rpc_status = status;
                }
                emit_inner_snapshot(&rpc_inner, &rpc_handle);
            }));
            if let Ok(mut slot) = state.discord_rpc.lock() {
                *slot = Some(Arc::clone(&rpc_mgr));
            }
            if let Ok(mut s) = state.inner.lock() {
                s.discord_rpc_status = rpc_mgr.status();
            }
            state.sync_discord_presence();

            // System Tray icon (pojok kanan bawah taskbar / hidden icons)
            let show_item =
                MenuItem::with_id(app, "show", "Buka Pumpkin Launcher", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Keluar", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let tray_quit_rpc = Arc::clone(&rpc_mgr);
            let mut tray_builder = TrayIconBuilder::with_id("pumpkin-tray")
                .tooltip("Pumpkin Launcher")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app_handle, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(win) = app_handle.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "quit" => {
                        tray_quit_rpc.shutdown();
                        app_handle.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                        && let Some(win) = tray.app_handle().get_webview_window("main")
                    {
                        let _ = win.unminimize();
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                });
            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(app)?;

            // Hide to System Tray ONLY while a game is actively running (`running_pid.is_some()`).
            // When idle (not playing), clicking Close (X) immediately exits the launcher.
            let close_rpc = Arc::clone(&rpc_mgr);
            let win_cfg = Arc::clone(&state.config);
            let win_inner = Arc::clone(&state.inner);
            let win_app = handle.clone();
            let win_for_events = main_win.clone();
            main_win.on_window_event(move |ev| match ev {
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    let to_tray = win_cfg
                        .lock()
                        .map(|c| c.minimize_to_tray)
                        .unwrap_or(true);
                    let is_playing = win_inner
                        .lock()
                        .map(|s| s.running_pid.is_some())
                        .unwrap_or(false);
                    if is_playing && to_tray {
                        api.prevent_close();
                        let _ = win_for_events.hide();
                    } else {
                        close_rpc.shutdown();
                        win_app.exit(0);
                    }
                }
                tauri::WindowEvent::Resized(_) => {
                    let to_tray = win_cfg
                        .lock()
                        .map(|c| c.minimize_to_tray)
                        .unwrap_or(true);
                    let is_playing = win_inner
                        .lock()
                        .map(|s| s.running_pid.is_some())
                        .unwrap_or(false);
                    if is_playing
                        && to_tray
                        && win_for_events.is_minimized().unwrap_or(false)
                        && win_for_events.is_visible().unwrap_or(false)
                    {
                        let _ = win_for_events.hide();
                    }
                }
                tauri::WindowEvent::Destroyed => {
                    close_rpc.shutdown();
                }
                _ => {}
            });

            start_event_forwarder(
                handle.clone(),
                Arc::clone(&state.config),
                Arc::clone(&state.inner),
                Arc::clone(&state.discord_rpc),
                &state.event_bus,
            );
            start_connectivity_monitor(
                handle.clone(),
                Arc::clone(&state.config),
                Arc::clone(&state.inner),
                Arc::clone(&state.server_icon_cache),
                Arc::clone(&state.discord_rpc),
            );

            let ping_inner = Arc::clone(&state.inner);
            let ping_icons = Arc::clone(&state.server_icon_cache);
            let ping_handle = handle.clone();
            let ping_addr = config.active_instance().server_address.clone();
            tauri::async_runtime::spawn(async move {
                run_server_ping(ping_handle, ping_inner, ping_icons, ping_addr).await;
            });

            let ms_client = config.effective_microsoft_client_id();
            if let Some(active_acc) = config.active_account().cloned()
                && active_acc.kind == AuthMode::Microsoft
                && !ms_client.is_empty()
            {
                let ms_cfg = Arc::clone(&state.config);
                let ms_inner = Arc::clone(&state.inner);
                let ms_bus = state.event_bus.clone();
                tauri::async_runtime::spawn(async move {
                    run_silent_ms_refresh(
                        handle,
                        ms_cfg,
                        ms_inner,
                        ms_bus,
                        ms_client,
                        active_acc.id,
                    )
                    .await;
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            set_ui_scale,
            apply_default_game_options_to_instance,
            reset_config,
            set_discord_screen,
            add_offline_account,
            select_account,
            update_account,
            delete_account,
            create_instance,
            duplicate_instance,
            delete_instance,
            get_snapshot,
            get_paths,
            ping_server,
            fetch_server_icon,
            check_connectivity,
            get_installed_instances,
            login_microsoft,
            logout_microsoft,
            launch_game,
            stop_game,
            clear_logs,
            fetch_minecraft_versions,
            fetch_fabric_loader_versions,
            search_modrinth,
            fetch_mod_categories,
            resolve_mod_dependencies,
            check_mods_compat,
            check_mod_updates,
            update_instance_mods,
            rollback_instance_mods,
            get_downloads_dir,
            open_downloads_folder,
            import_mod_from_downloads,
            fetch_modrinth_versions,
            cleanup_mod_files,
            list_installed_mods,
            toggle_installed_mod,
            delete_installed_mod,
            search_modrinth_packs,
            install_modrinth_pack,
            list_installed_packs,
            toggle_installed_pack,
            delete_installed_pack,
            export_instance_preset,
            import_instance_preset,
            fetch_horizon_mod_catalog,
            install_horizon_mod,
            list_installed_horizon_mods,
            toggle_installed_horizon_mod,
            delete_installed_horizon_mod,
            fetch_rust_releases,
            inspect_rust_binary,
            download_rust_release,
            list_screenshots,
            read_screenshot_data_url,
            delete_screenshot,
            open_screenshot_file,
            upload_instance_background,
            read_instance_background_data_url,
            delete_instance_background,
            fetch_official_backgrounds,
            read_official_background_data_url,
            fetch_mc_version_panoramas,
            read_mc_panorama_data_url,
            fetch_patch_notes,
            read_patch_banner_data_url,
            fetch_server_hub,
            install_launcher_update,
            fetch_discord_widget,
            fetch_minecraft_textures,
            open_folder,
            open_external_url,
            open_atlas_login,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::{is_allowed_main_window_url, is_pumpkin_atlas_url};

    #[test]
    fn allows_launcher_origins_and_blocks_external_sites() {
        let allowed = [
            "tauri://localhost/index.html",
            "http://tauri.localhost/",
            "https://tauri.localhost/index.html",
            "about:blank",
        ];
        for raw in allowed {
            let url = tauri::Url::parse(raw).unwrap();
            assert!(is_allowed_main_window_url(&url), "should allow {raw}");
        }

        let blocked = [
            "https://pumpkinproject.my.id/",
            "https://map.pumpkinproject.my.id/",
            "https://discord.com/oauth2/authorize",
            "http://example.com/",
        ];
        for raw in blocked {
            let url = tauri::Url::parse(raw).unwrap();
            assert!(!is_allowed_main_window_url(&url), "should block {raw}");
        }

        assert!(is_pumpkin_atlas_url(
            &tauri::Url::parse("https://www.pumpkinproject.my.id/auth/login?next=/map").unwrap()
        ));
        assert!(is_pumpkin_atlas_url(
            &tauri::Url::parse("https://map.pumpkinproject.my.id/").unwrap()
        ));
        assert!(!is_pumpkin_atlas_url(
            &tauri::Url::parse("https://evil-pumpkinproject.my.id/").unwrap()
        ));
    }
}
