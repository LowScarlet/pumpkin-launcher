export type Edition = "Java" | "Rust";
export type RustClientSource = "Horizon" | "GitHubRelease" | "LocalBinary";
export type AuthMode = "Offline" | "Microsoft";
export type LoaderMode = "Vanilla" | "Fabric";
export type JavaDistChoice = "Temurin" | "Zulu" | "GraalVM" | "Liberica";
export type SkinVariant = "classic" | "slim";
export type CapeStyle = "auto" | "none" | "pumpkin" | "emerald" | "obsidian";

export interface AccountProfile {
  id: string;
  kind: AuthMode;
  username: string;
  uuid: string | null;
  skin_variant: SkinVariant;
  accent_color: string;
  cape: CapeStyle;
}

export interface PendingModDependency {
  project_id: string;
  slug: string;
  name: string;
  description?: string;
  icon_url?: string | null;
  category?: string | null;
  version_id?: string | null;
  version_number?: string | null;
  filename?: string | null;
  download_url?: string | null;
  status: "manual" | "skipped";
}

export interface ModToggleItem {
  slug: string;
  name: string;
  description: string;
  category: string;
  enabled: boolean;
  icon_url?: string | null;
  version_id?: string | null;
  version_number?: string | null;
  filename?: string | null;
  previous_version_id?: string | null;
  previous_version_number?: string | null;
  previous_filename?: string | null;
  pending_dependencies?: PendingModDependency[];
  waiting_for_mc_version?: string | null;
}

export interface InstanceProfile {
  id: string;
  name: string;
  edition: Edition;
  is_default: boolean;
  minecraft_version: string;
  loader_mode: LoaderMode;
  fabric_loader_version: string;
  server_address: string;
  auto_join_server: boolean;
  auto_register_server: boolean;
  ram_mb: number;
  java_distribution: JavaDistChoice;
  default_mods: ModToggleItem[];
  extra_modrinth_mods: ModToggleItem[];
  rust_source: RustClientSource;
  rust_github_repo: string;
  rust_release_tag: string;
  rust_executable_path: string;
  rust_launch_args: string;
  use_official_backgrounds: boolean;
  hero_backgrounds: string[];
  hero_bg_interval_secs: number;
  last_played_ms: number | null;
  pinned: boolean;
}

export interface CreateInstanceRequest {
  name: string;
  edition?: Edition;
  minecraft_version: string;
  loader_mode?: LoaderMode;
  fabric_loader_version?: string;
  server_address?: string;
  auto_join_server?: boolean;
  auto_register_server?: boolean;
  ram_mb?: number;
  java_distribution?: JavaDistChoice;
  enable_default_mods?: boolean;
  rust_source?: RustClientSource;
  rust_github_repo?: string;
  rust_release_tag?: string;
  rust_executable_path?: string;
  rust_launch_args?: string;
}

export interface GameOptionsDefaults {
  fov: number;
  gui_scale: number;
  render_distance: number;
  max_fps: number;
  gamma: number;
  auto_jump: boolean;
  skip_tutorial: boolean;
}

export interface LauncherConfig {
  auth_mode: AuthMode;
  offline_username: string;
  microsoft_client_id: string;
  microsoft_cached_username: string | null;
  microsoft_cached_uuid: string | null;
  selected_account_id: string;
  accounts: AccountProfile[];
  minimize_on_launch: boolean;
  minimize_to_tray: boolean;
  close_on_launch: boolean;
  sound_effects: boolean;
  ui_scale: number;
  default_game_options: GameOptionsDefaults;
  discord_rpc: boolean;
  discord_app_id: string;
  selected_instance_id: string;
  selected_rust_instance_id: string;
  last_seen_patch_note_id: string;
  instances: InstanceProfile[];
}

export interface DeviceCodePrompt {
  user_code: string;
  verification_uri: string;
}

export interface MsAccountSummary {
  username: string;
  uuid: string;
}

export interface OnlinePlayerInfo {
  name: string;
  uuid?: string | null;
}

export type ServerReachability =
  | { kind: "unknown" }
  | { kind: "checking" }
  | {
      kind: "online";
      latency_ms: number;
      motd?: string | null;
      players_online?: number | null;
      players_max?: number | null;
      players_sample?: OnlinePlayerInfo[];
      favicon?: string | null;
      server_version?: string | null;
    }
  | { kind: "offline"; error: string };

export type DiscordRpcStatus =
  | "disabled"
  | "missing_app_id"
  | "waiting_for_discord"
  | "connected";

export interface RuntimeSnapshot {
  is_online: boolean;
  discord_rpc_status: DiscordRpcStatus;
  busy: boolean;
  phase: string;
  progress: number | null;
  downloaded_bytes: number;
  total_bytes: number;
  running_pid: number | null;
  running_instance_id: string | null;
  running_edition: Edition | null;
  device_code: DeviceCodePrompt | null;
  ms_account: MsAccountSummary | null;
  authenticated_account_ids: string[];
  server_status: ServerReachability;
  last_error: string | null;
  logs: string[];
}

export interface AppPaths {
  portable: boolean;
  root_dir: string;
  instances_dir: string;
  game_dir: string;
  mods_dir: string;
  java_dir: string;
  config_path: string;
}

export interface FabricLoaderOption {
  version: string;
  stable: boolean;
}

export interface ModrinthSearchItem {
  project_id: string;
  slug: string;
  title: string;
  description: string;
  icon_url: string | null;
  downloads: number;
  author: string;
  category?: string | null;
}

export interface ModrinthSearchPage {
  hits: ModrinthSearchItem[];
  total_hits: number;
}

export interface ModCompatInfo {
  slug: string;
  compatible: boolean;
  version_id: string | null;
  version_number: string | null;
  filename: string | null;
  icon_url: string | null;
}

export interface ModrinthVersionItem {
  id: string;
  name: string;
  version_number: string;
  version_type: string;
  game_versions: string[];
  loaders: string[];
  date_published: string;
  downloads: number;
  filename: string | null;
  file_size: number;
}

export interface InstalledModFile {
  filename: string;
  enabled: boolean;
  size_bytes: number;
  icon_data_url?: string | null;
  mod_id?: string | null;
  version?: string | null;
}

export interface ModUpdateInfo {
  slug: string;
  installed_filename: string | null;
  current_version_id: string | null;
  current_version_number: string | null;
  latest_version_id: string;
  latest_version_number: string;
  latest_filename: string;
  latest_download_url: string;
  has_update: boolean;
}

export interface ResolvedModDependency {
  project_id: string;
  slug: string;
  title: string;
  description: string;
  icon_url: string | null;
  downloads: number;
  category?: string | null;
  version_id?: string | null;
  version_number?: string | null;
  filename?: string | null;
  download_url?: string | null;
}

export interface InstalledPackFile {
  filename: string;
  enabled: boolean;
  size_bytes: number;
  is_dir: boolean;
  icon_data_url?: string | null;
  description?: string | null;
}

export interface ExportPresetResult {
  path: string;
  filename: string;
  mods_count: number;
  files_count: number;
  size_bytes: number;
}

export interface ImportPresetResult {
  config: LauncherConfig;
  instance_id: string;
  instance_name: string;
  imported_mods: number;
  extracted_overrides: number;
}

export interface RustReleaseOption {
  tag_name: string;
  name: string;
  asset_name: string;
  download_url: string;
  size_bytes: number;
  published_at: string;
  is_zip: boolean;
  prerelease: boolean;
}

export interface RustBinaryStatus {
  installed: boolean;
  executable_path: string | null;
  filename: string | null;
  bin_dir: string;
}

export interface ScreenshotEntry {
  instance_id: string;
  filename: string;
  path: string;
  size_bytes: number;
  modified_ms: number;
}

export interface ScreenshotGroup {
  instance_id: string;
  instance_name: string;
  edition: Edition;
  minecraft_version: string;
  is_default: boolean;
  screenshots_dir: string;
  items: ScreenshotEntry[];
}

export interface DiscordWidgetChannel {
  id: string;
  name: string;
  position: number;
}

export interface DiscordWidgetMember {
  id: string;
  username: string;
  status: string;
  avatar_url: string | null;
  is_bot: boolean;
  voice_channel_name: string | null;
  game_name: string | null;
}

export interface DiscordWidgetData {
  id: string;
  name: string;
  instant_invite: string;
  presence_count: number;
  channels: DiscordWidgetChannel[];
  members: DiscordWidgetMember[];
}

export interface MinecraftTextures {
  username: string;
  skin_data_url: string | null;
  cape_data_url: string | null;
  is_slim: boolean;
}

export interface OfficialBackgroundItem {
  id: string;
  title: string;
  filename: string;
  url: string;
}

export interface McPanoramaItem {
  index: number;
  label: string;
  filename: string;
}

export type PatchCategory = "LAUNCHER" | "SERVER" | "EVENT" | "HOTFIX";

export interface LauncherReleaseInfo {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  download_url: string;
  download_sha256: string;
  release_notes: string;
  mandatory: boolean;
  donation_enabled: boolean;
  donation_title: string;
  donation_subtitle: string;
  donation_button_text: string;
  donation_url: string;
  updated_at: string;
}

export interface PatchNoteEntry {
  id: string;
  title: string;
  version: string;
  category: string;
  summary: string;
  content: string;
  banner_filename: string | null;
  banner_url: string | null;
  pinned: boolean;
  author_name: string;
  published_at: string;
  updated_at: string;
}

export interface PatchNotesFeed {
  release: LauncherReleaseInfo;
  notes: PatchNoteEntry[];
  from_cache: boolean;
  synced_at_ms: number;
}

export interface VoteSiteInfo {
  name: string;
  href: string;
  icon: string;
}

export interface PumpkinServerHub {
  server_ip: string;
  store_url: string;
  vote_sites: VoteSiteInfo[];
  from_cache: boolean;
}

export interface HorizonModVersion {
  version: string;
  published: string;
  game: string;
  changelog: string;
  filename: string;
  url: string;
  size_bytes: number;
  sha256: string;
}

export interface HorizonModItem {
  id: string;
  kind: string;
  name: string;
  summary: string;
  authors: string[];
  icon_url: string | null;
  categories: string[];
  tags: string[];
  downloads: number;
  source_url: string | null;
  instant_installable: boolean;
  versions: HorizonModVersion[];
}

export interface HorizonInstalledSummary {
  files: InstalledModFile[];
  native_voice_bundled: boolean;
  native_mod_ids: string[];
}
