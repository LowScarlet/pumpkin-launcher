import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  FileWarning,
  Loader2,
  PackageCheck,
  Play,
  RefreshCw,
  X,
  XCircle,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api } from "../lib/api";
import type {
  InstalledModFile,
  InstanceProfile,
  ModCompatInfo,
  ModToggleItem,
} from "../types";

interface InstanceUpdateModalProps {
  instance: InstanceProfile;
  targetVersion: string;
  launchAfterUpdate: boolean;
  onClose: () => void;
  onPlayOldVersion?: () => void;
  onApplyUpdate: (updatedInstance: InstanceProfile, launchNow: boolean) => Promise<void>;
}

const BUNDLED_SYSTEM_MODS = new Set(["pumpkin-presence.jar"]);

export function InstanceUpdateModal({
  instance,
  targetVersion,
  launchAfterUpdate,
  onClose,
  onPlayOldVersion,
  onApplyUpdate,
}: InstanceUpdateModalProps) {
  const isFabric = instance.loader_mode === "Fabric";
  const [loading, setLoading] = useState(true);
  const [applying, setApplying] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [fabricSupported, setFabricSupported] = useState<boolean>(true);
  const [compatList, setCompatList] = useState<ModCompatInfo[]>([]);
  const [installedFiles, setInstalledFiles] = useState<InstalledModFile[]>([]);

  // User-reviewable decisions
  const [disableIncompatSlugs, setDisableIncompatSlugs] = useState<Record<string, boolean>>({});
  const [disableManualFiles, setDisableManualFiles] = useState<Record<string, boolean>>({});

  const enabledModItems = useMemo(() => {
    const map = new Map<string, ModToggleItem>();
    for (const m of [...instance.default_mods, ...instance.extra_modrinth_mods]) {
      if (m.enabled && !map.has(m.slug)) {
        map.set(m.slug, m);
      }
    }
    return Array.from(map.values());
  }, [instance.default_mods, instance.extra_modrinth_mods]);

  const managedFilenames = useMemo(() => {
    const set = new Set<string>(BUNDLED_SYSTEM_MODS);
    for (const m of [...instance.default_mods, ...instance.extra_modrinth_mods]) {
      if (m.filename) {
        set.add(m.filename.toLowerCase());
      }
    }
    return set;
  }, [instance.default_mods, instance.extra_modrinth_mods]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);

    const runCheck = async () => {
      try {
        const slugs = enabledModItems.map((m) => m.slug);
        const [compatRes, filesRes, fabricRes] = await Promise.all([
          isFabric && slugs.length > 0
            ? api.checkModsCompat(slugs, targetVersion)
            : Promise.resolve<ModCompatInfo[]>([]),
          isFabric ? api.listInstalledMods(instance.id) : Promise.resolve<InstalledModFile[]>([]),
          isFabric
            ? api.fetchFabricLoaderVersions(targetVersion).catch(() => [])
            : Promise.resolve([]),
        ]);

        if (cancelled) return;
        setCompatList(compatRes);
        setInstalledFiles(filesRes);
        setFabricSupported(!isFabric || fabricRes.length > 0);

        // Default: check all incompatible Modrinth mods to be disabled temporarily
        const initIncompat: Record<string, boolean> = {};
        for (const c of compatRes) {
          if (!c.compatible) {
            initIncompat[c.slug] = true;
          }
        }
        setDisableIncompatSlugs(initIncompat);

        // Default: check manual enabled .jar files to be disabled so old jars don't crash new MC
        const initManual: Record<string, boolean> = {};
        for (const f of filesRes) {
          if (!f.enabled) continue;
          const lower = f.filename.toLowerCase();
          const matchesManaged =
            managedFilenames.has(lower) ||
            slugs.some((slug) => lower.includes(slug.toLowerCase().replace(/-/g, "")));
          if (!matchesManaged) {
            initManual[f.filename] = true;
          }
        }
        setDisableManualFiles(initManual);
      } catch (e) {
        if (!cancelled) {
          setError(String(e));
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }
    };

    runCheck();
    return () => {
      cancelled = true;
    };
  }, [instance.id, isFabric, targetVersion, enabledModItems, managedFilenames]);

  const compatBySlug = useMemo(() => {
    const map = new Map<string, ModCompatInfo>();
    for (const c of compatList) {
      map.set(c.slug, c);
    }
    return map;
  }, [compatList]);

  const compatibleMods = useMemo(
    () => enabledModItems.filter((m) => compatBySlug.get(m.slug)?.compatible),
    [enabledModItems, compatBySlug]
  );

  const incompatibleMods = useMemo(
    () =>
      enabledModItems.filter((m) => {
        const info = compatBySlug.get(m.slug);
        return info ? !info.compatible : false;
      }),
    [enabledModItems, compatBySlug]
  );

  const manualJarFiles = useMemo(() => {
    if (!isFabric) return [];
    const slugs = enabledModItems.map((m) => m.slug.toLowerCase().replace(/-/g, ""));
    return installedFiles.filter((f) => {
      if (!f.enabled) return false;
      const lower = f.filename.toLowerCase();
      if (managedFilenames.has(lower)) return false;
      return !slugs.some((s) => s.length >= 4 && lower.includes(s));
    });
  }, [isFabric, installedFiles, managedFilenames, enabledModItems]);

  const handleConfirm = async () => {
    if (applying) return;
    setApplying(true);
    setError(null);
    try {
      // 1. Clean old cached .jar files for compatible mods that will update to targetVersion
      const staleFilenames: string[] = [];
      for (const m of compatibleMods) {
        const info = compatBySlug.get(m.slug);
        if (m.filename && m.filename !== info?.filename) {
          staleFilenames.push(m.filename);
        }
        // Also collect any installed .jar matching this slug whose filename differs from target
        const slugNorm = m.slug.toLowerCase().replace(/-/g, "");
        for (const f of installedFiles) {
          const fl = f.filename.toLowerCase();
          if (
            slugNorm.length >= 4 &&
            fl.includes(slugNorm) &&
            f.filename !== info?.filename &&
            !staleFilenames.includes(f.filename)
          ) {
            staleFilenames.push(f.filename);
          }
        }
      }
      if (staleFilenames.length > 0) {
        await api.cleanupModFiles(instance.id, staleFilenames).catch(() => {});
      }

      // 2. Disable selected manual .jar files (renames to .jar.disabled)
      for (const f of manualJarFiles) {
        if (disableManualFiles[f.filename]) {
          await api.toggleInstalledMod(instance.id, f.filename, false).catch(() => {});
        }
      }

      // 3. Build updated InstanceProfile:
      //    - minecraft_version -> targetVersion
      //    - fabric_loader_version -> "" (auto latest for targetVersion)
      //    - compatible mods -> clear stale pinned version_id/filename so launcher downloads targetVersion build
      //    - incompatible mods -> disable if user kept them checked
      const mapMod = (m: ModToggleItem): ModToggleItem => {
        if (!m.enabled) return m;
        const info = compatBySlug.get(m.slug);
        if (info?.compatible) {
          return {
            ...m,
            version_id: null,
            version_number: info.version_number ?? null,
            filename: info.filename ?? null,
            waiting_for_mc_version: null,
          };
        }
        if (info && !info.compatible && disableIncompatSlugs[m.slug]) {
          return {
            ...m,
            enabled: false,
            waiting_for_mc_version: targetVersion,
          };
        }
        return m;
      };

      const updated: InstanceProfile = {
        ...instance,
        minecraft_version: targetVersion,
        fabric_loader_version: isFabric ? "" : instance.fabric_loader_version,
        default_mods: instance.default_mods.map(mapMod),
        extra_modrinth_mods: instance.extra_modrinth_mods.map(mapMod),
      };

      await onApplyUpdate(updated, launchAfterUpdate);
    } catch (e) {
      setError(String(e));
      setApplying(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/80 backdrop-blur-xs flex items-center justify-center p-4">
      <div className="w-full max-w-2xl bg-[#18181f] border-2 border-orange-500/80 shadow-[0_24px_64px_rgba(0,0,0,0.9)] flex flex-col max-h-[86vh] overflow-hidden">
        {/* Header */}
        <div className="px-5 py-3.5 bg-[#121218] border-b-2 border-[#2a2a36] flex items-center justify-between gap-3">
          <div className="min-w-0">
            <div className="text-[10.5px] tracking-widest text-orange-400">
              UPDATE VERSI INSTANCE • {instance.name.toUpperCase()}
            </div>
            <div className="flex flex-wrap items-center gap-2 mt-1 text-sm text-white">
              <span className="px-2 py-0.5 bg-[#252530] border border-[#3e3e4d] text-stone-300 text-xs">
                MC {instance.minecraft_version}
              </span>
              <ArrowRight className="w-4 h-4 text-orange-400" />
              <span className="px-2 py-0.5 bg-emerald-950/90 border border-emerald-500/80 text-emerald-300 text-xs">
                MC {targetVersion}
              </span>
              {instance.server_address.trim() && (
                <span className="text-[11px] text-stone-400 truncate">
                  ({instance.server_address.trim()})
                </span>
              )}
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            disabled={applying}
            className="w-8 h-8 bg-[#24242e] hover:bg-[#323240] border border-[#3b3b48] text-stone-300 flex items-center justify-center shrink-0 disabled:opacity-40"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-5 space-y-4 text-xs">
          <p className="text-stone-300 leading-relaxed">
            Server yang kamu tuju sudah berjalan di{" "}
            <span className="text-emerald-300">Minecraft {targetVersion}</span>, sedangkan instance
            ini masih di <span className="text-orange-300">MC {instance.minecraft_version}</span>.
            {isFabric
              ? " Berikut hasil pengecekan kompatibilitas mod Fabric sebelum update:"
              : " Instance ini memakai Vanilla sehingga bisa langsung diperbarui."}
          </p>

          {error && (
            <div className="bg-red-950/85 border border-red-700 px-3.5 py-2.5 text-red-200">
              ⚠ {error}
            </div>
          )}

          {loading ? (
            <div className="space-y-2.5 py-3">
              <div className="flex items-center gap-2 text-stone-300">
                <Loader2 className="w-4 h-4 animate-spin text-orange-400" />
                <span>Mengecek kompatibilitas Fabric &amp; Modrinth untuk MC {targetVersion}...</span>
              </div>
              <div className="space-y-2">
                {[1, 2, 3, 4].map((i) => (
                  <div
                    key={i}
                    className="h-10 bg-[#22222b] border border-[#2f2f3b] animate-pulse"
                  />
                ))}
              </div>
            </div>
          ) : isFabric ? (
            <div className="space-y-4">
              {!fabricSupported && (
                <div className="bg-amber-950/75 border border-amber-500/70 px-3.5 py-2.5 text-amber-200 flex items-start gap-2">
                  <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5 text-amber-400" />
                  <span>
                    Fabric Loader untuk MC {targetVersion} belum terdeteksi dari Meta Fabric. Jika
                    gagal launch, kamu bisa ubah loader ke Vanilla di menu Instances → Edit.
                  </span>
                </div>
              )}

              {/* Compatible Mods */}
              <div className="space-y-2">
                <div className="flex items-center justify-between text-[11px] tracking-wider text-emerald-400">
                  <span className="inline-flex items-center gap-1.5">
                    <PackageCheck className="w-3.5 h-3.5" />
                    <span>MOD KOMPATIBEL — OTOMATIS UPDATE ({compatibleMods.length})</span>
                  </span>
                  <span className="text-stone-400">.jar lama dibersihkan otomatis</span>
                </div>
                {compatibleMods.length === 0 ? (
                  <div className="bg-[#131318] border border-[#2a2a34] px-3.5 py-2.5 text-stone-500">
                    Tidak ada mod Modrinth aktif yang kompatibel.
                  </div>
                ) : (
                  <div className="divide-y divide-[#252530] bg-[#131318] border border-[#2a2a34]">
                    {compatibleMods.map((m) => {
                      const info = compatBySlug.get(m.slug);
                      return (
                        <div
                          key={m.slug}
                          className="px-3.5 py-2 flex items-center justify-between gap-3"
                        >
                          <div className="flex items-center gap-2 min-w-0">
                            <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                            <span className="text-stone-100 truncate">{m.name}</span>
                          </div>
                          <span className="text-[11px] font-mono text-emerald-300 shrink-0">
                            {info?.version_number ? `v${info.version_number}` : `MC ${targetVersion}`}
                          </span>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>

              {/* Incompatible Mods */}
              {incompatibleMods.length > 0 && (
                <div className="space-y-2">
                  <div className="flex items-center justify-between text-[11px] tracking-wider text-amber-400">
                    <span className="inline-flex items-center gap-1.5">
                      <XCircle className="w-3.5 h-3.5" />
                      <span>BELUM KOMPATIBEL DENGAN MC {targetVersion} ({incompatibleMods.length})</span>
                    </span>
                    <span className="text-stone-400">Centang untuk nonaktifkan sementara</span>
                  </div>
                  <div className="divide-y divide-[#2c2520] bg-[#191513] border border-amber-700/50">
                    {incompatibleMods.map((m) => {
                      const checked = Boolean(disableIncompatSlugs[m.slug]);
                      return (
                        <label
                          key={m.slug}
                          className="px-3.5 py-2 flex items-center justify-between gap-3 cursor-pointer hover:bg-amber-950/30"
                        >
                          <div className="flex items-center gap-2.5 min-w-0">
                            <input
                              type="checkbox"
                              checked={checked}
                              onChange={(e) =>
                                setDisableIncompatSlugs((prev) => ({
                                  ...prev,
                                  [m.slug]: e.target.checked,
                                }))
                              }
                              className="accent-amber-500"
                            />
                            <span className="text-stone-100 truncate">{m.name}</span>
                          </div>
                          <span className="text-[10.5px] text-amber-300 shrink-0">
                            {checked ? "Akan dinonaktifkan" : "Tetap aktif (berisiko)"}
                          </span>
                        </label>
                      );
                    })}
                  </div>
                </div>
              )}

              {/* Manual .jar Files */}
              {manualJarFiles.length > 0 && (
                <div className="space-y-2">
                  <div className="flex items-center justify-between text-[11px] tracking-wider text-sky-300">
                    <span className="inline-flex items-center gap-1.5">
                      <FileWarning className="w-3.5 h-3.5" />
                      <span>FILE .JAR MANUAL DI FOLDER MODS/ ({manualJarFiles.length})</span>
                    </span>
                    <span className="text-stone-400">Centang untuk disable (.disabled)</span>
                  </div>
                  <div className="divide-y divide-[#232934] bg-[#12161c] border border-sky-800/50">
                    {manualJarFiles.map((f) => {
                      const checked = Boolean(disableManualFiles[f.filename]);
                      return (
                        <label
                          key={f.filename}
                          className="px-3.5 py-2 flex items-center justify-between gap-3 cursor-pointer hover:bg-sky-950/30"
                        >
                          <div className="flex items-center gap-2.5 min-w-0">
                            <input
                              type="checkbox"
                              checked={checked}
                              onChange={(e) =>
                                setDisableManualFiles((prev) => ({
                                  ...prev,
                                  [f.filename]: e.target.checked,
                                }))
                              }
                              className="accent-sky-400"
                            />
                            <span className="text-stone-200 font-mono text-[11px] truncate">
                              {f.filename}
                            </span>
                          </div>
                          <span className="text-[10.5px] text-sky-300 shrink-0">
                            {checked ? "Disable (.disabled)" : "Biarkan aktif"}
                          </span>
                        </label>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>
          ) : null}
        </div>

        {/* Footer */}
        <div className="px-5 py-3.5 bg-[#121218] border-t-2 border-[#2a2a36] flex flex-wrap items-center justify-between gap-2 text-xs">
          <button
            type="button"
            disabled={applying}
            onClick={onClose}
            className="pixel-btn px-4 py-2 bg-[#272732] hover:bg-[#343442] text-stone-200 disabled:opacity-40"
          >
            Batal
          </button>

          <div className="flex flex-wrap items-center gap-2">
            {launchAfterUpdate && onPlayOldVersion && (
              <button
                type="button"
                disabled={applying}
                onClick={onPlayOldVersion}
                className="pixel-btn px-4 py-2 bg-[#2a2520] hover:bg-[#3a322a] text-amber-200 disabled:opacity-40"
              >
                Tetap Main MC {instance.minecraft_version}
              </button>
            )}
            <button
              type="button"
              disabled={loading || applying}
              onClick={handleConfirm}
              data-sfx={launchAfterUpdate ? "play" : "success"}
              className="pixel-btn px-5 py-2 bg-[#3a8626] hover:bg-[#469d2f] text-white inline-flex items-center gap-1.5 disabled:opacity-40"
            >
              {applying ? (
                <>
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  <span>Memperbarui...</span>
                </>
              ) : launchAfterUpdate ? (
                <>
                  <Play className="w-3.5 h-3.5 fill-current" />
                  <span>Update ke MC {targetVersion} &amp; Main</span>
                </>
              ) : (
                <>
                  <RefreshCw className="w-3.5 h-3.5" />
                  <span>Update ke MC {targetVersion}</span>
                </>
              )}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
