import {
  AlertTriangle,
  Check,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  Pin,
  RefreshCw,
  Search,
  Sparkles,
  Terminal,
  Trash2,
  WifiOff,
} from "lucide-react";
import React, { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../lib/api";
import { analyzeCrashLogs, buildDiscordCrashReport } from "../lib/crashAnalyzer";
import type {
  InstanceProfile,
  PatchNoteEntry,
  PatchNotesFeed,
  RuntimeSnapshot,
} from "../types";

export type UpdatesSubTab = "patch_notes" | "logs";

interface NewsConsoleViewProps {
  activeTab: UpdatesSubTab;
  instance: InstanceProfile;
  snapshot: RuntimeSnapshot;
  isOnline: boolean;
  feed: PatchNotesFeed | null;
  loadingFeed: boolean;
  updatingLauncher: boolean;
  updateError: string | null;
  onRefreshFeed: () => Promise<void>;
  onAutoUpdateLauncher: () => void;
  onClearLogs: () => void;
  onOpenExternal: (url: string) => void;
}

type CategoryFilter = "ALL" | "LAUNCHER" | "SERVER" | "EVENT" | "HOTFIX";
type LogLevelFilter = "ALL" | "INFO" | "WARN" | "ERROR";

const CATEGORY_META: Record<
  string,
  { label: string; badgeClass: string; borderAccent: string }
> = {
  LAUNCHER: {
    label: "Launcher",
    badgeClass: "bg-orange-950/85 border-orange-500/70 text-orange-300",
    borderAccent: "border-l-orange-500",
  },
  SERVER: {
    label: "Server",
    badgeClass: "bg-emerald-950/85 border-emerald-500/70 text-emerald-300",
    borderAccent: "border-l-emerald-500",
  },
  EVENT: {
    label: "Event",
    badgeClass: "bg-purple-950/85 border-purple-500/70 text-purple-300",
    borderAccent: "border-l-purple-500",
  },
  HOTFIX: {
    label: "Hotfix",
    badgeClass: "bg-red-950/85 border-red-500/70 text-red-300",
    borderAccent: "border-l-red-500",
  },
};

function getCategoryMeta(cat: string) {
  return (
    CATEGORY_META[cat.toUpperCase()] ?? {
      label: cat || "Update",
      badgeClass: "bg-stone-900 border-stone-600 text-stone-300",
      borderAccent: "border-l-stone-500",
    }
  );
}

function classifyLogLevel(line: string): "INFO" | "WARN" | "ERROR" {
  const upper = line.toUpperCase();
  if (
    upper.includes("[ERROR]") ||
    upper.includes("[MC/ERR]") ||
    upper.includes("[RUST/ERR]") ||
    upper.includes("/ERROR]") ||
    upper.includes("EXCEPTION") ||
    upper.includes("FATAL")
  ) {
    return "ERROR";
  }
  if (
    upper.includes("[WARN]") ||
    upper.includes("/WARN]") ||
    upper.includes("WARNING")
  ) {
    return "WARN";
  }
  return "INFO";
}

function renderInlineMarkdown(
  text: string,
  onOpenExternal: (url: string) => void
): React.ReactNode {
  const parts = text.split(/(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\(https?:\/\/[^)]+\))/g);
  return parts.map((part, i) => {
    if (part.startsWith("**") && part.endsWith("**") && part.length > 4) {
      return (
        <strong key={i} className="text-white font-semibold">
          {part.slice(2, -2)}
        </strong>
      );
    }
    if (part.startsWith("`") && part.endsWith("`") && part.length > 2) {
      return (
        <code
          key={i}
          className="px-1.5 py-0.5 bg-[#121216] border border-[#34343f] text-orange-300 font-mono text-[11px]"
        >
          {part.slice(1, -1)}
        </code>
      );
    }
    const linkMatch = /^\[([^\]]+)\]\((https?:\/\/[^)]+)\)$/.exec(part);
    if (linkMatch) {
      return (
        <button
          key={i}
          type="button"
          onClick={() => onOpenExternal(linkMatch[2])}
          className="text-sky-300 hover:text-sky-200 underline underline-offset-2 inline-flex items-center gap-0.5"
        >
          <span>{linkMatch[1]}</span>
          <ExternalLink className="w-2.5 h-2.5 inline" />
        </button>
      );
    }
    return <React.Fragment key={i}>{part}</React.Fragment>;
  });
}

function MarkdownBody({
  content,
  onOpenExternal,
}: {
  content: string;
  onOpenExternal: (url: string) => void;
}) {
  const lines = content.split(/\r?\n/);
  const nodes: React.ReactNode[] = [];
  let listItems: string[] = [];

  const flushList = (key: string) => {
    if (listItems.length === 0) return;
    nodes.push(
      <ul key={key} className="space-y-1.5 pl-1">
        {listItems.map((item, idx) => (
          <li
            key={idx}
            className="flex items-start gap-2 text-xs text-stone-200 leading-relaxed"
          >
            <span className="text-orange-400 mt-0.5 shrink-0">▪</span>
            <span className="min-w-0">{renderInlineMarkdown(item, onOpenExternal)}</span>
          </li>
        ))}
      </ul>
    );
    listItems = [];
  };

  lines.forEach((raw, idx) => {
    const line = raw.trim();
    if (!line) {
      flushList(`ul-${idx}`);
      return;
    }
    if (line.startsWith("### ")) {
      flushList(`ul-${idx}`);
      nodes.push(
        <h4 key={idx} className="text-xs text-orange-300 tracking-wide pt-2.5">
          {renderInlineMarkdown(line.slice(4), onOpenExternal)}
        </h4>
      );
      return;
    }
    if (line.startsWith("## ") || line.startsWith("# ")) {
      flushList(`ul-${idx}`);
      const heading = line.replace(/^#{1,2}\s+/, "");
      nodes.push(
        <h3
          key={idx}
          className="text-sm text-white tracking-wide border-b border-[#2e2e38] pb-1.5 pt-3 first:pt-0"
        >
          {renderInlineMarkdown(heading, onOpenExternal)}
        </h3>
      );
      return;
    }
    if (/^[-*•]\s+/.test(line)) {
      listItems.push(line.replace(/^[-*•]\s+/, ""));
      return;
    }
    flushList(`ul-${idx}`);
    nodes.push(
      <p key={idx} className="text-xs text-stone-300 leading-relaxed">
        {renderInlineMarkdown(line, onOpenExternal)}
      </p>
    );
  });
  flushList("ul-end");

  return <div className="space-y-2">{nodes}</div>;
}

function formatPatchDate(iso: string): string {
  if (!iso) return "";
  const dt = new Date(iso);
  if (Number.isNaN(dt.getTime())) return iso;
  return dt.toLocaleDateString("id-ID", {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
}

export function NewsConsoleView({
  activeTab,
  instance,
  snapshot,
  isOnline,
  feed,
  loadingFeed,
  updatingLauncher,
  updateError,
  onRefreshFeed,
  onAutoUpdateLauncher,
  onClearLogs,
  onOpenExternal,
}: NewsConsoleViewProps) {
  // Patch Notes state
  const [categoryFilter, setCategoryFilter] = useState<CategoryFilter>("ALL");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [bannerCache, setBannerCache] = useState<Record<string, string>>({});

  // Logs Console state
  const [logQuery, setLogQuery] = useState("");
  const [levelFilter, setLevelFilter] = useState<LogLevelFilter>("ALL");
  const [autoScroll, setAutoScroll] = useState(true);
  const [copiedLogs, setCopiedLogs] = useState(false);
  const [copiedCrash, setCopiedCrash] = useState(false);
  const endRef = useRef<HTMLDivElement>(null);

  const crashDiagnosis = useMemo(
    () => analyzeCrashLogs(snapshot.logs, snapshot.last_error),
    [snapshot.logs, snapshot.last_error]
  );

  const notes = feed?.notes ?? [];
  const filteredNotes = useMemo(() => {
    if (categoryFilter === "ALL") return notes;
    return notes.filter((n) => n.category.toUpperCase() === categoryFilter);
  }, [notes, categoryFilter]);

  const selectedNote: PatchNoteEntry | null = useMemo(() => {
    if (filteredNotes.length === 0) return null;
    if (selectedId) {
      const found = filteredNotes.find((n) => n.id === selectedId);
      if (found) return found;
    }
    return filteredNotes[0];
  }, [filteredNotes, selectedId]);

  // Lazy-load cached patch note banners from Rust disk cache (`cache/patch-notes/`)
  useEffect(() => {
    if (activeTab !== "patch_notes") return;
    const toLoad = new Set<string>();
    if (selectedNote?.banner_filename) toLoad.add(selectedNote.banner_filename);
    for (const item of filteredNotes.slice(0, 12)) {
      if (item.banner_filename) toLoad.add(item.banner_filename);
    }
    for (const fname of toLoad) {
      if (!bannerCache[fname]) {
        api
          .readPatchBannerDataUrl(fname)
          .then((url) => {
            setBannerCache((prev) => (prev[fname] ? prev : { ...prev, [fname]: url }));
          })
          .catch(() => {});
      }
    }
  }, [activeTab, filteredNotes, selectedNote]);

  // Logs filtering & counts
  const logStats = useMemo(() => {
    let info = 0;
    let warn = 0;
    let err = 0;
    for (const line of snapshot.logs) {
      const lvl = classifyLogLevel(line);
      if (lvl === "ERROR") err++;
      else if (lvl === "WARN") warn++;
      else info++;
    }
    return { all: snapshot.logs.length, info, warn, err };
  }, [snapshot.logs]);

  const visibleLogs = useMemo(() => {
    const q = logQuery.trim().toLowerCase();
    return snapshot.logs.filter((line) => {
      if (levelFilter !== "ALL" && classifyLogLevel(line) !== levelFilter) {
        return false;
      }
      if (q && !line.toLowerCase().includes(q)) {
        return false;
      }
      return true;
    });
  }, [snapshot.logs, logQuery, levelFilter]);

  useEffect(() => {
    if (activeTab === "logs" && autoScroll) {
      endRef.current?.scrollIntoView({ behavior: "auto" });
    }
  }, [activeTab, autoScroll, visibleLogs.length]);

  const copyAllLogs = () => {
    navigator.clipboard.writeText(visibleLogs.join("\n"));
    setCopiedLogs(true);
    window.setTimeout(() => setCopiedLogs(false), 1600);
  };

  const copyCrashReportForDiscord = () => {
    const report = buildDiscordCrashReport(
      instance,
      crashDiagnosis,
      snapshot.logs,
      snapshot.last_error
    );
    navigator.clipboard.writeText(report);
    setCopiedCrash(true);
    window.setTimeout(() => setCopiedCrash(false), 1800);
  };

  if (activeTab === "logs") {
    return (
      <div className="flex-1 flex flex-col min-h-0 p-6 gap-4">
        {/* Top Instance & Log Controls Bar */}
        <div className="mc-card p-3.5 flex flex-wrap items-center justify-between gap-3 shrink-0 text-xs">
          <div className="flex items-center gap-2.5 min-w-0">
            <Terminal className="w-4 h-4 text-emerald-400 shrink-0" />
            <div className="min-w-0">
              <div className="text-white truncate">
                LIVE CONSOLE — {instance.name.toUpperCase()} (MC {instance.minecraft_version})
              </div>
              <div className="text-[10.5px] text-stone-400 truncate">
                Folder log Minecraft:{" "}
                <span className="text-emerald-300">instances/{instance.id}/logs/</span>
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => api.openFolder("logs", instance.id)}
              title="Buka folder logs instance Minecraft (latest.log)"
              className="px-2.5 py-1.5 bg-[#26262e] hover:bg-[#32323d] border border-[#3e3e4a] text-stone-100 inline-flex items-center gap-1.5"
            >
              <FolderOpen className="w-3.5 h-3.5 text-orange-400" />
              <span>Buka Folder Logs</span>
            </button>
            <button
              type="button"
              data-sfx="success"
              onClick={copyAllLogs}
              className="px-2.5 py-1.5 bg-[#26262e] hover:bg-[#32323d] border border-[#3e3e4a] text-stone-100 inline-flex items-center gap-1.5"
            >
              {copiedLogs ? (
                <Check className="w-3.5 h-3.5 text-emerald-400" />
              ) : (
                <Copy className="w-3.5 h-3.5" />
              )}
              <span>{copiedLogs ? "Disalin" : "Salin Log"}</span>
            </button>
            <button
              type="button"
              onClick={onClearLogs}
              className="px-2.5 py-1.5 bg-[#26262e] hover:bg-red-950/70 border border-[#3e3e4a] hover:border-red-600/70 text-stone-200 inline-flex items-center gap-1.5"
            >
              <Trash2 className="w-3.5 h-3.5 text-red-400" />
              <span>Clear</span>
            </button>
          </div>
        </div>

        {/* Crash / Error Diagnosis Summary Card */}
        {crashDiagnosis && (
          <div className="shrink-0 bg-gradient-to-r from-[#2b1416] via-[#211518] to-[#1a161c] border border-red-600/75 border-l-[4px] border-l-red-500 p-4 space-y-2.5">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div className="flex items-start gap-2.5 min-w-0 flex-1">
                <AlertTriangle className="w-4 h-4 text-red-400 shrink-0 mt-0.5" />
                <div className="min-w-0 space-y-1">
                  <div className="text-xs font-semibold text-red-200 tracking-wide">
                    RINGKASAN PENYEBAB CRASH: {crashDiagnosis.title}
                  </div>
                  <p className="text-xs text-stone-200 leading-relaxed">
                    {crashDiagnosis.summary}
                  </p>
                  <p className="text-[11px] text-amber-200/95 leading-relaxed">
                    <b>Saran:</b> {crashDiagnosis.suggestion}
                  </p>
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  data-sfx="success"
                  onClick={copyCrashReportForDiscord}
                  className="px-3 py-1.5 text-xs bg-red-900/70 hover:bg-red-800/80 border border-red-500/70 text-white inline-flex items-center gap-1.5"
                >
                  {copiedCrash ? (
                    <Check className="w-3.5 h-3.5 text-emerald-300" />
                  ) : (
                    <Copy className="w-3.5 h-3.5" />
                  )}
                  <span>{copiedCrash ? "Tersalin untuk Discord!" : "Salin Ringkasan + Log"}</span>
                </button>
                <button
                  type="button"
                  onClick={() => api.openFolder("crash-reports", instance.id)}
                  className="px-2.5 py-1.5 text-xs bg-[#26262e] hover:bg-[#32323d] border border-[#444452] text-stone-200 inline-flex items-center gap-1.5"
                  title="Buka folder crash-reports/ instance ini"
                >
                  <FolderOpen className="w-3.5 h-3.5 text-orange-400" />
                  <span>crash-reports/</span>
                </button>
              </div>
            </div>

            {crashDiagnosis.matchedLines.length > 0 && (
              <div className="bg-[#121014] border border-red-900/60 p-2.5 font-mono text-[10.5px] text-red-300/95 space-y-0.5 max-h-28 overflow-y-auto select-text">
                {crashDiagnosis.matchedLines.map((line, idx) => (
                  <div key={idx} className="whitespace-pre-wrap break-all">
                    {line}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        {/* Log Viewer Card */}
        <div className="mc-card flex-1 flex flex-col min-h-0 p-4 gap-3">
          <div className="flex flex-wrap items-center justify-between gap-2.5 shrink-0 text-xs">
            {/* Level Filter Pills */}
            <div className="flex flex-wrap items-center gap-1.5">
              {(
                [
                  ["ALL", `Semua (${logStats.all})`, "border-[#46a832] bg-[#21331f] text-white"],
                  ["INFO", `Info (${logStats.info})`, "border-sky-500/80 bg-sky-950/70 text-sky-200"],
                  [
                    "WARN",
                    `Warn (${logStats.warn})`,
                    "border-amber-500/80 bg-amber-950/70 text-amber-200",
                  ],
                  [
                    "ERROR",
                    `Error (${logStats.err})`,
                    "border-red-500/80 bg-red-950/70 text-red-200",
                  ],
                ] as const
              ).map(([lvl, label, activeCls]) => (
                <button
                  key={lvl}
                  type="button"
                  data-sfx="tab"
                  onClick={() => setLevelFilter(lvl)}
                  className={`px-2.5 py-1 border text-[11px] transition-colors ${
                    levelFilter === lvl
                      ? activeCls
                      : "border-[#34343e] bg-[#18181d] text-stone-400 hover:text-stone-200"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>

            <div className="flex flex-wrap items-center gap-2.5">
              <label className="inline-flex items-center gap-1.5 text-[11px] text-stone-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={autoScroll}
                  onChange={(e) => setAutoScroll(e.target.checked)}
                  className="accent-emerald-500"
                />
                <span>Auto-scroll</span>
              </label>

              <div className="flex items-center gap-1.5 bg-[#121216] border border-[#3a3a44] px-2.5 py-1">
                <Search className="w-3.5 h-3.5 text-stone-400" />
                <input
                  type="text"
                  value={logQuery}
                  onChange={(e) => setLogQuery(e.target.value)}
                  placeholder="Cari di log..."
                  className="bg-transparent text-xs text-white w-44 outline-none"
                />
              </div>
            </div>
          </div>

          <div className="flex-1 min-h-0 overflow-y-auto bg-[#101014] border border-[#2d2d36] p-3.5 font-mono text-[11.5px] leading-relaxed space-y-0.5 select-text">
            {visibleLogs.length === 0 ? (
              <div className="text-stone-500 py-8 text-center">
                {snapshot.logs.length === 0
                  ? "Belum ada output log sesi ini. Klik PLAY untuk memulai game."
                  : "Tidak ada baris log yang cocok dengan filter saat ini."}
              </div>
            ) : (
              visibleLogs.map((line, i) => {
                const lvl = classifyLogLevel(line);
                let cls = "text-stone-200";
                if (lvl === "ERROR") cls = "text-red-400";
                else if (lvl === "WARN") cls = "text-amber-300";
                else if (line.includes("[Auth]") || line.includes("[Discord]"))
                  cls = "text-orange-300";
                else if (line.includes("[Mods]") || line.includes("[Fabric]"))
                  cls = "text-emerald-300";
                else if (line.includes("[Servers]")) cls = "text-sky-300";
                return (
                  <div key={i} className={`${cls} whitespace-pre-wrap break-all`}>
                    {line}
                  </div>
                );
              })
            )}
            <div ref={endRef} />
          </div>
        </div>
      </div>
    );
  }

  // Sub-tab 1: Official-style Patch Notes + Launcher Release Update Checker
  const release = feed?.release;
  const resolveBannerSrc = (note: PatchNoteEntry): string | null => {
    if (note.banner_filename && bannerCache[note.banner_filename]) {
      return bannerCache[note.banner_filename];
    }
    if (isOnline && note.banner_url) {
      return note.banner_url;
    }
    return null;
  };

  return (
    <div className="flex-1 flex flex-col min-h-0 p-6 gap-4">
      {/* Launcher Update Available Banner (1-Click Auto-Update + Manual Download Fallback) */}
      {release?.update_available && (
        <div
          className={`shrink-0 border-2 p-4 space-y-3 shadow-[0_10px_28px_rgba(0,0,0,0.45)] ${
            release.mandatory
              ? "bg-gradient-to-r from-[#2c1910] via-[#211817] to-[#1a1a20] border-orange-500"
              : "bg-gradient-to-r from-[#172817] via-[#18221a] to-[#17191f] border-[#46a832]"
          }`}
        >
          <div className="flex flex-wrap items-center justify-between gap-4">
            <div className="flex items-start gap-3 min-w-0 flex-1">
              <div
                className={`w-10 h-10 shrink-0 border flex items-center justify-center ${
                  release.mandatory
                    ? "bg-orange-600/25 border-orange-500 text-orange-300"
                    : "bg-emerald-600/25 border-emerald-500 text-emerald-300"
                }`}
              >
                {release.mandatory ? (
                  <AlertTriangle className="w-5 h-5" />
                ) : (
                  <Sparkles className="w-5 h-5" />
                )}
              </div>
              <div className="min-w-0 space-y-1">
                <div className="flex flex-wrap items-center gap-2 text-xs">
                  <span className="text-white tracking-wide">
                    UPDATE LAUNCHER TERSEDIA: v{release.current_version} → v
                    {release.latest_version}
                  </span>
                  {release.mandatory && (
                    <span className="px-1.5 py-0.5 text-[10px] bg-orange-600 text-white">
                      WAJIB
                    </span>
                  )}
                </div>
                <p className="text-[11px] text-stone-300 truncate">
                  {release.release_notes ||
                    "Versi baru Pumpkin Launcher sudah dirilis. Klik Update & Restart untuk pembaruan otomatis 1-klik."}
                </p>
              </div>
            </div>

            {release.download_url && (
              <div className="flex flex-wrap items-center gap-2 shrink-0">
                <button
                  type="button"
                  disabled={updatingLauncher}
                  onClick={() => onOpenExternal(release.download_url)}
                  className="px-3 py-2 bg-[#23232c] hover:bg-[#2f2f3b] border border-[#424250] text-xs text-stone-100 inline-flex items-center gap-1.5 disabled:opacity-40"
                >
                  <ExternalLink className="w-3.5 h-3.5 text-orange-400" />
                  <span>Download Manual</span>
                </button>
                <button
                  type="button"
                  data-sfx="success"
                  disabled={
                    updatingLauncher || !isOnline || snapshot.running_pid !== null
                  }
                  title={
                    snapshot.running_pid !== null
                      ? "Hentikan Minecraft terlebih dahulu"
                      : "Unduh otomatis, verifikasi, dan restart Pumpkin Launcher"
                  }
                  onClick={onAutoUpdateLauncher}
                  className="mc-small-green-btn px-4 py-2 text-xs text-white inline-flex items-center gap-2 disabled:opacity-40"
                >
                  {updatingLauncher ? (
                    <RefreshCw className="w-4 h-4 animate-spin" />
                  ) : (
                    <Download className="w-4 h-4" />
                  )}
                  <span>
                    {updatingLauncher
                      ? "Mengunduh..."
                      : `Update & Restart (v${release.latest_version})`}
                  </span>
                </button>
              </div>
            )}
          </div>

          {updatingLauncher && (
            <div className="space-y-1.5">
              <div className="flex items-center justify-between text-[11px] text-stone-200">
                <span className="truncate">{snapshot.phase}</span>
                <span className="text-emerald-300 shrink-0">
                  {snapshot.total_bytes > 0
                    ? `${(snapshot.downloaded_bytes / (1024 * 1024)).toFixed(1)} / ${(
                        snapshot.total_bytes /
                        (1024 * 1024)
                      ).toFixed(1)} MB`
                    : ""}
                  {snapshot.progress !== null
                    ? ` (${Math.round(snapshot.progress * 100)}%)`
                    : ""}
                </span>
              </div>
              <div className="w-full h-2.5 bg-[#121216] border border-[#343440] overflow-hidden">
                <div
                  className={`h-full bg-gradient-to-r from-[#2e741e] via-[#46a832] to-[#5cd444] transition-all duration-150 ${
                    snapshot.progress === null ? "w-full opacity-40 animate-pulse" : ""
                  }`}
                  style={
                    snapshot.progress !== null
                      ? { width: `${Math.round(snapshot.progress * 100)}%` }
                      : undefined
                  }
                />
              </div>
            </div>
          )}

          {updateError && (
            <div className="text-[11px] text-red-300 bg-red-950/75 border border-red-700/70 px-3 py-2">
              ⚠ {updateError}
            </div>
          )}
        </div>
      )}

      {/* Top Filter & Status Bar */}
      <div className="flex flex-wrap items-center justify-between gap-3 shrink-0 text-xs">
        <div className="flex flex-wrap items-center gap-1.5">
          {(
            [
              ["ALL", `Semua (${notes.length})`],
              ["LAUNCHER", "Launcher"],
              ["SERVER", "Server"],
              ["EVENT", "Event"],
              ["HOTFIX", "Hotfix"],
            ] as const
          ).map(([cat, label]) => (
            <button
              key={cat}
              type="button"
              data-sfx="tab"
              onClick={() => setCategoryFilter(cat)}
              className={`px-3 py-1.5 border transition-colors ${
                categoryFilter === cat
                  ? "bg-[#22351f] border-[#46a832] text-white"
                  : "bg-[#1a1a20] border-[#32323c] text-stone-400 hover:text-stone-200"
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {release && (
            <span className="px-2.5 py-1 bg-[#16161b] border border-[#30303a] text-[11px] text-stone-300">
              Launcher <span className="text-orange-300">v{release.current_version}</span>
              {!release.update_available && (
                <span className="text-emerald-400 ml-1.5">• Terbaru</span>
              )}
            </span>
          )}

          {feed?.from_cache && (
            <span className="px-2.5 py-1 bg-amber-950/60 border border-amber-500/50 text-[11px] text-amber-200 inline-flex items-center gap-1.5">
              <WifiOff className="w-3 h-3" />
              <span>Cache Offline</span>
            </span>
          )}

          <button
            type="button"
            disabled={!isOnline || loadingFeed}
            onClick={() => onRefreshFeed()}
            title={
              isOnline
                ? "Muat ulang Patch Notes & cek versi terbaru dari web Pumpkin"
                : "Mode Offline: menampilkan cache lokal"
            }
            className="px-3 py-1.5 bg-[#24242b] hover:bg-[#30303a] border border-[#3c3c48] text-stone-200 inline-flex items-center gap-1.5 disabled:opacity-40"
          >
            <RefreshCw
              className={`w-3.5 h-3.5 text-emerald-400 ${loadingFeed ? "animate-spin" : ""}`}
            />
            <span>{loadingFeed ? "Memuat..." : "Refresh"}</span>
          </button>
        </div>
      </div>

      {/* Main Master-Detail Patch Notes Area */}
      {loadingFeed && notes.length === 0 ? (
        <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-12 gap-4">
          <div className="lg:col-span-4 space-y-2.5">
            {[0, 1, 2, 3].map((i) => (
              <div
                key={i}
                className="h-24 bg-[#1c1c22] border border-[#2d2d36] animate-pulse"
              />
            ))}
          </div>
          <div className="lg:col-span-8 bg-[#1c1c22] border border-[#2d2d36] animate-pulse" />
        </div>
      ) : filteredNotes.length === 0 ? (
        <div className="flex-1 mc-card flex flex-col items-center justify-center p-10 text-center gap-3">
          <img
            src="/assets/book.png"
            alt=""
            className="w-12 h-12 object-contain pixelated opacity-80"
          />
          <div className="text-sm text-white">
            {notes.length === 0
              ? "Belum Ada Patch Notes"
              : `Belum ada Patch Note untuk kategori ${categoryFilter}`}
          </div>
          <p className="text-xs text-stone-400 max-w-md">
            {notes.length === 0
              ? isOnline
                ? "Admin belum mempublikasikan catatan update di website PumpkinCraft, atau server web sedang belum terjangkau."
                : "Kamu sedang dalam Mode Offline dan belum ada cache Patch Notes yang tersimpan."
              : "Pilih kategori 'Semua' untuk melihat daftar catatan update lainnya."}
          </p>
        </div>
      ) : (
        <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-12 gap-4">
          {/* Left Column: Scrollable Patch Note Cards */}
          <div className="lg:col-span-4 min-h-0 overflow-y-auto pr-1 space-y-2.5">
            {filteredNotes.map((note) => {
              const active = selectedNote?.id === note.id;
              const meta = getCategoryMeta(note.category);
              const thumb = resolveBannerSrc(note);
              return (
                <button
                  key={note.id}
                  type="button"
                  data-sfx="tab"
                  onClick={() => setSelectedId(note.id)}
                  className={`w-full text-left border border-l-[3px] transition-colors overflow-hidden ${
                    meta.borderAccent
                  } ${
                    active
                      ? "bg-[#23252d] border-[#525464] shadow-[0_6px_18px_rgba(0,0,0,0.45)]"
                      : "bg-[#19191f] border-[#2d2d36] hover:bg-[#202028]"
                  }`}
                >
                  {thumb && (
                    <div className="w-full h-24 bg-[#101014] overflow-hidden border-b border-[#2b2b34]">
                      <img
                        src={thumb}
                        alt={note.title}
                        className="w-full h-full object-cover"
                      />
                    </div>
                  )}
                  <div className="p-3 space-y-1.5">
                    <div className="flex flex-wrap items-center gap-1.5 text-[9.5px] tracking-wider uppercase">
                      <span className={`px-1.5 py-0.5 border ${meta.badgeClass}`}>
                        {meta.label}
                      </span>
                      <span className="px-1.5 py-0.5 bg-[#121216] border border-[#34343f] text-stone-200">
                        {note.version}
                      </span>
                      {note.pinned && (
                        <span className="px-1.5 py-0.5 bg-amber-950/85 border border-amber-500/70 text-amber-300 inline-flex items-center gap-0.5">
                          <Pin className="w-2.5 h-2.5" />
                        </span>
                      )}
                    </div>
                    <div className="text-xs text-white leading-snug line-clamp-2">
                      {note.title}
                    </div>
                    <div className="text-[10.5px] text-stone-400 line-clamp-2">
                      {note.summary}
                    </div>
                    <div className="text-[10px] text-stone-500 pt-0.5">
                      {formatPatchDate(note.published_at)} • {note.author_name}
                    </div>
                  </div>
                </button>
              );
            })}
          </div>

          {/* Right Column: Full Patch Note Article Detail */}
          {selectedNote && (
            <article className="lg:col-span-8 min-h-0 overflow-y-auto mc-card flex flex-col">
              {(() => {
                const heroSrc = resolveBannerSrc(selectedNote);
                const meta = getCategoryMeta(selectedNote.category);
                return (
                  <>
                    {heroSrc && (
                      <div className="relative w-full h-48 sm:h-56 shrink-0 bg-[#101014] border-b border-[#2f2f38] overflow-hidden">
                        <img
                          src={heroSrc}
                          alt={selectedNote.title}
                          className="w-full h-full object-cover"
                        />
                        <div
                          className="absolute inset-0 pointer-events-none"
                          style={{
                            background:
                              "linear-gradient(180deg, rgba(16,16,20,0.08) 0%, rgba(16,16,20,0.88) 100%)",
                          }}
                        />
                      </div>
                    )}

                    <div className="p-6 space-y-4">
                      <div className="space-y-2 border-b border-[#2e2e38] pb-4">
                        <div className="flex flex-wrap items-center gap-2 text-[10.5px] tracking-wider uppercase">
                          <span className={`px-2 py-0.5 border ${meta.badgeClass}`}>
                            {meta.label}
                          </span>
                          <span className="px-2 py-0.5 bg-[#141419] border border-orange-500/60 text-orange-300">
                            {selectedNote.version}
                          </span>
                          {selectedNote.pinned && (
                            <span className="px-2 py-0.5 bg-amber-950/80 border border-amber-500/60 text-amber-300 inline-flex items-center gap-1">
                              <Pin className="w-3 h-3" />
                              <span>Pinned</span>
                            </span>
                          )}
                          <span className="text-stone-400 normal-case tracking-normal ml-auto">
                            {formatPatchDate(selectedNote.published_at)} • Oleh{" "}
                            <span className="text-stone-200">{selectedNote.author_name}</span>
                          </span>
                        </div>

                        <h2 className="text-xl text-white tracking-wide leading-snug">
                          {selectedNote.title}
                        </h2>
                        {selectedNote.summary && (
                          <p className="text-xs text-stone-400 leading-relaxed">
                            {selectedNote.summary}
                          </p>
                        )}
                      </div>

                      <MarkdownBody
                        content={selectedNote.content}
                        onOpenExternal={onOpenExternal}
                      />
                    </div>
                  </>
                );
              })()}
            </article>
          )}
        </div>
      )}
    </div>
  );
}
