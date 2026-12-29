//! Pure-Rust Discord Rich Presence (Discord IPC) client & Minecraft live log presence tracker.
//! Zero external crates or DLLs: speaks Discord's local IPC binary framing protocol directly
//! over Windows Named Pipes (`\\.\pipe\discord-ipc-0..9`) or Unix domain sockets.

use std::io::{Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;

const DISCORD_COMMUNITY_INVITE: &str = "https://discord.com/invite/re4WNZVY";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscordRpcStatus {
    Disabled,
    MissingAppId,
    WaitingForDiscord,
    Connected,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct LiveGamePresence {
    pub screen: String,
    pub server: Option<String>,
    pub world: Option<String>,
    pub dimension: Option<String>,
    #[serde(skip)]
    pub custom_zone: Option<String>,
}

impl LiveGamePresence {
    pub fn is_menu(&self) -> bool {
        let s = self.screen.trim().to_ascii_lowercase();
        s.is_empty()
            || s == "menu"
            || s == "title"
            || s == "multiplayer"
            || s == "select_world"
            || s == "connecting"
    }

    pub fn clean_server(&self) -> Option<String> {
        if self.is_menu() {
            return None;
        }
        let raw = self.server.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        Some(raw.strip_suffix(":25565").unwrap_or(raw).to_string())
    }

    pub fn format_state(&self) -> String {
        if self.is_menu() {
            return "Di Main Menu".to_string();
        }
        if let Some(ref zone) = self.custom_zone
            && !zone.trim().is_empty()
        {
            return zone.clone();
        }
        if self.server.is_none()
            && let Some(ref w) = self.world
            && !w.trim().is_empty()
        {
            return format!("Singleplayer • {}", w.trim());
        }
        format_dimension_label(self.dimension.as_deref())
    }
}

pub fn format_dimension_label(dim: Option<&str>) -> String {
    let raw = dim.unwrap_or("").trim().to_ascii_lowercase();
    if raw.is_empty() || raw.contains("overworld") {
        return "Berada di Overworld".to_string();
    }
    if raw.contains("nether") {
        return "Berada di Nether".to_string();
    }
    if raw.contains("the_end") || raw == "end" || raw.ends_with(":end") {
        return "Berada di The End".to_string();
    }
    if raw.contains("catacomb") || raw.contains("dungeon") {
        return "Berada di Ruined Catacomb".to_string();
    }
    if raw.contains("island") || raw.contains("skyblock") {
        return "Berada di Pulau".to_string();
    }
    let bare = raw.rsplit(':').next().unwrap_or(&raw);
    let pretty = bare
        .split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if pretty.is_empty() {
        "Berada di Overworld".to_string()
    } else {
        format!("Berada di {pretty}")
    }
}

/// Extracts PumpkinCraft custom location zones from chat logs (e.g. Ruined Catacomb or Pulau).
pub fn extract_custom_zone_from_log(line: &str) -> Option<String> {
    let lower = line.to_lowercase();
    if lower.contains("ruined catacomb") || line.contains("ʀᴜɪɴᴇᴅ ᴄᴀᴛᴀᴄᴏᴍʙ") {
        return Some("Berada di Ruined Catacomb".to_string());
    }
    if lower.contains("memasuki pulau") || line.contains("ᴍᴇᴍᴀsᴜᴋɪ ᴘᴜʟᴀᴜ") {
        return Some("Berada di Pulau".to_string());
    }
    if lower.contains("(overworld)")
        || line.contains("(ᴏᴠᴇʀᴡᴏʀʟᴅ)")
        || lower.contains("memasuki overworld")
        || line.contains("ᴍᴇᴍᴀsᴜᴋɪ ᴏᴠᴇʀᴡᴏʀʟᴅ")
    {
        return Some("Berada di Overworld".to_string());
    }
    None
}

/// Parses Horizon's `status` JSON reply (from `--control-socket`) into a `LiveGamePresence`.
/// Maps SRV-resolved host:port (e.g. `basic-4.mineidhost.com:19195`) back to the clean domain
/// (`mc.pumpkinproject.my.id`) when matching the launched instance's resolved SRV target.
pub fn parse_horizon_status_json(
    json_str: &str,
    instance_server_addr: &str,
    resolved_srv_addr: Option<&str>,
) -> Option<LiveGamePresence> {
    let val: serde_json::Value = serde_json::from_str(json_str).ok()?;
    let raw_screen = val.get("screen").and_then(|v| v.as_str()).unwrap_or("");
    let screen_lower = raw_screen.trim().to_ascii_lowercase();
    let is_in_world = matches!(
        screen_lower.as_str(),
        "playing" | "hud" | "game" | "in_game" | "ingame" | "pause" | "paused" | "chat" | "inventory"
    ) || (!screen_lower.is_empty()
        && !screen_lower.contains("title")
        && !screen_lower.contains("multiplayer")
        && !screen_lower.contains("select_world")
        && !screen_lower.contains("loading")
        && val.get("player").is_some_and(|p| !p.is_null()));

    let screen = if is_in_world {
        "playing".to_string()
    } else {
        "menu".to_string()
    };

    let dimension = val
        .get("dimension")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut server = val.get("server").and_then(|srv| {
        if let Some(s) = srv.as_str() {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_string())
        } else if let Some(obj) = srv.as_object() {
            obj.get("address")
                .or_else(|| obj.get("host"))
                .or_else(|| obj.get("addr"))
                .and_then(|a| a.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        } else {
            None
        }
    });

    if let (Some(live_srv), Some(resolved)) = (&server, resolved_srv_addr) {
        let inst_clean = instance_server_addr.trim();
        if !inst_clean.is_empty()
            && (live_srv.eq_ignore_ascii_case(resolved)
                || live_srv
                    .strip_suffix(":25565")
                    .unwrap_or(live_srv)
                    .eq_ignore_ascii_case(resolved.strip_suffix(":25565").unwrap_or(resolved)))
        {
            server = Some(inst_clean.to_string());
        }
    }

    Some(LiveGamePresence {
        screen,
        server,
        world: None,
        dimension,
        custom_zone: None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresencePayload {
    pub enabled: bool,
    pub app_id: String,
    pub details: String,
    pub state: String,
    pub start_timestamp: u64,
    pub large_image: String,
    pub large_text: String,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
}

#[derive(Debug, Clone)]
struct SharedDesired {
    desired: Option<PresencePayload>,
    generation: u64,
    status: DiscordRpcStatus,
    shutdown: bool,
}

pub struct DiscordRpcManager {
    state: Arc<(Mutex<SharedDesired>, Condvar)>,
}

impl DiscordRpcManager {
    pub fn start(on_status_change: impl Fn(DiscordRpcStatus) + Send + 'static) -> Self {
        let state = Arc::new((
            Mutex::new(SharedDesired {
                desired: None,
                generation: 0,
                status: DiscordRpcStatus::Disabled,
                shutdown: false,
            }),
            Condvar::new(),
        ));

        let worker_state = Arc::clone(&state);
        std::thread::Builder::new()
            .name("pumpkin-discord-rpc".to_string())
            .spawn(move || rpc_worker_loop(worker_state, on_status_change))
            .ok();

        Self { state }
    }

    pub fn update(&self, payload: PresencePayload) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            if guard.desired.as_ref() == Some(&payload) {
                return;
            }
            guard.desired = Some(payload);
            guard.generation = guard.generation.wrapping_add(1);
            cvar.notify_one();
        }
    }

    pub fn status(&self) -> DiscordRpcStatus {
        let (lock, _) = &*self.state;
        lock.lock()
            .map(|g| g.status.clone())
            .unwrap_or(DiscordRpcStatus::Disabled)
    }

    #[allow(dead_code)]
    pub fn shutdown(&self) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.shutdown = true;
            guard.generation = guard.generation.wrapping_add(1);
            cvar.notify_one();
        }
    }
}

pub fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Parses standard Minecraft (Java & Horizon Rust) client stdout/chat lines to detect live
/// Multiplayer joins, dimensions (Overworld / Nether / The End / Ruined Catacomb),
/// Singleplayer worlds, and returns to Main Menu so Discord Rich Presence updates live!
pub fn parse_mc_presence_log(line: &str, mc_version: &str) -> Option<String> {
    let lower = line.to_lowercase();

    // 1. Integrated Singleplayer world name (check before generic `minecraft:overworld`):
    //    `Saving chunks for level 'ServerLevel[New World]'/minecraft:overworld`
    if let Some(pos) = line.find("ServerLevel[") {
        let rest = &line[pos + "ServerLevel[".len()..];
        if let Some(end) = rest.find(']') {
            let world = rest[..end].trim();
            if !world.is_empty() {
                return Some(format!("Singleplayer • {world}"));
            }
        }
    }

    // 2. PumpkinCraft custom locations & dimension transitions (chat/log, normal + SmallCaps):
    if lower.contains("ruined catacomb") || line.contains("ʀᴜɪɴᴇᴅ ᴄᴀᴛᴀᴄᴏᴍʙ") {
        return Some("Berada di Ruined Catacomb".to_string());
    }
    if lower.contains("minecraft:the_nether")
        || lower.contains("(nether)")
        || line.contains("(ɴᴇᴛʜᴇʀ)")
        || lower.contains("memasuki nether")
        || line.contains("ᴍᴇᴍᴀsᴜᴋɪ ɴᴇᴛʜᴇʀ")
    {
        return Some("Berada di Nether".to_string());
    }
    if lower.contains("minecraft:the_end")
        || lower.contains("(the end)")
        || line.contains("(ᴛʜᴇ ᴇɴᴅ)")
        || lower.contains("memasuki the end")
        || line.contains("ᴍᴇᴍᴀsᴜᴋɪ ᴛʜᴇ ᴇɴᴅ")
    {
        return Some("Berada di The End".to_string());
    }
    if lower.contains("memasuki pulau") || line.contains("ᴍᴇᴍᴀsᴜᴋɪ ᴘᴜʟᴀᴜ") {
        return Some("Berada di Pulau".to_string());
    }
    if lower.contains("minecraft:overworld")
        || lower.contains("(overworld)")
        || line.contains("(ᴏᴠᴇʀᴡᴏʀʟᴅ)")
        || lower.contains("memasuki overworld")
        || line.contains("ᴍᴇᴍᴀsᴜᴋɪ ᴏᴠᴇʀᴡᴏʀʟᴅ")
    {
        return Some("Berada di Overworld".to_string());
    }

    // 3. Connecting to / joining a multiplayer server:
    //    `[Render thread/INFO]: Connecting to play.pumpkincraft.net, 25565`
    //    `[horizon-net/INFO]: Joining basic-4.mineidhost.com:19195 as a 26.3 server`
    if let Some(pos) = line.find("Connecting to ") {
        let rest = &line[pos + "Connecting to ".len()..];
        let host = rest
            .split([',', ' '])
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches('.');
        if !host.is_empty() {
            return Some("Berada di Overworld".to_string());
        }
    }
    if line.contains("[horizon-net/INFO]: Joining ") {
        return Some("Berada di Overworld".to_string());
    }

    // 4. Starting integrated singleplayer server (before world name appears):
    if line.contains("Starting integrated minecraft server") {
        return Some(format!("Singleplayer • MC {mc_version}"));
    }

    // 5. Stopping integrated server or disconnecting back to Main Menu:
    if line.contains("Stopping server")
        || line.contains("Stopping singleplayer server")
        || line.contains("Disconnected from server")
    {
        return Some("Di Main Menu".to_string());
    }

    None
}

fn clamp_discord_field(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    let s = if trimmed.chars().count() < 2 {
        fallback
    } else {
        trimmed
    };
    if s.chars().count() > 128 {
        s.chars().take(125).collect::<String>() + "..."
    } else {
        s.to_string()
    }
}

fn build_set_activity_json(payload: &PresencePayload, nonce: u64) -> Vec<u8> {
    let details = clamp_discord_field(&payload.details, "Pumpkin Launcher");
    let state = clamp_discord_field(&payload.state, "Siap bermain");

    let mut assets = serde_json::Map::new();
    if !payload.large_image.trim().is_empty() {
        assets.insert(
            "large_image".into(),
            serde_json::Value::String(payload.large_image.clone()),
        );
    }
    if !payload.large_text.trim().is_empty() {
        assets.insert(
            "large_text".into(),
            serde_json::Value::String(clamp_discord_field(&payload.large_text, "Pumpkin Launcher")),
        );
    }
    if let Some(ref si) = payload.small_image
        && !si.trim().is_empty()
    {
        assets.insert("small_image".into(), serde_json::Value::String(si.clone()));
    }
    if let Some(ref st) = payload.small_text
        && !st.trim().is_empty()
    {
        assets.insert(
            "small_text".into(),
            serde_json::Value::String(clamp_discord_field(st, "Minecraft")),
        );
    }

    let body = serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": std::process::id(),
            "activity": {
                "details": details,
                "state": state,
                "timestamps": {
                    "start": payload.start_timestamp
                },
                "assets": assets,
                "buttons": [
                    {
                        "label": "Join Pumpkin Community",
                        "url": DISCORD_COMMUNITY_INVITE
                    }
                ]
            }
        },
        "nonce": format!("pumpkin-{nonce}")
    });
    serde_json::to_vec(&body).unwrap_or_default()
}

fn build_clear_activity_json(nonce: u64) -> Vec<u8> {
    let body = serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": std::process::id(),
            "activity": null
        },
        "nonce": format!("pumpkin-clear-{nonce}")
    });
    serde_json::to_vec(&body).unwrap_or_default()
}

fn encode_ipc_frame(opcode: u32, payload: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(8 + payload.len());
    buf.extend_from_slice(&opcode.to_le_bytes());
    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    buf.extend_from_slice(payload);
    buf
}

struct IpcConn {
    #[cfg(target_os = "windows")]
    stream: std::fs::File,
    #[cfg(not(target_os = "windows"))]
    stream: std::os::unix::net::UnixStream,
    app_id: String,
}

impl IpcConn {
    fn connect(app_id: &str) -> std::io::Result<Self> {
        let mut conn = Self::open_pipe(app_id)?;
        let handshake = serde_json::json!({
            "v": 1,
            "client_id": app_id
        });
        let hs_bytes = serde_json::to_vec(&handshake).map_err(std::io::Error::other)?;
        conn.send_frame(OP_HANDSHAKE, &hs_bytes)?;
        let (_op, _reply) = conn.read_frame()?;
        Ok(conn)
    }

    #[cfg(target_os = "windows")]
    fn open_pipe(app_id: &str) -> std::io::Result<Self> {
        let mut last_err = std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "Discord IPC pipe tidak ditemukan",
        );
        for idx in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{idx}");
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
            {
                Ok(file) => {
                    return Ok(Self {
                        stream: file,
                        app_id: app_id.to_string(),
                    });
                }
                Err(err) => last_err = err,
            }
        }
        Err(last_err)
    }

    #[cfg(not(target_os = "windows"))]
    fn open_pipe(app_id: &str) -> std::io::Result<Self> {
        let dirs: Vec<String> = [
            std::env::var("XDG_RUNTIME_DIR").ok(),
            std::env::var("TMPDIR").ok(),
            Some("/tmp".to_string()),
        ]
        .into_iter()
        .flatten()
        .collect();
        let mut last_err = std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "Discord IPC socket tidak ditemukan",
        );
        for dir in &dirs {
            for idx in 0..10 {
                let path = format!("{dir}/discord-ipc-{idx}");
                match std::os::unix::net::UnixStream::connect(&path) {
                    Ok(sock) => {
                        let _ = sock.set_read_timeout(Some(Duration::from_secs(3)));
                        let _ = sock.set_write_timeout(Some(Duration::from_secs(3)));
                        return Ok(Self {
                            stream: sock,
                            app_id: app_id.to_string(),
                        });
                    }
                    Err(err) => last_err = err,
                }
            }
        }
        Err(last_err)
    }

    fn send_frame(&mut self, opcode: u32, payload: &[u8]) -> std::io::Result<()> {
        let frame = encode_ipc_frame(opcode, payload);
        self.stream.write_all(&frame)?;
        self.stream.flush()
    }

    fn read_frame(&mut self) -> std::io::Result<(u32, Vec<u8>)> {
        let mut header = [0u8; 8];
        self.stream.read_exact(&mut header)?;
        let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if len > 256 * 1024 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Discord IPC frame terlalu besar",
            ));
        }
        let mut body = vec![0u8; len];
        if len > 0 {
            self.stream.read_exact(&mut body)?;
        }
        Ok((opcode, body))
    }

    fn close_gracefully(&mut self, nonce: u64) {
        let _ = self.send_frame(OP_FRAME, &build_clear_activity_json(nonce));
        let _ = self.send_frame(OP_CLOSE, b"{}");
    }
}

fn set_status(
    state: &Arc<(Mutex<SharedDesired>, Condvar)>,
    next: DiscordRpcStatus,
    on_change: &impl Fn(DiscordRpcStatus),
) {
    let (lock, _) = &**state;
    let changed = if let Ok(mut g) = lock.lock() {
        if g.status != next {
            g.status = next.clone();
            true
        } else {
            false
        }
    } else {
        false
    };
    if changed {
        on_change(next);
    }
}

fn rpc_worker_loop(
    state: Arc<(Mutex<SharedDesired>, Condvar)>,
    on_status_change: impl Fn(DiscordRpcStatus),
) {
    let mut conn: Option<IpcConn> = None;
    let mut last_sent_gen: u64 = u64::MAX;
    let mut nonce: u64 = 1;

    loop {
        let (desired, cur_gen, shutdown) = {
            let (lock, cvar) = &*state;
            let Ok(mut guard) = lock.lock() else {
                break;
            };
            let wait_dur = if conn.is_some() {
                Duration::from_secs(20)
            } else {
                Duration::from_secs(6)
            };
            if !guard.shutdown && guard.generation == last_sent_gen {
                let res = cvar.wait_timeout(guard, wait_dur);
                guard = match res {
                    Ok((g, _)) => g,
                    Err(_) => break,
                };
            }
            (guard.desired.clone(), guard.generation, guard.shutdown)
        };

        if shutdown {
            if let Some(mut c) = conn.take() {
                nonce = nonce.wrapping_add(1);
                c.close_gracefully(nonce);
            }
            break;
        }

        let Some(payload) = desired else {
            last_sent_gen = cur_gen;
            continue;
        };

        if !payload.enabled {
            if let Some(mut c) = conn.take() {
                nonce = nonce.wrapping_add(1);
                c.close_gracefully(nonce);
            }
            set_status(&state, DiscordRpcStatus::Disabled, &on_status_change);
            last_sent_gen = cur_gen;
            continue;
        }

        let app_id = payload.app_id.trim();
        if app_id.is_empty() || !app_id.chars().all(|c| c.is_ascii_digit()) {
            if let Some(mut c) = conn.take() {
                nonce = nonce.wrapping_add(1);
                c.close_gracefully(nonce);
            }
            set_status(&state, DiscordRpcStatus::MissingAppId, &on_status_change);
            last_sent_gen = cur_gen;
            continue;
        }

        // Reconnect if App ID changed or connection was lost
        if conn.as_ref().is_some_and(|c| c.app_id != app_id)
            && let Some(mut old) = conn.take()
        {
            nonce = nonce.wrapping_add(1);
            old.close_gracefully(nonce);
        }

        if conn.is_none() {
            match IpcConn::connect(app_id) {
                Ok(c) => {
                    conn = Some(c);
                    set_status(&state, DiscordRpcStatus::Connected, &on_status_change);
                }
                Err(_) => {
                    set_status(
                        &state,
                        DiscordRpcStatus::WaitingForDiscord,
                        &on_status_change,
                    );
                    last_sent_gen = cur_gen;
                    continue;
                }
            }
        }

        if let Some(ref mut active) = conn {
            nonce = nonce.wrapping_add(1);
            let frame_body = build_set_activity_json(&payload, nonce);
            let ok = active.send_frame(OP_FRAME, &frame_body).is_ok()
                && active.read_frame().is_ok();
            if ok {
                set_status(&state, DiscordRpcStatus::Connected, &on_status_change);
                last_sent_gen = cur_gen;
            } else {
                // Pipe disconnected (user closed Discord) — drop & retry on next wake
                conn = None;
                set_status(
                    &state,
                    DiscordRpcStatus::WaitingForDiscord,
                    &on_status_change,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{encode_ipc_frame, parse_horizon_status_json, parse_mc_presence_log};

    #[test]
    fn formats_live_presence_and_parses_horizon_status() {
        let json = r#"{"screen":"playing","dimension":"minecraft:the_nether","server":{"address":"basic-4.mineidhost.com:19195"},"player":{"x":0}}"#;
        let parsed = parse_horizon_status_json(
            json,
            "mc.pumpkinproject.my.id",
            Some("basic-4.mineidhost.com:19195"),
        )
        .expect("horizon status");
        assert_eq!(parsed.clean_server().as_deref(), Some("mc.pumpkinproject.my.id"));
        assert_eq!(parsed.format_state(), "Berada di Nether");

        let other = parse_horizon_status_json(
            r#"{"screen":"playing","dimension":"minecraft:the_end","server":{"address":"play.hypixel.net:25565"},"player":{"x":1}}"#,
            "mc.pumpkinproject.my.id",
            Some("basic-4.mineidhost.com:19195"),
        )
        .expect("other server");
        assert_eq!(other.clean_server().as_deref(), Some("play.hypixel.net"));
        assert_eq!(other.format_state(), "Berada di The End");

        let menu = parse_horizon_status_json(
            r#"{"screen":"title","dimension":"minecraft:overworld","server":null}"#,
            "mc.pumpkinproject.my.id",
            None,
        )
        .expect("title screen");
        assert_eq!(menu.clean_server(), None);
        assert_eq!(menu.format_state(), "Di Main Menu");
    }

    #[test]
    fn encodes_discord_ipc_little_endian_header() {
        let frame = encode_ipc_frame(1, b"{}");
        assert_eq!(&frame[0..4], &[1, 0, 0, 0]);
        assert_eq!(&frame[4..8], &[2, 0, 0, 0]);
        assert_eq!(&frame[8..], b"{}");
    }

    #[test]
    fn parses_live_minecraft_console_presence_events() {
        assert_eq!(
            parse_mc_presence_log(
                "[12:00:00] [Render thread/INFO]: Connecting to mc.pumpkinproject.my.id, 25565",
                "26.3"
            )
            .as_deref(),
            Some("Berada di Overworld")
        );
        assert_eq!(
            parse_mc_presence_log(
                "[02:43:35] [Render thread/INFO]: [CHAT]  !  ✔ ᴍᴀsᴜᴋ ᴋᴇ ʀᴜɪɴᴇᴅ ᴄᴀᴛᴀᴄᴏᴍʙ.",
                "26.4.1"
            )
            .as_deref(),
            Some("Berada di Ruined Catacomb")
        );
        assert_eq!(
            parse_mc_presence_log(
                "[04:30:00] [Render thread/INFO]: [CHAT]  !  ✦ ᴍᴇᴍᴀsᴜᴋɪ ɴᴇᴛʜᴇʀ.",
                "26.4.1"
            )
            .as_deref(),
            Some("Berada di Nether")
        );
        assert_eq!(
            parse_mc_presence_log(
                "[04:31:00] [Render thread/INFO]: [CHAT]  !  ✦ ᴍᴇᴍᴀsᴜᴋɪ ᴛʜᴇ ᴇɴᴅ.",
                "26.4.1"
            )
            .as_deref(),
            Some("Berada di The End")
        );
        assert_eq!(
            parse_mc_presence_log(
                "[12:01:00] [Server thread/INFO]: Saving chunks for level 'ServerLevel[Survival World]'/minecraft:overworld",
                "26.3"
            )
            .as_deref(),
            Some("Singleplayer • Survival World")
        );
        assert_eq!(
            parse_mc_presence_log(
                "[12:02:00] [Server thread/INFO]: Stopping singleplayer server",
                "26.3"
            )
            .as_deref(),
            Some("Di Main Menu")
        );
    }
}
