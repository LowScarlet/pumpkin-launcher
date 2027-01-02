import {
  Check,
  Download,
  ExternalLink,
  FolderOpen,
  LayoutGrid,
  LayoutList,
  Loader2,
  Package,
  RefreshCw,
  Search,
  Sparkles,
  Trash2,
  WifiOff,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api } from "../lib/api";
import type { InstalledPackFile, InstanceProfile, ModrinthSearchItem } from "../types";

interface PacksManagerPanelProps {
  kind: "resourcepacks" | "shaderpacks";
  instance: InstanceProfile;
  isOnline: boolean;
  onEnableIris?: () => void;
  irisEnabled?: boolean;
}

const PAGE_SIZE = 24;

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "Folder";
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

function formatDownloads(downloads: number): string {
  if (downloads >= 1_000_000) return `${(downloads / 1_000_000).toFixed(1)}M dl`;
  if (downloads >= 1_000) return `${(downloads / 1_000).toFixed(0)}k dl`;
  return `${downloads} dl`;
}

export function PacksManagerPanel({
  kind,
  instance,
  isOnline,
  onEnableIris,
  irisEnabled = true,
}: PacksManagerPanelProps) {
  const isShader = kind === "shaderpacks";
  const projectType: "resourcepack" | "shader" = isShader ? "shader" : "resourcepack";
  const folderLabel = isShader ? "shaderpacks/" : "resourcepacks/";
  const titleLabel = isShader ? "Shader Packs" : "Resource Packs";
  const modrinthPath = isShader ? "shader" : "resourcepack";

  const [installed, setInstalled] = useState<InstalledPackFile[]>([]);
  const [loadingInstalled, setLoadingInstalled] = useState(false);
  const [localQuery, setLocalQuery] = useState("");
  const [localStatus, setLocalStatus] = useState<"all" | "enabled" | "disabled">("all");
  const [layout, setLayout] = useState<"compact" | "detail">(() => {
    try {
      return window.localStorage.getItem("pumpkin_packs_layout") === "detail"
        ? "detail"
        : "compact";
    } catch {
      return "compact";
    }
  });

  useEffect(() => {
    try {
      window.localStorage.setItem("pumpkin_packs_layout", layout);
    } catch {
      // ignore storage errors
    }
  }, [layout]);

  const [searchQuery, setSearchQuery] = useState("");
  const [filterMcVersion, setFilterMcVersion] = useState(!isShader);
  const [searchResults, setSearchResults] = useState<ModrinthSearchItem[]>([]);
  const [totalHits, setTotalHits] = useState(0);
  const [currentPage, setCurrentPage] = useState(1);
  const [searchLoading, setSearchLoading] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [installingSlug, setInstallingSlug] = useState<string | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  const refreshInstalled = async () => {
    setLoadingInstalled(true);
    try {
      const files = await api.listInstalledPacks(instance.id, kind);
      setInstalled(files);
    } catch {
      setInstalled([]);
    } finally {
      setLoadingInstalled(false);
    }
  };

  const runSearch = async (queryOverride?: string, pageOverride = 1) => {
    if (!isOnline) return;
    setSearchLoading(true);
    setSearchError(null);
    setCurrentPage(pageOverride);
    const offset = (pageOverride - 1) * PAGE_SIZE;
    try {
      const page = await api.searchModrinthPacks(
        queryOverride ?? searchQuery,
        instance.minecraft_version,
        projectType,
        undefined,
        offset,
        filterMcVersion
      );
      setSearchResults(page.hits);
      setTotalHits(page.total_hits);
    } catch (err) {
      setSearchError(String(err));
      setSearchResults([]);
      setTotalHits(0);
    } finally {
      setSearchLoading(false);
    }
  };

  useEffect(() => {
    setLocalQuery("");
    setLocalStatus("all");
    setStatusMsg(null);
    setFilterMcVersion(!isShader);
    refreshInstalled();
  }, [instance.id, kind]);

  useEffect(() => {
    if (isOnline) {
      runSearch(searchQuery, 1);
    }
  }, [instance.id, instance.minecraft_version, kind, filterMcVersion, isOnline]);

  const filteredInstalled = useMemo(() => {
    const q = localQuery.trim().toLowerCase();
    return installed.filter((file) => {
      if (localStatus === "enabled" && !file.enabled) return false;
      if (localStatus === "disabled" && file.enabled) return false;
      if (q) {
        const hay = `${file.filename} ${file.description ?? ""}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [installed, localQuery, localStatus]);

  const isPackLikelyInstalled = (hit: ModrinthSearchItem): boolean => {
    const slugNorm = hit.slug.toLowerCase().replace(/[^a-z0-9]/g, "");
    const titleNorm = hit.title.toLowerCase().replace(/[^a-z0-9]/g, "");
    return installed.some((f) => {
      const nameNorm = f.filename.toLowerCase().replace(/\.zip(\.disabled)?$/, "").replace(/[^a-z0-9]/g, "");
      return (
        (slugNorm.length >= 3 && nameNorm.includes(slugNorm)) ||
        (titleNorm.length >= 4 && nameNorm.includes(titleNorm))
      );
    });
  };

  const handleInstall = async (hit: ModrinthSearchItem) => {
    setInstallingSlug(hit.slug);
    setStatusMsg(null);
    try {
      const updated = await api.installModrinthPack(
        instance.id,
        hit.slug,
        instance.minecraft_version,
        projectType
      );
      setInstalled(updated);
      setStatusMsg(`Berhasil memasang "${hit.title}" ke ${folderLabel}`);
    } catch (err) {
      setStatusMsg(`Gagal memasang "${hit.title}": ${String(err)}`);
    } finally {
      setInstallingSlug(null);
    }
  };

  const handleToggle = async (file: InstalledPackFile) => {
    if (file.is_dir) return;
    try {
      const updated = await api.toggleInstalledPack(instance.id, kind, file.filename, !file.enabled);
      setInstalled(updated);
    } catch (err) {
      setStatusMsg(`Gagal ubah status: ${String(err)}`);
    }
  };

  const handleDelete = async (file: InstalledPackFile) => {
    try {
      const updated = await api.deleteInstalledPack(instance.id, kind, file.filename);
      setInstalled(updated);
    } catch (err) {
      setStatusMsg(`Gagal hapus file: ${String(err)}`);
    }
  };

  const totalPages = Math.max(1, Math.ceil(totalHits / PAGE_SIZE));

  return (
    <div className="space-y-4">
      {/* Iris Reminder for Shader Packs */}
      {isShader && !irisEnabled && onEnableIris && instance.loader_mode === "Fabric" && (
        <div className="bg-amber-950/60 border border-amber-600/60 px-4 py-2.5 text-xs text-amber-100 flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Sparkles className="w-4 h-4 text-amber-400 shrink-0" />
            <span>
              <b>Iris Shaders</b> belum aktif di instance ini. Aktifkan supaya Shader Packs bisa
              digunakan di dalam game.
            </span>
          </div>
          <button
            type="button"
            onClick={onEnableIris}
            className="mc-small-green-btn px-3 py-1 text-xs text-white shrink-0"
          >
            Aktifkan Iris Shaders
          </button>
        </div>
      )}

      {statusMsg && (
        <div className="bg-[#1b2220] border border-[#3a5242] px-4 py-2 text-xs text-emerald-200 flex items-center justify-between gap-2">
          <span>{statusMsg}</span>
          <button
            type="button"
            onClick={() => setStatusMsg(null)}
            className="text-stone-400 hover:text-white"
          >
            ✕
          </button>
        </div>
      )}

      {/* Section 1: Installed Packs in Instance Folder */}
      <div className="mc-card p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="text-xs text-stone-200">
            <span className="font-medium text-white">{titleLabel} Terpasang</span>{" "}
            <span className="text-stone-400">
              ({installed.length}) • <code>instances/{instance.id}/{folderLabel}</code>
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => api.openFolder(kind, instance.id)}
              className="px-2.5 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3e3e46] text-stone-200 inline-flex items-center gap-1.5"
            >
              <FolderOpen className="w-3.5 h-3.5 text-orange-400" />
              <span>Buka {folderLabel}</span>
            </button>
            <button
              type="button"
              onClick={refreshInstalled}
              disabled={loadingInstalled}
              className="px-2.5 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3e3e46] text-stone-200 inline-flex items-center gap-1.5"
            >
              <RefreshCw className={`w-3 h-3 ${loadingInstalled ? "animate-spin" : ""}`} />
              <span>Refresh</span>
            </button>
            <div className="inline-flex border border-[#3a3a42] bg-[#151518] shrink-0">
              <button
                type="button"
                onClick={() => setLayout("compact")}
                className={`p-1.5 ${layout === "compact" ? "bg-[#3a8626] text-white" : "text-stone-400 hover:text-white"}`}
                title="Tampilan Ringkas"
              >
                <LayoutGrid className="w-4 h-4" />
              </button>
              <button
                type="button"
                onClick={() => setLayout("detail")}
                className={`p-1.5 ${layout === "detail" ? "bg-[#3a8626] text-white" : "text-stone-400 hover:text-white"}`}
                title="Tampilan Detail"
              >
                <LayoutList className="w-4 h-4" />
              </button>
            </div>
          </div>
        </div>

        {/* Local Search & Filter Bar */}
        {installed.length > 0 && (
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <div className="flex-1 min-w-[180px] flex items-center gap-2 bg-[#141418] border border-[#34343e] px-2.5 py-1.5">
              <Search className="w-3.5 h-3.5 text-stone-400 shrink-0" />
              <input
                type="text"
                value={localQuery}
                onChange={(e) => setLocalQuery(e.target.value)}
                placeholder={`Filter ${titleLabel.toLowerCase()} terpasang...`}
                className="bg-transparent text-xs text-white w-full outline-none"
              />
              {localQuery && (
                <button
                  type="button"
                  onClick={() => setLocalQuery("")}
                  className="text-stone-400 hover:text-white"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              )}
            </div>
            <div className="inline-flex border border-[#34343e] bg-[#141418] text-[11px]">
              {(
                [
                  ["all", "Semua"],
                  ["enabled", "Aktif"],
                  ["disabled", "Nonaktif"],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => setLocalStatus(id)}
                  className={`px-2.5 py-1.5 transition-colors ${
                    localStatus === id
                      ? "bg-[#3a8626] text-white"
                      : "text-stone-400 hover:text-white"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
        )}

        {installed.length === 0 ? (
          <div className="text-xs text-stone-400 py-5 text-center">
            Belum ada file di <code>instances/{instance.id}/{folderLabel}</code>. Cari dan pasang
            langsung dari Modrinth di bawah!
          </div>
        ) : filteredInstalled.length === 0 ? (
          <div className="text-xs text-stone-400 py-4 text-center">
            Tidak ada pack yang cocok dengan filter saat ini.
          </div>
        ) : (
          <div
            className={
              layout === "compact"
                ? "grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 gap-2.5"
                : "grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3"
            }
          >
            {filteredInstalled.map((file) => (
              <div
                key={file.filename}
                title={file.description ? `${file.filename}\n${file.description}` : file.filename}
                className={`bg-[#1a1a1f] border border-[#32323a] p-3 flex flex-col gap-2 ${
                  file.enabled ? "border-l-[3px] border-l-[#46a832]" : "opacity-75"
                }`}
              >
                <div className="flex items-start gap-2.5 min-w-0">
                  {file.icon_data_url ? (
                    <img
                      src={file.icon_data_url}
                      alt={file.filename}
                      className="w-11 h-11 object-cover bg-[#141416] border border-[#36363c] shrink-0"
                    />
                  ) : (
                    <div className="w-11 h-11 bg-[#141416] border border-[#36363c] flex items-center justify-center shrink-0">
                      {isShader ? (
                        <Sparkles className="w-5 h-5 text-orange-400" />
                      ) : (
                        <Package className="w-5 h-5 text-stone-400" />
                      )}
                    </div>
                  )}
                  <div className="min-w-0 flex-1">
                    <div
                      className={`text-xs font-medium truncate ${
                        file.enabled ? "text-stone-100" : "text-stone-500 line-through"
                      }`}
                    >
                      {file.filename.replace(/\.zip(\.disabled)?$/i, "")}
                    </div>
                    <div className="text-[10px] text-stone-400 mt-0.5 flex items-center gap-1.5">
                      <span>{formatBytes(file.size_bytes)}</span>
                      <span>•</span>
                      <span className={file.enabled ? "text-emerald-400" : "text-stone-500"}>
                        {file.is_dir ? "Folder" : file.enabled ? "Aktif" : "Nonaktif"}
                      </span>
                    </div>
                  </div>
                </div>

                {layout === "detail" && file.description && (
                  <p className="text-[11px] text-stone-300/90 line-clamp-2 leading-relaxed">
                    {file.description}
                  </p>
                )}

                <div className="mt-auto pt-2 border-t border-[#2a2a30] flex items-center justify-between gap-2">
                  <span className="text-[10px] font-mono text-stone-500 truncate">
                    {file.filename}
                  </span>
                  <div className="flex items-center gap-1.5 shrink-0">
                    <button
                      type="button"
                      onClick={() => handleDelete(file)}
                      className="p-1 text-stone-400 hover:text-red-400"
                      title="Hapus pack ini"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                    {!file.is_dir && (
                      <button
                        type="button"
                        onClick={() => handleToggle(file)}
                        className={`w-10 h-5 p-0.5 border transition-colors flex items-center shrink-0 ${
                          file.enabled
                            ? "bg-[#3a8626] border-[#6ace4a] justify-end"
                            : "bg-[#161618] border-[#3d3d45] justify-start"
                        }`}
                        title={file.enabled ? "Nonaktifkan (.zip.disabled)" : "Aktifkan (.zip)"}
                      >
                        <span className="w-3.5 h-3.5 bg-white block" />
                      </button>
                    )}
                  </div>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Section 2: Browse & Install from Modrinth */}
      <div className="mc-card p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-xs text-white font-medium">
            Cari & Pasang {titleLabel} dari Modrinth
          </span>
          <label className="inline-flex items-center gap-1.5 text-[11px] text-stone-300 cursor-pointer">
            <input
              type="checkbox"
              checked={filterMcVersion}
              onChange={(e) => setFilterMcVersion(e.target.checked)}
              className="accent-emerald-500"
            />
            <span>Filter khusus MC {instance.minecraft_version}</span>
          </label>
        </div>

        {!isOnline ? (
          <div className="bg-red-950/60 border border-red-700/70 px-3.5 py-2.5 text-xs text-red-200 flex items-center gap-2">
            <WifiOff className="w-4 h-4 text-red-400 shrink-0" />
            <span>Mode Offline: hubungkan internet untuk mencari {titleLabel} di Modrinth.</span>
          </div>
        ) : (
          <>
            <form
              onSubmit={(e) => {
                e.preventDefault();
                runSearch(searchQuery, 1);
              }}
              className="flex flex-wrap items-center gap-2"
            >
              <div className="flex-1 min-w-[200px] flex items-center gap-2 bg-[#151518] border border-[#3a3a42] px-3 py-2">
                <Search className="w-4 h-4 text-stone-400" />
                <input
                  type="text"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder={
                    isShader
                      ? "Cari shader (mis. Complementary, BSL, MakeUp, Bliss)..."
                      : "Cari resource pack (mis. Faithful, Fresh Animations, Bare Bones)..."
                  }
                  className="bg-transparent text-xs text-white w-full outline-none"
                />
              </div>
              <button
                type="submit"
                disabled={searchLoading}
                className="mc-small-green-btn px-4 py-2 text-xs text-white"
              >
                {searchLoading ? "Mencari..." : "Cari"}
              </button>
            </form>

            {searchError && <div className="text-xs text-red-400">⚠ {searchError}</div>}

            {!searchLoading && searchResults.length === 0 && !searchError && (
              <div className="text-xs text-stone-400 py-5 text-center space-y-2">
                <div>
                  Tidak ditemukan {titleLabel.toLowerCase()}
                  {filterMcVersion ? ` untuk MC ${instance.minecraft_version}` : ""}.
                </div>
                {filterMcVersion && (
                  <button
                    type="button"
                    onClick={() => setFilterMcVersion(false)}
                    className="px-3 py-1 bg-[#26262f] hover:bg-[#33333f] border border-[#424252] text-orange-300"
                  >
                    Tampilkan semua versi MC
                  </button>
                )}
              </div>
            )}

            <div
              className={
                layout === "compact"
                  ? "grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 gap-2.5"
                  : "grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3"
              }
            >
              {searchResults.map((hit) => {
                const already = isPackLikelyInstalled(hit);
                const busy = installingSlug === hit.slug;
                return (
                  <div
                    key={hit.project_id}
                    title={`${hit.title} — ${hit.description}`}
                    className="bg-[#18181d] border border-[#30303a] p-3 flex flex-col gap-2.5"
                  >
                    <div className="flex items-start gap-2.5 min-w-0">
                      {hit.icon_url ? (
                        <img
                          src={hit.icon_url}
                          alt={hit.title}
                          loading="lazy"
                          className="w-11 h-11 object-cover bg-[#141416] border border-[#36363c] shrink-0"
                        />
                      ) : (
                        <div className="w-11 h-11 bg-[#141416] border border-[#36363c] flex items-center justify-center shrink-0">
                          {isShader ? (
                            <Sparkles className="w-5 h-5 text-orange-400" />
                          ) : (
                            <Package className="w-5 h-5 text-stone-400" />
                          )}
                        </div>
                      )}
                      <div className="min-w-0 flex-1">
                        <div className="text-xs text-white font-medium truncate">{hit.title}</div>
                        <div className="text-[10px] text-stone-400 truncate mt-0.5">
                          {hit.category ? `${hit.category} • ` : ""}
                          {formatDownloads(hit.downloads)}
                        </div>
                        <div className="text-[10px] text-stone-500 truncate">oleh {hit.author}</div>
                      </div>
                    </div>

                    {layout === "detail" && (
                      <p className="text-[11px] text-stone-300/90 line-clamp-2 leading-relaxed">
                        {hit.description}
                      </p>
                    )}

                    <div className="mt-auto pt-2 border-t border-[#2a2a30] flex items-center justify-between gap-1.5">
                      <button
                        type="button"
                        onClick={() =>
                          api.openExternalUrl(
                            `https://modrinth.com/${modrinthPath}/${encodeURIComponent(hit.slug)}`
                          )
                        }
                        className="px-2 py-1 text-[10px] bg-[#16161c] hover:bg-[#23232e] border border-[#353542] text-stone-300 hover:text-emerald-300 inline-flex items-center gap-1"
                        title="Buka halaman di Modrinth"
                      >
                        <ExternalLink className="w-3 h-3" />
                        <span>Web</span>
                      </button>

                      <button
                        type="button"
                        disabled={installingSlug !== null}
                        onClick={() => handleInstall(hit)}
                        className={`px-2.5 py-1 text-[11px] inline-flex items-center gap-1 disabled:opacity-50 ${
                          already
                            ? "bg-[#1a2e18] hover:bg-[#223d1f] border border-emerald-700/60 text-emerald-300"
                            : "mc-small-green-btn text-white"
                        }`}
                      >
                        {busy ? (
                          <Loader2 className="w-3 h-3 animate-spin" />
                        ) : already ? (
                          <Check className="w-3 h-3" />
                        ) : (
                          <Download className="w-3 h-3" />
                        )}
                        <span>{busy ? "Mengunduh..." : already ? "Terpasang" : "Pasang"}</span>
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>

            {/* Pagination */}
            {totalHits > PAGE_SIZE && (
              <div className="pt-2 flex items-center justify-center gap-2 text-xs">
                <button
                  type="button"
                  disabled={currentPage <= 1 || searchLoading}
                  onClick={() => runSearch(searchQuery, currentPage - 1)}
                  className="px-2.5 py-1 bg-[#1b1b20] hover:bg-[#26262c] border border-[#3a3a42] text-stone-200 disabled:opacity-40"
                >
                  Prev
                </button>
                <span className="text-[11px] text-stone-400">
                  Halaman {currentPage} dari {totalPages.toLocaleString()} (
                  {totalHits.toLocaleString()} hasil)
                </span>
                <button
                  type="button"
                  disabled={currentPage >= totalPages || searchLoading}
                  onClick={() => runSearch(searchQuery, currentPage + 1)}
                  className="px-2.5 py-1 bg-[#1b1b20] hover:bg-[#26262c] border border-[#3a3a42] text-stone-200 disabled:opacity-40"
                >
                  Next
                </button>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}
