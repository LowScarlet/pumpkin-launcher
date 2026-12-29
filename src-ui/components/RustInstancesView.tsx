import {
  CheckCircle2,
  CopyPlus,
  Download,
  ExternalLink,
  FolderOpen,
  Layers,
  Package,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Terminal,
  Trash2,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import {
  DEFAULT_HORIZON_REPO,
  DEFAULT_HORIZON_TAG,
  DEFAULT_RUST_MC_VERSION,
  DEFAULT_SERVER_LOCAL,
  DEFAULT_SERVER_PROD,
  HORIZON_DOWNLOAD_URL,
  HORIZON_GITHUB_URL,
  api,
  getInstancesFor,
} from "../lib/api";
import type {
  CreateInstanceRequest,
  InstanceProfile,
  LauncherConfig,
  RuntimeSnapshot,
  RustBinaryStatus,
  RustClientSource,
  RustReleaseOption,
} from "../types";
import { BackgroundsEditor } from "./BackgroundsEditor";
import { RustModsView } from "./RustModsView";

interface RustInstancesViewProps {
  config: LauncherConfig;
  snapshot: RuntimeSnapshot;
  isOnline: boolean;
  modsInstanceId: string | null;
  onOpenModsForInstance: (id: string | null) => void;
  onSelectInstance: (id: string) => void;
  onUpdateInstance: (id: string, patch: Partial<InstanceProfile>) => void;
  onConfigReplaced: (cfg: LauncherConfig) => void;
  onLaunchInstance: (id: string) => void;
  onOpenExternal: (url: string) => void;
}

const SOURCE_PRESETS: {
  source: RustClientSource;
  label: string;
  desc: string;
  repo?: string;
}[] = [
  {
    source: "GitHubRelease",
    label: "Horizon Standalone (horizon-rust/horizon • 1-Klik)",
    desc: "Otomatis unduh game client Horizon (Windows .zip / Linux .tar.gz) & siapkan resource MC tanpa Horizon Launcher",
    repo: DEFAULT_HORIZON_REPO,
  },
  {
    source: "LocalBinary",
    label: "Custom Native Binary (Lokal)",
    desc: "Jalankan langsung binary game Rust lokal (horizon-client / custom) hasil compile atau ekstrak sendiri",
    repo: "",
  },
  {
    source: "Horizon",
    label: "Horizon Nightly (Auto-Download)",
    desc: "Unduh otomatis rilis nightly terbaru dari github.com/horizon-rust/horizon ke instances/<id>/bin/",
    repo: DEFAULT_HORIZON_REPO,
  },
];

export function RustInstancesView({
  config,
  snapshot,
  isOnline,
  modsInstanceId,
  onOpenModsForInstance,
  onSelectInstance,
  onUpdateInstance,
  onConfigReplaced,
  onLaunchInstance,
  onOpenExternal,
}: RustInstancesViewProps) {
  const rustInstances = getInstancesFor(config, "Rust");
  const [binaryStatusMap, setBinaryStatusMap] = useState<Record<string, RustBinaryStatus>>({});
  const [releasesByRepo, setReleasesByRepo] = useState<Record<string, RustReleaseOption[]>>({});
  const [loadingRepo, setLoadingRepo] = useState<string | null>(null);
  const [downloadingId, setDownloadingId] = useState<string | null>(null);

  const [creating, setCreating] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [deleteTargetId, setDeleteTargetId] = useState<string | null>(null);
  const [deleteFilesToo, setDeleteFilesToo] = useState(true);
  const [actionError, setActionError] = useState<string | null>(null);

  const [newForm, setNewForm] = useState<CreateInstanceRequest>({
    name: "",
    edition: "Rust",
    minecraft_version: DEFAULT_RUST_MC_VERSION,
    server_address: DEFAULT_SERVER_PROD,
    auto_join_server: true,
    auto_register_server: true,
    rust_source: "GitHubRelease",
    rust_github_repo: DEFAULT_HORIZON_REPO,
    rust_release_tag: DEFAULT_HORIZON_TAG,
    rust_executable_path: "",
    rust_launch_args: "",
  });

  const refreshBinaryStatuses = async () => {
    const entries = await Promise.all(
      rustInstances.map(async (inst) => {
        try {
          const st = await api.inspectRustBinary(inst.id);
          return [inst.id, st] as const;
        } catch {
          return null;
        }
      })
    );
    const next: Record<string, RustBinaryStatus> = {};
    for (const pair of entries) {
      if (pair) next[pair[0]] = pair[1];
    }
    setBinaryStatusMap(next);
  };

  useEffect(() => {
    refreshBinaryStatuses();
  }, [config.instances]);

  const loadReleasesForRepo = async (repo: string) => {
    const cleaned = repo.trim();
    if (!cleaned) return;
    setLoadingRepo(cleaned);
    setActionError(null);
    try {
      const list = await api.fetchRustReleases(cleaned);
      setReleasesByRepo((prev) => ({ ...prev, [cleaned]: list }));
      if (list.length === 0) {
        setActionError(
          `Repo '${cleaned}' belum menyediakan asset Windows (.zip/.exe) di GitHub Releases.`
        );
      }
    } catch (err) {
      setActionError(String(err));
    } finally {
      setLoadingRepo(null);
    }
  };

  const handleDownloadRelease = async (inst: InstanceProfile) => {
    setActionError(null);
    setDownloadingId(inst.id);
    try {
      const status = await api.downloadRustRelease(
        inst.id,
        inst.rust_github_repo,
        inst.rust_release_tag
      );
      setBinaryStatusMap((prev) => ({ ...prev, [inst.id]: status }));
    } catch (err) {
      setActionError(String(err));
    } finally {
      setDownloadingId(null);
    }
  };

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    setActionError(null);
    try {
      const updated = await api.createInstance({
        ...newForm,
        edition: "Rust",
      });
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

  const applyPresetToNew = (preset: "horizon" | "local") => {
    if (preset === "horizon") {
      setNewForm((prev) => ({
        ...prev,
        rust_source: "GitHubRelease",
        rust_github_repo: DEFAULT_HORIZON_REPO,
        rust_release_tag: DEFAULT_HORIZON_TAG,
        minecraft_version: DEFAULT_RUST_MC_VERSION,
      }));
    } else {
      setNewForm((prev) => ({
        ...prev,
        rust_source: "LocalBinary",
        rust_github_repo: "",
        rust_release_tag: "",
      }));
    }
  };

  const modsTarget = modsInstanceId
    ? rustInstances.find((i) => i.id === modsInstanceId) ?? null
    : null;

  if (modsTarget) {
    return (
      <RustModsView
        config={config}
        instance={modsTarget}
        isOnline={isOnline}
        onSelectInstance={(id) => {
          onSelectInstance(id);
          onOpenModsForInstance(id);
        }}
        onBack={() => onOpenModsForInstance(null)}
        onLaunchInstance={onLaunchInstance}
        onOpenExternal={onOpenExternal}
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
            <span>RUST EDITION INSTANCES ({rustInstances.length})</span>
          </div>
          <p className="text-xs text-stone-400 mt-0.5">
            Sekali klik <b>PLAY</b> langsung unduh game client{" "}
            <span className="text-emerald-300">Horizon (horizon-rust/horizon)</span>, menyiapkan
            resource MC 26.4.1 otomatis, dan langsung masuk Minecraft tanpa Horizon Launcher.
          </p>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={refreshBinaryStatuses}
            className="px-3 py-2 text-xs bg-[#26262c] hover:bg-[#32323a] border border-[#3d3d46] text-stone-200 inline-flex items-center gap-1.5"
            title="Scan ulang binary .exe di folder bin/"
          >
            <RefreshCw className="w-3.5 h-3.5" />
            <span>Scan Binary</span>
          </button>
          <button
            type="button"
            onClick={() => setCreating((v) => !v)}
            className="mc-small-green-btn px-4 py-2 text-xs text-white inline-flex items-center gap-1.5"
          >
            {creating ? <X className="w-3.5 h-3.5" /> : <Plus className="w-3.5 h-3.5" />}
            <span>{creating ? "Tutup Form" : "Buat Instance Rust"}</span>
          </button>
        </div>
      </div>

      {actionError && (
        <div className="bg-red-950/60 border border-red-700/70 px-4 py-2.5 text-xs text-red-200 flex items-center justify-between gap-3">
          <span>⚠ {actionError}</span>
          <button
            type="button"
            onClick={() => setActionError(null)}
            className="text-red-300 hover:text-white"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {/* Create New Rust Instance Panel */}
      {creating && (
        <form
          onSubmit={handleCreate}
          className="mc-card p-5 border-l-[3px] border-l-orange-500 space-y-4 text-xs"
        >
          <div className="text-orange-400 tracking-wider">BUAT INSTANCE RUST EDITION BARU</div>

          {/* Quick Source Presets */}
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-stone-400">Preset Cepat:</span>
            <button
              type="button"
              onClick={() => applyPresetToNew("horizon")}
              className={`px-3 py-1.5 border ${
                newForm.rust_source === "GitHubRelease" &&
                newForm.rust_github_repo === DEFAULT_HORIZON_REPO
                  ? "bg-emerald-600/25 border-emerald-500 text-emerald-200"
                  : "bg-[#151518] border-[#3a3a42] text-stone-300 hover:bg-[#222229]"
              }`}
            >
              Horizon Standalone (1-Klik Langsung Game)
            </button>
            <button
              type="button"
              onClick={() => applyPresetToNew("local")}
              className={`px-3 py-1.5 border ${
                newForm.rust_source === "LocalBinary"
                  ? "bg-sky-600/25 border-sky-500 text-sky-200"
                  : "bg-[#151518] border-[#3a3a42] text-stone-300 hover:bg-[#222229]"
              }`}
            >
              Custom Local Binary
            </button>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-[170px_1fr] gap-y-3 gap-x-4 items-center">
            <label className="text-stone-300">Nama Instance:</label>
            <input
              type="text"
              required
              value={newForm.name}
              onChange={(e) => setNewForm({ ...newForm, name: e.target.value })}
              placeholder="Contoh: Horizon Survival, PumpkinCraft Rust..."
              className="bg-[#151518] border border-[#3a3a42] px-3 py-1.5 text-white w-80 outline-none focus:border-orange-500"
            />

            <label className="text-stone-300">Sumber Client:</label>
            <select
              value={newForm.rust_source ?? "GitHubRelease"}
              onChange={(e) =>
                setNewForm({ ...newForm, rust_source: e.target.value as RustClientSource })
              }
              className="bg-[#151518] border border-[#3a3a42] px-3 py-1.5 text-white w-80 outline-none"
            >
              {SOURCE_PRESETS.map((p) => (
                <option key={p.source} value={p.source}>
                  {p.label}
                </option>
              ))}
            </select>

            {newForm.rust_source !== "LocalBinary" && (
              <>
                <label className="text-stone-300">GitHub Repo:</label>
                <input
                  type="text"
                  value={newForm.rust_github_repo ?? ""}
                  onChange={(e) => setNewForm({ ...newForm, rust_github_repo: e.target.value })}
                  placeholder="owner/repo (mis. horizon-rust/horizon)"
                  className="bg-[#151518] border border-[#3a3a42] px-3 py-1.5 text-white w-80 outline-none focus:border-orange-500"
                />
              </>
            )}

            <label className="text-stone-300">Custom Path .exe:</label>
            <input
              type="text"
              value={newForm.rust_executable_path ?? ""}
              onChange={(e) => setNewForm({ ...newForm, rust_executable_path: e.target.value })}
              placeholder="Opsional (kosongkan untuk otomatis pakai instances/<id>/bin/)"
              className="bg-[#151518] border border-[#3a3a42] px-3 py-1.5 text-white w-96 outline-none focus:border-orange-500"
            />

            <label className="text-stone-300">Target Versi MC:</label>
            <input
              type="text"
              value={newForm.minecraft_version}
              onChange={(e) => setNewForm({ ...newForm, minecraft_version: e.target.value })}
              className="bg-[#151518] border border-[#3a3a42] px-3 py-1.5 text-white w-36 outline-none"
            />

            <label className="text-stone-300">Alamat Server:</label>
            <input
              type="text"
              value={newForm.server_address ?? ""}
              onChange={(e) => setNewForm({ ...newForm, server_address: e.target.value })}
              placeholder="mc.pumpkinproject.my.id"
              className="bg-[#151518] border border-[#3a3a42] px-3 py-1.5 text-white w-80 outline-none focus:border-orange-500"
            />

            <label className="text-stone-300">Argumen CLI:</label>
            <input
              type="text"
              value={newForm.rust_launch_args ?? ""}
              onChange={(e) => setNewForm({ ...newForm, rust_launch_args: e.target.value })}
              placeholder="Opsional, mendukung {username} {server} {game_dir}"
              className="bg-[#151518] border border-[#3a3a42] px-3 py-1.5 text-white w-96 outline-none focus:border-orange-500"
            />
          </div>

          <div className="flex items-center justify-end gap-2 pt-2 border-t border-[#32323a]">
            <button
              type="button"
              onClick={() => setCreating(false)}
              className="px-4 py-1.5 bg-[#2a2a30] hover:bg-[#35353d] border border-[#3e3e48] text-stone-200"
            >
              Batal
            </button>
            <button type="submit" className="mc-small-green-btn px-5 py-1.5 text-white">
              Simpan &amp; Buat Instance
            </button>
          </div>
        </form>
      )}

      {/* Independent Rust Edition Instance Cards */}
      <div className="space-y-3">
        {rustInstances.map((inst) => {
          const isSelected = inst.id === config.selected_rust_instance_id;
          const isEditing = editingId === inst.id;
          const isRunning = snapshot.running_instance_id === inst.id;
          const binStatus = binaryStatusMap[inst.id];
          const repoReleases = releasesByRepo[inst.rust_github_repo.trim()] ?? [];

          const modsTarget = modsInstanceId
    ? rustInstances.find((i) => i.id === modsInstanceId) ?? null
    : null;

  if (modsTarget) {
    return (
      <RustModsView
        config={config}
        instance={modsTarget}
        isOnline={isOnline}
        onSelectInstance={(id) => {
          onSelectInstance(id);
          onOpenModsForInstance(id);
        }}
        onBack={() => onOpenModsForInstance(null)}
        onLaunchInstance={onLaunchInstance}
        onOpenExternal={onOpenExternal}
      />
    );
  }

  return (
            <div
              key={inst.id}
              className={`mc-card overflow-hidden transition-colors ${
                isSelected ? "border-l-[4px] border-l-orange-500" : ""
              }`}
            >
              <div className="p-4 flex flex-wrap items-center justify-between gap-4">
                <div
                  onClick={() => onSelectInstance(inst.id)}
                  className="flex items-center gap-3.5 min-w-0 flex-1 cursor-pointer"
                >
                  <img
                    src={inst.is_default ? "/assets/brand.png" : "/assets/pumpkin_coin.png"}
                    alt={inst.name}
                    className="w-11 h-11 pixelated shrink-0"
                  />
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-sm text-white truncate">{inst.name}</span>
                      {inst.is_default && (
                        <span className="px-1.5 py-0.5 text-[10px] bg-orange-500/20 border border-orange-500/70 text-orange-300">
                          DEFAULT RUST
                        </span>
                      )}
                      {isSelected && (
                        <span className="px-1.5 py-0.5 text-[10px] bg-emerald-600/20 border border-emerald-500/60 text-emerald-300">
                          AKTIF
                        </span>
                      )}
                      {binStatus?.installed ? (
                        <span className="px-1.5 py-0.5 text-[10px] bg-emerald-950/70 border border-emerald-600/60 text-emerald-300 inline-flex items-center gap-1">
                          <CheckCircle2 className="w-3 h-3" />
                          <span>{binStatus.filename ?? "Binary Siap"}</span>
                        </span>
                      ) : (
                        <span className="px-1.5 py-0.5 text-[10px] bg-amber-950/70 border border-amber-600/60 text-amber-300">
                          Belum Ada Binary
                        </span>
                      )}
                      {isRunning && (
                        <span className="px-1.5 py-0.5 text-[10px] bg-sky-600/25 border border-sky-400/70 text-sky-300">
                          RUNNING
                        </span>
                      )}
                    </div>

                    <div className="flex flex-wrap items-center gap-x-2.5 gap-y-0.5 text-[11px] text-stone-400 mt-1">
                      <span className="text-orange-300">MC {inst.minecraft_version}</span>
                      <span>•</span>
                      <span>
                        {inst.rust_source === "Horizon"
                          ? "Horizon (playhorizon.dev)"
                          : inst.rust_source === "GitHubRelease"
                          ? `GitHub: ${inst.rust_github_repo || "-"}`
                          : "Local Native .exe"}
                      </span>
                      {inst.server_address.trim() && (
                        <>
                          <span>•</span>
                          <span className="text-stone-300">{inst.server_address}</span>
                        </>
                      )}
                    </div>
                    <div className="text-[10.5px] text-stone-500 font-mono mt-0.5">
                      instances/{inst.id}/bin/
                    </div>
                  </div>
                </div>

                {/* Action Buttons */}
                <div className="flex flex-wrap items-center gap-1.5">
                  <button
                    type="button"
                    disabled={snapshot.busy || snapshot.running_pid !== null}
                    onClick={() => onLaunchInstance(inst.id)}
                    className="mc-small-green-btn px-3.5 py-1.5 text-xs text-white inline-flex items-center gap-1.5 disabled:opacity-40"
                  >
                    <Play className="w-3.5 h-3.5 fill-current" />
                    <span>Play</span>
                  </button>

                  {inst.rust_source === "GitHubRelease" ? (
                    <button
                      type="button"
                      disabled={downloadingId === inst.id || snapshot.busy}
                      onClick={() => handleDownloadRelease(inst)}
                      className="px-3 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-emerald-600/60 text-emerald-300 inline-flex items-center gap-1.5 disabled:opacity-40"
                    >
                      <Download className="w-3.5 h-3.5" />
                      <span>
                        {downloadingId === inst.id ? "Mengunduh..." : "Unduh Rilis"}
                      </span>
                    </button>
                  ) : inst.rust_source === "Horizon" ? (
                    <button
                      type="button"
                      onClick={() => onOpenExternal(HORIZON_DOWNLOAD_URL)}
                      className="px-3 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-orange-500/60 text-orange-300 inline-flex items-center gap-1.5"
                      title="Buka halaman unduh resmi Horizon (playhorizon.dev)"
                    >
                      <ExternalLink className="w-3.5 h-3.5" />
                      <span>Unduh Horizon</span>
                    </button>
                  ) : null}

                  <button
                    type="button"
                    onClick={() => {
                      onSelectInstance(inst.id);
                      onOpenModsForInstance(inst.id);
                    }}
                    className="px-3 py-1.5 text-xs bg-[#26262c] hover:bg-[#32323a] border border-sky-500/60 text-sky-300 inline-flex items-center gap-1.5"
                    title="Kelola Horizon Mods (.hmod)"
                  >
                    <Package className="w-3.5 h-3.5" />
                    <span>Mods</span>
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
                    onClick={() => api.openFolder("bin", inst.id)}
                    className="p-1.5 bg-[#26262c] hover:bg-[#32323a] border border-[#3d3d46] text-orange-300"
                    title={`Buka folder instances/${inst.id}/bin/ untuk menaruh binary .exe`}
                  >
                    <FolderOpen className="w-4 h-4" />
                  </button>

                  <button
                    type="button"
                    onClick={() => handleDuplicate(inst)}
                    className="p-1.5 bg-[#26262c] hover:bg-[#32323a] border border-[#3d3d46] text-stone-300"
                    title="Duplikasi instance ini"
                  >
                    <CopyPlus className="w-4 h-4" />
                  </button>

                  {!inst.is_default && (
                    <button
                      type="button"
                      onClick={() => setDeleteTargetId(deleteTargetId === inst.id ? null : inst.id)}
                      className="p-1.5 bg-[#2d1c1c] hover:bg-[#412424] border border-red-800/70 text-red-300"
                      title="Hapus instance"
                    >
                      <Trash2 className="w-4 h-4" />
                    </button>
                  )}
                </div>
              </div>

              {/* Delete Confirmation */}
              {deleteTargetId === inst.id && !inst.is_default && (
                <div className="px-4 py-3 bg-[#241616] border-t border-red-900/70 flex flex-wrap items-center justify-between gap-3 text-xs">
                  <div className="space-y-1">
                    <div className="text-red-200">
                      Hapus instance Rust <b>{inst.name}</b>?
                    </div>
                    <label className="inline-flex items-center gap-2 text-stone-300 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={deleteFilesToo}
                        onChange={(e) => setDeleteFilesToo(e.target.checked)}
                        className="accent-red-500"
                      />
                      <span>
                        Hapus juga folder <code>instances/{inst.id}/</code> di disk
                      </span>
                    </label>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => setDeleteTargetId(null)}
                      className="px-3 py-1 bg-[#2a2a30] border border-[#3e3e48] text-stone-200"
                    >
                      Batal
                    </button>
                    <button
                      type="button"
                      onClick={() => handleConfirmDelete(inst.id)}
                      className="px-3 py-1 bg-red-700 hover:bg-red-600 text-white"
                    >
                      Ya, Hapus
                    </button>
                  </div>
                </div>
              )}

              {/* Inline Edit Drawer */}
              {isEditing && (
                <div className="p-5 bg-[#19191d] border-t border-[#32323a] space-y-4 text-xs">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="text-orange-400 tracking-wider">
                      PENGATURAN RUST INSTANCE — {inst.name.toUpperCase()}
                    </span>
                    <div className="flex items-center gap-2">
                      <button
                        type="button"
                        onClick={() => onOpenExternal(HORIZON_GITHUB_URL)}
                        className="text-[11px] text-stone-400 hover:text-emerald-300 inline-flex items-center gap-1"
                      >
                        <ExternalLink className="w-3 h-3" />
                        <span>Repo Horizon</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => setEditingId(null)}
                        className="text-stone-400 hover:text-white inline-flex items-center gap-1"
                      >
                        <X className="w-3.5 h-3.5" />
                        <span>Tutup</span>
                      </button>
                    </div>
                  </div>

                  <div className="grid grid-cols-1 md:grid-cols-[170px_1fr] gap-y-3 gap-x-4 items-center">
                    <label className="text-stone-300">Nama Instance:</label>
                    <input
                      type="text"
                      value={inst.name}
                      onChange={(e) => onUpdateInstance(inst.id, { name: e.target.value })}
                      className="bg-[#121215] border border-[#3a3a42] px-3 py-1.5 text-white w-72 outline-none focus:border-orange-500"
                    />

                    <label className="text-stone-300">Sumber Client:</label>
                    <div className="flex flex-wrap items-center gap-2">
                      <select
                        value={inst.rust_source}
                        onChange={(e) => {
                          const src = e.target.value as RustClientSource;
                          const patch: Partial<InstanceProfile> = { rust_source: src };
                          if (src === "GitHubRelease" && !inst.rust_github_repo) {
                            patch.rust_github_repo = DEFAULT_HORIZON_REPO;
                            patch.rust_release_tag = DEFAULT_HORIZON_TAG;
                          }
                          onUpdateInstance(inst.id, patch);
                        }}
                        className="bg-[#121215] border border-[#3a3a42] px-3 py-1.5 text-white w-72 outline-none"
                      >
                        {SOURCE_PRESETS.map((p) => (
                          <option key={p.source} value={p.source}>
                            {p.label}
                          </option>
                        ))}
                      </select>
                      <button
                        type="button"
                        onClick={() =>
                          onUpdateInstance(inst.id, {
                            rust_source: "GitHubRelease",
                            rust_github_repo: DEFAULT_HORIZON_REPO,
                            rust_release_tag: DEFAULT_HORIZON_TAG,
                          })
                        }
                        className="px-2.5 py-1.5 bg-[#26262c] hover:bg-[#32323a] border border-emerald-600/50 text-emerald-300"
                        title="Pakai preset Horizon Standalone (horizon-rust/horizon) dengan auto-download GitHub Releases"
                      >
                        Preset Horizon
                      </button>
                    </div>

                    {inst.rust_source !== "LocalBinary" && (
                      <>
                        <label className="text-stone-300">GitHub Repo:</label>
                        <div className="flex flex-wrap items-center gap-2">
                          <input
                            type="text"
                            value={inst.rust_github_repo}
                            onChange={(e) =>
                              onUpdateInstance(inst.id, { rust_github_repo: e.target.value })
                            }
                            placeholder="owner/repo"
                            className="bg-[#121215] border border-[#3a3a42] px-3 py-1.5 text-white w-64 outline-none focus:border-orange-500"
                          />
                          {inst.rust_source === "GitHubRelease" && (
                            <button
                              type="button"
                              disabled={loadingRepo === inst.rust_github_repo.trim()}
                              onClick={() => loadReleasesForRepo(inst.rust_github_repo)}
                              className="px-3 py-1.5 bg-[#2a2a30] hover:bg-[#35353d] border border-[#3f3f48] inline-flex items-center gap-1.5"
                            >
                              <RefreshCw
                                className={`w-3 h-3 ${
                                  loadingRepo === inst.rust_github_repo.trim() ? "animate-spin" : ""
                                }`}
                              />
                              <span>Cek Rilis</span>
                            </button>
                          )}
                        </div>
                      </>
                    )}

                    {inst.rust_source === "GitHubRelease" && (
                      <>
                        <label className="text-stone-300">Versi / Tag Rilis:</label>
                        <div className="flex flex-wrap items-center gap-2">
                          <select
                            value={inst.rust_release_tag}
                            onChange={(e) =>
                              onUpdateInstance(inst.id, { rust_release_tag: e.target.value })
                            }
                            className="bg-[#121215] border border-[#3a3a42] px-2.5 py-1.5 text-white w-64 outline-none"
                          >
                            <option value="">Latest Release (Otomatis)</option>
                            {repoReleases.map((rel) => (
                              <option key={rel.tag_name} value={rel.tag_name}>
                                {rel.tag_name} — {rel.asset_name} (
                                {(rel.size_bytes / (1024 * 1024)).toFixed(1)} MB)
                              </option>
                            ))}
                          </select>
                          <button
                            type="button"
                            disabled={downloadingId === inst.id || snapshot.busy}
                            onClick={() => handleDownloadRelease(inst)}
                            className="mc-small-green-btn px-3 py-1.5 text-white inline-flex items-center gap-1.5 disabled:opacity-40"
                          >
                            <Download className="w-3.5 h-3.5" />
                            <span>Unduh &amp; Pasang</span>
                          </button>
                        </div>
                      </>
                    )}

                    <label className="text-stone-300">Path Binary (.exe):</label>
                    <div className="flex flex-wrap items-center gap-2">
                      <input
                        type="text"
                        value={inst.rust_executable_path}
                        onChange={(e) =>
                          onUpdateInstance(inst.id, { rust_executable_path: e.target.value })
                        }
                        placeholder="Kosong = scan otomatis di instances/<id>/bin/*.exe"
                        className="bg-[#121215] border border-[#3a3a42] px-3 py-1.5 text-white w-80 outline-none focus:border-orange-500"
                      />
                      <button
                        type="button"
                        onClick={() => api.openFolder("bin", inst.id)}
                        className="px-2.5 py-1.5 bg-[#2a2a30] hover:bg-[#35353d] border border-[#3f3f48] inline-flex items-center gap-1"
                      >
                        <FolderOpen className="w-3.5 h-3.5 text-orange-400" />
                        <span>Folder bin/</span>
                      </button>
                    </div>

                    <label className="text-stone-300 inline-flex items-center gap-1.5">
                      <Terminal className="w-3.5 h-3.5 text-stone-400" />
                      <span>Argumen CLI:</span>
                    </label>
                    <input
                      type="text"
                      value={inst.rust_launch_args}
                      onChange={(e) =>
                        onUpdateInstance(inst.id, { rust_launch_args: e.target.value })
                      }
                      placeholder="Contoh: --username {username} --server {server}"
                      className="bg-[#121215] border border-[#3a3a42] px-3 py-1.5 text-white w-96 outline-none focus:border-orange-500"
                    />

                    <label className="text-stone-300">Target Versi MC:</label>
                    <input
                      type="text"
                      value={inst.minecraft_version}
                      onChange={(e) =>
                        onUpdateInstance(inst.id, { minecraft_version: e.target.value })
                      }
                      className="bg-[#121215] border border-[#3a3a42] px-3 py-1.5 text-white w-32 outline-none"
                    />

                    <label className="text-stone-300">Alamat Server:</label>
                    <div className="flex flex-wrap items-center gap-2">
                      <input
                        type="text"
                        value={inst.server_address}
                        onChange={(e) =>
                          onUpdateInstance(inst.id, { server_address: e.target.value })
                        }
                        placeholder="mc.pumpkinproject.my.id"
                        className="bg-[#121215] border border-[#3a3a42] px-3 py-1.5 text-white w-64 outline-none focus:border-orange-500"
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
                        <span>Auto-Join langsung ke server</span>
                      </label>
                      <label className="inline-flex items-center gap-2 cursor-pointer text-stone-200">
                        <input
                          type="checkbox"
                          checked={inst.auto_register_server}
                          onChange={(e) =>
                            onUpdateInstance(inst.id, { auto_register_server: e.target.checked })
                          }
                          className="accent-orange-500"
                        />
                        <span>Auto-register servers.dat</span>
                      </label>
                    </div>
                  </div>

                  <BackgroundsEditor instance={inst} onUpdateInstance={onUpdateInstance} />
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
