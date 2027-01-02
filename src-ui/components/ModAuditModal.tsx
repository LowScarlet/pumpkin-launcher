import {
  AlertTriangle,
  ArrowUpCircle,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  FileWarning,
  Loader2,
  ShieldCheck,
  Sparkles,
  Trash2,
  X,
  XCircle,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api } from "../lib/api";
import type {
  InstalledModFile,
  InstanceProfile,
  LauncherConfig,
  ModCompatInfo,
  ModToggleItem,
  ModUpdateInfo,
} from "../types";

const BUNDLED_SYSTEM_MODS = new Set(["pumpkin-presence.jar"]);

export interface DuplicateModEntry {
  modKey: string;
  kept: InstalledModFile;
  duplicates: InstalledModFile[];
}

function compareNaturalVersion(a: string, b: string): number {
  const pa = a.split(/[^0-9]+/).filter(Boolean).map((n) => parseInt(n, 10));
  const pb = b.split(/[^0-9]+/).filter(Boolean).map((n) => parseInt(n, 10));
  const len = Math.max(pa.length, pb.length);
  for (let i = 0; i < len; i += 1) {
    const na = pa[i] ?? 0;
    const nb = pb[i] ?? 0;
    if (na !== nb) return na - nb;
  }
  return a.localeCompare(b);
}

function mcVersionTokens(mcVersion: string): { exact: string; minor: string | null } {
  const clean = mcVersion.trim().toLowerCase();
  const parts = clean.split(".");
  // e.g. "26.4.1" -> exact "26.4.1", minor "26.4"; "1.21.4" -> exact "1.21.4", minor "1.21"
  const minor =
    parts.length >= 3
      ? parts[0] === "1"
        ? `${parts[0]}.${parts[1]}`
        : `${parts[0]}.${parts[1]}`
      : null;
  return { exact: clean, minor };
}

function scoreFilenameForMc(
  file: InstalledModFile,
  mcVersion: string,
  preferredFilenames: Set<string>
): number {
  const lower = file.filename.toLowerCase();
  let score = 0;
  if (preferredFilenames.has(lower)) score += 1000;
  const { exact, minor } = mcVersionTokens(mcVersion);
  if (exact && lower.includes(exact)) score += 200;
  else if (minor && lower.includes(minor)) score += 100;
  return score;
}

/**
 * Groups enabled `.jar` files by `mod_id` (from fabric.mod.json / quilt.mod.json / mods.toml)
 * and identifies duplicate / older versions that would conflict in Fabric Loader.
 */
export function detectDuplicateModJars(
  installedFiles: InstalledModFile[],
  mcVersion: string,
  trackedMods: ModToggleItem[],
  compatBySlug?: Record<string, ModCompatInfo>
): DuplicateModEntry[] {
  const preferredFilenames = new Set<string>();
  for (const m of trackedMods) {
    if (m.filename) preferredFilenames.add(m.filename.trim().toLowerCase());
    const cFile = compatBySlug?.[m.slug]?.filename;
    if (cFile) preferredFilenames.add(cFile.trim().toLowerCase());
  }

  const groups = new Map<string, InstalledModFile[]>();
  for (const file of installedFiles) {
    if (!file.enabled) continue;
    const lower = file.filename.toLowerCase();
    if (BUNDLED_SYSTEM_MODS.has(lower)) continue;

    let key = (file.mod_id ?? "").trim().toLowerCase();
    if (!key) {
      // Fallback: strip trailing version segment from filename (e.g. "foo-fabric-1.2.3.jar" -> "foo")
      const stem = lower.replace(/\.jar$/, "");
      const m = /^([a-z0-9_]+?)(?:[-_+ ](?:fabric|mc|v)?\d|\+\d)/i.exec(stem);
      if (m && m[1].length >= 3) {
        key = `name:${m[1]}`;
      }
    }
    if (!key) continue;
    const bucket = groups.get(key) ?? [];
    bucket.push(file);
    groups.set(key, bucket);
  }

  const result: DuplicateModEntry[] = [];
  for (const [modKey, files] of groups.entries()) {
    if (files.length < 2) continue;
    const sorted = [...files].sort((a, b) => {
      const sa = scoreFilenameForMc(a, mcVersion, preferredFilenames);
      const sb = scoreFilenameForMc(b, mcVersion, preferredFilenames);
      if (sa !== sb) return sb - sa;
      const va = a.version ?? a.filename;
      const vb = b.version ?? b.filename;
      const cmp = compareNaturalVersion(vb, va);
      if (cmp !== 0) return cmp;
      return b.filename.localeCompare(a.filename);
    });
    result.push({
      modKey,
      kept: sorted[0],
      duplicates: sorted.slice(1),
    });
  }

  result.sort((a, b) => a.kept.filename.localeCompare(b.kept.filename));
  return result;
}

/**
 * Checks whether a filename explicitly references an older Minecraft version
 * (e.g. `26.3`, `1.21.4`) that does NOT match the instance's current MC version.
 */
function looksLikeDifferentMcVersion(filename: string, mcVersion: string): string | null {
  const lower = filename.toLowerCase();
  const { exact, minor } = mcVersionTokens(mcVersion);
  if (exact && lower.includes(exact)) return null;
  if (minor && lower.includes(minor)) return null;

  // Match MC-style tokens like mc26.3, +26.3, -26.3, v26.3, 1.21.4, 1.20.1
  const mcMatch =
    /(?:mc|[-+_.]|v)(26\.\d+(?:\.\d+)?|1\.(?:1[6-9]|2\d)(?:\.\d+)?)(?=$|[^0-9])/i.exec(lower);
  if (!mcMatch) return null;
  const found = mcMatch[1].toLowerCase();
  if (found === exact || (minor && found === minor)) return null;
  return found;
}

function fileMatchesMod(file: InstalledModFile, modItem: ModToggleItem, compat?: ModCompatInfo): boolean {
  const lower = file.filename.toLowerCase();
  const base = lower.endsWith(".disabled") ? lower.slice(0, -".disabled".length) : lower;
  if (modItem.filename && modItem.filename.trim().toLowerCase() === base) return true;
  if (compat?.filename && compat.filename.trim().toLowerCase() === base) return true;
  const slugNorm = modItem.slug.toLowerCase().replace(/[^a-z0-9]/g, "");
  const idNorm = (file.mod_id ?? "").toLowerCase().replace(/[^a-z0-9]/g, "");
  if (slugNorm.length > 0 && idNorm === slugNorm) return true;
  const s = modItem.slug.toLowerCase();
  const compact = s.replace(/-/g, "");
  if (lower.startsWith(`${s}-extra`) || lower.startsWith(`${s}_extra`)) return false;
  return (
    lower.startsWith(`${s}-`) ||
    lower.startsWith(`${s}_`) ||
    lower.startsWith(`${compact}-`) ||
    lower.startsWith(`${compact}_`)
  );
}

interface ModAuditModalProps {
  instance: InstanceProfile;
  isOnline: boolean;
  onUpdateInstance: (id: string, patch: Partial<InstanceProfile>) => void;
  onConfigReplaced?: (cfg: LauncherConfig) => void;
  onDone: (summaryMessage: string) => void;
  onClose: () => void;
}

export function ModAuditModal({
  instance,
  isOnline,
  onUpdateInstance,
  onConfigReplaced,
  onDone,
  onClose,
}: ModAuditModalProps) {
  const [loading, setLoading] = useState(true);
  const [applying, setApplying] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [installedFiles, setInstalledFiles] = useState<InstalledModFile[]>([]);
  const [compatMap, setCompatMap] = useState<Record<string, ModCompatInfo>>({});
  const [updateMap, setUpdateMap] = useState<Record<string, ModUpdateInfo>>({});
  const [showReadyList, setShowReadyList] = useState(false);

  // Selected actions
  const [reenableReleasedSlugs, setReenableReleasedSlugs] = useState<Record<string, boolean>>({});
  const [deleteDupFiles, setDeleteDupFiles] = useState<Record<string, boolean>>({});
  const [disableIncompatSlugs, setDisableIncompatSlugs] = useState<Record<string, boolean>>({});
  const [disableStaleFiles, setDisableStaleFiles] = useState<Record<string, boolean>>({});
  const [updateSlugs, setUpdateSlugs] = useState<Record<string, boolean>>({});

  const allTrackedMods = useMemo(
    () => [...instance.default_mods, ...instance.extra_modrinth_mods],
    [instance.default_mods, instance.extra_modrinth_mods]
  );

  const enabledTrackedMods = useMemo(
    () => allTrackedMods.filter((m) => m.enabled),
    [allTrackedMods]
  );

  const waitingDisabledMods = useMemo(
    () =>
      allTrackedMods.filter(
        (m) => !m.enabled && m.waiting_for_mc_version === instance.minecraft_version
      ),
    [allTrackedMods, instance.minecraft_version]
  );

  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === "Escape" && !applying) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [applying, onClose]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);

    const runAudit = async () => {
      try {
        const slugs = Array.from(
          new Set([...enabledTrackedMods, ...waitingDisabledMods].map((m) => m.slug))
        );
        const [filesRes, compatRes, updatesRes] = await Promise.all([
          api.listInstalledMods(instance.id),
          isOnline && slugs.length > 0
            ? api.checkModsCompat(slugs, instance.minecraft_version).catch(() => [])
            : Promise.resolve<ModCompatInfo[]>([]),
          isOnline && instance.loader_mode === "Fabric"
            ? api.checkModUpdates(instance.id).catch(() => [])
            : Promise.resolve<ModUpdateInfo[]>([]),
        ]);

        if (cancelled) return;

        const cMap: Record<string, ModCompatInfo> = {};
        for (const c of compatRes) cMap[c.slug] = c;

        const uMap: Record<string, ModUpdateInfo> = {};
        for (const u of updatesRes) uMap[u.slug] = u;

        setInstalledFiles(filesRes);
        setCompatMap(cMap);
        setUpdateMap(uMap);

        // Pre-check waiting mods that have now released for this MC version!
        const initReenable: Record<string, boolean> = {};
        for (const m of waitingDisabledMods) {
          if (cMap[m.slug]?.compatible) {
            initReenable[m.slug] = true;
          }
        }
        setReenableReleasedSlugs(initReenable);

        // Pre-check all detected duplicates for safe cleanup
        const dups = detectDuplicateModJars(
          filesRes,
          instance.minecraft_version,
          allTrackedMods,
          cMap
        );
        const dupFileSet = new Set<string>();
        const initDup: Record<string, boolean> = {};
        for (const g of dups) {
          for (const d of g.duplicates) {
            initDup[d.filename] = true;
            dupFileSet.add(d.filename);
          }
        }
        setDeleteDupFiles(initDup);

        // Pre-check incompatible enabled tracked mods to disable temporarily
        const initIncompat: Record<string, boolean> = {};
        const incompatSlugs = new Set<string>();
        for (const m of enabledTrackedMods) {
          const c = cMap[m.slug];
          if (c && !c.compatible) {
            initIncompat[m.slug] = true;
            incompatSlugs.add(m.slug);
          }
        }
        setDisableIncompatSlugs(initIncompat);

        // Pre-check stale untracked local .jar files referencing an older MC version
        const initStale: Record<string, boolean> = {};
        for (const f of filesRes) {
          if (!f.enabled || dupFileSet.has(f.filename)) continue;
          if (BUNDLED_SYSTEM_MODS.has(f.filename.toLowerCase())) continue;
          const oldVer = looksLikeDifferentMcVersion(f.filename, instance.minecraft_version);
          if (!oldVer) continue;
          // Skip if already covered by an incompatible tracked mod above
          const coveredByIncompat = enabledTrackedMods.some(
            (m) => incompatSlugs.has(m.slug) && fileMatchesMod(f, m, cMap[m.slug])
          );
          if (!coveredByIncompat) {
            initStale[f.filename] = true;
          }
        }
        setDisableStaleFiles(initStale);

        // Pre-check available updates
        const initUpd: Record<string, boolean> = {};
        for (const m of enabledTrackedMods) {
          if (uMap[m.slug]?.has_update) {
            initUpd[m.slug] = true;
          }
        }
        setUpdateSlugs(initUpd);
      } catch (e) {
        if (!cancelled) setError(String(e));
      } finally {
        if (!cancelled) setLoading(false);
      }
    };

    runAudit();
    return () => {
      cancelled = true;
    };
  }, [instance.id, instance.minecraft_version, instance.loader_mode, isOnline]);

  const duplicateGroups = useMemo(
    () =>
      detectDuplicateModJars(
        installedFiles,
        instance.minecraft_version,
        allTrackedMods,
        compatMap
      ),
    [installedFiles, instance.minecraft_version, allTrackedMods, compatMap]
  );

  const duplicateFilenameSet = useMemo(() => {
    const s = new Set<string>();
    for (const g of duplicateGroups) {
      for (const d of g.duplicates) s.add(d.filename);
    }
    return s;
  }, [duplicateGroups]);

  const incompatibleMods = useMemo(
    () =>
      enabledTrackedMods.filter((m) => {
        const c = compatMap[m.slug];
        return c ? !c.compatible : false;
      }),
    [enabledTrackedMods, compatMap]
  );

  const staleLocalJars = useMemo(() => {
    const incompatSet = new Set(incompatibleMods.map((m) => m.slug));
    const out: { file: InstalledModFile; detectedMc: string }[] = [];
    for (const f of installedFiles) {
      if (!f.enabled || duplicateFilenameSet.has(f.filename)) continue;
      if (BUNDLED_SYSTEM_MODS.has(f.filename.toLowerCase())) continue;
      const oldVer = looksLikeDifferentMcVersion(f.filename, instance.minecraft_version);
      if (!oldVer) continue;
      const coveredByIncompat = enabledTrackedMods.some(
        (m) => incompatSet.has(m.slug) && fileMatchesMod(f, m, compatMap[m.slug])
      );
      if (!coveredByIncompat) {
        out.push({ file: f, detectedMc: oldVer });
      }
    }
    return out;
  }, [
    installedFiles,
    duplicateFilenameSet,
    instance.minecraft_version,
    incompatibleMods,
    enabledTrackedMods,
    compatMap,
  ]);

  const newlyReleasedMods = useMemo(
    () => waitingDisabledMods.filter((m) => compatMap[m.slug]?.compatible),
    [waitingDisabledMods, compatMap]
  );

  const updatableMods = useMemo(
    () => enabledTrackedMods.filter((m) => updateMap[m.slug]?.has_update),
    [enabledTrackedMods, updateMap]
  );

  const readyMods = useMemo(
    () =>
      enabledTrackedMods.filter(
        (m) => compatMap[m.slug]?.compatible && !updateMap[m.slug]?.has_update
      ),
    [enabledTrackedMods, compatMap, updateMap]
  );

  const selectedReenableCount = newlyReleasedMods.filter((m) => reenableReleasedSlugs[m.slug]).length;
  const selectedDupCount = Object.values(deleteDupFiles).filter(Boolean).length;
  const selectedIncompatCount = incompatibleMods.filter((m) => disableIncompatSlugs[m.slug]).length;
  const selectedStaleCount = staleLocalJars.filter((s) => disableStaleFiles[s.file.filename]).length;
  const selectedUpdateCount = updatableMods.filter((m) => updateSlugs[m.slug]).length;
  const totalSelectedActions =
    selectedReenableCount +
    selectedDupCount +
    selectedIncompatCount +
    selectedStaleCount +
    selectedUpdateCount;

  const handleApplyAll = async () => {
    if (applying) return;
    setApplying(true);
    setError(null);
    try {
      const actionsSummary: string[] = [];

      // 1. Delete selected duplicate .jar files
      const dupFilenames = Object.entries(deleteDupFiles)
        .filter(([, checked]) => checked)
        .map(([fname]) => fname);
      if (dupFilenames.length > 0) {
        await api.cleanupModFiles(instance.id, dupFilenames, null);
        actionsSummary.push(`${dupFilenames.length} file duplikat dihapus`);
      }

      // 2. Apply config changes for both newly released mods (re-enable) and incompatible mods (disable + watch)
      const slugsToReenable = new Set(
        newlyReleasedMods.filter((m) => reenableReleasedSlugs[m.slug]).map((m) => m.slug)
      );
      const slugsToDisable = new Set(
        incompatibleMods.filter((m) => disableIncompatSlugs[m.slug]).map((m) => m.slug)
      );

      if (slugsToReenable.size > 0) {
        // Remove stale old .jar/.jar.disabled files for mods being re-enabled so fresh MC version downloads cleanly
        const oldDisabledForReenable: string[] = [];
        for (const f of installedFiles) {
          const matchesReenable = newlyReleasedMods.some(
            (m) => slugsToReenable.has(m.slug) && fileMatchesMod(f, m, compatMap[m.slug])
          );
          if (matchesReenable) {
            const targetFilename = newlyReleasedMods
              .map((m) => compatMap[m.slug]?.filename)
              .find((fn) => fn && fn.toLowerCase() === f.filename.toLowerCase());
            if (!targetFilename) {
              oldDisabledForReenable.push(f.filename);
            }
          }
        }
        if (oldDisabledForReenable.length > 0) {
          await api.cleanupModFiles(instance.id, oldDisabledForReenable, null).catch(() => {});
        }
        actionsSummary.push(`${slugsToReenable.size} mod baru rilis diaktifkan kembali`);
      }

      if (slugsToReenable.size > 0 || slugsToDisable.size > 0) {
        const patch = (m: ModToggleItem): ModToggleItem => {
          if (slugsToReenable.has(m.slug)) {
            const info = compatMap[m.slug];
            return {
              ...m,
              enabled: true,
              waiting_for_mc_version: null,
              version_id: null,
              version_number: info?.version_number ?? null,
              filename: info?.filename ?? null,
            };
          }
          if (slugsToDisable.has(m.slug)) {
            return {
              ...m,
              enabled: false,
              waiting_for_mc_version: instance.minecraft_version,
            };
          }
          return m;
        };
        onUpdateInstance(instance.id, {
          default_mods: instance.default_mods.map(patch),
          extra_modrinth_mods: instance.extra_modrinth_mods.map(patch),
        });
      }

      if (slugsToDisable.size > 0) {
        for (const f of installedFiles) {
          if (!f.enabled || dupFilenames.includes(f.filename)) continue;
          const matchesDisabled = incompatibleMods.some(
            (m) => slugsToDisable.has(m.slug) && fileMatchesMod(f, m, compatMap[m.slug])
          );
          if (matchesDisabled) {
            await api.toggleInstalledMod(instance.id, f.filename, false).catch(() => {});
          }
        }
        actionsSummary.push(
          `${slugsToDisable.size} mod belum rilis dinonaktifkan sementara (dipantau otomatis)`
        );
      }

      // 3. Disable selected stale local .jar files
      const staleToDisable = staleLocalJars
        .filter((s) => disableStaleFiles[s.file.filename])
        .map((s) => s.file.filename);
      for (const fname of staleToDisable) {
        await api.toggleInstalledMod(instance.id, fname, false).catch(() => {});
      }
      if (staleToDisable.length > 0) {
        actionsSummary.push(`${staleToDisable.length} file .jar versi lama dinonaktifkan`);
      }

      // 4. Update selected mods to latest version for current MC
      const slugsToUpdate = updatableMods
        .filter((m) => updateSlugs[m.slug])
        .map((m) => m.slug);
      if (slugsToUpdate.length > 0) {
        const updatedCfg = await api.updateInstanceMods(instance.id, slugsToUpdate);
        onConfigReplaced?.(updatedCfg);
        actionsSummary.push(`${slugsToUpdate.length} mod di-update`);
      }

      onDone(
        actionsSummary.length > 0
          ? `Audit selesai: ${actionsSummary.join(" • ")}.`
          : "Tidak ada perubahan yang diterapkan."
      );
    } catch (e) {
      setError(`Gagal menerapkan pembersihan: ${String(e)}`);
      setApplying(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-black/80 backdrop-blur-[2px] flex items-center justify-center p-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !applying) onClose();
      }}
    >
      <div className="w-full max-w-2xl max-h-[86vh] bg-[#18181f] border-2 border-[#46a832]/75 shadow-[0_24px_64px_rgba(0,0,0,0.9)] flex flex-col overflow-hidden">
        {/* Header */}
        <div className="px-5 py-3.5 bg-[#121218] border-b border-[#2a2a36] flex items-center justify-between gap-3">
          <div className="min-w-0">
            <div className="text-xs font-semibold text-emerald-300 tracking-wider flex items-center gap-1.5">
              <ShieldCheck className="w-4 h-4 shrink-0" />
              <span>AUDIT &amp; BERESKAN MOD — {instance.name.toUpperCase()}</span>
            </div>
            <div className="text-[11px] text-stone-400 mt-0.5">
              Target: <span className="text-white">MC {instance.minecraft_version}</span> (
              {instance.loader_mode}) • Cek duplikat .jar, mod belum rilis, &amp; update tersedia
            </div>
          </div>
          <button
            type="button"
            disabled={applying}
            onClick={onClose}
            className="w-8 h-8 bg-[#24242e] hover:bg-[#323240] border border-[#3b3b48] text-stone-300 hover:text-white flex items-center justify-center shrink-0 disabled:opacity-40"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-5 space-y-4 text-xs">
          {error && (
            <div className="bg-red-950/80 border border-red-700 px-3.5 py-2.5 text-red-200">
              ⚠ {error}
            </div>
          )}

          {loading ? (
            <div className="py-10 flex flex-col items-center justify-center gap-2 text-stone-300">
              <Loader2 className="w-6 h-6 animate-spin text-emerald-400" />
              <span>Memeriksa folder mods/, duplikat .jar, dan status rilis MC {instance.minecraft_version}...</span>
            </div>
          ) : (
            <>
              {/* Quick Overview Pills */}
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                <div className="p-2.5 bg-[#1d1416] border border-red-700/60">
                  <div className="text-[10px] text-red-300">DUPLIKAT .JAR</div>
                  <div className="text-base font-semibold text-white mt-0.5">
                    {duplicateFilenameSet.size}
                  </div>
                </div>
                <div className="p-2.5 bg-[#1e1913] border border-amber-700/60">
                  <div className="text-[10px] text-amber-300">BELUM RILIS / LAMA</div>
                  <div className="text-base font-semibold text-white mt-0.5">
                    {incompatibleMods.length + staleLocalJars.length}
                  </div>
                </div>
                <div className="p-2.5 bg-[#142016] border border-emerald-700/60">
                  <div className="text-[10px] text-emerald-300">SIAP UPDATE</div>
                  <div className="text-base font-semibold text-white mt-0.5">
                    {updatableMods.length}
                  </div>
                </div>
                <div className="p-2.5 bg-[#151922] border border-sky-700/60">
                  <div className="text-[10px] text-sky-300">SUDAH AMAN</div>
                  <div className="text-base font-semibold text-white mt-0.5">
                    {readyMods.length}
                  </div>
                </div>
              </div>

              {newlyReleasedMods.length === 0 &&
                duplicateFilenameSet.size === 0 &&
                incompatibleMods.length === 0 &&
                staleLocalJars.length === 0 &&
                updatableMods.length === 0 && (
                  <div className="bg-emerald-950/50 border border-emerald-700/60 p-4 flex items-center gap-3 text-emerald-200">
                    <CheckCircle2 className="w-5 h-5 text-emerald-400 shrink-0" />
                    <div>
                      <div className="font-medium text-white">Semua mod terlihat bersih &amp; aman!</div>
                      <div className="text-[11px] text-emerald-200/80 mt-0.5">
                        Tidak ditemukan file .jar duplikat, mod tidak kompatibel, maupun update
                        tertunda untuk MC {instance.minecraft_version}.
                      </div>
                    </div>
                  </div>
                )}

              {/* Section 0: Waiting Mods That Have Now Released! */}
              {newlyReleasedMods.length > 0 && (
                <div className="space-y-2">
                  <div className="text-emerald-300 font-medium flex items-center gap-1.5">
                    <Sparkles className="w-3.5 h-3.5" />
                    <span>
                      Kabar Baik! {newlyReleasedMods.length} Mod yang Ditunggu Kini Sudah Rilis di
                      MC {instance.minecraft_version}
                    </span>
                  </div>
                  <div className="bg-[#121e15] border border-emerald-500/70 divide-y divide-[#1d3022] max-h-48 overflow-y-auto">
                    {newlyReleasedMods.map((modItem) => {
                      const info = compatMap[modItem.slug];
                      return (
                        <label
                          key={modItem.slug}
                          className="px-3 py-2 flex items-center justify-between gap-2.5 cursor-pointer hover:bg-[#18291c]"
                        >
                          <div className="flex items-start gap-2.5 min-w-0">
                            <input
                              type="checkbox"
                              checked={Boolean(reenableReleasedSlugs[modItem.slug])}
                              onChange={(e) =>
                                setReenableReleasedSlugs((prev) => ({
                                  ...prev,
                                  [modItem.slug]: e.target.checked,
                                }))
                              }
                              className="accent-emerald-500 mt-0.5 shrink-0"
                            />
                            <div className="min-w-0">
                              <div className="text-white font-medium truncate">{modItem.name}</div>
                              <div className="text-[10px] text-emerald-300 font-mono truncate">
                                Versi baru tersedia: {info?.version_number ?? "Terbaru"}
                              </div>
                            </div>
                          </div>
                          <span className="text-[10px] px-1.5 py-0.5 bg-emerald-950 border border-emerald-600/70 text-emerald-200 shrink-0">
                            Aktifkan Kembali
                          </span>
                        </label>
                      );
                    })}
                  </div>
                </div>
              )}

              {/* Section 1: Duplicate .jar files */}
              {duplicateGroups.length > 0 && (
                <div className="space-y-2">
                  <div className="flex items-center justify-between">
                    <div className="text-red-300 font-medium flex items-center gap-1.5">
                      <Trash2 className="w-3.5 h-3.5" />
                      <span>
                        1. File .jar Duplikat / Versi Lama ({duplicateFilenameSet.size} file — hapus
                        agar tidak crash)
                      </span>
                    </div>
                  </div>
                  <div className="bg-[#141216] border border-red-900/60 divide-y divide-[#282026] max-h-56 overflow-y-auto">
                    {duplicateGroups.map((group) =>
                      group.duplicates.map((dup) => (
                        <label
                          key={dup.filename}
                          className="px-3 py-2 flex items-start gap-2.5 cursor-pointer hover:bg-[#1e171b]"
                        >
                          <input
                            type="checkbox"
                            checked={Boolean(deleteDupFiles[dup.filename])}
                            onChange={(e) =>
                              setDeleteDupFiles((prev) => ({
                                ...prev,
                                [dup.filename]: e.target.checked,
                              }))
                            }
                            className="accent-red-500 mt-0.5 shrink-0"
                          />
                          <div className="min-w-0 flex-1">
                            <div className="text-red-200 font-mono text-[11px] truncate">
                              {dup.filename}
                            </div>
                            <div className="text-[10px] text-stone-400 truncate">
                              Dipertahankan:{" "}
                              <span className="text-emerald-300 font-mono">
                                {group.kept.filename}
                              </span>
                            </div>
                          </div>
                        </label>
                      ))
                    )}
                  </div>
                </div>
              )}

              {/* Section 2: Mods Not Yet Released for Current MC Version */}
              {(incompatibleMods.length > 0 || staleLocalJars.length > 0) && (
                <div className="space-y-2">
                  <div className="text-amber-300 font-medium flex items-center gap-1.5">
                    <AlertTriangle className="w-3.5 h-3.5" />
                    <span>
                      2. Belum Rilis di MC {instance.minecraft_version} / File MC Lama (
                      {incompatibleMods.length + staleLocalJars.length} item — nonaktifkan
                      sementara)
                    </span>
                  </div>
                  <p className="text-[11px] text-stone-400">
                    Mod yang dicentang tidak dihapus permanen — hanya dimatikan (
                    <code>.jar.disabled</code>) supaya MC {instance.minecraft_version} bisa jalan
                    mulus, dan nanti bisa diaktifkan lagi begitu developer mod merilis update.
                  </p>
                  <div className="bg-[#161412] border border-amber-900/60 divide-y divide-[#2a241d] max-h-56 overflow-y-auto">
                    {incompatibleMods.map((modItem) => (
                      <label
                        key={modItem.slug}
                        className="px-3 py-2 flex items-center justify-between gap-2.5 cursor-pointer hover:bg-[#1f1a15]"
                      >
                        <div className="flex items-start gap-2.5 min-w-0">
                          <input
                            type="checkbox"
                            checked={Boolean(disableIncompatSlugs[modItem.slug])}
                            onChange={(e) =>
                              setDisableIncompatSlugs((prev) => ({
                                ...prev,
                                [modItem.slug]: e.target.checked,
                              }))
                            }
                            className="accent-amber-500 mt-0.5 shrink-0"
                          />
                          <div className="min-w-0">
                            <div className="text-amber-100 font-medium truncate">
                              {modItem.name}{" "}
                              <span className="text-[10px] text-stone-400 font-mono">
                                ({modItem.slug})
                              </span>
                            </div>
                            <div className="text-[10px] text-amber-300/85 flex items-center gap-1">
                              <XCircle className="w-3 h-3 shrink-0" />
                              <span>Belum ada rilis resmi untuk MC {instance.minecraft_version}</span>
                            </div>
                          </div>
                        </div>
                        <span className="text-[10px] px-1.5 py-0.5 bg-amber-950 border border-amber-700/60 text-amber-200 shrink-0">
                          Nonaktifkan
                        </span>
                      </label>
                    ))}

                    {staleLocalJars.map(({ file, detectedMc }) => (
                      <label
                        key={file.filename}
                        className="px-3 py-2 flex items-center justify-between gap-2.5 cursor-pointer hover:bg-[#1f1a15]"
                      >
                        <div className="flex items-start gap-2.5 min-w-0">
                          <input
                            type="checkbox"
                            checked={Boolean(disableStaleFiles[file.filename])}
                            onChange={(e) =>
                              setDisableStaleFiles((prev) => ({
                                ...prev,
                                [file.filename]: e.target.checked,
                              }))
                            }
                            className="accent-amber-500 mt-0.5 shrink-0"
                          />
                          <div className="min-w-0">
                            <div className="text-amber-100 font-mono text-[11px] truncate">
                              {file.filename}
                            </div>
                            <div className="text-[10px] text-stone-400 flex items-center gap-1">
                              <FileWarning className="w-3 h-3 text-amber-400 shrink-0" />
                              <span>File lokal masih untuk MC {detectedMc}</span>
                            </div>
                          </div>
                        </div>
                        <span className="text-[10px] px-1.5 py-0.5 bg-amber-950 border border-amber-700/60 text-amber-200 shrink-0">
                          .disabled
                        </span>
                      </label>
                    ))}
                  </div>
                </div>
              )}

              {/* Section 3: Updatable Mods */}
              {updatableMods.length > 0 && (
                <div className="space-y-2">
                  <div className="text-emerald-300 font-medium flex items-center gap-1.5">
                    <ArrowUpCircle className="w-3.5 h-3.5" />
                    <span>
                      3. Siap Update ke Versi Baru MC {instance.minecraft_version} (
                      {updatableMods.length} mod)
                    </span>
                  </div>
                  <div className="bg-[#121814] border border-emerald-900/60 divide-y divide-[#1e2a21] max-h-48 overflow-y-auto">
                    {updatableMods.map((modItem) => {
                      const u = updateMap[modItem.slug];
                      return (
                        <label
                          key={modItem.slug}
                          className="px-3 py-2 flex items-center justify-between gap-2.5 cursor-pointer hover:bg-[#17211a]"
                        >
                          <div className="flex items-start gap-2.5 min-w-0">
                            <input
                              type="checkbox"
                              checked={Boolean(updateSlugs[modItem.slug])}
                              onChange={(e) =>
                                setUpdateSlugs((prev) => ({
                                  ...prev,
                                  [modItem.slug]: e.target.checked,
                                }))
                              }
                              className="accent-emerald-500 mt-0.5 shrink-0"
                            />
                            <div className="min-w-0">
                              <div className="text-white font-medium truncate">{modItem.name}</div>
                              <div className="text-[10px] text-emerald-300 font-mono truncate">
                                {u?.current_version_number ?? "lama"} → {u?.latest_version_number}
                              </div>
                            </div>
                          </div>
                        </label>
                      );
                    })}
                  </div>
                </div>
              )}

              {/* Section 4: Ready & Compatible Summary */}
              {readyMods.length > 0 && (
                <div className="border border-[#2e2e38] bg-[#141419]">
                  <button
                    type="button"
                    onClick={() => setShowReadyList((v) => !v)}
                    className="w-full px-3.5 py-2 flex items-center justify-between text-stone-300 hover:text-white"
                  >
                    <span className="inline-flex items-center gap-1.5">
                      <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400" />
                      <span>
                        {readyMods.length} mod sudah kompatibel &amp; siap di MC{" "}
                        {instance.minecraft_version}
                      </span>
                    </span>
                    {showReadyList ? (
                      <ChevronUp className="w-4 h-4" />
                    ) : (
                      <ChevronDown className="w-4 h-4" />
                    )}
                  </button>
                  {showReadyList && (
                    <div className="px-3.5 pb-3 pt-1 flex flex-wrap gap-1.5 border-t border-[#252530]">
                      {readyMods.map((m) => (
                        <span
                          key={m.slug}
                          className="px-2 py-0.5 text-[10px] bg-emerald-950/50 border border-emerald-800/60 text-emerald-200"
                        >
                          {m.name}
                        </span>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </>
          )}
        </div>

        {/* Footer */}
        <div className="px-5 py-3 bg-[#121218] border-t border-[#2a2a36] flex flex-wrap items-center justify-between gap-2">
          <span className="text-[11px] text-stone-400">
            {loading
              ? "Memeriksa..."
              : totalSelectedActions > 0
              ? `${totalSelectedActions} tindakan dipilih`
              : "Tidak ada tindakan yang perlu dijalankan"}
          </span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={applying}
              onClick={onClose}
              className="px-3.5 py-1.5 text-xs bg-[#24242c] hover:bg-[#32323c] border border-[#3e3e4a] text-stone-200 disabled:opacity-40"
            >
              Tutup
            </button>
            <button
              type="button"
              disabled={loading || applying || totalSelectedActions === 0}
              onClick={handleApplyAll}
              className="mc-small-green-btn px-4 py-1.5 text-xs text-white inline-flex items-center gap-1.5 disabled:opacity-40"
            >
              {applying ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <ShieldCheck className="w-3.5 h-3.5" />
              )}
              <span>
                {applying
                  ? "Membereskan..."
                  : `Bereskan Semua Pilihan (${totalSelectedActions})`}
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
