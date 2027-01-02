import {
  Clock,
  CopyPlus,
  FolderOpen,
  Layers,
  Loader2,
  Pencil,
  Pin,
  Play,
  Plus,
  Share2,
  Sparkles,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  DEFAULT_MC_VERSION,
  DEFAULT_SERVER_LOCAL,
  DEFAULT_SERVER_PROD,
  api,
  getInstancesFor,
} from "../lib/api";
import { formatLastPlayed, sortInstances } from "../lib/sessionCache";
import { playToggle } from "../lib/sfx";
import type {
  CreateInstanceRequest,
  InstanceProfile,
  JavaDistChoice,
  LauncherConfig,
  LoaderMode,
  RuntimeSnapshot,
} from "../types";
import { BackgroundsEditor } from "./BackgroundsEditor";
import { InstanceIcon } from "./InstanceIcon";
import { InstanceUpdateModal } from "./InstanceUpdateModal";
import { ModsView } from "./ModsView";

interface InstancesViewProps {
  config: LauncherConfig;
  snapshot: RuntimeSnapshot;
  isOnline: boolean;
  installedInstanceIds: string[];
  modsInstanceId: string | null;
  onOpenModsForInstance: (id: string | null) => void;
  onSelectInstance: (id: string) => void;
  onUpdateInstance: (id: string, patch: Partial<InstanceProfile>) => void;
  onConfigReplaced: (cfg: LauncherConfig) => void;
  onLaunchInstance: (id: string) => void;
}

const JAVA_OPTIONS: { value: JavaDistChoice; label: string }[] = [
  { value: "Temurin", label: "Eclipse Temurin (Recommended)" },
  { value: "Zulu", label: "Azul Zulu" },
  { value: "GraalVM", label: "GraalVM" },
  { value: "Liberica", label: "BellSoft Liberica" },
];

const FALLBACK_VERSIONS = ["26.3", "1.21.5", "1.21.4", "1.21.1", "1.20.4", "1.20.1"];

export function InstancesView({
  config,
  snapshot,
  isOnline,
  installedInstanceIds,
  modsInstanceId,
  onOpenModsForInstance,
  onSelectInstance,
  onUpdateInstance,
  onConfigReplaced,
  onLaunchInstance,
}: InstancesViewProps) {
  const [mcVersions, setMcVersions] = useState<string[]>(FALLBACK_VERSIONS);
  const [creating, setCreating] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [deleteTargetId, setDeleteTargetId] = useState<string | null>(null);
  const [deleteFilesToo, setDeleteFilesToo] = useState(true);
  const [actionError, setActionError] = useState<string | null>(null);
  const [presetMessage, setPresetMessage] = useState<{ text: string; showDownloads?: boolean } | null>(
    null
  );
  const [exportingId, setExportingId] = useState<string | null>(null);
  const [importingPreset, setImportingPreset] = useState(false);
  const [upgradeModal, setUpgradeModal] = useState<{
    instance: InstanceProfile;
    targetVersion: string;
  } | null>(null);
  const importInputRef = useRef<HTMLInputElement | null>(null);

  const javaInstances = sortInstances(getInstancesFor(config, "Java"));

  const [newForm, setNewForm] = useState<CreateInstanceRequest>({
    name: "",
    edition: "Java",
    minecraft_version: DEFAULT_MC_VERSION,
    loader_mode: "Fabric",
    fabric_loader_version: "",
    server_address: "",
    auto_join_server: false,
    auto_register_server: true,
    ram_mb: 2048,
    java_distribution: "Temurin",
    enable_default_mods: true,
  });

  useEffect(() => {
    if (!isOnline) {
      setCreating(false);
      return;
    }
    api
      .fetchMinecraftVersions()
      .then((list) => {
        if (list.length > 0) setMcVersions(list);
      })
      .catch(() => {});
  }, [isOnline]);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    setActionError(null);
    try {
      const updated = await api.createInstance(newForm);
      onConfigReplaced(updated);
      setCreating(false);
      setNewForm((prev) => ({ ...prev, name: "" }));
    } catch (err) {
      setActionError(String(err));
    }
  };

  const handleDuplicate = async (inst: InstanceProfile) => {
    setActionError(null);
    try {
      const updated = await api.duplicateInstance(inst.id, `${inst.name} Copy`);
      onConfigReplaced(updated);
    } catch (err) {
      setActionError(String(err));
    }
  };

  const handleExportPreset = async (inst: InstanceProfile) => {
    setActionError(null);
    setPresetMessage(null);
    setExportingId(inst.id);
    try {
      const res = await api.exportInstancePreset(inst.id, true);
      const sizeKb =
        res.size_bytes >= 1024 * 1024
          ? `${(res.size_bytes / (1024 * 1024)).toFixed(2)} MB`
          : `${Math.max(1, Math.round(res.size_bytes / 1024))} KB`;
      setPresetMessage({
        text: `Preset "${inst.name}" diekspor ke folder presets/: ${res.filename} (${res.mods_count} mod aktif, ${sizeKb}).`,
        showDownloads: true,
      });
    } catch (err) {
      setActionError(`Gagal export preset: ${String(err)}`);
    } finally {
      setExportingId(null);
    }
  };

  const handleImportPresetFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    if (file.size > 60 * 1024 * 1024) {
      setActionError("Ukuran file preset terlalu besar (maks. 60 MB).");
      return;
    }
    setActionError(null);
    setPresetMessage(null);
    setImportingPreset(true);
    try {
      const base64 = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => {
          const result = typeof reader.result === "string" ? reader.result : "";
          const comma = result.indexOf(",");
          resolve(comma >= 0 ? result.slice(comma + 1) : result);
        };
        reader.onerror = () => reject(new Error("Gagal membaca file preset."));
        reader.readAsDataURL(file);
      });
      const res = await api.importInstancePreset(file.name, base64);
      onConfigReplaced(res.config);
      setPresetMessage({
        text: `Berhasil mengimpor preset "${res.instance_name}" (${res.imported_mods} mod, ${res.extracted_overrides} file konfigurasi/override).`,
      });
    } catch (err) {
      setActionError(`Gagal import preset: ${String(err)}`);
    } finally {
      setImportingPreset(false);
    }
  };

  const handleConfirmDelete = async (id: string) => {
    setActionError(null);
    try {
      const updated = await api.deleteInstance(id, deleteFilesToo);
      onConfigReplaced(updated);
      setDeleteTargetId(null);
      if (editingId === id) setEditingId(null);
    } catch (err) {
      setActionError(String(err));
    }
  };

  const modsTarget = modsInstanceId
    ? javaInstances.find((i) => i.id === modsInstanceId) ?? null
    : null;

  if (modsTarget) {
    return (
      <ModsView
        config={config}
        instance={modsTarget}
        isOnline={isOnline}
        isInstalled={installedInstanceIds.includes(modsTarget.id)}
        onSelectInstance={(id) => {
          onSelectInstance(id);
          onOpenModsForInstance(id);
        }}
        onUpdateInstance={onUpdateInstance}
        onConfigReplaced={onConfigReplaced}
        onBack={() => onOpenModsForInstance(null)}
        onLaunchInstance={onLaunchInstance}
      />
    );
  }

  return (
    <div className="flex-1 overflow-y-auto p-6 space-y-4">
      {/* Header Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="text-sm text-white flex items-center gap-2">
            <Layers className="w-4 h-4 text-orange-400" />
            <span>JAVA EDITION INSTANCES ({javaInstances.length})</span>
          </div>
          <p className="text-xs text-stone-400 mt-0.5">
            Setiap instance terisolasi di <code>instances/&lt;id&gt;/</code> dengan versi MC,
            loader, mod, saves, dan server sendiri ala ATLauncher.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <input
            ref={importInputRef}
            type="file"
            accept=".mrpack,.zip"
            onChange={handleImportPresetFile}
            className="hidden"
          />
          <button
            type="button"
            disabled={importingPreset}
            onClick={() => importInputRef.current?.click()}
            title="Import modpack / preset dari file .mrpack (Modrinth) atau .zip"
            className="px-3 py-2 text-xs bg-[#1b2230] hover:bg-[#243045] border border-sky-700/70 text-sky-200 inline-flex items-center gap-1.5 disabled:opacity-50"
          >
            {importingPreset ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Upload className="w-3.5 h-3.5 text-sky-400" />
            )}
            <span>{importingPreset ? "Mengimpor..." : "Import Preset (.mrpack)"}</span>
          </button>
          <button
            type="button"
            onClick={() => api.openFolder("instances")}
            className="px-3 py-2 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3d3d46] text-stone-200 inline-flex items-center gap-1.5"
          >
            <FolderOpen className="w-3.5 h-3.5 text-orange-400" />
            <span>Folder instances/</span>
          </button>
          <button
            type="button"
            disabled={!isOnline}
            title={
              isOnline
                ? undefined
                : "Mode Offline: butuh internet untuk membuat & mengunduh instance baru"
            }
            onClick={() => setCreating((v) => !v)}
            className="mc-small-green-btn px-4 py-2 text-xs text-white inline-flex items-center gap-1.5 disabled:opacity-40 disabled:cursor-not-allowed"
          >
            {creating ? <X className="w-3.5 h-3.5" /> : <Plus className="w-3.5 h-3.5" />}
            <span>
              {!isOnline
                ? "Offline (Tidak Bisa Buat)"
                : creating
                ? "Tutup Form"
                : "Buat Instance Baru"}
            </span>
          </button>
        </div>
      </div>

      {actionError && (
        <div className="bg-red-950/70 border border-red-700/70 px-4 py-2.5 text-xs text-red-200">
          ⚠ {actionError}
        </div>
      )}

      {presetMessage && (
        <div className="bg-emerald-950/60 border border-emerald-700/70 px-4 py-2.5 text-xs text-emerald-200 flex flex-wrap items-center justify-between gap-2">
          <span>{presetMessage.text}</span>
          <div className="flex items-center gap-2 shrink-0">
            {presetMessage.showDownloads && (
              <button
                type="button"
                onClick={() => api.openFolder("presets")}
                className="px-2.5 py-1 bg-emerald-900/70 hover:bg-emerald-800 border border-emerald-600/70 text-[11px] text-emerald-100 inline-flex items-center gap-1"
              >
                <FolderOpen className="w-3 h-3" />
                <span>Buka Folder presets/</span>
              </button>
            )}
            <button
              type="button"
              onClick={() => setPresetMessage(null)}
              className="text-emerald-300 hover:text-white"
            >
              ✕
            </button>
          </div>
        </div>
      )}

      {/* Create New Instance Form (ATLauncher style) */}
      {creating && (
        <form onSubmit={handleCreate} className="mc-card p-5 space-y-4 border-l-[3px] border-l-[#46a832]">
          <div className="text-xs text-emerald-400 tracking-wider">BUAT INSTANCE INDEPENDEN BARU</div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4 text-xs">
            <div className="space-y-1.5">
              <label className="text-stone-300 block">Nama Instance:</label>
              <input
                type="text"
                required
                value={newForm.name}
                onChange={(e) => setNewForm({ ...newForm, name: e.target.value })}
                placeholder="mis. Survival 1.21.4 / Modpack Teman"
                className="w-full bg-[#151518] border border-[#3a3a42] px-3 py-2 text-white outline-none focus:border-[#46a832]"
              />
            </div>

            <div className="space-y-1.5">
              <label className="text-stone-300 block">Versi Minecraft:</label>
              <div className="flex gap-2">
                <select
                  value={mcVersions.includes(newForm.minecraft_version) ? newForm.minecraft_version : ""}
                  onChange={(e) => {
                    if (e.target.value) {
                      setNewForm({ ...newForm, minecraft_version: e.target.value });
                    }
                  }}
                  className="bg-[#151518] border border-[#3a3a42] px-2.5 py-2 text-white outline-none flex-1"
                >
                  <option value="">-- Pilih Rilis Mojang --</option>
                  {mcVersions.map((v) => (
                    <option key={v} value={v}>
                      Minecraft {v}
                    </option>
                  ))}
                </select>
                <input
                  type="text"
                  value={newForm.minecraft_version}
                  onChange={(e) => setNewForm({ ...newForm, minecraft_version: e.target.value })}
                  className="w-24 bg-[#151518] border border-[#3a3a42] px-2.5 py-2 text-white outline-none"
                  placeholder="26.3"
                />
              </div>
            </div>

            <div className="space-y-1.5">
              <label className="text-stone-300 block">Mod Loader:</label>
              <div className="inline-flex border border-[#3a3a42] bg-[#151518]">
                {(["Fabric", "Vanilla"] as LoaderMode[]).map((mode) => (
                  <button
                    key={mode}
                    type="button"
                    onClick={() => setNewForm({ ...newForm, loader_mode: mode })}
                    className={`px-4 py-1.5 text-xs ${
                      newForm.loader_mode === mode
                        ? "bg-[#3a8626] text-white"
                        : "text-stone-300 hover:bg-[#25252b]"
                    }`}
                  >
                    {mode}
                  </button>
                ))}
              </div>
            </div>

            <div className="space-y-1.5">
              <label className="text-stone-300 block">Alokasi RAM ({newForm.ram_mb} MB):</label>
              <input
                type="range"
                min={1024}
                max={16384}
                step={512}
                value={newForm.ram_mb}
                onChange={(e) => setNewForm({ ...newForm, ram_mb: Number(e.target.value) })}
                className="w-full accent-[#3a8626]"
              />
            </div>

            <div className="space-y-1.5">
              <label className="text-stone-300 block">Server IP (Opsional):</label>
              <div className="flex gap-2">
                <input
                  type="text"
                  value={newForm.server_address}
                  onChange={(e) => setNewForm({ ...newForm, server_address: e.target.value })}
                  placeholder="Kosongkan untuk Singleplayer / manual"
                  className="flex-1 bg-[#151518] border border-[#3a3a42] px-3 py-1.5 text-white outline-none"
                />
                <button
                  type="button"
                  onClick={() =>
                    setNewForm({
                      ...newForm,
                      server_address: DEFAULT_SERVER_PROD,
                      auto_join_server: true,
                    })
                  }
                  className="px-2.5 py-1.5 bg-[#2a2a30] hover:bg-[#35353d] border border-[#3f3f48]"
                >
                  PumpkinCraft
                </button>
              </div>
            </div>

            <div className="flex flex-col justify-center gap-2 pt-3">
              {newForm.loader_mode === "Fabric" && (
                <label className="inline-flex items-center gap-2 cursor-pointer text-stone-200">
                  <input
                    type="checkbox"
                    checked={newForm.enable_default_mods}
                    onChange={(e) =>
                      setNewForm({ ...newForm, enable_default_mods: e.target.checked })
                    }
                    className="accent-[#3a8626]"
                  />
                  <span>Aktifkan Default Performance Mods (Sodium, Lithium, dll.)</span>
                </label>
              )}
              <label className="inline-flex items-center gap-2 cursor-pointer text-stone-300">
                <input
                  type="checkbox"
                  checked={newForm.auto_join_server}
                  onChange={(e) =>
                    setNewForm({ ...newForm, auto_join_server: e.target.checked })
                  }
                  className="accent-orange-500"
                />
                <span>Auto-Join ke Server IP saat dibuka</span>
              </label>
            </div>
          </div>

          <div className="flex justify-end gap-2 pt-2 border-t border-[#303036]">
            <button
              type="button"
              onClick={() => setCreating(false)}
              className="px-3.5 py-1.5 text-xs bg-[#2a2a30] hover:bg-[#35353d] border border-[#3e3e48]"
            >
              Batal
            </button>
            <button type="submit" className="mc-small-green-btn px-5 py-1.5 text-xs text-white">
              Buat Instance
            </button>
          </div>
        </form>
      )}

      {/* Independent Java Instance Cards List */}
      <div className="space-y-3">
        {javaInstances.map((inst) => {
          const isSelected = inst.id === config.selected_instance_id;
          const isEditing = editingId === inst.id;
          const isRunning = snapshot.running_instance_id === inst.id;
          const isInstalled = installedInstanceIds.includes(inst.id);
          const playBlockedOffline = !isOnline && !isInstalled;
          const enabledMods = inst.default_mods
            .concat(inst.extra_modrinth_mods)
            .filter((m) => m.enabled).length;

          return (
            <div
              key={inst.id}
              className={`mc-card overflow-hidden transition-colors ${
                isSelected ? "border-l-[4px] border-l-[#46a832]" : ""
              }`}
            >
              {/* Main Instance Row */}
              <div className="p-4 flex flex-wrap items-center justify-between gap-4">
                <div
                  onClick={() => onSelectInstance(inst.id)}
                  className="flex items-center gap-3.5 min-w-0 flex-1 cursor-pointer"
                >
                  <InstanceIcon
                    instance={inst}
                    className="w-11 h-11 pixelated shrink-0"
                  />
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-sm text-white truncate">{inst.name}</span>
                      {inst.pinned && (
                        <span className="px-1.5 py-0.5 text-[10px] bg-amber-500/20 border border-amber-500/70 text-amber-300 inline-flex items-center gap-1">
                          <Pin className="w-2.5 h-2.5 fill-current" />
                          <span>PINNED</span>
                        </span>
                      )}
                      {inst.is_default && (
                        <span className="px-1.5 py-0.5 text-[10px] bg-orange-500/20 border border-orange-500/70 text-orange-300">
                          DEFAULT
                        </span>
                      )}
                      {isSelected && (
                        <span className="px-1.5 py-0.5 text-[10px] bg-[#1a2e18] border border-emerald-600/70 text-emerald-300">
                          AKTIF
                        </span>
                      )}
                      {isRunning && (
                        <span className="px-1.5 py-0.5 text-[10px] bg-emerald-600 text-white">
                          RUNNING
                        </span>
                      )}
                      {!isOnline && (
                        <span
                          className={`px-1.5 py-0.5 text-[10px] border ${
                            isInstalled
                              ? "bg-emerald-950/70 border-emerald-600/60 text-emerald-300"
                              : "bg-red-950/70 border-red-700/70 text-red-300"
                          }`}
                        >
                          {isInstalled ? "READY OFFLINE" : "BELUM TERINSTALL"}
                        </span>
                      )}
                    </div>
                    <div className="text-xs text-stone-400 mt-1 flex flex-wrap items-center gap-x-2.5 gap-y-0.5">
                      <span className="text-stone-200">MC {inst.minecraft_version}</span>
                      <span>•</span>
                      <span>
                        {inst.loader_mode === "Fabric"
                          ? `Fabric (${enabledMods} Mods)`
                          : "Vanilla"}
                      </span>
                      <span>•</span>
                      <span>{inst.ram_mb} MB RAM</span>
                      {inst.server_address.trim() && (
                        <>
                          <span>•</span>
                          <span className="text-orange-300/90">{inst.server_address}</span>
                        </>
                      )}
                    </div>
                    <div className="text-[10.5px] text-stone-500 mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-0.5">
                      <span className="font-mono">instances/{inst.id}/</span>
                      <span className="inline-flex items-center gap-1 text-stone-400">
                        <Clock className="w-3 h-3 text-stone-500" />
                        <span>Terakhir dimainkan: {formatLastPlayed(inst.last_played_ms)}</span>
                      </span>
                    </div>
                  </div>
                </div>

                {/* ATLauncher-style Instance Action Buttons */}
                <div className="flex flex-wrap items-center gap-1.5">
                  <button
                    type="button"
                    data-sfx="play"
                    disabled={snapshot.busy || snapshot.running_pid !== null || playBlockedOffline}
                    title={
                      playBlockedOffline
                        ? "Butuh internet untuk mengunduh file game instance ini pertama kali"
                        : undefined
                    }
                    onClick={() => onLaunchInstance(inst.id)}
                    className="mc-small-green-btn px-3.5 py-1.5 text-xs text-white inline-flex items-center gap-1.5 disabled:opacity-40"
                  >
                    <Play className="w-3.5 h-3.5 fill-current" />
                    <span>{!isOnline ? "Play Offline" : "Play"}</span>
                  </button>

                  <button
                    type="button"
                    data-sfx="none"
                    onClick={() => {
                      playToggle(!inst.pinned);
                      onUpdateInstance(inst.id, { pinned: !inst.pinned });
                    }}
                    className={`p-1.5 border transition-colors ${
                      inst.pinned
                        ? "bg-amber-600/25 border-amber-500 text-amber-300"
                        : "bg-[#26262c] hover:bg-[#32323a] border-[#3d3d46] text-stone-300"
                    }`}
                    title={inst.pinned ? "Lepas Pin instance" : "Pin instance ke paling atas"}
                  >
                    <Pin className={`w-4 h-4 ${inst.pinned ? "fill-current" : ""}`} />
                  </button>

                  <button
                    type="button"
                    onClick={() => {
                      onSelectInstance(inst.id);
                      onOpenModsForInstance(inst.id);
                    }}
                    className="px-3 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3d3d46] text-emerald-300 inline-flex items-center gap-1.5"
                    title="Tambah & kelola mod khusus instance ini"
                  >
                    <Sparkles className="w-3.5 h-3.5" />
                    <span>Edit Mods</span>
                  </button>

                  <button
                    type="button"
                    onClick={() => setEditingId(isEditing ? null : inst.id)}
                    className={`px-3 py-1.5 text-xs border inline-flex items-center gap-1.5 ${
                      isEditing
                        ? "bg-orange-600/25 border-orange-500 text-orange-300"
                        : "bg-[#26262c] hover:bg-[#32323a] border-[#3d3d46] text-stone-200"
                    }`}
                  >
                    <Pencil className="w-3.5 h-3.5" />
                    <span>Edit</span>
                  </button>

                  <button
                    type="button"
                    onClick={() => api.openFolder("instance", inst.id)}
                    className="p-1.5 bg-[#26262c] hover:bg-[#32323a] border border-[#3d3d46] text-stone-300"
                    title={`Buka folder instances/${inst.id}/`}
                  >
                    <FolderOpen className="w-4 h-4" />
                  </button>

                  <button
                    type="button"
                    disabled={exportingId !== null}
                    onClick={() => handleExportPreset(inst)}
                    className="p-1.5 bg-[#26262c] hover:bg-[#32323a] border border-[#3d3d46] text-sky-300 disabled:opacity-40"
                    title="Export preset instance (.mrpack) ke folder presets/ Pumpkin Launcher"
                  >
                    {exportingId === inst.id ? (
                      <Loader2 className="w-4 h-4 animate-spin" />
                    ) : (
                      <Share2 className="w-4 h-4" />
                    )}
                  </button>

                  <button
                    type="button"
                    onClick={() => handleDuplicate(inst)}
                    className="p-1.5 bg-[#26262c] hover:bg-[#32323a] border border-[#3d3d46] text-stone-300"
                    title="Duplikat instance"
                  >
                    <CopyPlus className="w-4 h-4" />
                  </button>

                  {!inst.is_default && (
                    <button
                      type="button"
                      onClick={() =>
                        setDeleteTargetId(deleteTargetId === inst.id ? null : inst.id)
                      }
                      className="p-1.5 bg-[#2a1d1d] hover:bg-[#3d2323] border border-red-900/70 text-red-300"
                      title="Hapus instance"
                    >
                      <Trash2 className="w-4 h-4" />
                    </button>
                  )}
                </div>
              </div>

              {/* Inline Delete Confirmation */}
              {deleteTargetId === inst.id && !inst.is_default && (
                <div className="border-t border-red-900/60 bg-red-950/35 px-4 py-3 flex flex-wrap items-center justify-between gap-3 text-xs">
                  <div className="flex flex-wrap items-center gap-3">
                    <span className="text-red-200">Hapus instance "{inst.name}"?</span>
                    <label className="inline-flex items-center gap-1.5 text-stone-300 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={deleteFilesToo}
                        onChange={(e) => setDeleteFilesToo(e.target.checked)}
                        className="accent-red-500"
                      />
                      <span>Hapus juga folder <code>instances/{inst.id}/</code></span>
                    </label>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => setDeleteTargetId(null)}
                      className="px-3 py-1 bg-[#2a2a30] border border-[#3f3f48]"
                    >
                      Batal
                    </button>
                    <button
                      type="button"
                      onClick={() => handleConfirmDelete(inst.id)}
                      className="px-3 py-1 bg-red-700 hover:bg-red-600 text-white"
                    >
                      Konfirmasi Hapus
                    </button>
                  </div>
                </div>
              )}

              {/* Inline Independent Instance Editor */}
              {isEditing && (
                <div className="border-t border-[#323238] bg-[#19191d] p-5 space-y-3.5 text-xs">
                  <div className="text-orange-400 tracking-wider">
                    PENGATURAN INSTANCE: {inst.name}
                  </div>
                  <div className="grid grid-cols-1 md:grid-cols-[175px_1fr] items-center gap-y-3 gap-x-4">
                    <label className="text-stone-300">Nama Instance:</label>
                    <input
                      type="text"
                      value={inst.name}
                      onChange={(e) => onUpdateInstance(inst.id, { name: e.target.value })}
                      className="bg-[#121215] border border-[#3a3a42] px-3 py-1.5 text-white w-72 outline-none focus:border-[#46a832]"
                    />

                    <label className="text-stone-300">Versi Minecraft:</label>
                    <div className="flex flex-wrap items-center gap-2">
                      <select
                        value={mcVersions.includes(inst.minecraft_version) ? inst.minecraft_version : ""}
                        onChange={(e) => {
                          const nextVer = e.target.value;
                          if (!nextVer || nextVer === inst.minecraft_version) return;
                          if (isOnline && inst.loader_mode === "Fabric") {
                            setUpgradeModal({ instance: inst, targetVersion: nextVer });
                          } else {
                            onUpdateInstance(inst.id, { minecraft_version: nextVer });
                          }
                        }}
                        className="bg-[#121215] border border-[#3a3a42] px-2.5 py-1.5 text-white outline-none"
                      >
                        <option value="">-- Rilis Mojang --</option>
                        {mcVersions.map((v) => (
                          <option key={v} value={v}>
                            {v}
                          </option>
                        ))}
                      </select>
                      <input
                        type="text"
                        value={inst.minecraft_version}
                        onChange={(e) =>
                          onUpdateInstance(inst.id, { minecraft_version: e.target.value })
                        }
                        className="bg-[#121215] border border-[#3a3a42] px-3 py-1.5 text-white w-28 outline-none"
                      />
                      <button
                        type="button"
                        onClick={() => {
                          if (
                            isOnline &&
                            inst.loader_mode === "Fabric" &&
                            inst.minecraft_version !== DEFAULT_MC_VERSION
                          ) {
                            setUpgradeModal({
                              instance: inst,
                              targetVersion: DEFAULT_MC_VERSION,
                            });
                          } else {
                            onUpdateInstance(inst.id, { minecraft_version: DEFAULT_MC_VERSION });
                          }
                        }}
                        className="px-2.5 py-1.5 bg-[#2a2a30] hover:bg-[#35353d] border border-[#3f3f48]"
                      >
                        Default ({DEFAULT_MC_VERSION})
                      </button>
                    </div>

                    <label className="text-stone-300">Mod Loader:</label>
                    <div className="inline-flex border border-[#3a3a42] bg-[#121215] w-fit">
                      {(["Fabric", "Vanilla"] as LoaderMode[]).map((mode) => (
                        <button
                          key={mode}
                          type="button"
                          onClick={() => onUpdateInstance(inst.id, { loader_mode: mode })}
                          className={`px-3.5 py-1.5 ${
                            inst.loader_mode === mode
                              ? "bg-[#3a8626] text-white"
                              : "text-stone-300 hover:bg-[#24242a]"
                          }`}
                        >
                          {mode}
                        </button>
                      ))}
                    </div>

                    <label className="text-stone-300">Alamat Server:</label>
                    <div className="flex flex-wrap items-center gap-2">
                      <input
                        type="text"
                        value={inst.server_address}
                        onChange={(e) =>
                          onUpdateInstance(inst.id, { server_address: e.target.value })
                        }
                        placeholder="Kosongkan jika Singleplayer"
                        className="bg-[#121215] border border-[#3a3a42] px-3 py-1.5 text-white w-64 outline-none focus:border-[#46a832]"
                      />
                      <button
                        type="button"
                        onClick={() => {
                          onUpdateInstance(inst.id, { server_address: DEFAULT_SERVER_PROD });
                          api.pingServer(DEFAULT_SERVER_PROD);
                        }}
                        className="px-2.5 py-1.5 bg-[#2a2a30] hover:bg-[#35353d] border border-[#3f3f48]"
                      >
                        Prod
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          onUpdateInstance(inst.id, { server_address: DEFAULT_SERVER_LOCAL });
                          api.pingServer(DEFAULT_SERVER_LOCAL);
                        }}
                        className="px-2.5 py-1.5 bg-[#2a2a30] hover:bg-[#35353d] border border-[#3f3f48]"
                      >
                        Localhost
                      </button>
                    </div>

                    <label className="text-stone-300">Opsi Server:</label>
                    <div className="flex flex-wrap items-center gap-5">
                      <label className="inline-flex items-center gap-2 cursor-pointer text-stone-200">
                        <input
                          type="checkbox"
                          checked={inst.auto_join_server}
                          onChange={(e) =>
                            onUpdateInstance(inst.id, { auto_join_server: e.target.checked })
                          }
                          className="accent-[#3a8626]"
                        />
                        <span>Auto-Join (--quickPlayMultiplayer)</span>
                      </label>
                    </div>

                    <label className="text-stone-300">Alokasi RAM (Xmx):</label>
                    <div className="flex items-center gap-3">
                      <input
                        type="range"
                        min={1024}
                        max={16384}
                        step={512}
                        value={inst.ram_mb}
                        onChange={(e) =>
                          onUpdateInstance(inst.id, { ram_mb: Number(e.target.value) })
                        }
                        className="w-64 accent-[#3a8626]"
                      />
                      <span className="text-white w-20">{inst.ram_mb} MB</span>
                    </div>

                    <label className="text-stone-300">Distribusi Java:</label>
                    <select
                      value={inst.java_distribution}
                      onChange={(e) =>
                        onUpdateInstance(inst.id, {
                          java_distribution: e.target.value as JavaDistChoice,
                        })
                      }
                      className="bg-[#121215] border border-[#3a3a42] px-3 py-1.5 text-white w-64 outline-none"
                    >
                      {JAVA_OPTIONS.map((opt) => (
                        <option key={opt.value} value={opt.value}>
                          {opt.label}
                        </option>
                      ))}
                    </select>
                  </div>

                  <BackgroundsEditor
                    instance={inst}
                    isOnline={isOnline}
                    onUpdateInstance={onUpdateInstance}
                  />
                </div>
              )}
            </div>
          );
        })}
      </div>
      {upgradeModal && (
        <InstanceUpdateModal
          instance={upgradeModal.instance}
          targetVersion={upgradeModal.targetVersion}
          launchAfterUpdate={false}
          onClose={() => setUpgradeModal(null)}
          onApplyUpdate={async (updatedInstance) => {
            onUpdateInstance(updatedInstance.id, {
              minecraft_version: updatedInstance.minecraft_version,
              fabric_loader_version: updatedInstance.fabric_loader_version,
              default_mods: updatedInstance.default_mods,
              extra_modrinth_mods: updatedInstance.extra_modrinth_mods,
            });
            setUpgradeModal(null);
            setPresetMessage({
              text: `Instance "${updatedInstance.name}" diperbarui ke MC ${updatedInstance.minecraft_version} dan mod lama sudah dirapikan.`,
            });
          }}
        />
      )}
    </div>
  );
}
