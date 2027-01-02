import {
  ArrowLeft,
  ArrowUpCircle,
  Check,
  CheckCircle2,
  Download,
  ExternalLink,
  FolderOpen,
  Layers,
  LayoutGrid,
  LayoutList,
  Loader2,
  Package,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  Share2,
  ShieldCheck,
  Sparkles,
  Tag,
  Trash2,
  WifiOff,
  X,
  XCircle,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../lib/api";
import type {
  FabricLoaderOption,
  InstalledModFile,
  InstanceProfile,
  LauncherConfig,
  ModCompatInfo,
  ModToggleItem,
  ModUpdateInfo,
  ModrinthSearchItem,
  ModrinthVersionItem,
  PendingModDependency,
  ResolvedModDependency,
} from "../types";
import { ModAuditModal, detectDuplicateModJars } from "./ModAuditModal";
import { PacksManagerPanel } from "./PacksManagerPanel";

interface ModsViewProps {
  config: LauncherConfig;
  instance: InstanceProfile;
  isOnline: boolean;
  isInstalled: boolean;
  onSelectInstance: (id: string) => void;
  onUpdateInstance: (id: string, patch: Partial<InstanceProfile>) => void;
  onConfigReplaced?: (cfg: LauncherConfig) => void;
  onBack: () => void;
  onLaunchInstance?: (id: string) => void;
}

type ModsSubTab = "recommended" | "browse" | "installed" | "resourcepacks" | "shaderpacks";
type ReleaseChannelFilter = "all" | "release" | "beta" | "alpha";
type LayoutMode = "compact" | "detail";
type TrackedStatusFilter = "all" | "enabled" | "disabled" | "updatable";

const MODRINTH_CATEGORIES = [
  { id: "all", label: "Semua" },
  { id: "optimization", label: "Optimization" },
  { id: "utility", label: "Utility" },
  { id: "adventure", label: "Adventure" },
  { id: "decoration", label: "Decoration" },
  { id: "equipment", label: "Equipment" },
  { id: "magic", label: "Magic" },
  { id: "technology", label: "Technology" },
  { id: "worldgen", label: "Worldgen" },
  { id: "mobs", label: "Mobs" },
  { id: "storage", label: "Storage" },
  { id: "food", label: "Food" },
  { id: "transportation", label: "Transport" },
  { id: "management", label: "Management" },
  { id: "social", label: "Social" },
] as const;

const PAGE_SIZE = 24;

interface VersionPickerTarget {
  mode: "change" | "add";
  listKind?: "default" | "extra";
  slug: string;
  name: string;
  description: string;
  category?: string | null;
  iconUrl: string | null;
  currentVersionId: string | null;
  currentVersionNumber: string | null;
  currentFilename: string | null;
}

interface DependencyModalTarget {
  parentSlug: string;
  parentName: string;
  deps: PendingModDependency[];
}

function openModrinthPage(slug: string) {
  const clean = slug.trim();
  if (!clean) return;
  api.openExternalUrl(`https://modrinth.com/mod/${encodeURIComponent(clean)}`);
}

function resolvedDepToPending(
  dep: ResolvedModDependency,
  status: "manual" | "skipped"
): PendingModDependency {
  return {
    project_id: dep.project_id,
    slug: dep.slug,
    name: dep.title,
    description: dep.description,
    icon_url: dep.icon_url,
    category: dep.category ?? null,
    version_id: dep.version_id ?? null,
    version_number: dep.version_number ?? null,
    filename: dep.filename ?? null,
    download_url: dep.download_url ?? null,
    status,
  };
}

// In-memory session caches so icons & compat info appear immediately when returning to Edit Mods.
const compatSessionCache = new Map<string, ModCompatInfo>();
const iconSessionCache = new Map<string, string>();

function compatCacheKey(mcVersion: string, slug: string): string {
  return `${mcVersion.trim().toLowerCase()}::${slug.trim().toLowerCase()}`;
}

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 KB";
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

function formatDateShort(iso: string): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleDateString("id-ID", {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
}

function findInstalledJarForMod(
  installedFiles: InstalledModFile[],
  modItem: ModToggleItem,
  compat?: ModCompatInfo
): InstalledModFile | null {
  const exactTargets = [modItem.filename, compat?.filename]
    .filter((f): f is string => Boolean(f && f.trim()))
    .map((f) => f.trim().toLowerCase());

  if (exactTargets.length > 0) {
    const hit = installedFiles.find((file) => {
      const lower = file.filename.toLowerCase();
      const base = lower.endsWith(".disabled") ? lower.slice(0, -".disabled".length) : lower;
      return exactTargets.includes(base);
    });
    if (hit) return hit;
  }

  const slugNorm = modItem.slug.toLowerCase().replace(/[^a-z0-9]/g, "");
  const nameNorm = modItem.name.toLowerCase().replace(/[^a-z0-9]/g, "");

  // Match exact mod_id extracted from fabric.mod.json / quilt.mod.json / mods.toml
  if (slugNorm.length > 0) {
    const byId = installedFiles.find((f) => {
      const idNorm = (f.mod_id ?? "").toLowerCase().replace(/[^a-z0-9]/g, "");
      return idNorm.length > 0 && idNorm === slugNorm;
    });
    if (byId) return byId;
  }

  // Fallback to filename prefix matching slug (avoiding sodium -> sodium-extra)
  const s = modItem.slug.toLowerCase();
  const compact = s.replace(/-/g, "");
  const byPrefix = installedFiles.find((f) => {
    const lower = f.filename.toLowerCase();
    if (lower === `${s}.jar` || lower === `${s}.jar.disabled`) return true;
    if (lower.startsWith(`${s}-extra`) || lower.startsWith(`${s}_extra`)) return false;
    return (
      lower.startsWith(`${s}-`) ||
      lower.startsWith(`${s}_`) ||
      lower.startsWith(`${compact}-`) ||
      lower.startsWith(`${compact}_`)
    );
  });
  if (byPrefix) return byPrefix;

  if (nameNorm.length >= 4) {
    const byNameId = installedFiles.find((f) => {
      const idNorm = (f.mod_id ?? "").toLowerCase().replace(/[^a-z0-9]/g, "");
      return idNorm.length >= 4 && idNorm === nameNorm;
    });
    if (byNameId) return byNameId;
  }

  return null;
}

function findTrackedModForFile(
  file: InstalledModFile,
  allTracked: ModToggleItem[]
): ModToggleItem | null {
  const lower = file.filename.toLowerCase();
  const base = lower.endsWith(".disabled") ? lower.slice(0, -".disabled".length) : lower;

  const exactByFilename = allTracked.find(
    (m) => m.filename && m.filename.trim().toLowerCase() === base
  );
  if (exactByFilename) return exactByFilename;

  const fileNorm = lower.replace(/\.jar(\.disabled)?$/, "").replace(/[^a-z0-9]/g, "");
  const idNorm = (file.mod_id ?? "").toLowerCase().replace(/[^a-z0-9]/g, "");
  if (idNorm.length > 0) {
    const byId = allTracked.find(
      (m) => m.slug.toLowerCase().replace(/[^a-z0-9]/g, "") === idNorm
    );
    if (byId) return byId;
  }

  return (
    allTracked.find((m) => {
      const s = m.slug.toLowerCase();
      const compact = s.replace(/[^a-z0-9]/g, "");
      const nameCompact = m.name.toLowerCase().replace(/[^a-z0-9]/g, "");
      if (lower.startsWith(`${s}-extra`) || lower.startsWith(`${s}_extra`)) return false;
      return (
        lower.startsWith(`${s}-`) ||
        lower.startsWith(`${s}_`) ||
        lower === `${s}.jar` ||
        lower === `${s}.jar.disabled` ||
        (compact.length >= 3 && fileNorm.startsWith(compact)) ||
        (nameCompact.length >= 4 && fileNorm.startsWith(nameCompact))
      );
    }) ?? null
  );
}

function formatDownloadCount(downloads: number): string {
  if (downloads >= 1_000_000) return `${(downloads / 1_000_000).toFixed(1)}M dl`;
  if (downloads >= 1_000) return `${(downloads / 1_000).toFixed(0)}k dl`;
  return `${downloads} dl`;
}

export function ModsView({
  config,
  instance,
  isOnline,
  isInstalled,
  onSelectInstance,
  onUpdateInstance,
  onConfigReplaced,
  onBack,
  onLaunchInstance,
}: ModsViewProps) {
  const [subTab, setSubTab] = useState<ModsSubTab>("recommended");
  const [fabricVersions, setFabricVersions] = useState<FabricLoaderOption[]>([]);
  const [fabricLoading, setFabricLoading] = useState(false);
  const [fabricError, setFabricError] = useState<string | null>(null);

  const [compatMap, setCompatMap] = useState<Record<string, ModCompatInfo>>({});
  const [compatLoading, setCompatLoading] = useState(false);

  const [searchQuery, setSearchQuery] = useState("");
  const [searchResults, setSearchResults] = useState<ModrinthSearchItem[]>([]);
  const [totalHits, setTotalHits] = useState(0);
  const [currentPage, setCurrentPage] = useState(1);
  const [selectedCategory, setSelectedCategory] = useState<string>("all");
  const [browseNavMode, setBrowseNavMode] = useState<"scroll" | "pages">(() => {
    try {
      return window.localStorage.getItem("pumpkin_mods_browse_nav") === "pages"
        ? "pages"
        : "scroll";
    } catch {
      return "scroll";
    }
  });
  const [searchLoading, setSearchLoading] = useState(false);
  const [searchLoadingMore, setSearchLoadingMore] = useState(false);
  const [searchHasMore, setSearchHasMore] = useState(true);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [recommendedLayout, setRecommendedLayout] = useState<LayoutMode>(() => {
    try {
      return window.localStorage.getItem("pumpkin_mods_layout_rec") === "compact"
        ? "compact"
        : "detail";
    } catch {
      return "detail";
    }
  });
  const [browseLayout, setBrowseLayout] = useState<LayoutMode>(() => {
    try {
      return window.localStorage.getItem("pumpkin_mods_layout_browse") === "detail"
        ? "detail"
        : "compact";
    } catch {
      return "compact";
    }
  });
  const [installedLayout, setInstalledLayout] = useState<LayoutMode>(() => {
    try {
      return window.localStorage.getItem("pumpkin_mods_layout_installed") === "compact"
        ? "compact"
        : "detail";
    } catch {
      return "detail";
    }
  });

  useEffect(() => {
    try {
      window.localStorage.setItem("pumpkin_mods_browse_nav", browseNavMode);
      window.localStorage.setItem("pumpkin_mods_layout_rec", recommendedLayout);
      window.localStorage.setItem("pumpkin_mods_layout_browse", browseLayout);
      window.localStorage.setItem("pumpkin_mods_layout_installed", installedLayout);
    } catch {
      // ignore storage errors
    }
  }, [browseNavMode, recommendedLayout, browseLayout, installedLayout]);
  const [pageInput, setPageInput] = useState("");
  const [scrollRows, setScrollRows] = useState(3);
  const browseScrollRef = useRef<HTMLDivElement | null>(null);
  const fetchedCategoriesRef = useRef<Set<string>>(new Set());
  const latestExtraModsRef = useRef<ModToggleItem[]>(instance.extra_modrinth_mods);
  const latestDefaultModsRef = useRef<ModToggleItem[]>(instance.default_mods);

  const [installedFiles, setInstalledFiles] = useState<InstalledModFile[]>([]);
  const latestInstalledFilesRef = useRef<InstalledModFile[]>([]);
  const [versionPicker, setVersionPicker] = useState<VersionPickerTarget | null>(null);

  const [updateMap, setUpdateMap] = useState<Record<string, ModUpdateInfo>>({});
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [updatingTarget, setUpdatingTarget] = useState<string | null>(null);
  const [rollingBackTarget, setRollingBackTarget] = useState<string | null>(null);
  const [updateStatusMsg, setUpdateStatusMsg] = useState<string | null>(null);

  const [depModalTarget, setDepModalTarget] = useState<DependencyModalTarget | null>(null);
  const [depNotice, setDepNotice] = useState<string | null>(null);
  const [downloadsDir, setDownloadsDir] = useState<string | null>(null);
  const [checkingDownloads, setCheckingDownloads] = useState(false);
  const isScanningDownloadsRef = useRef(false);

  const [trackedQuery, setTrackedQuery] = useState("");
  const [trackedStatus, setTrackedStatus] = useState<TrackedStatusFilter>("all");
  const [trackedCategory, setTrackedCategory] = useState<string>("all");
  const [installedQuery, setInstalledQuery] = useState("");
  const [installedStatus, setInstalledStatus] = useState<"all" | "enabled" | "disabled">("all");
  const [exportingPreset, setExportingPreset] = useState(false);
  const [auditModalOpen, setAuditModalOpen] = useState(false);

  const allTrackedMods = useMemo(
    () => [...instance.default_mods, ...instance.extra_modrinth_mods],
    [instance.default_mods, instance.extra_modrinth_mods]
  );

  const duplicateJarCount = useMemo(() => {
    const groups = detectDuplicateModJars(
      installedFiles,
      instance.minecraft_version,
      allTrackedMods,
      compatMap
    );
    return groups.reduce((acc, g) => acc + g.duplicates.length, 0);
  }, [installedFiles, instance.minecraft_version, allTrackedMods, compatMap]);

  const incompatibleEnabledCount = useMemo(
    () =>
      allTrackedMods.filter((m) => {
        if (!m.enabled) return false;
        const c = compatMap[m.slug];
        return Boolean(c && !c.compatible);
      }).length,
    [allTrackedMods, compatMap]
  );

  const newlyReleasedWaitingMods = useMemo(
    () =>
      allTrackedMods.filter(
        (m) =>
          !m.enabled &&
          m.waiting_for_mc_version === instance.minecraft_version &&
          Boolean(compatMap[m.slug]?.compatible)
      ),
    [allTrackedMods, compatMap, instance.minecraft_version]
  );

  const handleReenableReleasedMods = async (slugs: string[]) => {
    if (slugs.length === 0) return;
    const targetSet = new Set(slugs);
    const staleOldFiles: string[] = [];
    for (const m of allTrackedMods) {
      if (!targetSet.has(m.slug)) continue;
      const localFile = findInstalledJarForMod(installedFiles, m, compatMap[m.slug]);
      const targetFilename = compatMap[m.slug]?.filename;
      if (localFile && (!targetFilename || localFile.filename.toLowerCase() !== targetFilename.toLowerCase())) {
        staleOldFiles.push(localFile.filename);
      }
    }
    if (staleOldFiles.length > 0) {
      await api.cleanupModFiles(instance.id, staleOldFiles, null).catch(() => {});
    }
    const patch = (m: ModToggleItem): ModToggleItem => {
      if (!targetSet.has(m.slug)) return m;
      const info = compatMap[m.slug];
      return {
        ...m,
        enabled: true,
        waiting_for_mc_version: null,
        version_id: null,
        version_number: info?.version_number ?? null,
        filename: info?.filename ?? null,
      };
    };
    onUpdateInstance(instance.id, {
      default_mods: instance.default_mods.map(patch),
      extra_modrinth_mods: instance.extra_modrinth_mods.map(patch),
    });
    await refreshInstalled();
    setUpdateStatusMsg(
      `${slugs.length} mod yang sebelumnya menunggu rilis kini diaktifkan kembali untuk MC ${instance.minecraft_version} (akan diunduh otomatis saat PLAY).`
    );
  };

  const availableCategories = useMemo(() => {
    const set = new Set<string>();
    for (const m of allTrackedMods) {
      if (m.category && m.category.trim()) set.add(m.category.trim());
    }
    return Array.from(set).sort((a, b) => a.localeCompare(b));
  }, [allTrackedMods]);

  const matchesTrackedFilter = (m: ModToggleItem): boolean => {
    if (trackedStatus === "enabled" && !m.enabled) return false;
    if (trackedStatus === "disabled" && m.enabled) return false;
    if (trackedStatus === "updatable" && !updateMap[m.slug]?.has_update) return false;
    if (trackedCategory !== "all" && m.category !== trackedCategory) return false;
    const q = trackedQuery.trim().toLowerCase();
    if (q) {
      const hay = `${m.name} ${m.slug} ${m.category} ${m.description ?? ""}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  };

  const filteredDefaultMods = useMemo(
    () => instance.default_mods.filter(matchesTrackedFilter),
    [instance.default_mods, trackedQuery, trackedStatus, trackedCategory, updateMap]
  );

  const filteredExtraMods = useMemo(
    () => instance.extra_modrinth_mods.filter(matchesTrackedFilter),
    [instance.extra_modrinth_mods, trackedQuery, trackedStatus, trackedCategory, updateMap]
  );

  const filteredInstalledFiles = useMemo(() => {
    const q = installedQuery.trim().toLowerCase();
    return installedFiles.filter((file) => {
      if (installedStatus === "enabled" && !file.enabled) return false;
      if (installedStatus === "disabled" && file.enabled) return false;
      if (q) {
        const tracked = findTrackedModForFile(file, allTrackedMods);
        const hay = `${file.filename} ${file.mod_id ?? ""} ${tracked?.name ?? ""} ${
          tracked?.category ?? ""
        }`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [installedFiles, installedQuery, installedStatus, allTrackedMods]);

  const hasTrackedFilterActive =
    trackedQuery.trim().length > 0 || trackedStatus !== "all" || trackedCategory !== "all";

  const handleExportPreset = async () => {
    setExportingPreset(true);
    setUpdateStatusMsg(null);
    try {
      const res = await api.exportInstancePreset(instance.id, true);
      setUpdateStatusMsg(
        `Preset diekspor ke folder presets/: ${res.filename} (${res.mods_count} mod aktif, ${formatBytes(res.size_bytes)})`
      );
    } catch (err) {
      setUpdateStatusMsg(`Gagal export preset: ${String(err)}`);
    } finally {
      setExportingPreset(false);
    }
  };

  const hasManualPendingDeps = useMemo(
    () =>
      allTrackedMods.some((m) =>
        (m.pending_dependencies ?? []).some((d) => d.status === "manual")
      ),
    [allTrackedMods]
  );

  const trackedSlugsKey = useMemo(
    () =>
      [
        ...instance.default_mods.map((m) => m.slug),
        ...instance.extra_modrinth_mods.map((m) => m.slug),
      ]
        .sort()
        .join(","),
    [instance.default_mods, instance.extra_modrinth_mods]
  );

  const loadFabricVersions = async () => {
    setFabricLoading(true);
    setFabricError(null);
    try {
      const list = await api.fetchFabricLoaderVersions(instance.minecraft_version);
      setFabricVersions(list);
      if (list.length === 0) {
        setFabricError(`Belum ada rilis Fabric Loader untuk MC ${instance.minecraft_version}.`);
      }
    } catch (err) {
      setFabricError(String(err));
    } finally {
      setFabricLoading(false);
    }
  };

  const refreshInstalled = async () => {
    try {
      const files = await api.listInstalledMods(instance.id);
      setInstalledFiles(files);
    } catch {
      setInstalledFiles([]);
    }
  };

  const checkCompatibility = async (force = false) => {
    const slugs = Array.from(
      new Set([
        ...instance.default_mods.map((m) => m.slug),
        ...instance.extra_modrinth_mods.map((m) => m.slug),
      ])
    );
    if (slugs.length === 0) return;

    const cachedSnapshot: Record<string, ModCompatInfo> = {};
    const missing: string[] = [];
    for (const slug of slugs) {
      const hit = compatSessionCache.get(compatCacheKey(instance.minecraft_version, slug));
      if (!force && hit) {
        cachedSnapshot[slug] = hit;
      } else {
        missing.push(slug);
      }
    }

    if (Object.keys(cachedSnapshot).length > 0) {
      setCompatMap((prev) => ({ ...prev, ...cachedSnapshot }));
    }
    if (missing.length === 0 || !isOnline) {
      return;
    }

    setCompatLoading(true);
    try {
      const results = await api.checkModsCompat(missing, instance.minecraft_version);
      const next: Record<string, ModCompatInfo> = { ...cachedSnapshot };
      for (const item of results) {
        compatSessionCache.set(compatCacheKey(instance.minecraft_version, item.slug), item);
        if (item.icon_url) {
          iconSessionCache.set(item.slug.toLowerCase(), item.icon_url);
        }
        next[item.slug] = item;
      }
      setCompatMap((prev) => ({ ...prev, ...next }));
    } catch {
      // ignore transient offline/API errors
    } finally {
      setCompatLoading(false);
    }
  };

  const runSearch = async (
    queryOverride?: string,
    pageOverride = 1,
    categoryOverride?: string
  ) => {
    setSearchLoading(true);
    setSearchError(null);
    setSearchHasMore(true);
    setCurrentPage(pageOverride);
    if (browseScrollRef.current) {
      browseScrollRef.current.scrollLeft = 0;
    }
    const cat = categoryOverride ?? selectedCategory;
    const offset = (pageOverride - 1) * PAGE_SIZE;
    try {
      const page = await api.searchModrinth(
        queryOverride ?? searchQuery,
        instance.minecraft_version,
        cat === "all" ? undefined : cat,
        offset
      );
      for (const hit of page.hits) {
        if (hit.icon_url) {
          iconSessionCache.set(hit.slug.toLowerCase(), hit.icon_url);
        }
      }
      setSearchResults(page.hits);
      setTotalHits(page.total_hits);
      setSearchHasMore(offset + page.hits.length < page.total_hits && page.hits.length >= PAGE_SIZE);
    } catch (err) {
      setSearchError(String(err));
      setSearchResults([]);
      setTotalHits(0);
    } finally {
      setSearchLoading(false);
    }
  };

  const loadMoreSearch = async () => {
    if (
      browseNavMode !== "scroll" ||
      searchLoading ||
      searchLoadingMore ||
      !searchHasMore ||
      !isOnline
    ) {
      return;
    }
    setSearchLoadingMore(true);
    try {
      const page = await api.searchModrinth(
        searchQuery,
        instance.minecraft_version,
        selectedCategory === "all" ? undefined : selectedCategory,
        searchResults.length
      );
      setTotalHits(page.total_hits);
      for (const hit of page.hits) {
        if (hit.icon_url) {
          iconSessionCache.set(hit.slug.toLowerCase(), hit.icon_url);
        }
      }
      if (page.hits.length < PAGE_SIZE) {
        setSearchHasMore(false);
      }
      if (page.hits.length > 0) {
        setSearchResults((prev) => {
          const seen = new Set(prev.map((item) => item.project_id));
          const unique = page.hits.filter((item) => !seen.has(item.project_id));
          return [...prev, ...unique];
        });
      }
    } catch {
      setSearchHasMore(false);
    } finally {
      setSearchLoadingMore(false);
    }
  };

  // Reload per-instance state whenever selected instance or its MC version changes.
  useEffect(() => {
    setCompatMap({});
    setSearchResults([]);
    setTotalHits(0);
    setCurrentPage(1);
    setSearchHasMore(true);
    setVersionPicker(null);
    if (isOnline) {
      loadFabricVersions();
    } else {
      setFabricError(null);
    }
    refreshInstalled();
  }, [instance.id, instance.minecraft_version, isOnline]);

  // Automatically fetch Modrinth icons & compatible version numbers for all tracked mods
  useEffect(() => {
    checkCompatibility(false);
  }, [instance.id, instance.minecraft_version, trackedSlugsKey, isOnline]);

  // Redirect away from Browse if offline, and refresh local jars when viewing installed tab.
  useEffect(() => {
    if (!isOnline && subTab === "browse") {
      setSubTab("installed");
      return;
    }
    if (subTab === "installed") {
      refreshInstalled();
    }
  }, [subTab, instance.id, isOnline]);

  // Auto-load Modrinth search results whenever Browse tab is active or filters/nav mode change.
  useEffect(() => {
    if (subTab === "browse" && isOnline) {
      runSearch(searchQuery, 1, selectedCategory);
    }
  }, [subTab, instance.id, instance.minecraft_version, selectedCategory, browseNavMode, isOnline]);

  // Native non-passive wheel listener so vertical wheel inside horizontal Browse list
  // scrolls horizontally ONLY and never leaks vertical scroll to the outer page.
  useEffect(() => {
    const el = browseScrollRef.current;
    if (!el || subTab !== "browse" || browseNavMode !== "scroll") return;
    const handleWheel = (e: WheelEvent) => {
      if (Math.abs(e.deltaY) >= Math.abs(e.deltaX) && e.deltaY !== 0) {
        e.preventDefault();
        e.stopPropagation();
        let delta = e.deltaY;
        if (e.deltaMode === 1) delta *= 32;
        else if (e.deltaMode === 2) delta *= el.clientWidth;
        el.scrollLeft += delta;
      }
    };
    el.addEventListener("wheel", handleWheel, { passive: false });
    return () => {
      el.removeEventListener("wheel", handleWheel);
    };
  }, [subTab, browseNavMode, searchResults.length, browseLayout]);

  // Dynamically fill available vertical height in Scroll Kanan mode:
  // short/windowed screens show ~2-3 rows, tall/fullscreen fills down cleanly.
  useEffect(() => {
    if (subTab !== "browse" || browseNavMode !== "scroll") return;
    const calcRows = () => {
      const el = browseScrollRef.current;
      const top = el ? el.getBoundingClientRect().top : 300;
      const available = Math.max(240, window.innerHeight - top - 52);
      const cardH = browseLayout === "compact" ? 124 : 190;
      setScrollRows(Math.max(2, Math.floor(available / cardH)));
    };
    calcRows();
    const timer = window.setTimeout(calcRows, 60);
    window.addEventListener("resize", calcRows);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("resize", calcRows);
    };
  }, [subTab, browseNavMode, browseLayout, searchResults.length]);

  useEffect(() => {
    latestExtraModsRef.current = instance.extra_modrinth_mods;
  }, [instance.extra_modrinth_mods]);

  // Backfill real Modrinth categories for existing extra mods saved as generic "Modrinth".
  useEffect(() => {
    latestDefaultModsRef.current = instance.default_mods;
  }, [instance.default_mods]);

  useEffect(() => {
    latestInstalledFilesRef.current = installedFiles;
  }, [installedFiles]);

  useEffect(() => {
    api
      .getDownloadsDir()
      .then((dir) => setDownloadsDir(dir))
      .catch(() => {});
  }, []);

  useEffect(() => {
    setUpdateMap({});
    setUpdateStatusMsg(null);
    setDepModalTarget(null);
    setDepNotice(null);
  }, [instance.id, instance.minecraft_version]);

  useEffect(() => {
    if (!isOnline) return;
    const missing = instance.extra_modrinth_mods
      .filter(
        (m) =>
          (!m.category || m.category === "Modrinth") &&
          !fetchedCategoriesRef.current.has(`${instance.id}:${m.slug}`)
      )
      .map((m) => m.slug);
    if (missing.length === 0) return;
    for (const slug of missing) {
      fetchedCategoriesRef.current.add(`${instance.id}:${slug}`);
    }
    let cancelled = false;
    api
      .fetchModCategories(missing)
      .then((cats) => {
        if (cancelled || !cats) return;
        const current = latestExtraModsRef.current;
        let changed = false;
        const next = current.map((m) => {
          const resolved = cats[m.slug] ?? cats[m.slug.toLowerCase()];
          if (resolved && (!m.category || m.category === "Modrinth")) {
            changed = true;
            return { ...m, category: resolved };
          }
          return m;
        });
        if (changed) {
          latestExtraModsRef.current = next;
          onUpdateInstance(instance.id, { extra_modrinth_mods: next });
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [instance.id, instance.extra_modrinth_mods, isOnline]);

  const checkModUpdates = async () => {
    setCheckingUpdates(true);
    setUpdateStatusMsg(null);
    try {
      const list = await api.checkModUpdates(instance.id);
      const next: Record<string, ModUpdateInfo> = {};
      for (const info of list) {
        next[info.slug] = info;
      }
      setUpdateMap(next);
      const count = list.filter((i) => i.has_update).length;
      setUpdateStatusMsg(
        count > 0
          ? `Ditemukan ${count} mod yang bisa di-update.`
          : "Semua mod terpasang sudah versi terbaru!"
      );
    } catch (err) {
      setUpdateStatusMsg(`Gagal cek update: ${String(err)}`);
    } finally {
      setCheckingUpdates(false);
    }
  };

  const applyModUpdates = async (slugs: string[]) => {
    if (slugs.length === 0) return;
    setUpdatingTarget(slugs.length > 1 ? "__all__" : slugs[0]);
    setUpdateStatusMsg(null);
    try {
      const updatedCfg = await api.updateInstanceMods(instance.id, slugs);
      onConfigReplaced?.(updatedCfg);
      setUpdateMap((prev) => {
        const next = { ...prev };
        for (const s of slugs) {
          if (next[s]) {
            next[s] = {
              ...next[s],
              current_version_id: next[s].latest_version_id,
              current_version_number: next[s].latest_version_number,
              has_update: false,
            };
          }
        }
        return next;
      });
      await refreshInstalled();
      setUpdateStatusMsg(
        slugs.length > 1
          ? `Berhasil meng-update ${slugs.length} mod! Backup versi lama tersimpan jika butuh rollback.`
          : `Berhasil meng-update '${slugs[0]}'!`
      );
    } catch (err) {
      setUpdateStatusMsg(`Gagal update mod: ${String(err)}`);
    } finally {
      setUpdatingTarget(null);
    }
  };

  const rollbackMods = async (slugs: string[]) => {
    if (slugs.length === 0) return;
    setRollingBackTarget(slugs.length > 1 ? "__all__" : slugs[0]);
    setUpdateStatusMsg(null);
    try {
      const updatedCfg = await api.rollbackInstanceMods(instance.id, slugs);
      onConfigReplaced?.(updatedCfg);
      await refreshInstalled();
      setUpdateStatusMsg(
        slugs.length > 1
          ? `Berhasil mengembalikan ${slugs.length} mod ke versi sebelum update!`
          : `Berhasil mengembalikan '${slugs[0]}' ke versi sebelum update!`
      );
    } catch (err) {
      setUpdateStatusMsg(`Gagal rollback mod: ${String(err)}`);
    } finally {
      setRollingBackTarget(null);
    }
  };

  const patchTrackedModPendingDeps = (
    parentSlug: string,
    nextPending: PendingModDependency[],
    extraModsToAdd: ModToggleItem[] = []
  ) => {
    const defList = latestDefaultModsRef.current;
    const extList = latestExtraModsRef.current;

    const trackedSlugs = new Set([...defList.map((m) => m.slug), ...extList.map((m) => m.slug)]);
    const uniqueAdds = extraModsToAdd.filter((item) => {
      if (trackedSlugs.has(item.slug)) return false;
      trackedSlugs.add(item.slug);
      return true;
    });

    const isDefault = defList.some((m) => m.slug === parentSlug);
    const patch: Partial<InstanceProfile> = {};

    if (isDefault) {
      const nextDef = defList.map((m) =>
        m.slug === parentSlug ? { ...m, pending_dependencies: nextPending } : m
      );
      latestDefaultModsRef.current = nextDef;
      patch.default_mods = nextDef;
      if (uniqueAdds.length > 0) {
        const nextExt = [...extList, ...uniqueAdds];
        latestExtraModsRef.current = nextExt;
        patch.extra_modrinth_mods = nextExt;
      }
    } else {
      const nextExtBase = extList.map((m) =>
        m.slug === parentSlug ? { ...m, pending_dependencies: nextPending } : m
      );
      const nextExt = [...nextExtBase, ...uniqueAdds];
      latestExtraModsRef.current = nextExt;
      patch.extra_modrinth_mods = nextExt;
    }

    onUpdateInstance(instance.id, patch);
  };

  const scanDownloadsForManualDeps = async (showEmptyNotice = false, parentSlugOnly?: string) => {
    if (isScanningDownloadsRef.current) return;
    isScanningDownloadsRef.current = true;
    if (showEmptyNotice) setCheckingDownloads(true);

    try {
      const allNow = [...latestDefaultModsRef.current, ...latestExtraModsRef.current];
      const candidates = allNow.filter(
        (m) =>
          (!parentSlugOnly || m.slug === parentSlugOnly) &&
          (m.pending_dependencies ?? []).some((d) => d.status === "manual")
      );

      let importedCount = 0;
      const importedNames: string[] = [];

      for (const parentMod of candidates) {
        const currentPending = parentMod.pending_dependencies ?? [];
        const remaining: PendingModDependency[] = [];
        const addedItems: ModToggleItem[] = [];
        let changed = false;

        for (const dep of currentPending) {
          if (dep.status !== "manual") {
            remaining.push(dep);
            continue;
          }
          try {
            const importedFile = await api.importModFromDownloads(
              instance.id,
              dep.slug,
              dep.filename ?? null,
              true
            );
            if (importedFile) {
              changed = true;
              importedCount += 1;
              importedNames.push(`${dep.name} (${importedFile})`);
              const cleanName = importedFile.endsWith(".disabled")
                ? importedFile.slice(0, -".disabled".length)
                : importedFile;
              addedItems.push({
                slug: dep.slug,
                name: dep.name,
                description: dep.description ?? "",
                category: "Dependency",
                enabled: true,
                icon_url: dep.icon_url ?? null,
                version_id: dep.version_id ?? null,
                version_number: dep.version_number ?? null,
                filename: cleanName,
                pending_dependencies: [],
              });
            } else {
              remaining.push(dep);
            }
          } catch {
            remaining.push(dep);
          }
        }

        if (changed) {
          patchTrackedModPendingDeps(parentMod.slug, remaining, addedItems);
          setDepModalTarget((prev) => {
            if (!prev || prev.parentSlug !== parentMod.slug) return prev;
            if (remaining.length === 0) return null;
            return { ...prev, deps: remaining };
          });
        }
      }

      if (importedCount > 0) {
        await refreshInstalled();
        setDepNotice(
          `Berhasil mengambil ${importedCount} dependency dari Downloads ke folder mods/: ${importedNames.join(", ")}`
        );
      } else if (showEmptyNotice) {
        setDepNotice(
          `Belum ditemukan file .jar dependency yang lengkap di folder Downloads${downloadsDir ? ` (${downloadsDir})` : ""}.`
        );
      }
    } finally {
      isScanningDownloadsRef.current = false;
      if (showEmptyNotice) setCheckingDownloads(false);
    }
  };

  // Poll default Downloads folder while any mod is waiting for a manual dependency download.
  useEffect(() => {
    if (!hasManualPendingDeps) return;
    scanDownloadsForManualDeps(false);
    const id = window.setInterval(() => {
      scanDownloadsForManualDeps(false);
    }, 3000);
    return () => window.clearInterval(id);
  }, [hasManualPendingDeps, instance.id]);

  const handleDepAutoDownload = (parentSlug: string, deps: PendingModDependency[]) => {
    const newItems: ModToggleItem[] = deps.map((dep) => ({
      slug: dep.slug,
      name: dep.name,
      description: dep.description ?? "",
      category: "Dependency",
      enabled: true,
      icon_url: dep.icon_url ?? null,
      version_id: dep.version_id ?? null,
      version_number: dep.version_number ?? null,
      filename: dep.filename ?? null,
      pending_dependencies: [],
    }));
    patchTrackedModPendingDeps(parentSlug, [], newItems);
    setDepModalTarget(null);
    setDepNotice(
      `Dependency wajib ditambahkan otomatis (akan diunduh saat PLAY): ${deps.map((d) => d.name).join(", ")}`
    );
  };

  const handleDepManualDownload = (parentSlug: string, deps: PendingModDependency[]) => {
    const marked: PendingModDependency[] = deps.map((dep) => ({ ...dep, status: "manual" }));
    patchTrackedModPendingDeps(parentSlug, marked);
    for (const dep of marked) {
      const targetUrl =
        dep.download_url && dep.download_url.startsWith("https://")
          ? dep.download_url
          : `https://modrinth.com/mod/${encodeURIComponent(dep.slug)}/versions`;
      api.openExternalUrl(targetUrl);
    }
    setDepModalTarget((prev) =>
      prev && prev.parentSlug === parentSlug ? { ...prev, deps: marked } : prev
    );
    setDepNotice(
      `Membuka link download manual untuk ${marked.length} dependency. File .jar di folder Downloads akan dipindahkan otomatis ke mods/ instance begitu selesai diunduh.`
    );
  };

  const handleDepSkip = (parentSlug: string, deps: PendingModDependency[]) => {
    const marked: PendingModDependency[] = deps.map((dep) => ({ ...dep, status: "skipped" }));
    patchTrackedModPendingDeps(parentSlug, marked);
    setDepModalTarget(null);
    setDepNotice(
      `Dependency dilewati untuk sementara. Kamu bisa membukanya lagi lewat tombol "Dep" di kartu mod tersebut.`
    );
  };

  const openDependencyModalForMod = (modItem: ModToggleItem) => {
    const pending = modItem.pending_dependencies ?? [];
    if (pending.length === 0) return;
    setDepModalTarget({
      parentSlug: modItem.slug,
      parentName: modItem.name,
      deps: pending,
    });
  };

  const toggleDefaultMod = (slug: string) => {
    const c = compatMap[slug];
    const updated = instance.default_mods.map((m) => {
      if (m.slug !== slug) return m;
      const nextEnabled = !m.enabled;
      return {
        ...m,
        enabled: nextEnabled,
        waiting_for_mc_version: nextEnabled
          ? null
          : c && !c.compatible
          ? instance.minecraft_version
          : m.waiting_for_mc_version ?? null,
      };
    });
    onUpdateInstance(instance.id, { default_mods: updated });
  };

  const enableAllRecommended = () => {
    const updated = instance.default_mods.map((m) => ({ ...m, enabled: true }));
    onUpdateInstance(instance.id, { default_mods: updated });
  };

  const findTrackedMod = (
    slug: string
  ): { listKind: "default" | "extra"; item: ModToggleItem } | null => {
    const def = instance.default_mods.find((m) => m.slug === slug);
    if (def) return { listKind: "default", item: def };
    const ext = instance.extra_modrinth_mods.find((m) => m.slug === slug);
    if (ext) return { listKind: "extra", item: ext };
    return null;
  };

  const resolveModIcon = (
    modItem: ModToggleItem,
    localFile?: InstalledModFile | null
  ): string | null =>
    localFile?.icon_data_url ||
    modItem.icon_url ||
    compatMap[modItem.slug]?.icon_url ||
    iconSessionCache.get(modItem.slug.toLowerCase()) ||
    null;

  const addExtraMod = async (
    hit: Pick<ModrinthSearchItem, "slug" | "title" | "description" | "icon_url" | "category">,
    chosenVersion?: ModrinthVersionItem | null
  ) => {
    if (findTrackedMod(hit.slug)) return;
    const item: ModToggleItem = {
      slug: hit.slug,
      name: hit.title,
      description: hit.description,
      category: hit.category || "Modrinth",
      enabled: true,
      icon_url: hit.icon_url ?? iconSessionCache.get(hit.slug.toLowerCase()) ?? null,
      version_id: chosenVersion ? chosenVersion.id : null,
      version_number: chosenVersion ? chosenVersion.version_number : null,
      filename: chosenVersion?.filename ?? null,
      pending_dependencies: [],
    };
    const nextExtra = [...latestExtraModsRef.current, item];
    latestExtraModsRef.current = nextExtra;
    onUpdateInstance(instance.id, {
      extra_modrinth_mods: nextExtra,
    });

    if (!isOnline) return;
    try {
      const deps = await api.resolveModDependencies(hit.slug, instance.minecraft_version);
      const trackedSlugs = new Set([
        ...latestDefaultModsRef.current.map((m) => m.slug.toLowerCase()),
        ...latestExtraModsRef.current.map((m) => m.slug.toLowerCase()),
      ]);
      const installedNow = latestInstalledFilesRef.current;

      const missingDeps = deps.filter((dep) => {
        if (trackedSlugs.has(dep.slug.toLowerCase())) return false;
        const alreadyOnDisk = findInstalledJarForMod(installedNow, {
          slug: dep.slug,
          name: dep.title,
          description: dep.description,
          category: "Dependency",
          enabled: true,
          filename: dep.filename ?? null,
        });
        return !alreadyOnDisk;
      });

      if (missingDeps.length > 0) {
        setDepModalTarget({
          parentSlug: hit.slug,
          parentName: hit.title,
          deps: missingDeps.map((d) => resolvedDepToPending(d, "skipped")),
        });
      }
    } catch {
      // Dependency lookup is best-effort.
    }
  };

  const toggleExtraMod = (slug: string) => {
    const c = compatMap[slug];
    const updated = instance.extra_modrinth_mods.map((m) => {
      if (m.slug !== slug) return m;
      const nextEnabled = !m.enabled;
      return {
        ...m,
        enabled: nextEnabled,
        waiting_for_mc_version: nextEnabled
          ? null
          : c && !c.compatible
          ? instance.minecraft_version
          : m.waiting_for_mc_version ?? null,
      };
    });
    onUpdateInstance(instance.id, { extra_modrinth_mods: updated });
  };

  const removeExtraMod = (slug: string) => {
    onUpdateInstance(instance.id, {
      extra_modrinth_mods: instance.extra_modrinth_mods.filter((m) => m.slug !== slug),
    });
  };

  const openChangeVersionModal = (listKind: "default" | "extra", modItem: ModToggleItem) => {
    setVersionPicker({
      mode: "change",
      listKind,
      slug: modItem.slug,
      name: modItem.name,
      description: modItem.description,
      iconUrl: resolveModIcon(modItem),
      currentVersionId: modItem.version_id ?? null,
      currentVersionNumber: modItem.version_number ?? null,
      currentFilename: modItem.filename ?? null,
    });
  };

  const openAddWithVersionModal = (hit: ModrinthSearchItem) => {
    const tracked = findTrackedMod(hit.slug);
    if (tracked) {
      openChangeVersionModal(tracked.listKind, tracked.item);
      return;
    }
    setVersionPicker({
      mode: "add",
      slug: hit.slug,
      name: hit.title,
      description: hit.description,
      category: hit.category ?? null,
      iconUrl: hit.icon_url ?? null,
      currentVersionId: null,
      currentVersionNumber: null,
      currentFilename: null,
    });
  };

  const handleConfirmVersionPick = async (
    chosen: ModrinthVersionItem | null,
    allKnownFilenames: string[]
  ) => {
    const target = versionPicker;
    if (!target) return;

    if (target.mode === "add") {
      addExtraMod(
        {
          slug: target.slug,
          title: target.name,
          description: target.description,
          category: target.category ?? null,
          icon_url: target.iconUrl,
        },
        chosen
      );
      setVersionPicker(null);
      return;
    }

    const patchItem = (m: ModToggleItem): ModToggleItem =>
      m.slug === target.slug
        ? {
            ...m,
            icon_url: m.icon_url || target.iconUrl,
            version_id: chosen ? chosen.id : null,
            version_number: chosen ? chosen.version_number : null,
            filename: chosen?.filename ?? null,
          }
        : m;

    if (target.listKind === "default") {
      onUpdateInstance(instance.id, {
        default_mods: instance.default_mods.map(patchItem),
      });
    } else {
      onUpdateInstance(instance.id, {
        extra_modrinth_mods: instance.extra_modrinth_mods.map(patchItem),
      });
    }

    const staleSet = new Set<string>(allKnownFilenames);
    if (target.currentFilename) staleSet.add(target.currentFilename);
    const compatFilename = compatMap[target.slug]?.filename;
    if (compatFilename) staleSet.add(compatFilename);

    const keepFile = chosen?.filename ?? (chosen === null ? compatFilename ?? null : null);
    if (staleSet.size > 0) {
      try {
        const refreshed = await api.cleanupModFiles(
          instance.id,
          Array.from(staleSet),
          keepFile
        );
        setInstalledFiles(refreshed);
      } catch {
        // ignore cleanup errors
      }
    }

    setVersionPicker(null);
  };

  const toggleDiskFile = async (filename: string, enable: boolean) => {
    const updated = await api.toggleInstalledMod(instance.id, filename, enable);
    setInstalledFiles(updated);
  };

  const deleteDiskFile = async (filename: string) => {
    const updated = await api.deleteInstalledMod(instance.id, filename);
    setInstalledFiles(updated);
  };

  return (
    <div className="flex-1 overflow-y-auto p-6 space-y-4">
      {/* Per-Instance Editor Header (Embedded Inside Instances Menu) */}
      <div className="mc-card p-3.5 border-l-[3px] border-l-orange-500 flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2.5 text-xs">
          <button
            type="button"
            onClick={onBack}
            className="px-3 py-1.5 bg-[#2a2a32] hover:bg-[#363640] border border-[#444450] text-white inline-flex items-center gap-1.5 transition-colors"
          >
            <ArrowLeft className="w-3.5 h-3.5" />
            <span>Kembali ke Instances</span>
          </button>
          <span className="text-stone-600">|</span>
          <Layers className="w-4 h-4 text-orange-400" />
          <span className="text-stone-400">EDIT MODS:</span>
          <select
            value={instance.id}
            onChange={(e) => onSelectInstance(e.target.value)}
            className="bg-[#141417] border border-[#3c3c45] px-3 py-1.5 text-white outline-none focus:border-[#46a832]"
          >
            {config.instances
              .filter((inst) => inst.edition === "Java")
              .map((inst) => (
                <option key={inst.id} value={inst.id}>
                  {inst.name} (MC {inst.minecraft_version} • {inst.loader_mode})
                </option>
              ))}
          </select>
          <span className="text-[11px] text-stone-500 font-mono">
            instances/{instance.id}/mods/
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={exportingPreset}
            onClick={handleExportPreset}
            title="Export instance & daftar mod sebagai file .mrpack ke folder presets/ Pumpkin Launcher"
            className="px-3 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3f3f48] text-stone-100 inline-flex items-center gap-1.5 disabled:opacity-40"
          >
            <Share2 className="w-3.5 h-3.5 text-sky-400" />
            <span>{exportingPreset ? "Mengekspor..." : "Export Preset"}</span>
          </button>
          <button
            type="button"
            onClick={() => api.openFolder("mods", instance.id)}
            className="px-3 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3f3f48] text-stone-100 inline-flex items-center gap-1.5"
          >
            <FolderOpen className="w-3.5 h-3.5 text-orange-400" />
            <span>Buka Folder mods/</span>
          </button>
          {onLaunchInstance && (
            <button
              type="button"
              data-sfx="play"
              disabled={!isOnline && !isInstalled}
              title={
                !isOnline && !isInstalled
                  ? "Mode Offline: butuh internet untuk mengunduh instance ini pertama kali"
                  : undefined
              }
              onClick={() => onLaunchInstance(instance.id)}
              className="mc-small-green-btn px-3.5 py-1.5 text-xs text-white inline-flex items-center gap-1.5 disabled:opacity-40"
            >
              <Play className="w-3.5 h-3.5 fill-current" />
              <span>{!isOnline ? "Play Offline" : "Play Instance"}</span>
            </button>
          )}
        </div>
      </div>

      {/* Loader & Fabric Control Card (Scoped to Selected Instance) */}
      <div className="mc-card p-4 flex flex-wrap items-center justify-between gap-4">
        <div className="flex flex-wrap items-center gap-3">
          <span className="text-xs text-stone-400">MOD LOADER:</span>
          <div className="inline-flex border border-[#3a3a42] bg-[#151518]">
            {(["Fabric", "Vanilla"] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                onClick={() => onUpdateInstance(instance.id, { loader_mode: mode })}
                className={`px-3.5 py-1.5 text-xs transition-colors ${
                  instance.loader_mode === mode
                    ? "bg-[#3a8626] text-white"
                    : "text-stone-300 hover:bg-[#26262c]"
                }`}
              >
                {mode}
              </button>
            ))}
          </div>

          {instance.loader_mode === "Fabric" && (
            <div className="flex items-center gap-2">
              <span className="text-xs text-stone-400">Fabric Loader:</span>
              <select
                value={instance.fabric_loader_version}
                onChange={(e) =>
                  onUpdateInstance(instance.id, { fabric_loader_version: e.target.value })
                }
                className="bg-[#151518] border border-[#3a3a42] px-2.5 py-1.5 text-xs text-stone-100 outline-none"
              >
                <option value="">Auto (Latest Stable)</option>
                {fabricVersions.map((v) => (
                  <option key={v.version} value={v.version}>
                    {v.version} {v.stable ? "(Stable)" : "(Beta)"}
                  </option>
                ))}
              </select>
              <button
                type="button"
                onClick={loadFabricVersions}
                disabled={fabricLoading || !isOnline}
                className="p-1.5 bg-[#26262c] hover:bg-[#32323a] border border-[#3d3d45] text-stone-200 disabled:opacity-40"
                title={
                  isOnline
                    ? "Refresh daftar Fabric Loader"
                    : "Butuh internet untuk memuat daftar Fabric Loader"
                }
              >
                <RefreshCw className={`w-3.5 h-3.5 ${fabricLoading ? "animate-spin" : ""}`} />
              </button>
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => setAuditModalOpen(true)}
            disabled={instance.loader_mode === "Vanilla"}
            title="Cek file .jar duplikat, mod yang belum rilis di MC ini, dan update tersedia sekaligus"
            className={`px-3 py-1.5 text-xs border inline-flex items-center gap-1.5 disabled:opacity-40 ${
              duplicateJarCount > 0 || incompatibleEnabledCount > 0
                ? "bg-amber-950/75 hover:bg-amber-900/80 border-amber-500/80 text-amber-100"
                : "bg-[#1a222c] hover:bg-[#222d3a] border-sky-600/60 text-sky-200"
            }`}
          >
            <ShieldCheck className="w-3.5 h-3.5" />
            <span>Audit &amp; Bereskan Mod</span>
            {duplicateJarCount + incompatibleEnabledCount > 0 && (
              <span className="px-1.5 py-0.2 bg-red-600 text-white text-[10px] font-semibold">
                {duplicateJarCount + incompatibleEnabledCount}
              </span>
            )}
          </button>

          <button
            type="button"
            onClick={checkModUpdates}
            disabled={checkingUpdates || !isOnline || instance.loader_mode === "Vanilla"}
            title={
              isOnline ? "Periksa apakah ada update mod terbaru di Modrinth" : "Butuh internet"
            }
            className="px-3 py-1.5 text-xs bg-[#1e2d1d] hover:bg-[#273d25] border border-[#46a832]/60 text-emerald-200 inline-flex items-center gap-1.5 disabled:opacity-40"
          >
            <ArrowUpCircle className={`w-3.5 h-3.5 ${checkingUpdates ? "animate-spin" : ""}`} />
            <span>{checkingUpdates ? "Mengecek..." : "Cek Update Mod"}</span>
          </button>

          <button
            type="button"
            onClick={() => checkCompatibility(true)}
            disabled={compatLoading || !isOnline}
            title={isOnline ? undefined : "Butuh internet untuk cek kompatibilitas Modrinth"}
            className="px-3 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3f3f48] text-stone-100 inline-flex items-center gap-1.5 disabled:opacity-40"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${compatLoading ? "animate-spin" : ""}`} />
            <span>Cek Versi MC {instance.minecraft_version}</span>
          </button>
        </div>
      </div>

      {!isOnline && (
        <div className="bg-red-950/60 border border-red-700/70 px-4 py-2.5 text-xs text-red-200 flex items-center gap-2">
          <WifiOff className="w-4 h-4 text-red-400 shrink-0" />
          <span>
            <b>Mode Offline:</b> Pencarian Modrinth &amp; pemilihan versi online dinonaktifkan.
            Kamu tetap bisa mengaktifkan, menonaktifkan, atau menghapus file mod lokal di tab{" "}
            <b>File di mods/</b>.
          </span>
        </div>
      )}

      {fabricError && instance.loader_mode === "Fabric" && (
        <div className="bg-amber-950/60 border border-amber-700/70 px-4 py-2.5 text-xs text-amber-200">
          ⚠ {fabricError} Ubah versi Minecraft instance ini di tab <b>Instances</b> atau beralih ke{" "}
          <b>Vanilla</b>.
        </div>
      )}

      {instance.loader_mode === "Fabric" && newlyReleasedWaitingMods.length > 0 && (
        <div className="bg-emerald-950/70 border border-emerald-500/75 px-4 py-2.5 text-xs text-emerald-100 flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <Sparkles className="w-4 h-4 text-emerald-400 shrink-0" />
            <span>
              <b>Kabar Baik!</b>{" "}
              <b>
                {newlyReleasedWaitingMods.map((m) => m.name).slice(0, 4).join(", ")}
                {newlyReleasedWaitingMods.length > 4
                  ? ` +${newlyReleasedWaitingMods.length - 4} lainnya`
                  : ""}
              </b>{" "}
              yang sebelumnya belum rilis kini <b>sudah tersedia untuk MC {instance.minecraft_version}</b>!
            </span>
          </div>
          <button
            type="button"
            onClick={() => handleReenableReleasedMods(newlyReleasedWaitingMods.map((m) => m.slug))}
            className="mc-small-green-btn px-3 py-1 text-xs text-white inline-flex items-center gap-1.5 shrink-0"
          >
            <CheckCircle2 className="w-3.5 h-3.5" />
            <span>Aktifkan Kembali ({newlyReleasedWaitingMods.length})</span>
          </button>
        </div>
      )}

      {instance.loader_mode === "Fabric" &&
        (duplicateJarCount > 0 || incompatibleEnabledCount > 0) && (
          <div className="bg-amber-950/70 border border-amber-500/75 px-4 py-2.5 text-xs text-amber-100 flex flex-wrap items-center justify-between gap-2">
            <div>
              <b>Perhatian Mod MC {instance.minecraft_version}:</b>{" "}
              {duplicateJarCount > 0 && (
                <span>
                  Terdeteksi <b>{duplicateJarCount} file .jar duplikat</b> di folder{" "}
                  <code>mods/</code>
                </span>
              )}
              {duplicateJarCount > 0 && incompatibleEnabledCount > 0 && <span> &amp; </span>}
              {incompatibleEnabledCount > 0 && (
                <span>
                  <b>{incompatibleEnabledCount} mod aktif</b> belum rilis untuk MC{" "}
                  {instance.minecraft_version}
                </span>
              )}
              . Ini bisa membuat Fabric gagal jalan.
            </div>
            <button
              type="button"
              onClick={() => setAuditModalOpen(true)}
              className="mc-small-green-btn px-3 py-1 text-xs text-white inline-flex items-center gap-1.5 shrink-0"
            >
              <ShieldCheck className="w-3.5 h-3.5" />
              <span>Lihat &amp; Bereskan</span>
            </button>
          </div>
        )}

      {/* ATLauncher-style Sub-Tabs */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[#323238]">
        <div className="flex flex-wrap items-center gap-1">
          {(
            [
              [
                "recommended",
                `Default Mods (${instance.default_mods.filter((m) => m.enabled).length}/${instance.default_mods.length})`,
              ],
              ["browse", "Cari Modrinth"],
              ["installed", `File di mods/ (${installedFiles.length})`],
              ["resourcepacks", "Resource Packs"],
              ["shaderpacks", "Shader Packs"],
            ] as const
          ).map(([id, label]) => {
            const disabled = id === "browse" && !isOnline;
            return (
              <button
                key={id}
                type="button"
                disabled={disabled}
                title={disabled ? "Butuh internet untuk mencari mod di Modrinth" : undefined}
                onClick={() => setSubTab(id)}
                className={`px-3.5 py-2 text-xs border-b-2 transition-colors disabled:opacity-40 disabled:cursor-not-allowed ${
                  subTab === id
                    ? "border-[#46a832] text-white bg-[#222226]"
                    : "border-transparent text-stone-400 hover:text-stone-200"
                }`}
              >
                {label}
                {disabled ? " (Offline)" : ""}
              </button>
            );
          })}
        </div>

        {subTab === "recommended" && (() => {
          const updatableSlugs = allTrackedMods
            .filter((m) => updateMap[m.slug]?.has_update)
            .map((m) => m.slug);
          const rollbackableSlugs = allTrackedMods
            .filter((m) => m.previous_filename || m.previous_version_id)
            .map((m) => m.slug);
          return (
            <div className="flex flex-wrap items-center gap-2">
              {updatableSlugs.length > 0 && (
                <button
                  type="button"
                  disabled={updatingTarget !== null}
                  onClick={() => applyModUpdates(updatableSlugs)}
                  className="mc-small-green-btn px-2.5 py-1 text-xs text-white inline-flex items-center gap-1.5 disabled:opacity-50"
                >
                  <ArrowUpCircle className="w-3.5 h-3.5" />
                  <span>
                    {updatingTarget === "__all__"
                      ? "Mengupdate..."
                      : `Update Semua (${updatableSlugs.length})`}
                  </span>
                </button>
              )}
              {rollbackableSlugs.length > 0 && (
                <button
                  type="button"
                  disabled={rollingBackTarget !== null}
                  onClick={() => rollbackMods(rollbackableSlugs)}
                  className="px-2.5 py-1 text-xs bg-amber-950/70 hover:bg-amber-900/70 border border-amber-600/60 text-amber-200 inline-flex items-center gap-1.5 disabled:opacity-50"
                >
                  <RotateCcw className="w-3.5 h-3.5" />
                  <span>
                    {rollingBackTarget === "__all__"
                      ? "Mengembalikan..."
                      : `Rollback Semua (${rollbackableSlugs.length})`}
                  </span>
                </button>
              )}
              <button
                type="button"
                onClick={enableAllRecommended}
                className="text-xs text-emerald-400 hover:text-emerald-300 px-2 py-1"
              >
                Aktifkan Semua Default
              </button>
              <LayoutModeToggle
                value={recommendedLayout}
                onChange={setRecommendedLayout}
                title="Ubah tampilan Default & Mod Tambahan"
              />
            </div>
          );
        })()}
      </div>

      {updateStatusMsg && (
        <div className="bg-[#1b2220] border border-[#3a5242] px-4 py-2 text-xs text-emerald-200 flex items-center justify-between gap-2">
          <span>{updateStatusMsg}</span>
          <div className="flex items-center gap-2 shrink-0">
            {updateStatusMsg.includes("presets/") && (
              <button
                type="button"
                onClick={() => api.openFolder("presets")}
                className="px-2 py-0.5 bg-emerald-900/70 hover:bg-emerald-800 border border-emerald-600/70 text-[11px] text-emerald-100 inline-flex items-center gap-1"
              >
                <FolderOpen className="w-3 h-3" />
                <span>Buka presets/</span>
              </button>
            )}
            <button
              type="button"
              onClick={() => setUpdateStatusMsg(null)}
              className="text-stone-400 hover:text-white text-xs"
            >
              ✕
            </button>
          </div>
        </div>
      )}

      {depNotice && (
        <div className="bg-sky-950/60 border border-sky-700/70 px-4 py-2 text-xs text-sky-100 flex items-center justify-between gap-2">
          <span>{depNotice}</span>
          <div className="flex items-center gap-2 shrink-0">
            {hasManualPendingDeps && (
              <button
                type="button"
                onClick={() => scanDownloadsForManualDeps(true)}
                disabled={checkingDownloads}
                className="px-2 py-0.5 bg-sky-900/70 hover:bg-sky-800 border border-sky-600/70 text-[11px] text-sky-100 disabled:opacity-50"
              >
                {checkingDownloads ? "Mengecek..." : "Cek Downloads"}
              </button>
            )}
            <button
              type="button"
              onClick={() => setDepNotice(null)}
              className="text-sky-300 hover:text-white text-xs"
            >
              ✕
            </button>
          </div>
        </div>
      )}

      {/* Sub-Tab 1: Default Recommended Mods + User Added Modrinth Mods */}
      {subTab === "recommended" && (
        <div className="space-y-4">
          {/* Search & Filter Toolbar for Installed/Tracked Mods */}
          <div className="mc-card p-3 flex flex-wrap items-center gap-2 text-xs">
            <div className="flex-1 min-w-[200px] flex items-center gap-2 bg-[#141418] border border-[#34343e] px-2.5 py-1.5">
              <Search className="w-3.5 h-3.5 text-stone-400 shrink-0" />
              <input
                type="text"
                value={trackedQuery}
                onChange={(e) => setTrackedQuery(e.target.value)}
                placeholder={`Cari di ${allTrackedMods.length} mod terpasang (nama, slug, kategori)...`}
                className="bg-transparent text-xs text-white w-full outline-none"
              />
              {trackedQuery && (
                <button
                  type="button"
                  onClick={() => setTrackedQuery("")}
                  className="text-stone-400 hover:text-white"
                  title="Hapus pencarian"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              )}
            </div>

            <div className="inline-flex border border-[#34343e] bg-[#141418] text-[11px] shrink-0">
              {(
                [
                  ["all", "Semua"],
                  ["enabled", "Aktif"],
                  ["disabled", "Nonaktif"],
                  [
                    "updatable",
                    `Update${
                      Object.values(updateMap).filter((u) => u.has_update).length > 0
                        ? ` (${Object.values(updateMap).filter((u) => u.has_update).length})`
                        : ""
                    }`,
                  ],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => setTrackedStatus(id)}
                  className={`px-2.5 py-1.5 transition-colors ${
                    trackedStatus === id
                      ? "bg-[#3a8626] text-white"
                      : "text-stone-400 hover:text-white"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>

            <select
              value={trackedCategory}
              onChange={(e) => setTrackedCategory(e.target.value)}
              className="bg-[#141418] border border-[#34343e] px-2.5 py-1.5 text-xs text-stone-200 outline-none focus:border-[#46a832]"
            >
              <option value="all">Semua Kategori</option>
              {availableCategories.map((cat) => (
                <option key={cat} value={cat}>
                  {cat}
                </option>
              ))}
            </select>

            {hasTrackedFilterActive && (
              <div className="flex items-center gap-2 text-[11px] text-stone-400">
                <span>
                  {filteredDefaultMods.length + filteredExtraMods.length}/{allTrackedMods.length}
                </span>
                <button
                  type="button"
                  onClick={() => {
                    setTrackedQuery("");
                    setTrackedStatus("all");
                    setTrackedCategory("all");
                  }}
                  className="text-orange-300 hover:text-orange-200 underline"
                >
                  Reset
                </button>
              </div>
            )}
          </div>

          {filteredDefaultMods.length === 0 && filteredExtraMods.length === 0 ? (
            <div className="mc-card p-6 text-center text-xs text-stone-400">
              Tidak ada mod yang cocok dengan filter saat ini.
            </div>
          ) : (
            <div className="space-y-5">
              {filteredDefaultMods.length > 0 && (
                <div
                  className={
                    recommendedLayout === "compact"
                      ? "grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 gap-2.5"
                      : "grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3"
                  }
                >
                  {filteredDefaultMods.map((modItem) => {
                    const compat = compatMap[modItem.slug];
                    const upd = updateMap[modItem.slug];
                    const localFile = findInstalledJarForMod(installedFiles, modItem, compat);
                    return (
                      <TrackedModCard
                        key={modItem.slug}
                        modItem={modItem}
                        variant="default"
                        layout={recommendedLayout}
                        mcVersion={instance.minecraft_version}
                        iconUrl={resolveModIcon(modItem, localFile)}
                        compat={compat}
                        compatLoading={compatLoading}
                        installedFile={localFile}
                        updateInfo={upd}
                        updating={updatingTarget === modItem.slug}
                        rollingBack={rollingBackTarget === modItem.slug}
                        actionBusy={updatingTarget !== null || rollingBackTarget !== null}
                        isOnline={isOnline}
                        onToggle={() => toggleDefaultMod(modItem.slug)}
                        onChangeVersion={() => openChangeVersionModal("default", modItem)}
                        onUpdate={() => applyModUpdates([modItem.slug])}
                        onRollback={() => rollbackMods([modItem.slug])}
                        onOpenDeps={() => openDependencyModalForMod(modItem)}
                      />
                    );
                  })}
                </div>
              )}

              {filteredExtraMods.length > 0 && (
                <div className="space-y-2.5">
                  <div className="flex items-center justify-between text-xs">
                    <span className="text-orange-400 tracking-wider">
                      MOD TAMBAHAN UNTUK {instance.name.toUpperCase()} ({filteredExtraMods.length}
                      {hasTrackedFilterActive ? `/${instance.extra_modrinth_mods.length}` : ""})
                    </span>
                  </div>
                  <div
                    className={
                      recommendedLayout === "compact"
                        ? "grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 gap-2.5"
                        : "grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3"
                    }
                  >
                    {filteredExtraMods.map((modItem) => {
                      const compat = compatMap[modItem.slug];
                      const upd = updateMap[modItem.slug];
                      const localFile = findInstalledJarForMod(installedFiles, modItem, compat);
                      return (
                        <TrackedModCard
                          key={modItem.slug}
                          modItem={modItem}
                          variant="extra"
                          layout={recommendedLayout}
                          mcVersion={instance.minecraft_version}
                          iconUrl={resolveModIcon(modItem, localFile)}
                          compat={compat}
                          compatLoading={compatLoading}
                          installedFile={localFile}
                          updateInfo={upd}
                          updating={updatingTarget === modItem.slug}
                          rollingBack={rollingBackTarget === modItem.slug}
                          actionBusy={updatingTarget !== null || rollingBackTarget !== null}
                          isOnline={isOnline}
                          onToggle={() => toggleExtraMod(modItem.slug)}
                          onChangeVersion={() => openChangeVersionModal("extra", modItem)}
                          onUpdate={() => applyModUpdates([modItem.slug])}
                          onRollback={() => rollbackMods([modItem.slug])}
                          onOpenDeps={() => openDependencyModalForMod(modItem)}
                          onRemove={() => removeExtraMod(modItem.slug)}
                        />
                      );
                    })}
                  </div>
                </div>
              )}
            </div>
          )}
        </div>
      )}

      {/* Sub-Tab 2: Modrinth Search Browser (with Optional Version Picker, Scroll & Pagination) */}
      {subTab === "browse" && (
        <div className="space-y-3">
          <form
            onSubmit={(e) => {
              e.preventDefault();
              runSearch(searchQuery, 1, selectedCategory);
            }}
            className="flex flex-wrap items-center gap-2"
          >
            <div className="flex-1 min-w-[200px] flex items-center gap-2 bg-[#151518] border border-[#3a3a42] px-3 py-2">
              <Search className="w-4 h-4 text-stone-400" />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder={`Cari mod Fabric untuk ${instance.name} (MC ${instance.minecraft_version})...`}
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

            {/* Navigation mode toggle: Horizontal Scroll vs Page Numbers */}
            <div
              className="inline-flex border border-[#3a3a42] bg-[#151518] shrink-0 text-[11px]"
              title="Pilih cara navigasi hasil Modrinth"
            >
              <button
                type="button"
                onClick={() => setBrowseNavMode("scroll")}
                className={`px-2.5 py-2 transition-colors ${
                  browseNavMode === "scroll"
                    ? "bg-[#3a8626] text-white"
                    : "text-stone-400 hover:text-white"
                }`}
              >
                Scroll Kanan
              </button>
              <button
                type="button"
                onClick={() => setBrowseNavMode("pages")}
                className={`px-2.5 py-2 transition-colors ${
                  browseNavMode === "pages"
                    ? "bg-[#3a8626] text-white"
                    : "text-stone-400 hover:text-white"
                }`}
              >
                Halaman 1,2,3
              </button>
            </div>

            {/* Card layout toggle: Compact vs Detail */}
            <LayoutModeToggle
              value={browseLayout}
              onChange={setBrowseLayout}
              title="Ubah tampilan kartu Modrinth"
            />
          </form>

          {/* Modrinth Category Filter Pills */}
          <div className="flex items-center gap-1.5 overflow-x-auto pb-1">
            {MODRINTH_CATEGORIES.map((cat) => (
              <button
                key={cat.id}
                type="button"
                onClick={() => setSelectedCategory(cat.id)}
                className={`px-2.5 py-1 text-[11px] border shrink-0 transition-colors ${
                  selectedCategory === cat.id
                    ? "bg-[#3a8626] border-[#6ace4a]/60 text-white"
                    : "bg-[#151518] border-[#32323a] text-stone-300 hover:bg-[#222228]"
                }`}
              >
                {cat.label}
              </button>
            ))}
          </div>

          {searchError && <div className="text-xs text-red-400">⚠ {searchError}</div>}

          {!searchLoading && searchResults.length === 0 && !searchError && (
            <div className="mc-card p-6 text-center text-xs text-stone-400">
              Tidak ada mod <b>Fabric</b> yang ditemukan untuk{" "}
              <b>MC {instance.minecraft_version}</b>
              {selectedCategory !== "all" ? ` di kategori "${selectedCategory}"` : ""}.
            </div>
          )}

          {searchResults.length > 0 && browseNavMode === "scroll" && (
            <>
              <div
                ref={browseScrollRef}
                onScroll={(e) => {
                  const el = e.currentTarget;
                  if (el.scrollLeft + el.clientWidth >= el.scrollWidth - 280) {
                    loadMoreSearch();
                  }
                }}
                className="overflow-x-auto overscroll-contain pb-2"
              >
                <div
                  style={{ gridTemplateRows: `repeat(${scrollRows}, minmax(0, 1fr))` }}
                  className={`grid grid-flow-col gap-3 w-max ${
                    browseLayout === "compact"
                      ? "auto-cols-[225px] sm:auto-cols-[245px]"
                      : "auto-cols-[310px] sm:auto-cols-[345px]"
                  }`}
                >
                  {searchResults.map((hit) => (
                    <ModrinthResultCard
                      key={hit.project_id}
                      hit={hit}
                      layout={browseLayout}
                      tracked={findTrackedMod(hit.slug)}
                      isOnline={isOnline}
                      onAdd={() => addExtraMod(hit, null)}
                      onPickVersion={() => openAddWithVersionModal(hit)}
                    />
                  ))}
                  {searchLoadingMore && (
                    <div className="mc-card px-4 py-3 flex items-center justify-center text-xs text-stone-400 row-span-full">
                      Memuat mod berikutnya...
                    </div>
                  )}
                </div>
              </div>

              <div className="text-[11px] text-stone-500 flex items-center justify-between">
                <span>
                  Menampilkan {searchResults.length} dari {totalHits.toLocaleString()} mod • Scroll ke
                  kanan untuk memuat lebih banyak
                </span>
                {!searchHasMore && <span>Semua hasil sudah ditampilkan</span>}
              </div>
            </>
          )}

          {searchResults.length > 0 && browseNavMode === "pages" && (
            <>
              <div
                className={
                  browseLayout === "compact"
                    ? "grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 gap-2.5"
                    : "grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3"
                }
              >
                {searchResults.map((hit) => (
                  <ModrinthResultCard
                    key={hit.project_id}
                    hit={hit}
                    layout={browseLayout}
                    tracked={findTrackedMod(hit.slug)}
                    isOnline={isOnline}
                    onAdd={() => addExtraMod(hit, null)}
                    onPickVersion={() => openAddWithVersionModal(hit)}
                  />
                ))}
              </div>

              {(() => {
                const totalPages = Math.max(1, Math.ceil(totalHits / PAGE_SIZE));
                const windowStart = Math.max(1, currentPage - 2);
                const windowEnd = Math.min(totalPages, windowStart + 4);
                const pageNumbers: number[] = [];
                for (let p = windowStart; p <= windowEnd; p += 1) {
                  pageNumbers.push(p);
                }
                const jumpToPage = () => {
                  const parsed = parseInt(pageInput, 10);
                  if (Number.isNaN(parsed)) return;
                  const target = Math.max(1, Math.min(totalPages, parsed));
                  setPageInput("");
                  if (target !== currentPage) {
                    runSearch(searchQuery, target, selectedCategory);
                  }
                };
                return (
                  <div className="pt-3 flex flex-col items-center gap-2 text-xs">
                    <div className="flex flex-wrap items-center justify-center gap-1.5">
                      <button
                        type="button"
                        disabled={currentPage <= 1 || searchLoading}
                        onClick={() => runSearch(searchQuery, currentPage - 1, selectedCategory)}
                        className="px-2.5 py-1 bg-[#1b1b20] hover:bg-[#26262c] border border-[#3a3a42] text-stone-200 disabled:opacity-40"
                      >
                        Prev
                      </button>
                      {windowStart > 1 && (
                        <>
                          <button
                            type="button"
                            onClick={() => runSearch(searchQuery, 1, selectedCategory)}
                            className="px-2.5 py-1 bg-[#1b1b20] hover:bg-[#26262c] border border-[#3a3a42] text-stone-300"
                          >
                            1
                          </button>
                          {windowStart > 2 && <span className="px-1 text-stone-500">...</span>}
                        </>
                      )}
                      {pageNumbers.map((p) => (
                        <button
                          key={p}
                          type="button"
                          disabled={searchLoading}
                          onClick={() => runSearch(searchQuery, p, selectedCategory)}
                          className={`px-2.5 py-1 border ${
                            p === currentPage
                              ? "bg-[#3a8626] border-[#6ace4a]/60 text-white"
                              : "bg-[#1b1b20] hover:bg-[#26262c] border-[#3a3a42] text-stone-300"
                          }`}
                        >
                          {p}
                        </button>
                      ))}
                      {windowEnd < totalPages && (
                        <>
                          {windowEnd < totalPages - 1 && (
                            <span className="px-1 text-stone-500">...</span>
                          )}
                          <button
                            type="button"
                            onClick={() => runSearch(searchQuery, totalPages, selectedCategory)}
                            className="px-2.5 py-1 bg-[#1b1b20] hover:bg-[#26262c] border border-[#3a3a42] text-stone-300"
                          >
                            {totalPages}
                          </button>
                        </>
                      )}
                      <button
                        type="button"
                        disabled={currentPage >= totalPages || searchLoading}
                        onClick={() => runSearch(searchQuery, currentPage + 1, selectedCategory)}
                        className="px-2.5 py-1 bg-[#1b1b20] hover:bg-[#26262c] border border-[#3a3a42] text-stone-200 disabled:opacity-40"
                      >
                        Next
                      </button>

                      <form
                        onSubmit={(e) => {
                          e.preventDefault();
                          jumpToPage();
                        }}
                        className="inline-flex items-center gap-1 ml-2 pl-2 border-l border-[#34343c]"
                      >
                        <span className="text-[11px] text-stone-400">Ke hal:</span>
                        <input
                          type="number"
                          min={1}
                          max={totalPages}
                          value={pageInput}
                          onChange={(e) => setPageInput(e.target.value)}
                          placeholder={`${currentPage}`}
                          className="w-16 bg-[#151518] border border-[#3a3a42] px-2 py-1 text-xs text-white text-center outline-none focus:border-[#46a832]"
                        />
                        <button
                          type="submit"
                          disabled={searchLoading || !pageInput.trim()}
                          className="px-2.5 py-1 bg-[#2a2a32] hover:bg-[#3a8626] border border-[#3a3a42] text-stone-200 hover:text-white disabled:opacity-40 transition-colors"
                        >
                          Go
                        </button>
                      </form>
                    </div>

                    <span className="text-[11px] text-stone-400">
                      Halaman {currentPage} dari {totalPages.toLocaleString()} (
                      {totalHits.toLocaleString()} mod)
                    </span>
                  </div>
                );
              })()}
            </>
          )}
        </div>
      )}

      {/* Sub-Tab 3: Actual .jar files inside `instances/<id>/mods/` */}
      {subTab === "installed" && (
        <div className="mc-card p-4 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-xs text-stone-300">
              File mod di <code>instances/{instance.id}/mods/</code> (toggle ON/OFF rename{" "}
              <code>.jar</code> ↔ <code>.jar.disabled</code>)
            </span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={refreshInstalled}
                className="px-2.5 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3e3e46] text-stone-200 inline-flex items-center gap-1.5"
              >
                <RefreshCw className="w-3 h-3" />
                <span>Refresh</span>
              </button>
              <LayoutModeToggle
                value={installedLayout}
                onChange={setInstalledLayout}
                title="Ubah tampilan File di mods/"
              />
            </div>
          </div>

          {installedFiles.length > 0 && (
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <div className="flex-1 min-w-[200px] flex items-center gap-2 bg-[#141418] border border-[#34343e] px-2.5 py-1.5">
                <Search className="w-3.5 h-3.5 text-stone-400 shrink-0" />
                <input
                  type="text"
                  value={installedQuery}
                  onChange={(e) => setInstalledQuery(e.target.value)}
                  placeholder="Cari nama file .jar atau nama mod..."
                  className="bg-transparent text-xs text-white w-full outline-none"
                />
                {installedQuery && (
                  <button
                    type="button"
                    onClick={() => setInstalledQuery("")}
                    className="text-stone-400 hover:text-white"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                )}
              </div>
              <div className="inline-flex border border-[#34343e] bg-[#141418] text-[11px]">
                {(
                  [
                    ["all", `Semua (${installedFiles.length})`],
                    ["enabled", `Aktif (${installedFiles.filter((f) => f.enabled).length})`],
                    ["disabled", `Nonaktif (${installedFiles.filter((f) => !f.enabled).length})`],
                  ] as const
                ).map(([id, label]) => (
                  <button
                    key={id}
                    type="button"
                    onClick={() => setInstalledStatus(id)}
                    className={`px-2.5 py-1.5 transition-colors ${
                      installedStatus === id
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

          {installedFiles.length === 0 ? (
            <div className="text-xs text-stone-400 py-6 text-center">
              Belum ada file mod di <code>instances/{instance.id}/mods/</code>. Klik <b>PLAY</b>{" "}
              pada instance ini dengan mode <b>{instance.loader_mode}</b> untuk mengunduh mod aktif
              otomatis.
            </div>
          ) : filteredInstalledFiles.length === 0 ? (
            <div className="text-xs text-stone-400 py-6 text-center">
              Tidak ada file .jar yang cocok dengan filter saat ini.
            </div>
          ) : installedLayout === "compact" ? (
            <div className="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 gap-2.5">
              {filteredInstalledFiles.map((file) => {
                const tracked = findTrackedModForFile(file, allTrackedMods);
                return (
                  <div
                    key={file.filename}
                    title={
                      tracked
                        ? `${tracked.name} (${file.filename})\n${tracked.description}`
                        : file.filename
                    }
                    className={`bg-[#1a1a1f] border border-[#32323a] p-3 flex flex-col gap-2.5 ${
                      file.enabled
                        ? tracked?.category === "Dependency"
                          ? "border-l-[3px] border-l-sky-500"
                          : "border-l-[3px] border-l-[#46a832]"
                        : "opacity-75"
                    }`}
                  >
                    <div className="flex items-start gap-2.5 min-w-0">
                      <ModIconThumb
                        iconUrl={file.icon_data_url || (tracked ? resolveModIcon(tracked) : null)}
                        name={tracked?.name ?? file.filename}
                        fallback="package"
                        sizeClass="w-11 h-11"
                      />
                      <div className="min-w-0 flex-1">
                        <div
                          className={`text-xs font-medium truncate leading-snug ${
                            file.enabled ? "text-stone-100" : "text-stone-500 line-through"
                          }`}
                        >
                          {tracked?.name ?? file.filename}
                        </div>
                        <div className="flex items-center gap-1.5 mt-0.5 min-w-0">
                          {tracked?.category && renderModCategoryBadge(tracked.category)}
                          <span className="text-[10px] text-stone-500 shrink-0">
                            {tracked?.category ? "• " : ""}
                            {formatBytes(file.size_bytes)}
                          </span>
                        </div>
                      </div>
                    </div>
                    <div className="mt-auto flex items-center justify-between gap-1.5 pt-2 border-t border-[#2a2a30]">
                      <span
                        className="text-[10px] font-mono text-stone-400 truncate min-w-0"
                        title={file.version ?? file.filename}
                      >
                        {file.version ?? "lokal"}
                      </span>
                      <div className="flex items-center gap-1 shrink-0">
                        {tracked?.slug && (
                          <button
                            type="button"
                            onClick={() => openModrinthPage(tracked.slug)}
                            className="p-1 text-stone-400 hover:text-emerald-300"
                            title="Buka halaman mod di Modrinth"
                          >
                            <ExternalLink className="w-3.5 h-3.5" />
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => deleteDiskFile(file.filename)}
                          className="p-1 text-stone-400 hover:text-red-400"
                          title={
                            tracked?.category === "Dependency"
                              ? "Dependency wajib — hati-hati sebelum menghapus"
                              : "Hapus file .jar"
                          }
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                        <ModToggleSwitch
                          checked={file.enabled}
                          onChange={() => toggleDiskFile(file.filename, !file.enabled)}
                        />
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          ) : (
            <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3">
              {filteredInstalledFiles.map((file) => {
                const tracked = findTrackedModForFile(file, allTrackedMods);
                return (
                  <div
                    key={file.filename}
                    title={file.filename}
                    className={`bg-[#1a1a1f] border border-[#32323a] p-3.5 flex flex-col gap-2.5 ${
                      file.enabled
                        ? tracked?.category === "Dependency"
                          ? "border-l-[3px] border-l-sky-500"
                          : "border-l-[3px] border-l-[#46a832]"
                        : "opacity-75"
                    }`}
                  >
                    <div className="flex items-start gap-3 min-w-0">
                      <ModIconThumb
                        iconUrl={file.icon_data_url || (tracked ? resolveModIcon(tracked) : null)}
                        name={tracked?.name ?? file.filename}
                        fallback="package"
                        sizeClass="w-12 h-12"
                      />
                      <div className="min-w-0 flex-1">
                        <div
                          className={`text-sm font-medium leading-tight truncate ${
                            file.enabled ? "text-white" : "text-stone-500 line-through"
                          }`}
                        >
                          {tracked?.name ?? file.filename}
                        </div>
                        <div className="flex flex-wrap items-center gap-1.5 mt-1">
                          {tracked?.category && renderModCategoryBadge(tracked.category, true)}
                          {file.version && (
                            <span className="text-[10px] px-1.5 py-0.5 bg-[#18181c] border border-[#34343c] text-stone-300 font-mono">
                              {file.version}
                            </span>
                          )}
                          <span className="text-[10px] px-1.5 py-0.5 bg-[#151518] border border-[#35353c] text-stone-300">
                            {formatBytes(file.size_bytes)}
                          </span>
                          <span
                            className={`text-[10px] px-1.5 py-0.5 border ${
                              file.enabled
                                ? "bg-emerald-950/50 border-emerald-700/60 text-emerald-300"
                                : "bg-stone-900 border-stone-700 text-stone-400"
                            }`}
                          >
                            {file.enabled ? "Aktif" : "Nonaktif"}
                          </span>
                        </div>
                        <div className="text-[10px] text-stone-500 font-mono truncate mt-1">
                          {file.filename}
                        </div>
                      </div>
                    </div>

                    <p className="text-xs text-stone-300/90 leading-relaxed line-clamp-2">
                      {tracked?.description ||
                        "File mod lokal (.jar) yang tidak tercatat di daftar Modrinth instance ini."}
                    </p>

                    <div className="mt-auto pt-2 border-t border-[#2a2a30] flex items-center justify-between gap-2">
                      <span className="text-[10px] text-stone-500 font-mono truncate">
                        {tracked?.slug ?? file.mod_id ?? "lokal"}
                      </span>
                      <div className="flex items-center gap-1.5 shrink-0">
                        {tracked?.slug && (
                          <button
                            type="button"
                            onClick={() => openModrinthPage(tracked.slug)}
                            className="p-1.5 text-stone-400 hover:text-emerald-300"
                            title="Buka halaman mod di Modrinth"
                          >
                            <ExternalLink className="w-4 h-4" />
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => deleteDiskFile(file.filename)}
                          className="p-1.5 text-stone-400 hover:text-red-400"
                          title={
                            tracked?.category === "Dependency"
                              ? "Dependency wajib — hati-hati sebelum menghapus"
                              : "Hapus file .jar"
                          }
                        >
                          <Trash2 className="w-4 h-4" />
                        </button>
                        <ModToggleSwitch
                          checked={file.enabled}
                          onChange={() => toggleDiskFile(file.filename, !file.enabled)}
                        />
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      {/* Sub-Tab 4: Resource Packs Manager */}
      {subTab === "resourcepacks" && (
        <PacksManagerPanel kind="resourcepacks" instance={instance} isOnline={isOnline} />
      )}

      {/* Sub-Tab 5: Shader Packs Manager */}
      {subTab === "shaderpacks" && (
        <PacksManagerPanel
          kind="shaderpacks"
          instance={instance}
          isOnline={isOnline}
          irisEnabled={Boolean(
            allTrackedMods.find((m) => m.slug === "iris" && m.enabled)
          )}
          onEnableIris={() => {
            const hasIrisDefault = instance.default_mods.some((m) => m.slug === "iris");
            if (hasIrisDefault) {
              onUpdateInstance(instance.id, {
                default_mods: instance.default_mods.map((m) =>
                  m.slug === "iris" ? { ...m, enabled: true } : m
                ),
              });
            }
          }}
        />
      )}

      {/* Mod Health / Migration Audit Modal */}
      {auditModalOpen && (
        <ModAuditModal
          instance={instance}
          isOnline={isOnline}
          onUpdateInstance={onUpdateInstance}
          onConfigReplaced={onConfigReplaced}
          onDone={async (msg) => {
            setAuditModalOpen(false);
            setUpdateStatusMsg(msg);
            await refreshInstalled();
            await checkCompatibility(true);
          }}
          onClose={() => setAuditModalOpen(false)}
        />
      )}

      {/* Shared Modrinth Version Picker Modal */}
      {versionPicker && (
        <ModVersionPickerModal
          target={versionPicker}
          mcVersion={instance.minecraft_version}
          isOnline={isOnline}
          onConfirm={handleConfirmVersionPick}
          onClose={() => setVersionPicker(null)}
        />
      )}

      {/* Required Dependency Choice Modal */}
      {depModalTarget && (
        <DependencyChoiceModal
          target={depModalTarget}
          downloadsDir={downloadsDir}
          checkingDownloads={checkingDownloads}
          onAutoDownload={() => handleDepAutoDownload(depModalTarget.parentSlug, depModalTarget.deps)}
          onManualDownload={() =>
            handleDepManualDownload(depModalTarget.parentSlug, depModalTarget.deps)
          }
          onSkip={() => handleDepSkip(depModalTarget.parentSlug, depModalTarget.deps)}
          onCheckDownloads={() => scanDownloadsForManualDeps(true, depModalTarget.parentSlug)}
          onOpenDownloadsFolder={() => api.openDownloadsFolder()}
          onOpenSingleManual={(dep) => {
            const url =
              dep.download_url && dep.download_url.startsWith("https://")
                ? dep.download_url
                : `https://modrinth.com/mod/${encodeURIComponent(dep.slug)}/versions`;
            const nextDeps = depModalTarget.deps.map((d) =>
              d.slug === dep.slug ? { ...d, status: "manual" as const } : d
            );
            patchTrackedModPendingDeps(depModalTarget.parentSlug, nextDeps);
            setDepModalTarget((prev) => (prev ? { ...prev, deps: nextDeps } : prev));
            api.openExternalUrl(url);
          }}
          onClose={() => setDepModalTarget(null)}
        />
      )}
    </div>
  );
}

function ModIconThumb({
  iconUrl,
  name,
  fallback,
  sizeClass = "w-11 h-11",
}: {
  iconUrl: string | null | undefined;
  name: string;
  fallback: "sparkles" | "package";
  sizeClass?: string;
}) {
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setFailed(false);
  }, [iconUrl]);

  if (iconUrl && !failed) {
    return (
      <div
        className={`${sizeClass} bg-[#141416] border border-[#36363c] shrink-0 overflow-hidden flex items-center justify-center`}
      >
        <img
          src={iconUrl}
          alt={name}
          loading="lazy"
          onError={() => setFailed(true)}
          className="w-full h-full object-cover"
        />
      </div>
    );
  }

  return (
    <div
      className={`${sizeClass} bg-[#141416] border border-[#36363c] shrink-0 flex items-center justify-center`}
    >
      {fallback === "sparkles" ? (
        <Sparkles className="w-5 h-5 text-orange-400" />
      ) : (
        <Package className="w-5 h-5 text-stone-400" />
      )}
    </div>
  );
}

function renderModCategoryBadge(category: string, pill = false) {
  if (category === "Dependency") {
    return (
      <span
        title="Dependency wajib untuk mod lain — jangan dihapus sembarangan"
        className={`bg-sky-950/70 border border-sky-700/60 text-sky-300 shrink-0 ${
          pill ? "text-[10px] px-1.5 py-0.5" : "text-[9.5px] px-1 py-0 leading-tight"
        }`}
      >
        Dependency
      </span>
    );
  }
  if (pill) {
    return (
      <span className="text-[10px] px-1.5 py-0.5 bg-[#151518] border border-[#35353c] text-stone-400 shrink-0">
        {category}
      </span>
    );
  }
  return <span className="text-[10px] text-stone-400 truncate">{category}</span>;
}

function LayoutModeToggle({
  value,
  onChange,
  title,
}: {
  value: LayoutMode;
  onChange: (next: LayoutMode) => void;
  title?: string;
}) {
  return (
    <div
      className="inline-flex border border-[#3a3a42] bg-[#151518] shrink-0"
      title={title ?? "Ubah tampilan"}
    >
      <button
        type="button"
        onClick={() => onChange("compact")}
        className={`p-1.5 transition-colors ${
          value === "compact"
            ? "bg-[#3a8626] text-white"
            : "text-stone-400 hover:text-white"
        }`}
        title="Tampilan Ringkas"
      >
        <LayoutGrid className="w-4 h-4" />
      </button>
      <button
        type="button"
        onClick={() => onChange("detail")}
        className={`p-1.5 transition-colors ${
          value === "detail"
            ? "bg-[#3a8626] text-white"
            : "text-stone-400 hover:text-white"
        }`}
        title="Tampilan Detail"
      >
        <LayoutList className="w-4 h-4" />
      </button>
    </div>
  );
}

function TrackedModCard({
  modItem,
  variant,
  layout,
  mcVersion,
  iconUrl,
  compat,
  compatLoading,
  installedFile,
  updateInfo,
  updating,
  rollingBack,
  actionBusy,
  isOnline,
  onToggle,
  onChangeVersion,
  onUpdate,
  onRollback,
  onOpenDeps,
  onRemove,
}: {
  modItem: ModToggleItem;
  variant: "default" | "extra";
  layout: LayoutMode;
  mcVersion: string;
  iconUrl: string | null;
  compat?: ModCompatInfo;
  compatLoading: boolean;
  installedFile: InstalledModFile | null;
  updateInfo?: ModUpdateInfo;
  updating: boolean;
  rollingBack: boolean;
  actionBusy: boolean;
  isOnline: boolean;
  onToggle: () => void;
  onChangeVersion: () => void;
  onUpdate: () => void;
  onRollback: () => void;
  onOpenDeps: () => void;
  onRemove?: () => void;
}) {
  const isPinned = Boolean(modItem.version_id);
  const isDependency = modItem.category === "Dependency";
  const canRollback = Boolean(modItem.previous_filename || modItem.previous_version_id);
  const pendingDeps = modItem.pending_dependencies ?? [];
  const hasManualWait = pendingDeps.some((d) => d.status === "manual");
  const isOkStatus = Boolean(compat?.compatible || (updateInfo && !updateInfo.has_update));
  const resolvedVersion =
    updateInfo?.current_version_number ??
    modItem.version_number ??
    installedFile?.version ??
    compat?.version_number ??
    null;

  const borderClass =
    variant === "extra"
      ? isDependency
        ? modItem.enabled
          ? "border-l-[3px] border-l-sky-500"
          : "border-l-[3px] border-l-sky-700/70 opacity-75"
        : modItem.enabled
        ? "border-l-[3px] border-l-orange-500"
        : "border-l-[3px] border-l-stone-600 opacity-75"
      : modItem.enabled
      ? "border-l-[3px] border-l-[#46a832]"
      : "opacity-75";

  if (layout === "compact") {
    return (
      <div
        title={`${modItem.name} — ${modItem.description || modItem.slug}`}
        className={`mc-card p-3 flex flex-col gap-2.5 ${borderClass}`}
      >
        <div className="flex items-start gap-2.5 min-w-0">
          <ModIconThumb
            iconUrl={iconUrl}
            name={modItem.name}
            fallback={variant === "default" ? "sparkles" : "package"}
            sizeClass="w-11 h-11"
          />
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1 min-w-0">
              <div className="text-xs text-white font-medium truncate leading-snug">
                {modItem.name}
              </div>
              {isOkStatus && (
                <span
                  title="Kompatibel / versi terbaru"
                  className="text-emerald-400 inline-flex items-center shrink-0"
                >
                  <CheckCircle2 className="w-3 h-3" />
                </span>
              )}
              {compat && !compat.compatible && (
                <span
                  title={`Belum rilis di MC ${mcVersion}`}
                  className="text-amber-400 inline-flex items-center shrink-0"
                >
                  <XCircle className="w-3 h-3" />
                </span>
              )}
              {!compat && compatLoading && isOnline && (
                <Loader2 className="w-3 h-3 animate-spin text-stone-500 shrink-0" />
              )}
            </div>
            <div className="flex items-center gap-1.5 mt-0.5 min-w-0">
              {renderModCategoryBadge(modItem.category)}
              {installedFile && (
                <span className="text-[10px] text-stone-500 shrink-0">
                  • {formatBytes(installedFile.size_bytes)}
                </span>
              )}
            </div>
          </div>
        </div>

        <div className="mt-auto flex items-center justify-between gap-1 pt-2 border-t border-[#2a2a30]">
          <span
            className="text-[10px] font-mono text-stone-400 truncate min-w-0"
            title={resolvedVersion ?? modItem.slug}
          >
            {resolvedVersion ?? "—"}
          </span>
          <div className="flex items-center gap-1 shrink-0">
            {pendingDeps.length > 0 && (
              <button
                type="button"
                onClick={onOpenDeps}
                className={`px-1.5 py-0.5 text-[9.5px] border inline-flex items-center gap-0.5 ${
                  hasManualWait
                    ? "bg-amber-950/70 hover:bg-amber-900/70 border-amber-500/70 text-amber-200"
                    : "bg-sky-950/70 hover:bg-sky-900/70 border-sky-600/70 text-sky-300"
                }`}
                title={
                  hasManualWait
                    ? "Menunggu dependency manual di folder Downloads — klik untuk kelola"
                    : `Mod ini membutuhkan ${pendingDeps.length} dependency — klik untuk download`
                }
              >
                <span>Dep ({pendingDeps.length})</span>
              </button>
            )}
            {updateInfo?.has_update && (
              <button
                type="button"
                disabled={actionBusy}
                onClick={onUpdate}
                className="px-1.5 py-0.5 text-[10px] bg-amber-500/20 hover:bg-amber-500/35 border border-amber-500/70 text-amber-200 inline-flex items-center gap-0.5 disabled:opacity-50"
                title={`Update → ${updateInfo.latest_version_number}`}
              >
                <ArrowUpCircle className="w-3 h-3" />
                <span>{updating ? "..." : "Upd"}</span>
              </button>
            )}
            {canRollback && (
              <button
                type="button"
                disabled={actionBusy}
                onClick={onRollback}
                className="p-1 text-[10px] bg-amber-950/70 hover:bg-amber-900/70 border border-amber-600/60 text-amber-200 inline-flex items-center disabled:opacity-50"
                title={`Rollback${modItem.previous_version_number ? ` (${modItem.previous_version_number})` : ""}`}
              >
                <RotateCcw className="w-3 h-3" />
              </button>
            )}
            <button
              type="button"
              onClick={() => openModrinthPage(modItem.slug)}
              className="p-1 text-stone-400 hover:text-emerald-300 transition-colors"
              title="Buka halaman mod di Modrinth"
            >
              <ExternalLink className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              data-sfx="tab"
              disabled={!isOnline}
              onClick={onChangeVersion}
              title={
                isOnline
                  ? isPinned
                    ? `Pinned ke ${modItem.version_number ?? modItem.version_id} — klik untuk ubah`
                    : "Ubah versi mod ini dari Modrinth"
                  : "Butuh koneksi internet untuk memilih versi mod"
              }
              className={`p-1 border transition-colors disabled:opacity-40 disabled:cursor-not-allowed ${
                isPinned
                  ? "bg-orange-950/60 border-orange-500/60 text-orange-300 hover:bg-orange-900/60"
                  : "bg-[#17171d] hover:bg-[#252530] border-[#393947] hover:border-orange-500/70 text-stone-300 hover:text-white"
              }`}
            >
              <Tag className="w-3 h-3" />
            </button>
            {onRemove && (
              <button
                type="button"
                onClick={onRemove}
                className="p-1 text-stone-400 hover:text-red-400"
                title={
                  isDependency
                    ? "Dependency wajib — hati-hati sebelum menghapus"
                    : "Hapus mod dari instance ini"
                }
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            )}
            <ModToggleSwitch checked={modItem.enabled} onChange={onToggle} />
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className={`mc-card p-3.5 flex flex-col gap-3 ${borderClass}`}>
      <div className="flex items-start gap-3 min-w-0">
        <ModIconThumb
          iconUrl={iconUrl}
          name={modItem.name}
          fallback={variant === "default" ? "sparkles" : "package"}
          sizeClass="w-12 h-12"
        />

        <div className="min-w-0 flex-1">
          <div className="text-sm text-white font-medium leading-tight truncate">
            {modItem.name}
          </div>

          <div className="flex flex-wrap items-center gap-1.5 mt-1">
            {renderModCategoryBadge(modItem.category, true)}
            {installedFile && (
              <span className="text-[10px] px-1.5 py-0.5 bg-[#151518] border border-[#35353c] text-stone-400">
                {formatBytes(installedFile.size_bytes)}
              </span>
            )}
            {installedFile && (
              <span
                title={installedFile.filename}
                className={`text-[9.5px] px-1.5 py-0.5 border ${
                  installedFile.enabled
                    ? "bg-[#172818] border-emerald-700/60 text-emerald-300"
                    : "bg-[#1a1a20] border-[#393944] text-stone-400"
                }`}
              >
                {installedFile.enabled ? "Terpasang" : "Nonaktif"}
              </span>
            )}
            {!modItem.enabled && modItem.waiting_for_mc_version === mcVersion && (
              <span
                className={`text-[9.5px] px-1.5 py-0.5 border ${
                  compat?.compatible
                    ? "bg-emerald-950/80 border-emerald-500/70 text-emerald-200"
                    : "bg-sky-950/70 border-sky-600/60 text-sky-200"
                }`}
              >
                {compat?.compatible
                  ? `Baru Rilis di MC ${mcVersion}!`
                  : `Dipantau untuk MC ${mcVersion}`}
              </span>
            )}
          </div>

          {/* Version Info Row */}
          <div className="flex flex-wrap items-center gap-1.5 mt-1">
            {isPinned ? (
              <span
                title={`Versi dikunci ke ${modItem.version_number ?? modItem.version_id}`}
                className="text-[10px] px-1.5 py-0.5 bg-orange-950/70 border border-orange-500/60 text-orange-300 inline-flex items-center gap-1 max-w-full"
              >
                <Tag className="w-2.5 h-2.5 shrink-0" />
                <span className="truncate">
                  Pinned: {modItem.version_number ?? modItem.version_id}
                </span>
              </span>
            ) : compat ? (
              compat.compatible ? (
                <span
                  title={`Otomatis menggunakan versi terbaru untuk MC ${mcVersion}`}
                  className="text-[10px] px-1.5 py-0.5 bg-emerald-950/60 border border-emerald-600/50 text-emerald-300 inline-flex items-center gap-1 max-w-full"
                >
                  <CheckCircle2 className="w-2.5 h-2.5 shrink-0" />
                  <span className="truncate">Auto: {compat.version_number ?? "Terbaru"}</span>
                </span>
              ) : (
                <span className="text-[10px] px-1.5 py-0.5 bg-amber-950/60 border border-amber-600/50 text-amber-300 inline-flex items-center gap-1">
                  <XCircle className="w-2.5 h-2.5 shrink-0" />
                  <span>Belum rilis di MC {mcVersion}</span>
                </span>
              )
            ) : compatLoading && isOnline ? (
              <span className="text-[10px] px-1.5 py-0.5 bg-[#16161b] border border-[#343440] text-stone-400 inline-flex items-center gap-1">
                <Loader2 className="w-2.5 h-2.5 animate-spin shrink-0" />
                <span>Memuat versi...</span>
              </span>
            ) : (
              <span className="text-[10px] px-1.5 py-0.5 bg-[#16161b] border border-[#343440] text-stone-400 inline-flex items-center gap-1">
                <Tag className="w-2.5 h-2.5 shrink-0" />
                <span>Auto (Terbaru)</span>
              </span>
            )}
          </div>
        </div>
      </div>

      <p className="text-xs text-stone-300/90 leading-relaxed line-clamp-3">
        {modItem.description || modItem.slug}
      </p>

      {(updateInfo?.has_update || canRollback || pendingDeps.length > 0) && (
        <div className="flex flex-wrap items-center gap-1.5">
          {pendingDeps.length > 0 && (
            <button
              type="button"
              onClick={onOpenDeps}
              className={`px-2 py-1 text-[10.5px] border inline-flex items-center gap-1 ${
                hasManualWait
                  ? "bg-amber-950/70 hover:bg-amber-900/70 border-amber-500/70 text-amber-200"
                  : "bg-sky-950/70 hover:bg-sky-900/70 border-sky-600/70 text-sky-300"
              }`}
            >
              <Download className="w-3 h-3 shrink-0" />
              <span>
                {hasManualWait
                  ? `Cek Dep Downloads (${pendingDeps.length})`
                  : `Butuh Dependency (${pendingDeps.length})`}
              </span>
            </button>
          )}
          {updateInfo?.has_update && (
            <button
              type="button"
              disabled={actionBusy}
              onClick={onUpdate}
              className="px-2 py-1 text-[10.5px] mc-small-green-btn text-white inline-flex items-center gap-1 disabled:opacity-50"
            >
              <ArrowUpCircle className="w-3 h-3 shrink-0" />
              <span>
                {updating ? "Updating..." : `Update → ${updateInfo.latest_version_number}`}
              </span>
            </button>
          )}
          {canRollback && (
            <button
              type="button"
              disabled={actionBusy}
              onClick={onRollback}
              className="px-2 py-1 text-[10.5px] bg-amber-950/70 hover:bg-amber-900/70 border border-amber-600/60 text-amber-200 inline-flex items-center gap-1 disabled:opacity-50 max-w-full"
              title={`Rollback ke versi ${modItem.previous_version_number ?? "sebelumnya"}`}
            >
              <RotateCcw className="w-3 h-3 shrink-0" />
              <span className="truncate">
                {rollingBack
                  ? "Rolling back..."
                  : `Rollback${
                      modItem.previous_version_number
                        ? ` (${modItem.previous_version_number})`
                        : ""
                    }`}
              </span>
            </button>
          )}
        </div>
      )}

      <div className="mt-auto pt-2.5 border-t border-[#2a2a30] flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            data-sfx="tab"
            disabled={!isOnline}
            onClick={onChangeVersion}
            title={
              isOnline
                ? "Ubah versi mod ini dari Modrinth"
                : "Butuh koneksi internet untuk memilih versi mod"
            }
            className="px-2 py-1 text-[10.5px] bg-[#17171d] hover:bg-[#252530] border border-[#393947] hover:border-orange-500/70 text-stone-200 hover:text-white inline-flex items-center gap-1 transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
          >
            <Tag className="w-3 h-3 text-orange-400" />
            <span>Ubah Versi</span>
          </button>
          <button
            type="button"
            onClick={() => openModrinthPage(modItem.slug)}
            title="Buka halaman mod di Modrinth"
            className="px-2 py-1 text-[10.5px] bg-[#17171d] hover:bg-[#252530] border border-[#393947] hover:border-emerald-500/70 text-stone-300 hover:text-emerald-300 inline-flex items-center gap-1 transition-colors"
          >
            <ExternalLink className="w-3 h-3" />
            <span>Web</span>
          </button>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          {onRemove && (
            <button
              type="button"
              onClick={onRemove}
              className="p-1.5 text-stone-400 hover:text-red-400 transition-colors"
              title={
                isDependency
                  ? "Dependency wajib — hati-hati sebelum menghapus"
                  : "Hapus mod dari instance ini"
              }
            >
              <Trash2 className="w-4 h-4" />
            </button>
          )}
          <ModToggleSwitch checked={modItem.enabled} onChange={onToggle} />
        </div>
      </div>
    </div>
  );
}

function ModrinthResultCard({
  hit,
  layout,
  tracked,
  isOnline,
  onAdd,
  onPickVersion,
}: {
  hit: ModrinthSearchItem;
  layout: LayoutMode;
  tracked: { listKind: "default" | "extra"; item: ModToggleItem } | null;
  isOnline: boolean;
  onAdd: () => void;
  onPickVersion: () => void;
}) {
  const added = Boolean(tracked);

  if (layout === "compact") {
    return (
      <div
        className="mc-card p-3 flex flex-col gap-2.5 hover:border-[#555562] transition-colors"
        title={`${hit.title} — ${hit.description}`}
      >
        <div className="flex items-start gap-2.5 min-w-0">
          <ModIconThumb
            iconUrl={hit.icon_url}
            name={hit.title}
            fallback="package"
            sizeClass="w-11 h-11"
          />
          <div className="min-w-0 flex-1">
            <div className="text-xs text-white font-medium truncate leading-snug">{hit.title}</div>
            <div className="text-[10px] text-stone-400 truncate mt-0.5">
              {hit.category ? `${hit.category} • ` : ""}
              {formatDownloadCount(hit.downloads)}
            </div>
          </div>
        </div>
        <div className="mt-auto flex items-center justify-between gap-1.5 pt-2 border-t border-[#2a2a30]">
          <span className="text-[10px] text-stone-500 truncate min-w-0">
            {tracked?.item.version_number ? `📌 ${tracked.item.version_number}` : hit.author}
          </span>
          <div className="flex items-center gap-1 shrink-0">
            <button
              type="button"
              onClick={() => openModrinthPage(hit.slug)}
              title="Buka halaman mod di Modrinth"
              className="p-1 text-stone-400 hover:text-emerald-300 transition-colors"
            >
              <ExternalLink className="w-3 h-3" />
            </button>
            <button
              type="button"
              data-sfx="tab"
              disabled={!isOnline}
              onClick={onPickVersion}
              title={
                added
                  ? "Ubah versi mod yang digunakan pada instance ini"
                  : "Pilih versi Modrinth spesifik (opsional)"
              }
              className="p-1 bg-[#18181f] hover:bg-[#262632] border border-[#3a3a48] hover:border-orange-500/70 text-orange-400 transition-colors disabled:opacity-40"
            >
              <Tag className="w-3 h-3" />
            </button>
            <button
              type="button"
              disabled={added}
              onClick={onAdd}
              className={`px-2 py-1 text-[11px] shrink-0 inline-flex items-center justify-center gap-1 ${
                added
                  ? "bg-[#1a2e18] border border-emerald-700/60 text-emerald-400"
                  : "mc-small-green-btn text-white"
              }`}
            >
              {added ? <Check className="w-3 h-3" /> : <Plus className="w-3 h-3" />}
              <span>{added ? "Ada" : "Tambah"}</span>
            </button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="mc-card p-3.5 flex flex-col gap-3">
      <div className="flex items-start gap-3 min-w-0">
        <ModIconThumb
          iconUrl={hit.icon_url}
          name={hit.title}
          fallback="package"
          sizeClass="w-12 h-12"
        />
        <div className="min-w-0 flex-1">
          <div className="text-sm text-white font-medium leading-tight truncate">{hit.title}</div>
          <div className="flex flex-wrap items-center gap-1.5 mt-1">
            {hit.category && renderModCategoryBadge(hit.category, true)}
            <span className="text-[10px] text-stone-500">
              {formatDownloadCount(hit.downloads)}
            </span>
          </div>
          <div className="text-[10.5px] text-stone-400 truncate mt-0.5">oleh {hit.author}</div>
          {tracked?.item.version_number && (
            <div className="mt-1 inline-flex items-center gap-1 px-1.5 py-0.5 text-[10px] bg-orange-950/60 border border-orange-500/50 text-orange-300">
              <Tag className="w-2.5 h-2.5" />
              <span>Pinned: {tracked.item.version_number}</span>
            </div>
          )}
        </div>
      </div>
      <p className="text-xs text-stone-300/90 leading-relaxed line-clamp-3">{hit.description}</p>
      <div className="mt-auto pt-2.5 border-t border-[#2a2a30] flex items-center justify-between gap-2">
        <button
          type="button"
          onClick={() => openModrinthPage(hit.slug)}
          title="Buka halaman mod di Modrinth"
          className="px-2 py-1 text-[10.5px] bg-[#17171d] hover:bg-[#252530] border border-[#393947] hover:border-emerald-500/70 text-stone-300 hover:text-emerald-300 inline-flex items-center gap-1 transition-colors shrink-0"
        >
          <ExternalLink className="w-3 h-3" />
          <span>Web</span>
        </button>
        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            data-sfx="tab"
            disabled={!isOnline}
            onClick={onPickVersion}
            title={
              added
                ? "Ubah versi mod yang digunakan pada instance ini"
                : "Pilih versi Modrinth spesifik (opsional) sebelum menambah"
            }
            className="px-2 py-1.5 text-[10.5px] bg-[#18181f] hover:bg-[#262632] border border-[#3a3a48] hover:border-orange-500/70 text-stone-200 hover:text-white inline-flex items-center justify-center gap-1 transition-colors disabled:opacity-40"
          >
            <Tag className="w-3 h-3 text-orange-400" />
            <span>{added ? "Ubah Versi" : "Pilih Versi"}</span>
          </button>
          <button
            type="button"
            disabled={added}
            onClick={onAdd}
            title={
              added
                ? "Mod sudah ada di instance ini"
                : "Tambah langsung dengan versi terbaru kompatibel"
            }
            className={`px-2.5 py-1.5 text-xs shrink-0 inline-flex items-center gap-1 ${
              added
                ? "bg-[#1a2e18] border border-emerald-700/60 text-emerald-400"
                : "mc-small-green-btn text-white"
            }`}
          >
            {added ? <Check className="w-3.5 h-3.5" /> : <Download className="w-3.5 h-3.5" />}
            <span>{added ? "Ditambah" : "Tambah"}</span>
          </button>
        </div>
      </div>
    </div>
  );
}

function ModVersionPickerModal({
  target,
  mcVersion,
  isOnline,
  onConfirm,
  onClose,
}: {
  target: VersionPickerTarget;
  mcVersion: string;
  isOnline: boolean;
  onConfirm: (chosen: ModrinthVersionItem | null, allKnownFilenames: string[]) => void;
  onClose: () => void;
}) {
  const [versions, setVersions] = useState<ModrinthVersionItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [channel, setChannel] = useState<ReleaseChannelFilter>("all");
  const [showAllMcVersions, setShowAllMcVersions] = useState(false);

  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    if (!isOnline) {
      setLoading(false);
      setError("Mode Offline: butuh internet untuk mengambil daftar versi Modrinth.");
      return;
    }
    let cancelled = false;
    setLoading(true);
    setError(null);
    api
      .fetchModrinthVersions(target.slug, mcVersion, !showAllMcVersions)
      .then((list) => {
        if (!cancelled) {
          setVersions(list);
          setLoading(false);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setError(String(err));
          setVersions([]);
          setLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [target.slug, mcVersion, showAllMcVersions, isOnline]);

  const filteredVersions = useMemo(() => {
    if (channel === "all") return versions;
    return versions.filter((v) => v.version_type.toLowerCase() === channel);
  }, [versions, channel]);

  const allKnownFilenames = useMemo(
    () =>
      versions
        .map((v) => v.filename)
        .filter((f): f is string => Boolean(f && f.trim())),
    [versions]
  );

  const channelCounts = useMemo(() => {
    const counts = { all: versions.length, release: 0, beta: 0, alpha: 0 };
    for (const v of versions) {
      const t = v.version_type.toLowerCase();
      if (t === "release") counts.release += 1;
      else if (t === "beta") counts.beta += 1;
      else if (t === "alpha") counts.alpha += 1;
    }
    return counts;
  }, [versions]);

  const latestMatchingVersion = versions.find((v) => v.game_versions.includes(mcVersion));

  return (
    <div
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-[2px] flex items-center justify-center p-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="w-full max-w-2xl max-h-[84vh] bg-[#18181d] border-2 border-[#3c3c48] shadow-[0_24px_60px_rgba(0,0,0,0.85)] flex flex-col">
        {/* Modal Header */}
        <div className="px-4 py-3.5 bg-[#141418] border-b border-[#2e2e38] flex items-center justify-between gap-3">
          <div className="flex items-center gap-3 min-w-0">
            <ModIconThumb
              iconUrl={target.iconUrl}
              name={target.name}
              fallback="package"
              sizeClass="w-10 h-10"
            />
            <div className="min-w-0">
              <div className="text-sm text-white truncate">
                {target.mode === "add" ? `Pilih Versi — ${target.name}` : `Ubah Versi — ${target.name}`}
              </div>
              <div className="text-[11px] text-stone-400 truncate mt-0.5">
                Modrinth: <span className="text-stone-300">{target.slug}</span> • Target:{" "}
                <span className="text-orange-300">MC {mcVersion} (Fabric)</span>
              </div>
            </div>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={() => openModrinthPage(target.slug)}
              className="px-2.5 py-1.5 text-[11px] bg-[#222229] hover:bg-[#2e2e3a] border border-[#3d3d4a] hover:border-emerald-500/70 text-stone-200 hover:text-emerald-300 inline-flex items-center gap-1 transition-colors"
              title="Buka halaman mod di Modrinth"
            >
              <ExternalLink className="w-3.5 h-3.5" />
              <span>Buka Web</span>
            </button>
            <button
              type="button"
              onClick={onClose}
              aria-label="Tutup modal versi"
              className="w-8 h-8 bg-[#222229] hover:bg-[#30303a] border border-[#3d3d4a] text-stone-300 hover:text-white flex items-center justify-center shrink-0 transition-colors"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Filter Toolbar */}
        <div className="px-4 py-2.5 bg-[#1b1b21] border-b border-[#2d2d36] flex flex-wrap items-center justify-between gap-2 text-xs">
          <div className="flex flex-wrap items-center gap-1.5">
            {(
              [
                ["all", `Semua (${channelCounts.all})`],
                ["release", `Release (${channelCounts.release})`],
                ["beta", `Beta (${channelCounts.beta})`],
                ["alpha", `Alpha (${channelCounts.alpha})`],
              ] as const
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                data-sfx="tab"
                onClick={() => setChannel(id)}
                className={`px-2.5 py-1 text-[11px] border transition-colors ${
                  channel === id
                    ? "bg-[#3a8626] border-[#6ace4a] text-white"
                    : "bg-[#15151a] hover:bg-[#23232c] border-[#343440] text-stone-300"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          <label className="inline-flex items-center gap-2 cursor-pointer text-[11px] text-stone-300">
            <input
              type="checkbox"
              checked={showAllMcVersions}
              onChange={(e) => setShowAllMcVersions(e.target.checked)}
              className="accent-orange-500"
            />
            <span>Tampilkan semua versi MC</span>
          </label>
        </div>

        {/* Auto / Latest Option */}
        <div className="px-4 pt-3 pb-2">
          <div
            className={`p-3 border flex items-center justify-between gap-3 ${
              target.currentVersionId === null
                ? "bg-[#1a2819] border-[#46a832]"
                : "bg-[#15151a] border-[#33333e]"
            }`}
          >
            <div className="min-w-0">
              <div className="flex items-center gap-2 text-xs text-white">
                <Sparkles className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                <span>Otomatis (Versi Terbaru Kompatibel MC {mcVersion})</span>
                {target.mode === "change" && target.currentVersionId === null && (
                  <span className="px-1.5 py-0.5 text-[9.5px] bg-emerald-950 border border-emerald-500/70 text-emerald-300">
                    AKTIF
                  </span>
                )}
              </div>
              <div className="text-[11px] text-stone-400 mt-0.5 truncate">
                {latestMatchingVersion
                  ? `Terbaru saat ini: ${latestMatchingVersion.version_number}`
                  : "Launcher otomatis mengunduh rilis Fabric terbaru yang cocok saat PLAY."}
              </div>
            </div>
            <button
              type="button"
              data-sfx="success"
              onClick={() => onConfirm(null, allKnownFilenames)}
              className="mc-small-green-btn px-3 py-1.5 text-xs text-white shrink-0"
            >
              {target.mode === "add" ? "Tambah (Auto)" : "Pakai Auto"}
            </button>
          </div>
        </div>

        {/* Version List */}
        <div className="flex-1 overflow-y-auto px-4 pb-4 space-y-2">
          {loading ? (
            <div className="py-10 flex flex-col items-center justify-center gap-2 text-xs text-stone-400">
              <Loader2 className="w-5 h-5 animate-spin text-orange-400" />
              <span>Mengambil daftar versi dari Modrinth...</span>
            </div>
          ) : error ? (
            <div className="py-8 text-center text-xs text-red-400">⚠ {error}</div>
          ) : filteredVersions.length === 0 ? (
            <div className="py-8 text-center text-xs text-stone-400 space-y-2">
              <div>
                Tidak ditemukan versi Modrinth untuk filter{" "}
                {showAllMcVersions ? "channel ini" : `MC ${mcVersion} (Fabric)`}.
              </div>
              {!showAllMcVersions && (
                <button
                  type="button"
                  onClick={() => setShowAllMcVersions(true)}
                  className="px-3 py-1.5 bg-[#26262f] hover:bg-[#33333f] border border-[#424252] text-orange-300"
                >
                  Tampilkan semua versi MC
                </button>
              )}
            </div>
          ) : (
            filteredVersions.map((ver) => {
              const isSelected = target.currentVersionId === ver.id;
              const matchesInstanceMc = ver.game_versions.includes(mcVersion);
              const ch = ver.version_type.toLowerCase();
              const chClass =
                ch === "release"
                  ? "bg-emerald-950/75 border-emerald-600/60 text-emerald-300"
                  : ch === "beta"
                  ? "bg-amber-950/75 border-amber-600/60 text-amber-300"
                  : "bg-red-950/75 border-red-600/60 text-red-300";

              return (
                <div
                  key={ver.id}
                  className={`p-3 border flex items-center justify-between gap-3 transition-colors ${
                    isSelected
                      ? "bg-[#261f16] border-orange-500"
                      : "bg-[#141419] hover:bg-[#1c1c24] border-[#2e2e38]"
                  }`}
                >
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="text-xs text-white truncate">{ver.version_number}</span>
                      <span className={`px-1.5 py-0.5 text-[9px] uppercase border ${chClass}`}>
                        {ver.version_type}
                      </span>
                      {isSelected && (
                        <span className="px-1.5 py-0.5 text-[9px] bg-orange-500/20 border border-orange-500/70 text-orange-300">
                          TERPILIH
                        </span>
                      )}
                      {!matchesInstanceMc && (
                        <span className="px-1.5 py-0.5 text-[9px] bg-amber-950/70 border border-amber-600/60 text-amber-300">
                          Beda versi MC
                        </span>
                      )}
                    </div>

                    {ver.name && ver.name !== ver.version_number && (
                      <div className="text-[11px] text-stone-300 truncate">{ver.name}</div>
                    )}

                    <div className="flex flex-wrap items-center gap-2 text-[10px] text-stone-400">
                      <span>
                        MC:{" "}
                        <span className="text-stone-300">
                          {ver.game_versions.slice(0, 4).join(", ")}
                          {ver.game_versions.length > 4
                            ? ` +${ver.game_versions.length - 4}`
                            : ""}
                        </span>
                      </span>
                      {ver.file_size > 0 && <span>• {formatBytes(ver.file_size)}</span>}
                      {ver.date_published && <span>• {formatDateShort(ver.date_published)}</span>}
                    </div>
                  </div>

                  <button
                    type="button"
                    data-sfx="success"
                    onClick={() => onConfirm(ver, allKnownFilenames)}
                    className={`px-3 py-1.5 text-xs shrink-0 transition-colors ${
                      isSelected
                        ? "bg-orange-600 hover:bg-orange-500 border border-orange-400 text-white"
                        : "bg-[#262630] hover:bg-[#3a8626] border border-[#40404e] hover:border-[#6ace4a] text-stone-100 hover:text-white"
                    }`}
                  >
                    {target.mode === "add" ? "Tambah" : isSelected ? "Aktif" : "Pilih"}
                  </button>
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}

function DependencyChoiceModal({
  target,
  downloadsDir,
  checkingDownloads,
  onAutoDownload,
  onManualDownload,
  onSkip,
  onCheckDownloads,
  onOpenDownloadsFolder,
  onOpenSingleManual,
  onClose,
}: {
  target: DependencyModalTarget;
  downloadsDir: string | null;
  checkingDownloads: boolean;
  onAutoDownload: () => void;
  onManualDownload: () => void;
  onSkip: () => void;
  onCheckDownloads: () => void;
  onOpenDownloadsFolder: () => void;
  onOpenSingleManual: (dep: PendingModDependency) => void;
  onClose: () => void;
}) {
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const hasManual = target.deps.some((d) => d.status === "manual");

  return (
    <div
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-[2px] flex items-center justify-center p-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="w-full max-w-xl max-h-[84vh] bg-[#18181d] border-2 border-sky-700/70 shadow-[0_24px_60px_rgba(0,0,0,0.85)] flex flex-col">
        {/* Header */}
        <div className="px-4 py-3.5 bg-[#141418] border-b border-[#2e2e38] flex items-center justify-between gap-3">
          <div className="min-w-0">
            <div className="text-sm text-white font-medium truncate">
              Dependency Wajib untuk {target.parentName}
            </div>
            <div className="text-[11px] text-stone-400 mt-0.5">
              Ditemukan {target.deps.length} dependency yang belum terpasang. Pilih cara
              mengunduhnya:
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Tutup modal dependency"
            className="w-8 h-8 bg-[#222229] hover:bg-[#30303a] border border-[#3d3d4a] text-stone-300 hover:text-white flex items-center justify-center shrink-0 transition-colors"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Dependency List */}
        <div className="flex-1 overflow-y-auto px-4 py-3 space-y-2">
          {target.deps.map((dep) => (
            <div
              key={dep.slug}
              className="p-3 bg-[#141419] border border-[#2f2f3b] border-l-[3px] border-l-sky-500 flex items-center justify-between gap-3"
            >
              <div className="flex items-center gap-2.5 min-w-0 flex-1">
                <ModIconThumb
                  iconUrl={dep.icon_url}
                  name={dep.name}
                  fallback="package"
                  sizeClass="w-10 h-10"
                />
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="text-xs text-white font-medium truncate">{dep.name}</span>
                    {renderModCategoryBadge("Dependency", true)}
                    {dep.status === "manual" && (
                      <span className="text-[9.5px] px-1.5 py-0.5 bg-amber-950/70 border border-amber-600/60 text-amber-200">
                        Menunggu di Downloads
                      </span>
                    )}
                  </div>
                  <div className="text-[10px] text-stone-400 font-mono truncate mt-0.5">
                    {dep.version_number ?? dep.slug}
                    {dep.filename ? ` • ${dep.filename}` : ""}
                  </div>
                </div>
              </div>
              <div className="flex items-center gap-1 shrink-0">
                <button
                  type="button"
                  onClick={() => onOpenSingleManual(dep)}
                  className="px-2 py-1 text-[10.5px] bg-[#22222c] hover:bg-amber-950/70 border border-[#3d3d4a] hover:border-amber-500/70 text-stone-200 hover:text-amber-200 inline-flex items-center gap-1"
                  title="Buka link download langsung ke browser (simpan ke Downloads)"
                >
                  <Download className="w-3 h-3" />
                  <span>Unduh</span>
                </button>
                <button
                  type="button"
                  onClick={() => openModrinthPage(dep.slug)}
                  className="p-1.5 bg-[#22222c] hover:bg-[#2d2d3a] border border-[#3d3d4a] hover:border-emerald-500/70 text-stone-300 hover:text-emerald-300"
                  title="Buka halaman mod di Modrinth"
                >
                  <ExternalLink className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          ))}

          {hasManual && (
            <div className="bg-amber-950/40 border border-amber-700/60 p-3 text-[11px] text-amber-100 space-y-2">
              <div>
                Launcher sedang memantau folder{" "}
                <code className="text-amber-200">{downloadsDir ?? "Downloads"}</code>. Begitu file{" "}
                <code>.jar</code> selesai diunduh, launcher otomatis memindahkannya ke folder{" "}
                <code>mods/</code> instance ini.
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  disabled={checkingDownloads}
                  onClick={onCheckDownloads}
                  className="px-2.5 py-1 bg-amber-900/70 hover:bg-amber-800/80 border border-amber-500/70 text-amber-100 inline-flex items-center gap-1 disabled:opacity-50"
                >
                  <RefreshCw className={`w-3 h-3 ${checkingDownloads ? "animate-spin" : ""}`} />
                  <span>{checkingDownloads ? "Mengecek..." : "Cek Downloads Sekarang"}</span>
                </button>
                <button
                  type="button"
                  onClick={onOpenDownloadsFolder}
                  className="px-2.5 py-1 bg-[#222229] hover:bg-[#30303a] border border-[#3d3d4a] text-stone-200 inline-flex items-center gap-1"
                >
                  <FolderOpen className="w-3 h-3" />
                  <span>Buka Folder Downloads</span>
                </button>
              </div>
            </div>
          )}
        </div>

        {/* Footer Actions */}
        <div className="px-4 py-3 bg-[#141418] border-t border-[#2e2e38] flex flex-wrap items-center justify-end gap-2">
          <button
            type="button"
            onClick={onSkip}
            className="px-3 py-1.5 text-xs bg-[#24242c] hover:bg-[#32323c] border border-[#3e3e4a] text-stone-200"
          >
            Tidak
          </button>
          <button
            type="button"
            onClick={onManualDownload}
            className="px-3 py-1.5 text-xs bg-amber-950/80 hover:bg-amber-900/80 border border-amber-600/70 text-amber-100 inline-flex items-center gap-1.5"
          >
            <ExternalLink className="w-3.5 h-3.5" />
            <span>Download Manual</span>
          </button>
          <button
            type="button"
            onClick={onAutoDownload}
            className="mc-small-green-btn px-3.5 py-1.5 text-xs text-white inline-flex items-center gap-1.5"
          >
            <Download className="w-3.5 h-3.5" />
            <span>Download Otomatis</span>
          </button>
        </div>
      </div>
    </div>
  );
}

function ModToggleSwitch({
  checked,
  onChange,
}: {
  checked: boolean;
  onChange: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onChange}
      className={`w-11 h-6 p-0.5 border transition-colors flex items-center shrink-0 ${
        checked
          ? "bg-[#3a8626] border-[#6ace4a] justify-end"
          : "bg-[#161618] border-[#3d3d45] justify-start"
      }`}
    >
      <span className="w-4 h-4 bg-white block" />
    </button>
  );
}
