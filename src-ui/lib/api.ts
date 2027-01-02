import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AccountProfile,
  AppPaths,
  CapeStyle,
  CreateInstanceRequest,
  DiscordWidgetData,
  Edition,
  ExportPresetResult,
  FabricLoaderOption,
  HorizonInstalledSummary,
  HorizonModItem,
  HorizonModVersion,
  ImportPresetResult,
  InstalledModFile,
  InstalledPackFile,
  InstanceProfile,
  LauncherConfig,
  McPanoramaItem,
  MinecraftTextures,
  ModCompatInfo,
  ModUpdateInfo,
  ModrinthSearchPage,
  ModrinthVersionItem,
  ResolvedModDependency,
  OfficialBackgroundItem,
  PatchNotesFeed,
  PumpkinServerHub,
  RuntimeSnapshot,
  RustBinaryStatus,
  RustReleaseOption,
  ScreenshotGroup,
  SkinVariant,
} from "../types";

export const DEFAULT_SERVER_PROD =
  import.meta.env.VITE_PUMPKIN_SERVER_IP?.trim() || "mc.pumpkinproject.my.id";
export const DEFAULT_WEB_URL = (
  import.meta.env.VITE_PUMPKIN_WEB_URL?.trim() || "https://pumpkinproject.my.id"
).replace(/\/+$/, "");
export const DEFAULT_SERVER_LOCAL = "localhost:25565";
export const DEFAULT_MC_VERSION = "26.4.1";
export const DEFAULT_RUST_MC_VERSION = "26.4.1";
export const DEFAULT_HORIZON_REPO = "horizon-rust/horizon";
export const DEFAULT_HORIZON_TAG = "nightly";
export const DEFAULT_HORIZON_VOICE_REPO = "LowScarlet/pumpkin-launcher";
export const DEFAULT_HORIZON_VOICE_TAG = "horizon-nightly";
export const DEFAULT_POMME_REPO = "PommeMC/Client";
export const HORIZON_DOWNLOAD_URL = "https://github.com/horizon-rust/horizon/releases";
export const HORIZON_GITHUB_URL = "https://github.com/horizon-rust/horizon";
export const POMME_GITHUB_URL = "https://github.com/PommeMC/Client";

export const api = {
  getConfig: () => invoke<LauncherConfig>("get_config"),
  saveConfig: (config: LauncherConfig) => invoke<LauncherConfig>("save_config", { config }),
  setUiScale: (scale: number) => invoke<LauncherConfig>("set_ui_scale", { scale }),
  applyDefaultGameOptions: (instanceId: string) =>
    invoke<void>("apply_default_game_options_to_instance", { instanceId }),
  resetConfig: () => invoke<LauncherConfig>("reset_config"),
  setDiscordScreen: (screen: string) => invoke<void>("set_discord_screen", { screen }),
  addOfflineAccount: (params: {
    username: string;
    skinVariant?: SkinVariant;
    accentColor?: string;
    cape?: CapeStyle;
  }) =>
    invoke<LauncherConfig>("add_offline_account", {
      username: params.username,
      skinVariant: params.skinVariant ?? null,
      accentColor: params.accentColor ?? null,
      cape: params.cape ?? null,
    }),
  selectAccount: (accountId: string) =>
    invoke<LauncherConfig>("select_account", { accountId }),
  updateAccount: (params: {
    accountId: string;
    username?: string;
    skinVariant?: SkinVariant;
    accentColor?: string;
    cape?: CapeStyle;
  }) =>
    invoke<LauncherConfig>("update_account", {
      accountId: params.accountId,
      username: params.username ?? null,
      skinVariant: params.skinVariant ?? null,
      accentColor: params.accentColor ?? null,
      cape: params.cape ?? null,
    }),
  deleteAccount: (accountId: string) =>
    invoke<LauncherConfig>("delete_account", { accountId }),
  createInstance: (req: CreateInstanceRequest) =>
    invoke<LauncherConfig>("create_instance", { req }),
  duplicateInstance: (sourceId: string, newName: string) =>
    invoke<LauncherConfig>("duplicate_instance", { sourceId, newName }),
  deleteInstance: (instanceId: string, deleteFiles: boolean) =>
    invoke<LauncherConfig>("delete_instance", { instanceId, deleteFiles }),
  getSnapshot: () => invoke<RuntimeSnapshot>("get_snapshot"),
  getPaths: (instanceId?: string) =>
    invoke<AppPaths>("get_paths", { instanceId: instanceId ?? null }),
  pingServer: (address: string) => invoke<void>("ping_server", { address }),
  fetchServerIcon: (address: string) => invoke<string | null>("fetch_server_icon", { address }),
  checkConnectivity: () => invoke<boolean>("check_connectivity"),
  getInstalledInstances: () => invoke<string[]>("get_installed_instances"),
  loginMicrosoft: (accountId?: string) =>
    invoke<void>("login_microsoft", { accountId: accountId ?? null }),
  logoutMicrosoft: (accountId?: string) =>
    invoke<LauncherConfig>("logout_microsoft", { accountId: accountId ?? null }),
  launchGame: (instanceId?: string) =>
    invoke<void>("launch_game", { instanceId: instanceId ?? null }),
  stopGame: (pid: number, instanceId?: string) =>
    invoke<void>("stop_game", { pid, instanceId: instanceId ?? null }),
  clearLogs: () => invoke<void>("clear_logs"),
  fetchMinecraftVersions: () => invoke<string[]>("fetch_minecraft_versions"),
  fetchFabricLoaderVersions: (mcVersion: string) =>
    invoke<FabricLoaderOption[]>("fetch_fabric_loader_versions", { mcVersion }),
  searchModrinth: (
    query: string,
    mcVersion: string,
    category?: string,
    offset?: number
  ) =>
    invoke<ModrinthSearchPage>("search_modrinth", {
      query,
      mcVersion,
      category: category ?? null,
      offset: offset ?? 0,
    }),
  fetchModCategories: (slugs: string[]) =>
    invoke<Record<string, string>>("fetch_mod_categories", { slugs }),
  resolveModDependencies: (slug: string, mcVersion: string) =>
    invoke<ResolvedModDependency[]>("resolve_mod_dependencies", { slug, mcVersion }),
  checkModsCompat: (slugs: string[], mcVersion: string) =>
    invoke<ModCompatInfo[]>("check_mods_compat", { slugs, mcVersion }),
  checkModUpdates: (instanceId: string) =>
    invoke<ModUpdateInfo[]>("check_mod_updates", { instanceId }),
  updateInstanceMods: (instanceId: string, slugs: string[]) =>
    invoke<LauncherConfig>("update_instance_mods", { instanceId, slugs }),
  rollbackInstanceMods: (instanceId: string, slugs: string[]) =>
    invoke<LauncherConfig>("rollback_instance_mods", { instanceId, slugs }),
  getDownloadsDir: () => invoke<string>("get_downloads_dir"),
  openDownloadsFolder: () => invoke<void>("open_downloads_folder"),
  importModFromDownloads: (
    instanceId: string,
    slug: string,
    expectedFilename?: string | null,
    enable = true
  ) =>
    invoke<string | null>("import_mod_from_downloads", {
      instanceId,
      slug,
      expectedFilename: expectedFilename ?? null,
      enable,
    }),
  fetchModrinthVersions: (slug: string, mcVersion: string, filterMcVersion = true) =>
    invoke<ModrinthVersionItem[]>("fetch_modrinth_versions", {
      slug,
      mcVersion,
      filterMcVersion,
    }),
  cleanupModFiles: (
    instanceId: string,
    staleFilenames: string[],
    keepFilename?: string | null
  ) =>
    invoke<InstalledModFile[]>("cleanup_mod_files", {
      instanceId,
      staleFilenames,
      keepFilename: keepFilename ?? null,
    }),
  listInstalledMods: (instanceId: string) =>
    invoke<InstalledModFile[]>("list_installed_mods", { instanceId }),
  toggleInstalledMod: (instanceId: string, filename: string, enable: boolean) =>
    invoke<InstalledModFile[]>("toggle_installed_mod", { instanceId, filename, enable }),
  deleteInstalledMod: (instanceId: string, filename: string) =>
    invoke<InstalledModFile[]>("delete_installed_mod", { instanceId, filename }),
  searchModrinthPacks: (
    query: string,
    mcVersion: string,
    projectType: "resourcepack" | "shader",
    category?: string,
    offset?: number,
    filterMcVersion = true
  ) =>
    invoke<ModrinthSearchPage>("search_modrinth_packs", {
      query,
      mcVersion,
      projectType,
      category: category ?? null,
      offset: offset ?? 0,
      filterMcVersion,
    }),
  installModrinthPack: (
    instanceId: string,
    slug: string,
    mcVersion: string,
    projectType: "resourcepack" | "shader"
  ) =>
    invoke<InstalledPackFile[]>("install_modrinth_pack", {
      instanceId,
      slug,
      mcVersion,
      projectType,
    }),
  listInstalledPacks: (instanceId: string, kind: "resourcepacks" | "shaderpacks") =>
    invoke<InstalledPackFile[]>("list_installed_packs", { instanceId, kind }),
  toggleInstalledPack: (
    instanceId: string,
    kind: "resourcepacks" | "shaderpacks",
    filename: string,
    enable: boolean
  ) => invoke<InstalledPackFile[]>("toggle_installed_pack", { instanceId, kind, filename, enable }),
  deleteInstalledPack: (
    instanceId: string,
    kind: "resourcepacks" | "shaderpacks",
    filename: string
  ) => invoke<InstalledPackFile[]>("delete_installed_pack", { instanceId, kind, filename }),
  exportInstancePreset: (instanceId: string, includeConfigs = true) =>
    invoke<ExportPresetResult>("export_instance_preset", { instanceId, includeConfigs }),
  importInstancePreset: (filename: string, base64Data: string) =>
    invoke<ImportPresetResult>("import_instance_preset", { filename, base64Data }),
  fetchHorizonModCatalog: (params?: {
    query?: string;
    kindFilter?: string;
    limit?: number;
    forceRefresh?: boolean;
  }) =>
    invoke<HorizonModItem[]>("fetch_horizon_mod_catalog", {
      query: params?.query ?? "",
      kindFilter: params?.kindFilter ?? "instant",
      limit: params?.limit ?? 150,
      forceRefresh: params?.forceRefresh ?? false,
    }),
  installHorizonMod: (instanceId: string, modId: string, version?: string | null) =>
    invoke<HorizonModVersion>("install_horizon_mod", {
      instanceId,
      modId,
      version: version ?? null,
    }),
  listInstalledHorizonMods: (instanceId: string) =>
    invoke<HorizonInstalledSummary>("list_installed_horizon_mods", { instanceId }),
  toggleInstalledHorizonMod: (instanceId: string, filename: string, enable: boolean) =>
    invoke<InstalledModFile[]>("toggle_installed_horizon_mod", { instanceId, filename, enable }),
  deleteInstalledHorizonMod: (instanceId: string, filename: string) =>
    invoke<InstalledModFile[]>("delete_installed_horizon_mod", { instanceId, filename }),
  fetchRustReleases: (repo: string) =>
    invoke<RustReleaseOption[]>("fetch_rust_releases", { repo }),
  inspectRustBinary: (instanceId: string) =>
    invoke<RustBinaryStatus>("inspect_rust_binary", { instanceId }),
  downloadRustRelease: (instanceId: string, repo?: string, tag?: string) =>
    invoke<RustBinaryStatus>("download_rust_release", {
      instanceId,
      repo: repo ?? null,
      tag: tag ?? null,
    }),
  listScreenshots: (edition?: Edition) =>
    invoke<ScreenshotGroup[]>("list_screenshots", { edition: edition ?? null }),
  readScreenshotDataUrl: (instanceId: string, filename: string) =>
    invoke<string>("read_screenshot_data_url", { instanceId, filename }),
  deleteScreenshot: (instanceId: string, filename: string) =>
    invoke<void>("delete_screenshot", { instanceId, filename }),
  openScreenshotFile: (instanceId: string, filename: string) =>
    invoke<void>("open_screenshot_file", { instanceId, filename }),
  uploadInstanceBackground: (instanceId: string, filename: string, base64Data: string) =>
    invoke<string>("upload_instance_background", { instanceId, filename, base64Data }),
  readInstanceBackgroundDataUrl: (instanceId: string, filename: string) =>
    invoke<string>("read_instance_background_data_url", { instanceId, filename }),
  deleteInstanceBackground: (instanceId: string, filename: string) =>
    invoke<void>("delete_instance_background", { instanceId, filename }),
  fetchOfficialBackgrounds: () =>
    invoke<OfficialBackgroundItem[]>("fetch_official_backgrounds"),
  readOfficialBackgroundDataUrl: (filename: string) =>
    invoke<string>("read_official_background_data_url", { filename }),
  fetchMcVersionPanoramas: (instanceId: string, mcVersion: string) =>
    invoke<McPanoramaItem[]>("fetch_mc_version_panoramas", { instanceId, mcVersion }),
  readMcPanoramaDataUrl: (mcVersion: string, filename: string) =>
    invoke<string>("read_mc_panorama_data_url", { mcVersion, filename }),
  fetchPatchNotes: () => invoke<PatchNotesFeed>("fetch_patch_notes"),
  readPatchBannerDataUrl: (filename: string) =>
    invoke<string>("read_patch_banner_data_url", { filename }),
  fetchServerHub: () => invoke<PumpkinServerHub>("fetch_server_hub"),
  installLauncherUpdate: (downloadUrl: string, expectedSha256?: string) =>
    invoke<void>("install_launcher_update", {
      downloadUrl,
      expectedSha256: expectedSha256?.trim() ? expectedSha256.trim() : null,
    }),
  fetchDiscordWidget: () => invoke<DiscordWidgetData>("fetch_discord_widget"),
  fetchMinecraftTextures: (username: string, forceRefresh?: boolean) =>
    invoke<MinecraftTextures>("fetch_minecraft_textures", {
      username,
      forceRefresh: forceRefresh ?? false,
    }),
  openFolder: (
    kind:
      | "root"
      | "presets"
      | "instances"
      | "instance"
      | "mods"
      | "resourcepacks"
      | "shaderpacks"
      | "crash-reports"
      | "horizon-mods"
      | "bin"
      | "screenshots"
      | "backgrounds"
      | "logs"
      | "java",
    instanceId?: string
  ) => invoke<void>("open_folder", { kind, instanceId: instanceId ?? null }),
  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),
  openAtlasLogin: () => invoke<void>("open_atlas_login"),
  onAtlasLoginUpdated: (cb: () => void): Promise<UnlistenFn> =>
    listen<void>("launcher://atlas-login-updated", () => cb()),
  onSnapshot: (cb: (snap: RuntimeSnapshot) => void): Promise<UnlistenFn> =>
    listen<RuntimeSnapshot>("launcher://snapshot", (ev) => cb(ev.payload)),
  onConfig: (cb: (cfg: LauncherConfig) => void): Promise<UnlistenFn> =>
    listen<LauncherConfig>("launcher://config", (ev) => cb(ev.payload)),
};

export function getActiveAccount(config: LauncherConfig): AccountProfile {
  return (
    config.accounts.find((a) => a.id === config.selected_account_id) ??
    config.accounts[0] ?? {
      id: "offline-player",
      kind: config.auth_mode,
      username: config.offline_username || "Player",
      uuid: null,
      skin_variant: "classic",
      accent_color: "#f97316",
      cape: "auto",
    }
  );
}

export function getInstancesFor(config: LauncherConfig, edition: Edition): InstanceProfile[] {
  return config.instances.filter((i) => i.edition === edition);
}

export function getActiveInstanceFor(config: LauncherConfig, edition: Edition): InstanceProfile {
  const list = getInstancesFor(config, edition);
  const selectedId =
    edition === "Rust" ? config.selected_rust_instance_id : config.selected_instance_id;
  return list.find((i) => i.id === selectedId) ?? list[0] ?? config.instances[0];
}

export function getActiveInstance(config: LauncherConfig): InstanceProfile {
  return getActiveInstanceFor(config, "Java");
}

export function normalizeServerAddr(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  return trimmed.includes(":") ? trimmed : `${trimmed}:25565`;
}

export function formatServerShort(raw: string): string {
  const norm = normalizeServerAddr(raw);
  if (!norm) return "No Server";
  return norm.endsWith(":25565") ? norm.slice(0, -6) : norm;
}

function extractServerHost(raw: string | null | undefined): string {
  const trimmed = (raw ?? "").trim().toLowerCase();
  if (!trimmed) return "";
  if (trimmed.startsWith("[")) {
    const end = trimmed.indexOf("]");
    return end > 1 ? trimmed.slice(1, end) : trimmed;
  }
  const colonIdx = trimmed.lastIndexOf(":");
  return colonIdx > 0 ? trimmed.slice(0, colonIdx) : trimmed;
}

/**
 * Returns true when an instance's server address points to an official PumpkinCraft server
 * (matches `/admin` SiteConfig.serverIp, DEFAULT_SERVER_PROD, or official Pumpkin domains).
 */
export function isPumpkinCraftServerAddress(
  serverAddress: string,
  officialServerIp?: string | null
): boolean {
  const host = extractServerHost(serverAddress);
  if (!host) return false;

  const knownHosts = new Set<string>([
    "mc.pumpkinproject.my.id",
    "play.pumpkincraft.net",
    "pumpkincraft.net",
    "pumpkinproject.my.id",
  ]);
  const prodHost = extractServerHost(DEFAULT_SERVER_PROD);
  if (prodHost) knownHosts.add(prodHost);
  const officialHost = extractServerHost(officialServerIp);
  if (officialHost) knownHosts.add(officialHost);

  if (knownHosts.has(host)) return true;
  if (host.endsWith(".pumpkincraft.net") || host.endsWith(".pumpkinproject.my.id")) {
    return true;
  }
  return false;
}

export function validateOfflineUsername(name: string): string | null {
  const trimmed = name.trim();
  if (trimmed.length < 3 || trimmed.length > 16) {
    return "Username harus 3–16 karakter.";
  }
  if (!/^[A-Za-z0-9_]+$/.test(trimmed)) {
    return "Hanya huruf, angka, dan underscore (_).";
  }
  return null;
}
