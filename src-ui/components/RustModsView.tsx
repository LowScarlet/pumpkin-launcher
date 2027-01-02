import {
  ArrowLeft,
  Check,
  CheckCircle2,
  Download,
  ExternalLink,
  FolderOpen,
  Layers,
  Loader2,
  Mic,
  Package,
  Play,
  RefreshCw,
  Search,
  Tag,
  Trash2,
  WifiOff,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import {
  DEFAULT_HORIZON_VOICE_REPO,
  DEFAULT_HORIZON_VOICE_TAG,
  api,
  getInstancesFor,
} from "../lib/api";
import type {
  HorizonInstalledSummary,
  HorizonModItem,
  InstalledModFile,
  InstanceProfile,
  LauncherConfig,
} from "../types";

interface RustModsViewProps {
  config: LauncherConfig;
  instance: InstanceProfile;
  isOnline: boolean;
  onSelectInstance: (id: string) => void;
  onBack: () => void;
  onLaunchInstance?: (id: string) => void;
  onOpenExternal: (url: string) => void;
}

type RustModsSubTab = "recommended" | "browse" | "installed";
type RegistryFilter = "instant" | "all";

interface CuratedHorizonMod {
  id: string;
  fallbackName: string;
  fallbackCategory: string;
  fallbackSummary: string;
}

const CURATED_HORIZON_MODS: CuratedHorizonMod[] = [
  {
    id: "zoom",
    fallbackName: "Zoom",
    fallbackCategory: "Utility",
    fallbackSummary: "Tahan tombol Z untuk zoom kamera + scroll roda mouse hingga 10x.",
  },
  {
    id: "fps_overlay",
    fallbackName: "FPS Counter",
    fallbackCategory: "Performance",
    fallbackSummary: "Tampilkan FPS counter ringan di sudut layar tanpa mengganggu HUD.",
  },
  {
    id: "appleskin_plus",
    fallbackName: "AppleSkin +",
    fallbackCategory: "Utility",
    fallbackSummary: "Menampilkan saturasi makanan di bar lapar & tooltip nilai makanan.",
  },
  {
    id: "jade_horizon",
    fallbackName: "Jade for Horizon",
    fallbackCategory: "Utility",
    fallbackSummary: "Info HUD blok & entitas yang sedang diarahkan oleh crosshair.",
  },
  {
    id: "keystrokes",
    fallbackName: "Keystrokes",
    fallbackCategory: "HUD",
    fallbackSummary: "Overlay tombol gerak (WASD/LMB/RMB/CPS) bersih di layar.",
  },
  {
    id: "additional_lights",
    fallbackName: "Additional Lights",
    fallbackCategory: "Visuals",
    fallbackSummary: "Tambahan dekorasi lampu & pencahayaan untuk bangunan pulau.",
  },
];

let catalogSessionCache: HorizonModItem[] | null = null;

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 KB";
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

function formatDownloads(count: number): string {
  if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1)}M`;
  if (count >= 1_000) return `${(count / 1_000).toFixed(1)}K`;
  return `${count}`;
}

function findInstalledFileForMod(
  files: InstalledModFile[],
  modId: string
): InstalledModFile | null {
  const lowerId = modId.toLowerCase();
  return (
    files.find((f) => {
      const lower = f.filename.toLowerCase();
      const base = lower.endsWith(".disabled") ? lower.slice(0, -".disabled".length) : lower;
      return base === `${lowerId}.hmod` || base.startsWith(`${lowerId}-`);
    }) ?? null
  );
}

function extractVersionFromFilename(modId: string, filename: string): string | null {
  const base = filename.endsWith(".disabled")
    ? filename.slice(0, -".disabled".length)
    : filename;
  const noExt = base.endsWith(".hmod") ? base.slice(0, -".hmod".length) : base;
  const prefix = `${modId.toLowerCase()}-`;
  if (noExt.toLowerCase().startsWith(prefix)) {
    return noExt.slice(prefix.length);
  }
  return null;
}

export function RustModsView({
  config,
  instance,
  isOnline,
  onSelectInstance,
  onBack,
  onLaunchInstance,
  onOpenExternal,
}: RustModsViewProps) {
  const rustInstances = useMemo(() => getInstancesFor(config, "Rust"), [config]);
  const [subTab, setSubTab] = useState<RustModsSubTab>("recommended");
  const [registryFilter, setRegistryFilter] = useState<RegistryFilter>("instant");

  const [catalog, setCatalog] = useState<HorizonModItem[]>(catalogSessionCache ?? []);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const [catalogError, setCatalogError] = useState<string | null>(null);

  const [installedSummary, setInstalledSummary] = useState<HorizonInstalledSummary>({
    files: [],
    native_voice_bundled: false,
    native_mod_ids: [],
  });
  const [busyModId, setBusyModId] = useState<string | null>(null);
  const [downloadingVoiceBundle, setDownloadingVoiceBundle] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState("");
  const [versionPickerMod, setVersionPickerMod] = useState<HorizonModItem | null>(null);

  const refreshInstalled = async () => {
    try {
      const summary = await api.listInstalledHorizonMods(instance.id);
      setInstalledSummary(summary);
    } catch {
      setInstalledSummary({ files: [], native_voice_bundled: false, native_mod_ids: [] });
    }
  };

  const loadCatalog = async (force = false) => {
    if (!force && catalogSessionCache && catalogSessionCache.length > 0) {
      setCatalog(catalogSessionCache);
      return;
    }
    setCatalogLoading(true);
    setCatalogError(null);
    try {
      const items = await api.fetchHorizonModCatalog({
        query: "",
        kindFilter: "all",
        limit: 200,
        forceRefresh: force,
      });
      catalogSessionCache = items;
      setCatalog(items);
    } catch (err) {
      setCatalogError(String(err));
    } finally {
      setCatalogLoading(false);
    }
  };

  useEffect(() => {
    refreshInstalled();
  }, [instance.id]);

  useEffect(() => {
    if (isOnline) {
      loadCatalog(false);
    }
  }, [isOnline]);

  const catalogById = useMemo(() => {
    const map = new Map<string, HorizonModItem>();
    for (const item of catalog) {
      map.set(item.id.toLowerCase(), item);
    }
    return map;
  }, [catalog]);

  const instantModsCount = useMemo(
    () => catalog.filter((m) => m.instant_installable).length,
    [catalog]
  );

  const activeDefaultCount = useMemo(() => {
    let count = installedSummary.native_voice_bundled ? 1 : 0;
    for (const c of CURATED_HORIZON_MODS) {
      const f = findInstalledFileForMod(installedSummary.files, c.id);
      if (f && f.enabled) count++;
    }
    return count;
  }, [installedSummary]);

  const filteredBrowse = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return catalog.filter((m) => {
      if (registryFilter === "instant" && !m.instant_installable) return false;
      if (!q) return true;
      return (
        m.id.toLowerCase().includes(q) ||
        m.name.toLowerCase().includes(q) ||
        m.summary.toLowerCase().includes(q) ||
        m.tags.some((t) => t.toLowerCase().includes(q)) ||
        m.categories.some((c) => c.toLowerCase().includes(q))
      );
    });
  }, [catalog, registryFilter, searchQuery]);

  const handleInstallOrUpdate = async (modId: string, version?: string | null) => {
    setBusyModId(modId);
    setActionError(null);
    try {
      await api.installHorizonMod(instance.id, modId, version ?? null);
      await refreshInstalled();
      setVersionPickerMod(null);
    } catch (err) {
      setActionError(String(err));
    } finally {
      setBusyModId(null);
    }
  };

  const handleToggleCurated = async (modId: string) => {
    const existing = findInstalledFileForMod(installedSummary.files, modId);
    setBusyModId(modId);
    setActionError(null);
    try {
      if (existing) {
        const nextFiles = await api.toggleInstalledHorizonMod(
          instance.id,
          existing.filename,
          !existing.enabled
        );
        setInstalledSummary((prev) => ({ ...prev, files: nextFiles }));
      } else {
        await api.installHorizonMod(instance.id, modId, null);
        await refreshInstalled();
      }
    } catch (err) {
      setActionError(String(err));
    } finally {
      setBusyModId(null);
    }
  };

  const handleToggleFile = async (file: InstalledModFile) => {
    setBusyModId(file.filename);
    setActionError(null);
    try {
      const nextFiles = await api.toggleInstalledHorizonMod(
        instance.id,
        file.filename,
        !file.enabled
      );
      setInstalledSummary((prev) => ({ ...prev, files: nextFiles }));
    } catch (err) {
      setActionError(String(err));
    } finally {
      setBusyModId(null);
    }
  };

  const handleDeleteFile = async (file: InstalledModFile) => {
    setBusyModId(file.filename);
    setActionError(null);
    try {
      const nextFiles = await api.deleteInstalledHorizonMod(instance.id, file.filename);
      setInstalledSummary((prev) => ({ ...prev, files: nextFiles }));
    } catch (err) {
      setActionError(String(err));
    } finally {
      setBusyModId(null);
    }
  };

  const handleEnableAllDefaults = async () => {
    setActionError(null);
    for (const c of CURATED_HORIZON_MODS) {
      const existing = findInstalledFileForMod(installedSummary.files, c.id);
      if (existing && existing.enabled) continue;
      setBusyModId(c.id);
      try {
        if (existing) {
          await api.toggleInstalledHorizonMod(instance.id, existing.filename, true);
        } else {
          await api.installHorizonMod(instance.id, c.id, null);
        }
      } catch (err) {
        setActionError(String(err));
      }
    }
    setBusyModId(null);
    await refreshInstalled();
  };

  const handleDownloadVoiceBundle = async () => {
    setDownloadingVoiceBundle(true);
    setActionError(null);
    try {
      await api.downloadRustRelease(
        instance.id,
        DEFAULT_HORIZON_VOICE_REPO,
        DEFAULT_HORIZON_VOICE_TAG
      );
      await refreshInstalled();
    } catch (err) {
      setActionError(String(err));
    } finally {
      setDownloadingVoiceBundle(false);
    }
  };

  return (
    <div className="flex-1 overflow-y-auto px-6 py-5 space-y-4">
      {/* Top Bar matching Java ModsView */}
      <div className="bg-[#18181c] border border-[#2d2d34] px-4 py-3 flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-3 min-w-0">
          <button
            type="button"
            onClick={onBack}
            className="px-3 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3a3a44] text-stone-200 inline-flex items-center gap-1.5"
          >
            <ArrowLeft className="w-3.5 h-3.5" />
            <span>Kembali ke Instances</span>
          </button>

          <div className="flex items-center gap-2 text-xs text-stone-300">
            <Layers className="w-4 h-4 text-orange-400" />
            <span className="text-stone-400 uppercase tracking-wider">EDIT MODS:</span>
            <select
              value={instance.id}
              onChange={(e) => onSelectInstance(e.target.value)}
              className="bg-[#101014] border border-[#3a3a44] px-2.5 py-1 text-xs text-white focus:outline-none focus:border-emerald-500"
            >
              {rustInstances.map((inst) => (
                <option key={inst.id} value={inst.id}>
                  {inst.name} (Horizon MC {inst.minecraft_version})
                </option>
              ))}
            </select>
            <span className="text-[11px] font-mono text-stone-500 hidden lg:inline">
              instances/{instance.id}/horizon-mods/
            </span>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => api.openFolder("horizon-mods", instance.id)}
            className="px-3 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3a3a44] text-stone-200 inline-flex items-center gap-1.5"
          >
            <FolderOpen className="w-3.5 h-3.5 text-amber-300" />
            <span>Buka Folder horizon-mods/</span>
          </button>

          {onLaunchInstance && (
            <button
              type="button"
              onClick={() => onLaunchInstance(instance.id)}
              className="mc-small-green-btn px-3.5 py-1.5 text-xs text-white inline-flex items-center gap-1.5"
            >
              <Play className="w-3.5 h-3.5 fill-current" />
              <span>Play Instance</span>
            </button>
          )}
        </div>
      </div>

      {/* Horizon Registry Status Bar */}
      <div className="bg-[#18181c] border border-[#2d2d34] px-4 py-2.5 flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2.5 text-xs">
          <span className="text-stone-400 uppercase tracking-wider text-[11px]">MOD LOADER:</span>
          <span className="px-2.5 py-1 bg-orange-600/25 border border-orange-500/70 text-orange-300 text-xs">
            Horizon (.hmod • WASM + Native)
          </span>
          <span className="text-stone-400 text-[11px]">
            Registry: <span className="text-stone-200">{instantModsCount} mod instan</span> di{" "}
            <button
              type="button"
              onClick={() => onOpenExternal("https://playhorizon.dev/mods")}
              className="text-sky-300 hover:underline inline-flex items-center gap-1"
            >
              playhorizon.dev/mods
              <ExternalLink className="w-3 h-3" />
            </button>
          </span>
        </div>

        <button
          type="button"
          disabled={!isOnline || catalogLoading}
          onClick={() => loadCatalog(true)}
          className="px-3 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3a3a44] text-stone-200 inline-flex items-center gap-1.5 disabled:opacity-40"
        >
          <RefreshCw className={`w-3.5 h-3.5 ${catalogLoading ? "animate-spin" : ""}`} />
          <span>Segarkan Katalog Horizon</span>
        </button>
      </div>

      {!isOnline && (
        <div className="bg-amber-950/40 border border-amber-600/50 px-4 py-2.5 text-xs text-amber-200 flex items-center gap-2">
          <WifiOff className="w-4 h-4 shrink-0" />
          <span>
            Mode Offline: pencarian Horizon Registry tidak tersedia, tetapi kamu tetap bisa toggle
            atau hapus file <code>.hmod</code> lokal di tab File.
          </span>
        </div>
      )}

      {(actionError || catalogError) && (
        <div className="bg-red-950/50 border border-red-600/60 px-4 py-2.5 text-xs text-red-200 flex items-center justify-between gap-2">
          <span>{actionError ?? catalogError}</span>
          <button
            type="button"
            onClick={() => {
              setActionError(null);
              setCatalogError(null);
            }}
            className="text-red-300 hover:text-white"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {/* Sub-Tabs matching Java ModsView */}
      <div className="border-b border-[#2d2d34] flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => setSubTab("recommended")}
            className={`px-4 py-2 text-xs border-b-2 transition-colors ${
              subTab === "recommended"
                ? "border-emerald-500 text-white"
                : "border-transparent text-stone-400 hover:text-stone-200"
            }`}
          >
            Default Mods ({activeDefaultCount}/{CURATED_HORIZON_MODS.length + 1})
          </button>
          <button
            type="button"
            onClick={() => setSubTab("browse")}
            className={`px-4 py-2 text-xs border-b-2 transition-colors ${
              subTab === "browse"
                ? "border-emerald-500 text-white"
                : "border-transparent text-stone-400 hover:text-stone-200"
            }`}
          >
            Cari Horizon Registry ({instantModsCount})
          </button>
          <button
            type="button"
            onClick={() => setSubTab("installed")}
            className={`px-4 py-2 text-xs border-b-2 transition-colors ${
              subTab === "installed"
                ? "border-emerald-500 text-white"
                : "border-transparent text-stone-400 hover:text-stone-200"
            }`}
          >
            File di horizon-mods/ ({installedSummary.files.length})
          </button>
        </div>

        {subTab === "recommended" && (
          <button
            type="button"
            disabled={!isOnline || busyModId !== null}
            onClick={handleEnableAllDefaults}
            className="text-xs text-emerald-400 hover:text-emerald-300 px-2 py-1 disabled:opacity-40"
          >
            Aktifkan Semua Default
          </button>
        )}
      </div>

      {/* TAB 1: DEFAULT / RECOMMENDED HORIZON MODS */}
      {subTab === "recommended" && (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          {/* Built-in Pre-built Simple Voice Chat Card */}
          <div className="bg-[#18181c] border border-[#2d2d34] p-4 flex items-start justify-between gap-3">
            <div className="flex items-start gap-3 min-w-0">
              <div className="w-11 h-11 bg-[#101014] border border-[#2d2d34] flex items-center justify-center shrink-0 overflow-hidden">
                {catalogById.get("voice_chat")?.icon_url ? (
                  <img
                    src={catalogById.get("voice_chat")!.icon_url!}
                    alt="Simple Voice Chat"
                    className="w-10 h-10 object-contain pixelated"
                  />
                ) : (
                  <Mic className="w-5 h-5 text-emerald-400" />
                )}
              </div>
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="text-sm text-white">Simple Voice Chat</span>
                  <span className="px-1.5 py-0.5 text-[10px] bg-[#26262c] border border-[#3a3a44] text-stone-300">
                    Social
                  </span>
                </div>
                <div className="flex flex-wrap items-center gap-1.5 mt-1">
                  {installedSummary.native_voice_bundled ? (
                    <span className="px-1.5 py-0.5 text-[10px] bg-emerald-950/70 border border-emerald-600/60 text-emerald-300 inline-flex items-center gap-1">
                      <CheckCircle2 className="w-3 h-3" />
                      <span>Built-in • Terpasang</span>
                    </span>
                  ) : (
                    <span className="px-1.5 py-0.5 text-[10px] bg-stone-800 border border-stone-600 text-stone-300">
                      Built-in • Aktif saat Play
                    </span>
                  )}
                </div>
                <p className="text-[11px] text-stone-400 mt-1.5 leading-relaxed">
                  Proximity voice chat & grup suara in-game khusus PumpkinCraft (tekan V).
                </p>
              </div>
            </div>

            <div className="flex flex-col items-end gap-2 shrink-0">
              {installedSummary.native_voice_bundled ? (
                <span className="px-2.5 py-1 text-[11px] bg-emerald-600/20 border border-emerald-500/60 text-emerald-300">
                  Built-in
                </span>
              ) : (
                <button
                  type="button"
                  disabled={!isOnline || downloadingVoiceBundle}
                  onClick={handleDownloadVoiceBundle}
                  className="px-2.5 py-1.5 text-[11px] bg-emerald-700 hover:bg-emerald-600 border border-emerald-500 text-white inline-flex items-center gap-1 disabled:opacity-40"
                >
                  {downloadingVoiceBundle ? (
                    <Loader2 className="w-3 h-3 animate-spin" />
                  ) : (
                    <Download className="w-3 h-3" />
                  )}
                  <span>{downloadingVoiceBundle ? "Mengunduh..." : "Unduh"}</span>
                </button>
              )}
            </div>
          </div>

          {/* Curated Instant WASM Horizon Mods */}
          {CURATED_HORIZON_MODS.map((curated) => {
            const regItem = catalogById.get(curated.id.toLowerCase());
            const installed = findInstalledFileForMod(installedSummary.files, curated.id);
            const installedVer = installed
              ? extractVersionFromFilename(curated.id, installed.filename)
              : null;
            const latestVer = regItem?.versions[0]?.version ?? null;
            const isBusy = busyModId === curated.id;
            const isEnabled = Boolean(installed && installed.enabled);

            return (
              <div
                key={curated.id}
                className="bg-[#18181c] border border-[#2d2d34] p-4 flex items-start justify-between gap-3"
              >
                <div className="flex items-start gap-3 min-w-0">
                  <div className="w-11 h-11 bg-[#101014] border border-[#2d2d34] flex items-center justify-center shrink-0 overflow-hidden">
                    {regItem?.icon_url ? (
                      <img
                        src={regItem.icon_url}
                        alt={regItem.name}
                        className="w-10 h-10 object-contain pixelated"
                      />
                    ) : (
                      <Package className="w-5 h-5 text-stone-400" />
                    )}
                  </div>
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="text-sm text-white">
                        {regItem?.name ?? curated.fallbackName}
                      </span>
                      <span className="px-1.5 py-0.5 text-[10px] bg-[#26262c] border border-[#3a3a44] text-stone-300">
                        {regItem?.categories[0] ?? curated.fallbackCategory}
                      </span>
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5 mt-1">
                      <span className="px-1.5 py-0.5 text-[10px] bg-emerald-950/60 border border-emerald-700/60 text-emerald-300 inline-flex items-center gap-1">
                        <CheckCircle2 className="w-3 h-3" />
                        <span>
                          {installedVer
                            ? `v${installedVer}`
                            : latestVer
                            ? `Auto: v${latestVer}`
                            : "WASM .hmod"}
                        </span>
                      </span>
                      {installed && (
                        <span
                          className={`px-1.5 py-0.5 text-[10px] border ${
                            installed.enabled
                              ? "bg-emerald-950/70 border-emerald-600/60 text-emerald-300"
                              : "bg-stone-800 border-stone-600 text-stone-400"
                          }`}
                        >
                          {installed.enabled ? "Terpasang" : "Nonaktif"}
                        </span>
                      )}
                    </div>

                    <p className="text-[11px] text-stone-400 mt-1.5 leading-relaxed line-clamp-2">
                      {regItem?.summary || curated.fallbackSummary}
                    </p>
                  </div>
                </div>

                <div className="flex flex-col items-end gap-2 shrink-0">
                  <button
                    type="button"
                    disabled={isBusy || (!installed && !isOnline)}
                    onClick={() => handleToggleCurated(curated.id)}
                    aria-label={`Toggle ${curated.fallbackName}`}
                    className={`w-11 h-6 p-0.5 border transition-colors flex items-center disabled:opacity-40 ${
                      isEnabled
                        ? "bg-emerald-600 border-emerald-400 justify-end"
                        : "bg-[#26262c] border-[#3a3a44] justify-start"
                    }`}
                  >
                    <span className="w-4 h-4 bg-white flex items-center justify-center">
                      {isBusy && <Loader2 className="w-3 h-3 animate-spin text-stone-800" />}
                    </span>
                  </button>

                  {regItem && regItem.versions.length > 0 && (
                    <button
                      type="button"
                      disabled={!isOnline || isBusy}
                      onClick={() => setVersionPickerMod(regItem)}
                      className="px-2 py-1 text-[10.5px] bg-[#26262c] hover:bg-[#32323a] border border-[#3a3a44] text-stone-300 inline-flex items-center gap-1 disabled:opacity-40"
                    >
                      <Tag className="w-3 h-3" />
                      <span>Ubah Versi</span>
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* TAB 2: BROWSE HORIZON REGISTRY */}
      {subTab === "browse" && (
        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative flex-1 min-w-[220px]">
              <Search className="w-4 h-4 text-stone-500 absolute left-3 top-1/2 -translate-y-1/2" />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Cari mod Horizon (mis. zoom, fps, hud, appleskin, jade, map)..."
                className="w-full bg-[#121216] border border-[#2d2d34] pl-9 pr-3 py-2 text-xs text-white placeholder:text-stone-500 focus:outline-none focus:border-emerald-500"
              />
            </div>

            <div className="flex items-center border border-[#2d2d34] bg-[#121216]">
              <button
                type="button"
                onClick={() => setRegistryFilter("instant")}
                className={`px-3 py-2 text-xs ${
                  registryFilter === "instant"
                    ? "bg-emerald-600/25 text-emerald-300"
                    : "text-stone-400 hover:text-white"
                }`}
              >
                Instan (.hmod)
              </button>
              <button
                type="button"
                onClick={() => setRegistryFilter("all")}
                className={`px-3 py-2 text-xs border-l border-[#2d2d34] ${
                  registryFilter === "all"
                    ? "bg-orange-600/25 text-orange-300"
                    : "text-stone-400 hover:text-white"
                }`}
              >
                Semua (+Native)
              </button>
            </div>
          </div>

          {catalogLoading && catalog.length === 0 ? (
            <div className="bg-[#18181c] border border-[#2d2d34] p-8 text-center text-xs text-stone-400 flex items-center justify-center gap-2">
              <Loader2 className="w-4 h-4 animate-spin text-emerald-400" />
              <span>Memuat katalog Horizon Mod Registry...</span>
            </div>
          ) : filteredBrowse.length === 0 ? (
            <div className="bg-[#18181c] border border-[#2d2d34] p-8 text-center text-xs text-stone-400">
              Tidak ada mod Horizon yang cocok dengan pencarian "{searchQuery}".
            </div>
          ) : (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {filteredBrowse.slice(0, 60).map((item) => {
                const installed = findInstalledFileForMod(installedSummary.files, item.id);
                const latest = item.versions[0];
                const isBusy = busyModId === item.id;

                return (
                  <div
                    key={item.id}
                    className="bg-[#18181c] border border-[#2d2d34] p-4 flex items-start justify-between gap-3"
                  >
                    <div className="flex items-start gap-3 min-w-0">
                      <div className="w-11 h-11 bg-[#101014] border border-[#2d2d34] flex items-center justify-center shrink-0 overflow-hidden">
                        {item.icon_url ? (
                          <img
                            src={item.icon_url}
                            alt={item.name}
                            className="w-10 h-10 object-contain pixelated"
                          />
                        ) : (
                          <Package className="w-5 h-5 text-stone-400" />
                        )}
                      </div>
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="text-sm text-white truncate">{item.name}</span>
                          <span
                            className={`px-1.5 py-0.5 text-[10px] border ${
                              item.instant_installable
                                ? "bg-emerald-950/60 border-emerald-700/60 text-emerald-300"
                                : "bg-orange-950/60 border-orange-700/60 text-orange-300"
                            }`}
                          >
                            {item.instant_installable ? "WASM .hmod" : "Native (Compile)"}
                          </span>
                          {installed && (
                            <span className="px-1.5 py-0.5 text-[10px] bg-sky-950/70 border border-sky-600/60 text-sky-300">
                              Terpasang
                            </span>
                          )}
                        </div>
                        <div className="text-[10.5px] text-stone-500 mt-0.5 flex flex-wrap items-center gap-2">
                          <span>oleh {item.authors[0] ?? "Community"}</span>
                          <span>•</span>
                          <span>{formatDownloads(item.downloads)} unduhan</span>
                          {latest && (
                            <>
                              <span>•</span>
                              <span>v{latest.version}</span>
                            </>
                          )}
                        </div>
                        <p className="text-[11px] text-stone-400 mt-1 line-clamp-2">
                          {item.summary}
                        </p>
                      </div>
                    </div>

                    <div className="flex flex-col items-end gap-1.5 shrink-0">
                      {item.instant_installable ? (
                        <>
                          <button
                            type="button"
                            disabled={!isOnline || isBusy}
                            onClick={() => handleInstallOrUpdate(item.id, latest?.version)}
                            className="px-2.5 py-1.5 text-[11px] bg-emerald-700 hover:bg-emerald-600 border border-emerald-500 text-white inline-flex items-center gap-1 disabled:opacity-40"
                          >
                            {isBusy ? (
                              <Loader2 className="w-3 h-3 animate-spin" />
                            ) : installed ? (
                              <Check className="w-3 h-3" />
                            ) : (
                              <Download className="w-3 h-3" />
                            )}
                            <span>{installed ? "Update" : "Install"}</span>
                          </button>
                          {item.versions.length > 1 && (
                            <button
                              type="button"
                              disabled={!isOnline || isBusy}
                              onClick={() => setVersionPickerMod(item)}
                              className="px-2 py-1 text-[10px] bg-[#26262c] hover:bg-[#32323a] border border-[#3a3a44] text-stone-300 inline-flex items-center gap-1"
                            >
                              <Tag className="w-3 h-3" />
                              <span>Versi</span>
                            </button>
                          )}
                        </>
                      ) : (
                        <button
                          type="button"
                          onClick={() =>
                            onOpenExternal(`https://playhorizon.dev/mods/${item.id}`)
                          }
                          className="px-2.5 py-1.5 text-[11px] bg-[#26262c] hover:bg-[#32323a] border border-orange-500/50 text-orange-300 inline-flex items-center gap-1"
                          title="Native mod membutuhkan compile SDK Horizon"
                        >
                          <ExternalLink className="w-3 h-3" />
                          <span>Info</span>
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      {/* TAB 3: INSTALLED FILES IN horizon-mods/ */}
      {subTab === "installed" && (
        <div className="bg-[#18181c] border border-[#2d2d34] divide-y divide-[#26262e]">
          {installedSummary.files.length === 0 ? (
            <div className="p-8 text-center text-xs text-stone-400">
              Folder <code>instances/{instance.id}/horizon-mods/</code> masih kosong. Aktifkan mod
              di tab Default Mods atau pasang dari tab Cari Horizon Registry.
            </div>
          ) : (
            installedSummary.files.map((file) => {
              const isBusy = busyModId === file.filename;
              return (
                <div
                  key={file.filename}
                  className="px-4 py-3 flex items-center justify-between gap-3"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <Package className="w-4 h-4 text-orange-400 shrink-0" />
                      <span
                        className={`text-xs font-mono truncate ${
                          file.enabled ? "text-white" : "text-stone-500 line-through"
                        }`}
                      >
                        {file.filename}
                      </span>
                      <span
                        className={`px-1.5 py-0.5 text-[10px] border ${
                          file.enabled
                            ? "bg-emerald-950/70 border-emerald-600/60 text-emerald-300"
                            : "bg-stone-800 border-stone-600 text-stone-400"
                        }`}
                      >
                        {file.enabled ? "Aktif" : "Nonaktif"}
                      </span>
                    </div>
                    <div className="text-[10.5px] text-stone-500 mt-0.5 pl-6">
                      {formatBytes(file.size_bytes)}
                    </div>
                  </div>

                  <div className="flex items-center gap-2 shrink-0">
                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => handleToggleFile(file)}
                      className={`w-11 h-6 p-0.5 border transition-colors flex items-center ${
                        file.enabled
                          ? "bg-emerald-600 border-emerald-400 justify-end"
                          : "bg-[#26262c] border-[#3a3a44] justify-start"
                      }`}
                    >
                      <span className="w-4 h-4 bg-white" />
                    </button>
                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => handleDeleteFile(file)}
                      className="p-1.5 bg-[#26262c] hover:bg-red-900/60 border border-[#3a3a44] hover:border-red-500/70 text-stone-300 hover:text-red-200"
                      title="Hapus file .hmod"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      )}

      {/* Version Picker Modal */}
      {versionPickerMod && (
        <div className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-4">
          <div className="bg-[#18181c] border border-[#3a3a44] w-full max-w-lg max-h-[80vh] flex flex-col">
            <div className="px-4 py-3 border-b border-[#2d2d34] flex items-center justify-between gap-2">
              <div className="min-w-0">
                <div className="text-sm text-white truncate">
                  Pilih Versi • {versionPickerMod.name}
                </div>
                <div className="text-[11px] text-stone-400">
                  Unduh langsung file .hmod terverifikasi SHA-256 ke horizon-mods/
                </div>
              </div>
              <button
                type="button"
                onClick={() => setVersionPickerMod(null)}
                className="p-1 text-stone-400 hover:text-white"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="overflow-y-auto divide-y divide-[#26262e]">
              {versionPickerMod.versions.map((ver) => {
                const isBusy = busyModId === versionPickerMod.id;
                return (
                  <div
                    key={ver.version}
                    className="px-4 py-3 flex items-start justify-between gap-3"
                  >
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-xs text-white font-mono">v{ver.version}</span>
                        {ver.game && (
                          <span className="px-1.5 py-0.5 text-[10px] bg-orange-950/60 border border-orange-700/60 text-orange-300">
                            MC {ver.game}
                          </span>
                        )}
                        <span className="text-[10.5px] text-stone-500">
                          {ver.published} • {formatBytes(ver.size_bytes)}
                        </span>
                      </div>
                      {ver.changelog && (
                        <p className="text-[11px] text-stone-400 mt-1 line-clamp-2">
                          {ver.changelog}
                        </p>
                      )}
                    </div>

                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => handleInstallOrUpdate(versionPickerMod.id, ver.version)}
                      className="px-2.5 py-1.5 text-[11px] bg-emerald-700 hover:bg-emerald-600 border border-emerald-500 text-white shrink-0 inline-flex items-center gap-1 disabled:opacity-40"
                    >
                      {isBusy ? (
                        <Loader2 className="w-3 h-3 animate-spin" />
                      ) : (
                        <Download className="w-3 h-3" />
                      )}
                      <span>Pasang</span>
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
