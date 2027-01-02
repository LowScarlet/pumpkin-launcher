import {
  Check,
  CheckCircle2,
  ChevronUp,
  Copy,
  ExternalLink,
  Pin,
  Plus,
  RefreshCw,
  ShoppingBag,
  Sparkles,
  Wrench,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  DEFAULT_WEB_URL,
  formatServerShort,
  getActiveAccount,
  isPumpkinCraftServerAddress,
  validateOfflineUsername,
} from "../lib/api";
import { analyzeCrashLogs, buildDiscordCrashReport } from "../lib/crashAnalyzer";
import {
  formatLastPlayed,
  useMcVersionPanoramas,
  useOfficialBackgrounds,
  usePumpkinServerHub,
  useSkinHead,
} from "../lib/sessionCache";
import type {
  Edition,
  InstanceProfile,
  LauncherConfig,
  OnlinePlayerInfo,
  RuntimeSnapshot,
  RustBinaryStatus,
} from "../types";
import { InstanceIcon } from "./InstanceIcon";
import { VoteModal } from "./VoteModal";

interface PlayViewProps {
  config: LauncherConfig;
  edition: Edition;
  editionInstances: InstanceProfile[];
  instance: InstanceProfile;
  snapshot: RuntimeSnapshot;
  isOnline: boolean;
  installedInstanceIds: string[];
  serverUpdateTarget?: string | null;
  onOpenServerUpdate?: () => void;
  onSelectInstance: (id: string) => void;
  onLaunch: (instanceId: string) => void;
  onStop: (pid: number, instanceId?: string) => void;
  onOpenInstances: () => void;
  onOpenInstanceMods: (instanceId: string) => void;
  onOpenAccounts: () => void;
  onOpenExternal: (url: string) => void;
}

function formatRustSourceShort(inst: InstanceProfile): string {
  if (inst.rust_source === "Horizon") return "Horizon (Rust)";
  if (inst.rust_source === "GitHubRelease") {
    return inst.rust_github_repo ? inst.rust_github_repo : "GitHub Release";
  }
  return "Native .exe";
}

export function PlayView({
  config,
  edition,
  editionInstances,
  instance,
  snapshot,
  isOnline,
  installedInstanceIds,
  serverUpdateTarget,
  onOpenServerUpdate,
  onSelectInstance,
  onLaunch,
  onStop,
  onOpenInstances,
  onOpenInstanceMods,
  onOpenAccounts,
  onOpenExternal,
}: PlayViewProps) {
  const [copiedCode, setCopiedCode] = useState(false);
  const [copiedErrorLog, setCopiedErrorLog] = useState(false);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [voteModalOpen, setVoteModalOpen] = useState(false);
  const [rustBinary, setRustBinary] = useState<RustBinaryStatus | null>(null);
  const [localBgCache, setLocalBgCache] = useState<Record<string, string>>({});
  const [bgIndex, setBgIndex] = useState(0);
  const [prevBgIndex, setPrevBgIndex] = useState<number | null>(null);
  const bgCacheRef = useRef<Record<string, string>>({});
  const bgInFlightRef = useRef<Set<string>>(new Set());
  const activeBgKeysRef = useRef<Set<string>>(new Set());
  const mountedRef = useRef(true);
  const pickerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (!pickerOpen) return;
    const handleOutside = (e: MouseEvent) => {
      if (pickerRef.current && !pickerRef.current.contains(e.target as Node)) {
        setPickerOpen(false);
      }
    };
    document.addEventListener("mousedown", handleOutside);
    return () => document.removeEventListener("mousedown", handleOutside);
  }, [pickerOpen]);

  useEffect(() => {
    if (edition !== "Rust") {
      setRustBinary(null);
      return;
    }
    api
      .inspectRustBinary(instance.id)
      .then(setRustBinary)
      .catch(() => setRustBinary(null));
  }, [edition, instance.id, instance.rust_executable_path, snapshot.busy]);

  const useOfficialBg = Boolean(instance.use_official_backgrounds);
  const { items: officialBackgrounds } = useOfficialBackgrounds(useOfficialBg, isOnline);

  const customBgs = useMemo(
    () =>
      (instance.hero_backgrounds || []).filter(
        (b) => b.startsWith("local:") || b.startsWith("http://") || b.startsWith("https://")
      ),
    [instance.hero_backgrounds]
  );

  const needMcPanorama =
    (useOfficialBg && officialBackgrounds.length === 0) ||
    (!useOfficialBg && customBgs.length === 0);

  const { items: mcPanoramas } = useMcVersionPanoramas(
    instance.id,
    instance.minecraft_version,
    needMcPanorama,
    isOnline
  );

  // Multi-background list for the active instance:
  // 1. Official PumpkinCraft Background (when checked & available in web/cache)
  // 2. User-uploaded custom backgrounds (when unchecked & user has uploads)
  // 3. Official Minecraft title-screen panoramas matching instance.minecraft_version (panorama_0..3.png)
  const bgKeys = useMemo(() => {
    if (useOfficialBg && officialBackgrounds.length > 0) {
      return officialBackgrounds.map((item) => `official:${item.filename}`);
    }
    if (!useOfficialBg && customBgs.length > 0) {
      return customBgs;
    }
    if (mcPanoramas.length > 0) {
      return mcPanoramas.map((p) => `mc:${instance.minecraft_version}::${p.filename}`);
    }
    return [];
  }, [useOfficialBg, officialBackgrounds, customBgs, mcPanoramas, instance.minecraft_version]);

  const cacheKeyFor = (key: string): string => {
    if (key.startsWith("local:")) return `${instance.id}::${key}`;
    if (key.startsWith("official:")) return `official::${key}`;
    if (key.startsWith("mc:")) return `mc::${key}`;
    return key;
  };

  // Prune only unused bitmaps when bgKeys changes (preserves shared MC panoramas / official bgs
  // across instances so switching instances never causes a blank race condition!)
  useEffect(() => {
    const activeCacheKeys = new Set(bgKeys.map(cacheKeyFor));
    activeBgKeysRef.current = activeCacheKeys;
    let pruned = false;
    const nextCache: Record<string, string> = {};
    for (const [k, v] of Object.entries(bgCacheRef.current)) {
      if (activeCacheKeys.has(k)) {
        nextCache[k] = v;
      } else {
        pruned = true;
      }
    }
    if (pruned) {
      bgCacheRef.current = nextCache;
      setLocalBgCache(nextCache);
    }
  }, [instance.id, bgKeys]);

  // Reset slideshow cursor when switching instance, MC version, or background mode
  useEffect(() => {
    setBgIndex(0);
    setPrevBgIndex(null);
  }, [instance.id, instance.minecraft_version, useOfficialBg]);

  // Lazy-load ONLY the active + next slide using ref-backed tracking (immune to stale React state)
  useEffect(() => {
    if (bgKeys.length === 0) return;
    const activeSet = new Set(bgKeys.map(cacheKeyFor));
    activeBgKeysRef.current = activeSet;
    const safeIdx = bgIndex % bgKeys.length;
    const indicesToLoad = [safeIdx];
    if (bgKeys.length > 1) {
      indicesToLoad.push((safeIdx + 1) % bgKeys.length);
    }

    const loadOne = (key: string) => {
      const ck = cacheKeyFor(key);
      if (bgCacheRef.current[ck] || bgInFlightRef.current.has(ck)) return;

      let promise: Promise<string> | null = null;
      if (key.startsWith("local:")) {
        promise = api.readInstanceBackgroundDataUrl(instance.id, key.slice("local:".length));
      } else if (key.startsWith("official:")) {
        promise = api.readOfficialBackgroundDataUrl(key.slice("official:".length));
      } else if (key.startsWith("mc:")) {
        const rest = key.slice("mc:".length);
        const sep = rest.indexOf("::");
        if (sep > 0) {
          promise = api.readMcPanoramaDataUrl(rest.slice(0, sep), rest.slice(sep + 2));
        }
      }
      if (!promise) return;

      bgInFlightRef.current.add(ck);
      promise
        .then((url) => {
          if (!mountedRef.current || !url || !activeBgKeysRef.current.has(ck)) return;
          bgCacheRef.current = { ...bgCacheRef.current, [ck]: url };
          setLocalBgCache(bgCacheRef.current);
        })
        .catch(() => {})
        .finally(() => {
          bgInFlightRef.current.delete(ck);
        });
    };

    for (const idx of indicesToLoad) {
      const key = bgKeys[idx];
      if (key) loadOne(key);
    }
  }, [instance.id, bgKeys, bgIndex]);

  const resolveKeyUrl = (key: string | undefined): string | null => {
    if (!key) return null;
    if (key.startsWith("http://") || key.startsWith("https://")) {
      return key;
    }
    return localBgCache[cacheKeyFor(key)] ?? null;
  };

  const advanceSlide = (nextIdx: number) => {
    if (bgKeys.length === 0) return;
    setBgIndex((curr) => {
      if (curr === nextIdx) return curr;
      setPrevBgIndex(curr);
      return nextIdx;
    });
  };

  // Clear previous crossfade layer after transition completes so only 1 bitmap stays mounted
  useEffect(() => {
    if (prevBgIndex === null) return;
    const t = window.setTimeout(() => setPrevBgIndex(null), 1100);
    return () => window.clearTimeout(t);
  }, [prevBgIndex, bgIndex]);

  // Automatic slideshow rotation across ALL bgKeys (pauses when window hidden or Minecraft is running)
  const intervalMs = Math.max(2, instance.hero_bg_interval_secs || 8) * 1000;
  useEffect(() => {
    if (bgKeys.length <= 1 || snapshot.running_pid !== null) return;
    const timer = window.setInterval(() => {
      if (document.hidden) return;
      setBgIndex((curr) => {
        const next = (curr + 1) % bgKeys.length;
        setPrevBgIndex(curr);
        return next;
      });
    }, intervalMs);
    return () => window.clearInterval(timer);
  }, [bgKeys.length, intervalMs, snapshot.running_pid]);

  const safeBgIndex = bgKeys.length > 0 ? bgIndex % bgKeys.length : 0;
  const safePrevIndex =
    bgKeys.length > 0 && prevBgIndex !== null && prevBgIndex !== safeBgIndex
      ? prevBgIndex % bgKeys.length
      : null;

  const currBgUrl =
    resolveKeyUrl(bgKeys[safeBgIndex]) ??
    (safePrevIndex !== null ? resolveKeyUrl(bgKeys[safePrevIndex]) : null) ??
    bgKeys.map(resolveKeyUrl).find((u): u is string => Boolean(u)) ??
    null;
  const prevBgUrl = safePrevIndex !== null ? resolveKeyUrl(bgKeys[safePrevIndex]) : null;

  const enabledModCount = instance.default_mods
    .concat(instance.extra_modrinth_mods)
    .filter((m) => m.enabled).length;

  const activeAccount = getActiveAccount(config);
  const activeSkinHead = useSkinHead(activeAccount.username);
  const usernameError =
    activeAccount.kind === "Offline" ? validateOfflineUsername(activeAccount.username) : null;

  const copyDeviceCode = (code: string) => {
    navigator.clipboard.writeText(code);
    setCopiedCode(true);
    setTimeout(() => setCopiedCode(false), 1800);
  };

  const errorDiagnosis = useMemo(
    () => (snapshot.last_error ? analyzeCrashLogs(snapshot.logs, snapshot.last_error) : null),
    [snapshot.logs, snapshot.last_error]
  );

  const copyErrorLogs = () => {
    const text = buildDiscordCrashReport(
      instance,
      errorDiagnosis,
      snapshot.logs,
      snapshot.last_error
    );
    navigator.clipboard.writeText(text);
    setCopiedErrorLog(true);
    setTimeout(() => setCopiedErrorLog(false), 1800);
  };

  const progressPct =
    snapshot.progress !== null ? Math.round(snapshot.progress * 100) : null;

  const isRust = edition === "Rust";
  const isInstanceInstalled = installedInstanceIds.includes(instance.id);
  const playBlockedOffline = !isOnline && !isInstanceInstalled;

  const {
    hub: serverHub,
    loading: loadingServerHub,
    refresh: refreshServerHub,
  } = usePumpkinServerHub(isOnline);

  const isPumpkinServer = useMemo(
    () => isPumpkinCraftServerAddress(instance.server_address, serverHub?.server_ip),
    [instance.server_address, serverHub?.server_ip]
  );

  // Close vote modal automatically if user switches to a non-PumpkinCraft instance
  useEffect(() => {
    if (!isPumpkinServer && voteModalOpen) {
      setVoteModalOpen(false);
    }
  }, [isPumpkinServer, voteModalOpen]);

  return (
    <div className="flex flex-col flex-1 min-h-0">
      {/* Cinematic Full-Bleed Multi-Background Hero Landing Canvas (Max 2 DOM layers for low RAM) */}
      <div
        className="relative flex-1 min-h-0 overflow-hidden bg-[#141417]"
        style={{
          backgroundImage:
            "radial-gradient(circle at 65% 28%, rgba(58, 92, 54, 0.35) 0%, rgba(22, 24, 30, 0.92) 55%, rgba(14, 14, 18, 1) 100%)",
        }}
      >
        {prevBgUrl && prevBgUrl !== currBgUrl && (
          <img
            key={`${instance.id}-bg-prev-${safePrevIndex}`}
            src={prevBgUrl}
            alt=""
            className="absolute inset-0 w-full h-full object-cover object-center scale-[1.01] opacity-100"
          />
        )}
        {currBgUrl && (
          <img
            key={`${instance.id}-bg-curr-${safeBgIndex}`}
            src={currBgUrl}
            alt={`${instance.name} Background`}
            className="absolute inset-0 w-full h-full object-cover object-center scale-[1.01] transition-opacity duration-1000 opacity-100"
          />
        )}

        {/* Layered Cinematic Vignette */}
        <div
          className="absolute inset-0 pointer-events-none"
          style={{
            background: isRust
              ? "radial-gradient(circle at 76% 24%, rgba(249,115,22,0.16) 0%, rgba(16,14,18,0.24) 50%, rgba(12,12,16,0.88) 100%)"
              : "radial-gradient(circle at 76% 24%, rgba(255,190,120,0.08) 0%, rgba(14,14,18,0.18) 50%, rgba(12,12,16,0.86) 100%)",
          }}
        />
        <div
          className="absolute inset-0 pointer-events-none"
          style={{
            background:
              "linear-gradient(180deg, rgba(14,14,18,0.42) 0%, rgba(14,14,18,0.04) 28%, rgba(14,14,18,0.56) 68%, rgba(15,15,18,0.97) 100%)",
          }}
        />
        <div
          className="absolute inset-0 pointer-events-none"
          style={{
            background:
              "linear-gradient(90deg, rgba(12,12,16,0.72) 0%, rgba(12,12,16,0.26) 46%, rgba(12,12,16,0.04) 100%)",
          }}
        />

        {/* Top Alert / Device Code / Download Banner (Only shown when active) */}
        {(snapshot.device_code ||
          snapshot.last_error ||
          (snapshot.busy && snapshot.total_bytes > 0)) && (
          <div className="relative z-10 mx-7 mt-5 max-w-xl mc-glass-panel border-l-[3px] border-l-orange-500 px-4 py-3 flex flex-col gap-1.5">
            {snapshot.device_code && (
              <div className="flex flex-wrap items-center gap-2.5 text-xs">
                <span className="text-orange-400">LOGIN MICROSOFT:</span>
                <span className="px-2.5 py-0.5 bg-[#1b1b22] border border-orange-500/60 text-white tracking-widest text-sm">
                  {snapshot.device_code.user_code}
                </span>
                <button
                  type="button"
                  onClick={() => copyDeviceCode(snapshot.device_code!.user_code)}
                  className="px-2.5 py-1 bg-[#2a2a33] hover:bg-[#383844] border border-white/15 text-stone-100 inline-flex items-center gap-1.5"
                >
                  {copiedCode ? (
                    <Check className="w-3.5 h-3.5 text-emerald-400" />
                  ) : (
                    <Copy className="w-3.5 h-3.5" />
                  )}
                  <span>{copiedCode ? "Disalin" : "Copy Kode"}</span>
                </button>
                <button
                  type="button"
                  onClick={() => onOpenExternal(snapshot.device_code!.verification_uri)}
                  className="px-2.5 py-1 bg-orange-500 hover:bg-orange-400 text-black inline-flex items-center gap-1.5"
                >
                  <ExternalLink className="w-3.5 h-3.5" />
                  <span>Buka Browser</span>
                </button>
              </div>
            )}

            {snapshot.busy && snapshot.total_bytes > 0 && (
              <div className="text-xs text-stone-200 flex items-center justify-between gap-3">
                <span className="truncate">{snapshot.phase}</span>
                <span className="text-emerald-300 shrink-0">
                  {(snapshot.downloaded_bytes / (1024 * 1024)).toFixed(1)} /{" "}
                  {(snapshot.total_bytes / (1024 * 1024)).toFixed(1)} MB
                  {progressPct !== null ? ` (${progressPct}%)` : ""}
                </span>
              </div>
            )}

            {snapshot.last_error && (
              <div className="space-y-1.5">
                <div className="flex items-start justify-between gap-2">
                  <div className="text-xs text-red-300 font-medium">
                    ⚠ {errorDiagnosis?.title ?? snapshot.last_error}
                  </div>
                  <button
                    type="button"
                    data-sfx="success"
                    onClick={copyErrorLogs}
                    className="px-2 py-0.5 text-[10.5px] bg-[#241a1d] hover:bg-red-900/70 border border-red-600/70 text-red-100 inline-flex items-center gap-1 shrink-0"
                    title="Salin ringkasan crash & log terakhir untuk dikirim ke Discord"
                  >
                    {copiedErrorLog ? (
                      <Check className="w-3 h-3 text-emerald-300" />
                    ) : (
                      <Copy className="w-3 h-3" />
                    )}
                    <span>{copiedErrorLog ? "Disalin!" : "Salin Log"}</span>
                  </button>
                </div>
                {errorDiagnosis && errorDiagnosis.summary !== snapshot.last_error && (
                  <div className="text-[11px] text-red-200/90 leading-snug">
                    {errorDiagnosis.summary}
                  </div>
                )}
                {errorDiagnosis?.suggestion && (
                  <div className="text-[10.5px] text-amber-200/90 leading-snug">
                    <b>Saran:</b> {errorDiagnosis.suggestion}
                  </div>
                )}
                <div className="text-[10.5px] text-red-400/90 font-mono break-all">
                  {snapshot.last_error}
                </div>
              </div>
            )}
          </div>
        )}

        {/* Right-Edge Floating Quick Action Dock (Only for PumpkinCraft IP instances) */}
        {isPumpkinServer && (
          <div className="absolute right-5 top-1/2 -translate-y-1/2 z-20 flex flex-col gap-2.5">
            {/* 1. Vote Server */}
            <div className="relative group/action">
              <button
                type="button"
                data-sfx="tab"
                onClick={() => setVoteModalOpen(true)}
                aria-label="Vote Server"
                className="mc-glass-panel w-12 h-12 border-2 border-emerald-500/60 hover:border-emerald-400 hover:bg-[#1b2b1e]/90 flex items-center justify-center shadow-[0_8px_22px_rgba(0,0,0,0.75)] transition-colors"
              >
                <img
                  src="/assets/pumpkin_coin.png"
                  alt="Vote Server"
                  className="w-7 h-7 object-contain pixelated group-hover/action:scale-110 transition-transform"
                />
              </button>
              <div className="pointer-events-none opacity-0 translate-x-1 group-hover/action:opacity-100 group-hover/action:translate-x-0 transition-all duration-150 absolute right-full top-1/2 -translate-y-1/2 mr-2.5 px-2.5 py-1.5 bg-[#121216]/95 border border-emerald-500/70 text-[11px] text-white whitespace-nowrap shadow-[0_8px_20px_rgba(0,0,0,0.85)] flex items-center gap-1.5">
                <span>Vote Server</span>
                {serverHub && serverHub.vote_sites.length > 0 && (
                  <span className="px-1 py-0.5 text-[9px] bg-emerald-950 border border-emerald-500/70 text-emerald-300">
                    {serverHub.vote_sites.length}
                  </span>
                )}
              </div>
            </div>

            {/* 2. Redeem Code (Coming Soon) */}
            <div className="relative group/action">
              <button
                type="button"
                data-sfx="none"
                disabled
                aria-label="Redeem Code (Coming Soon)"
                className="mc-glass-panel relative w-12 h-12 border-2 border-stone-600/70 bg-[#15151a]/80 flex items-center justify-center shadow-[0_8px_22px_rgba(0,0,0,0.75)] cursor-not-allowed"
              >
                <img
                  src="/assets/gifts.png"
                  alt="Redeem Code"
                  className="w-6 h-6 object-contain pixelated grayscale opacity-60 -mt-1"
                />
                <span className="absolute -bottom-1.5 left-1/2 -translate-x-1/2 px-1 py-[1px] text-[8px] tracking-wider bg-amber-950/95 border border-amber-500/80 text-amber-300 leading-none">
                  SOON
                </span>
              </button>
              <div className="pointer-events-none opacity-0 translate-x-1 group-hover/action:opacity-100 group-hover/action:translate-x-0 transition-all duration-150 absolute right-full top-1/2 -translate-y-1/2 mr-2.5 px-2.5 py-1.5 bg-[#121216]/95 border border-amber-500/70 text-[11px] text-stone-200 whitespace-nowrap shadow-[0_8px_20px_rgba(0,0,0,0.85)] flex items-center gap-1.5">
                <span>Redeem Code</span>
                <span className="text-[9.5px] text-amber-300">• Coming Soon</span>
              </div>
            </div>

            {/* 3. Store */}
            <div className="relative group/action">
              <button
                type="button"
                data-sfx="success"
                disabled={!isOnline}
                onClick={() =>
                  onOpenExternal(serverHub?.store_url || `${DEFAULT_WEB_URL}/store`)
                }
                aria-label="Store"
                className="mc-glass-panel w-12 h-12 border-2 border-orange-500/60 hover:border-orange-400 hover:bg-[#2a1c14]/90 flex items-center justify-center shadow-[0_8px_22px_rgba(0,0,0,0.75)] transition-colors disabled:opacity-45 disabled:cursor-not-allowed"
              >
                <ShoppingBag className="w-5 h-5 text-orange-400 group-hover/action:scale-110 transition-transform" />
              </button>
              <div className="pointer-events-none opacity-0 translate-x-1 group-hover/action:opacity-100 group-hover/action:translate-x-0 transition-all duration-150 absolute right-full top-1/2 -translate-y-1/2 mr-2.5 px-2.5 py-1.5 bg-[#121216]/95 border border-orange-500/70 text-[11px] text-white whitespace-nowrap shadow-[0_8px_20px_rgba(0,0,0,0.85)] flex items-center gap-1.5">
                <span>{isOnline ? "Store" : "Store • Offline"}</span>
                {isOnline && <ExternalLink className="w-3 h-3 text-orange-400" />}
              </div>
            </div>
          </div>
        )}

        {/* Bottom-Left Aligned Hero Showcase (Clean: no IP bar, title always matches instance name) */}
        <div className="absolute bottom-7 left-7 right-7 z-10 flex items-end justify-between gap-4">
          <div className="flex items-center gap-4 min-w-0">
            <div className="mc-glass-panel w-[78px] h-[78px] p-2 flex items-center justify-center shrink-0 border border-white/15">
              <InstanceIcon
                instance={instance}
                className="w-full h-full object-contain pixelated drop-shadow-[0_4px_10px_rgba(0,0,0,0.8)]"
              />
            </div>

            <div className="min-w-0 flex flex-col gap-1.5">
              {/* Crisp Status Badges aligned with Title */}
              <div className="flex flex-wrap items-center gap-2 text-[10.5px]">
                <span
                  className={`px-2 py-0.5 text-white tracking-wider border ${
                    isRust
                      ? "bg-[#c2410c] border-orange-400/60"
                      : "bg-[#3a8626] border-[#6ace4a]/50"
                  }`}
                >
                  {isRust
                    ? instance.is_default
                      ? "RUST EDITION • OFFICIAL"
                      : "RUST EDITION • CUSTOM"
                    : instance.is_default
                    ? "JAVA EDITION • OFFICIAL"
                    : "JAVA EDITION • CUSTOM"}
                </span>
                <span className="px-2 py-0.5 bg-[#141418]/85 border border-orange-500/70 text-orange-300 backdrop-blur-sm">
                  MC {instance.minecraft_version}
                </span>

                {!isRust && serverUpdateTarget && onOpenServerUpdate && (
                  <button
                    type="button"
                    onClick={onOpenServerUpdate}
                    title={`Server sudah di MC ${serverUpdateTarget} — klik untuk review mod & update instance`}
                    className="px-2.5 py-0.5 bg-amber-950/90 hover:bg-amber-900/90 border border-amber-400/80 text-amber-200 inline-flex items-center gap-1.5 backdrop-blur-sm transition-colors animate-pulse hover:animate-none"
                  >
                    <RefreshCw className="w-3 h-3 text-amber-300" />
                    <span>Server MC {serverUpdateTarget} • Update</span>
                  </button>
                )}

                {isRust ? (
                  <>
                    <button
                      type="button"
                      onClick={onOpenInstances}
                      title="Kelola client Rust di tab Instances"
                      className="px-2 py-0.5 bg-[#141418]/85 border border-white/15 hover:border-orange-400/70 text-stone-100 inline-flex items-center gap-1.5 backdrop-blur-sm transition-colors"
                    >
                      <Wrench className="w-3 h-3 text-orange-400" />
                      <span>{formatRustSourceShort(instance)}</span>
                    </button>
                    {rustBinary?.installed ? (
                      <span className="px-2 py-0.5 bg-emerald-950/75 border border-emerald-500/60 text-emerald-300 inline-flex items-center gap-1 backdrop-blur-sm">
                        <CheckCircle2 className="w-3 h-3" />
                        <span>Siap Main</span>
                      </span>
                    ) : instance.rust_source === "GitHubRelease" ? (
                      <span className="px-2 py-0.5 bg-sky-950/80 border border-sky-500/60 text-sky-200 inline-flex items-center gap-1 backdrop-blur-sm">
                        <span>Auto-Download saat PLAY</span>
                      </span>
                    ) : (
                      <button
                        type="button"
                        onClick={onOpenInstances}
                        className="px-2 py-0.5 bg-amber-950/80 border border-amber-500/60 hover:border-amber-400 text-amber-200 inline-flex items-center gap-1 backdrop-blur-sm transition-colors"
                      >
                        <span>Setup Binary</span>
                      </button>
                    )}
                  </>
                ) : (
                  <button
                    type="button"
                    onClick={() => onOpenInstanceMods(instance.id)}
                    title="Kelola mod dari menu Instances"
                    className="px-2 py-0.5 bg-[#141418]/85 border border-white/15 hover:border-emerald-400/70 text-stone-100 inline-flex items-center gap-1.5 backdrop-blur-sm transition-colors"
                  >
                    <Sparkles className="w-3 h-3 text-emerald-400" />
                    <span>
                      {instance.loader_mode === "Fabric"
                        ? `Fabric • ${enabledModCount} Mods`
                        : "Vanilla"}
                    </span>
                  </button>
                )}
              </div>

              {/* Hero Title dynamically follows instance.name */}
              <h1 className="font-minecrafter hero-title-shadow text-4xl sm:text-[50px] leading-none text-white tracking-wider truncate">
                {instance.name.toUpperCase()}
              </h1>

              {/* Dynamic Subtitle: Live Server MOTD when online, or Offline Mode readiness */}
              {!isOnline ? (
                <p className="text-[11px] sm:text-xs text-stone-200/95 tracking-[0.12em] drop-shadow-[0_2px_4px_rgba(0,0,0,0.95)]">
                  MODE OFFLINE <span className="text-red-400 mx-1.5">◆</span>{" "}
                  {isInstanceInstalled
                    ? "SINGLEPLAYER SIAP MAIN • SKIN CACHE AKTIF"
                    : "BUTUH INTERNET UNTUK INSTALL PERTAMA KALI"}
                </p>
              ) : instance.server_address.trim() ? (
                <div className="text-[11px] sm:text-xs text-stone-100/95 tracking-[0.06em] drop-shadow-[0_2px_4px_rgba(0,0,0,0.95)] space-y-0.5 max-w-2xl">
                  {snapshot.server_status.kind === "online" && snapshot.server_status.motd ? (
                    snapshot.server_status.motd.split("\n").map((line, i) => (
                      <div
                        key={i}
                        className={
                          i === 0
                            ? "text-stone-100 truncate"
                            : "text-orange-200/90 text-[10.5px] sm:text-[11.5px] truncate"
                        }
                      >
                        {line}
                      </div>
                    ))
                  ) : snapshot.server_status.kind === "checking" ||
                    snapshot.server_status.kind === "unknown" ? (
                    <div className="text-stone-300/90 tracking-[0.12em]">
                      MENGHUBUNGKAN KE {formatServerShort(instance.server_address).toUpperCase()}...
                    </div>
                  ) : snapshot.server_status.kind === "offline" ? (
                    <div className="text-stone-300/90 tracking-[0.12em]">
                      {formatServerShort(instance.server_address).toUpperCase()}{" "}
                      <span className="text-red-400 mx-1.5">◆</span> SERVER OFFLINE
                    </div>
                  ) : (
                    <div className="text-stone-200/90 tracking-[0.12em]">
                      {formatServerShort(instance.server_address).toUpperCase()}{" "}
                      <span className="text-emerald-400 mx-1.5">◆</span> ONLINE{" "}
                      {snapshot.server_status.latency_ms}MS
                    </div>
                  )}

                  {snapshot.server_status.kind === "online" && (
                    <OnlinePlayersStrip
                      playersOnline={snapshot.server_status.players_online ?? 0}
                      playersMax={snapshot.server_status.players_max ?? null}
                      players={snapshot.server_status.players_sample ?? []}
                    />
                  )}
                </div>
              ) : (
                <p className="text-[11px] sm:text-xs text-stone-100/90 tracking-[0.14em] drop-shadow-[0_2px_4px_rgba(0,0,0,0.95)]">
                  INDEPENDENT INSTANCE <span className="text-orange-400 mx-1.5">◆</span> MC{" "}
                  {instance.minecraft_version}{" "}
                  <span className="text-orange-400 mx-1.5">◆</span>{" "}
                  {instance.loader_mode.toUpperCase()}{" "}
                  <span className="text-orange-400 mx-1.5">◆</span> PORTABLE
                </p>
              )}
            </div>
          </div>

          {/* Subtle Slideshow Dots Indicator (when instance has multiple backgrounds) */}
          {bgKeys.length > 1 && (
            <div className="flex items-center gap-1.5 shrink-0 pb-1">
              {bgKeys.map((_, idx) => (
                <button
                  key={idx}
                  type="button"
                  onClick={() => advanceSlide(idx)}
                  title={`Background ${idx + 1}`}
                  className={`h-2 transition-all border border-black/60 ${
                    idx === safeBgIndex
                      ? "w-5 bg-orange-400"
                      : "w-2 bg-white/40 hover:bg-white/75"
                  }`}
                />
              ))}
            </div>
          )}
        </div>
      </div>

      {/* Upgraded Official Launcher Bottom Play Dock */}
      <div className="relative bg-gradient-to-b from-[#1e1e22] to-[#151518] border-t border-[#34343c] px-5 py-3.5 shadow-[0_-8px_24px_rgba(0,0,0,0.45)]">
        <div className="grid grid-cols-3 items-center gap-4">
          {/* Left: Interactive Instance Switcher Dropdown */}
          <div className="relative max-w-[305px]" ref={pickerRef}>
            {pickerOpen && (
              <div className="absolute bottom-full left-0 mb-2.5 w-[320px] bg-[#16161b] border border-[#3d3d48] shadow-[0_14px_40px_rgba(0,0,0,0.75)] z-30">
                <div className="px-3.5 py-2 border-b border-[#2b2b34] text-[10.5px] text-stone-400 tracking-wider flex items-center justify-between">
                  <span>
                    {isRust ? "RUST INSTANCES" : "JAVA INSTANCES"} ({editionInstances.length})
                  </span>
                  <span className="text-orange-400">INDEPENDEN</span>
                </div>
                <div className="max-h-60 overflow-y-auto divide-y divide-[#25252d]">
                  {editionInstances.map((item) => {
                    const selected = item.id === instance.id;
                    const itemMods = item.default_mods
                      .concat(item.extra_modrinth_mods)
                      .filter((m) => m.enabled).length;
                    return (
                      <button
                        key={item.id}
                        type="button"
                        onClick={() => {
                          onSelectInstance(item.id);
                          setPickerOpen(false);
                        }}
                        className={`w-full px-3.5 py-2.5 flex items-center gap-2.5 text-left transition-colors ${
                          selected
                            ? isRust
                              ? "bg-[#312116] text-white"
                              : "bg-[#21331f] text-white"
                            : "hover:bg-[#22222a] text-stone-200"
                        }`}
                      >
                        <InstanceIcon
                          instance={item}
                          className="w-7 h-7 pixelated shrink-0"
                        />
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-1.5">
                            {item.pinned && (
                              <Pin className="w-3 h-3 text-amber-400 fill-amber-400 shrink-0" />
                            )}
                            <span className="text-xs truncate">{item.name}</span>
                            {item.is_default && (
                              <span className="px-1 py-0.5 text-[9px] bg-orange-500/20 border border-orange-500/50 text-orange-300 shrink-0">
                                DEFAULT
                              </span>
                            )}
                          </div>
                          <div className="text-[10.5px] text-stone-400 truncate mt-0.5">
                            {isRust
                              ? `MC ${item.minecraft_version} • ${formatRustSourceShort(item)}`
                              : `MC ${item.minecraft_version} • ${item.loader_mode}${
                                  item.loader_mode === "Fabric" ? ` (${itemMods} mods)` : ""
                                }`}
                          </div>
                          {item.last_played_ms && (
                            <div className="text-[9.5px] text-stone-500 truncate">
                              Terakhir: {formatLastPlayed(item.last_played_ms)}
                            </div>
                          )}
                        </div>
                        {selected && <Check className="w-3.5 h-3.5 text-emerald-400 shrink-0" />}
                      </button>
                    );
                  })}
                </div>
                <button
                  type="button"
                  onClick={() => {
                    setPickerOpen(false);
                    onOpenInstances();
                  }}
                  className="w-full px-3 py-2.5 border-t border-[#2b2b34] bg-[#1c1c23] hover:bg-[#262630] text-xs text-emerald-300 flex items-center justify-center gap-1.5 transition-colors"
                >
                  <Plus className="w-3.5 h-3.5" />
                  <span>
                    {isRust
                      ? "Kelola / Buat Instance Rust"
                      : "Kelola / Buat Instance & Edit Mods"}
                  </span>
                </button>
              </div>
            )}

            <button
              type="button"
              onClick={() => setPickerOpen((v) => !v)}
              className="w-full flex items-center gap-3 bg-[#141418] hover:bg-[#1b1b21] border border-[#34343e] hover:border-[#4b4b58] px-3 py-2 text-left transition-colors"
            >
              <InstanceIcon
                instance={instance}
                className="w-8 h-8 pixelated shrink-0"
              />
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5">
                  <span
                    className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                      isRust ? "bg-orange-400" : "bg-emerald-400"
                    }`}
                  />
                  <span className="text-xs text-white truncate">{instance.name}</span>
                </div>
                <div className="text-[10.5px] text-stone-400 truncate mt-0.5">
                  {snapshot.busy
                    ? snapshot.phase
                    : isRust
                    ? `MC ${instance.minecraft_version} • ${formatRustSourceShort(instance)}`
                    : `MC ${instance.minecraft_version} • ${instance.loader_mode} • ${instance.ram_mb} MB`}
                </div>
              </div>
              <ChevronUp
                className={`w-4 h-4 text-stone-400 shrink-0 transition-transform ${
                  pickerOpen ? "rotate-180" : ""
                }`}
              />
            </button>
          </div>

          {/* Center: Iconic 3D Beveled Green PLAY button (with integrated install progress) */}
          <div className="flex flex-col items-center -mt-6">
            <div className="flex justify-center items-center gap-2">
              {snapshot.running_pid !== null ? (
                <>
                  <button
                    type="button"
                    disabled
                    className="mc-play-btn h-[56px] px-6 text-base tracking-wider text-white"
                  >
                    RUNNING ({snapshot.running_pid})
                  </button>
                  <button
                    type="button"
                    data-sfx="stop"
                    onClick={() =>
                      onStop(snapshot.running_pid!, snapshot.running_instance_id ?? instance.id)
                    }
                    className="mc-stop-btn h-[56px] px-5 text-base tracking-wider text-white"
                  >
                    STOP
                  </button>
                </>
              ) : snapshot.busy ? (
                <div className="relative w-[252px] h-[58px] bg-[#18181f] border-2 border-[#3b3b47] overflow-hidden flex flex-col items-center justify-center shadow-[0_6px_18px_rgba(0,0,0,0.65),inset_0_2px_0_rgba(255,255,255,0.08)]">
                  <div
                    className={`absolute inset-y-0 left-0 bg-gradient-to-r from-[#2e741e] via-[#46a832] to-[#5cd444] transition-all duration-150 ${
                      progressPct === null ? "w-full opacity-35 animate-pulse" : ""
                    }`}
                    style={progressPct !== null ? { width: `${progressPct}%` } : undefined}
                  />
                  {/* Pixel inner bottom bevel */}
                  <div className="absolute inset-x-0 bottom-0 h-[4px] bg-black/35 pointer-events-none" />
                  <span className="relative z-10 text-base tracking-[0.14em] text-white drop-shadow-[0_2px_0_rgba(0,0,0,0.85)]">
                    {progressPct !== null ? `INSTALLING ${progressPct}%` : "LOADING..."}
                  </span>
                </div>
              ) : (
                <button
                  type="button"
                  data-sfx="play"
                  disabled={Boolean(usernameError) || playBlockedOffline}
                  title={
                    playBlockedOffline
                      ? "Butuh internet untuk mengunduh file game instance ini pertama kali"
                      : undefined
                  }
                  onClick={() => onLaunch(instance.id)}
                  className="mc-play-btn w-[252px] h-[58px] text-xl tracking-[0.14em] text-white"
                >
                  {playBlockedOffline ? "OFFLINE" : !isOnline ? "PLAY OFFLINE" : "PLAY"}
                </button>
              )}
            </div>
            <div className="text-[10px] text-stone-400 mt-1 truncate max-w-[300px]">
              {snapshot.busy
                ? snapshot.total_bytes > 0
                  ? `${snapshot.phase} (${(snapshot.downloaded_bytes / (1024 * 1024)).toFixed(1)}/${(
                      snapshot.total_bytes /
                      (1024 * 1024)
                    ).toFixed(1)} MB)`
                  : snapshot.phase
                : snapshot.running_pid !== null
                ? `${snapshot.running_edition === "Rust" ? "Rust Client" : "Minecraft"} aktif • PID ${snapshot.running_pid}`
                : playBlockedOffline
                ? "Butuh internet untuk unduh file game pertama kali"
                : !isOnline
                ? "Mode Offline • Singleplayer & Skin Cache aktif"
                : `Copyright PumpkinProject 2017 - ${Math.max(2026, new Date().getFullYear())}`}
            </div>
          </div>

          {/* Right: Active Multi-Account Switcher Button (Opens Bedrock Dressing Room) */}
          <div className="flex justify-end items-center gap-2">
            <button
              type="button"
              onClick={onOpenAccounts}
              title="Buka halaman Accounts (Dressing Room)"
              className="px-3 py-2 bg-[#141418] hover:bg-[#1c1c23] border border-[#34343e] hover:border-[#4c4c5a] text-stone-100 inline-flex items-center gap-2.5 transition-colors max-w-[235px]"
            >
              <img
                src={activeSkinHead ?? "/assets/default_avatar.png"}
                alt={activeAccount.username}
                className="w-6 h-6 pixelated shrink-0"
              />
              <div className="min-w-0 text-left">
                <div className="text-xs text-white truncate">{activeAccount.username}</div>
                <div className="text-[10px] truncate mt-0.5">
                  {activeAccount.kind === "Microsoft" ? (
                    <span className="text-sky-300">
                      {snapshot.authenticated_account_ids.includes(activeAccount.id)
                        ? "Premium • Signed In"
                        : "Premium • Sign In"}
                    </span>
                  ) : (
                    <span className="text-orange-300">Cracked • Offline</span>
                  )}
                </div>
              </div>
            </button>
          </div>
        </div>
      </div>

      {voteModalOpen && (
        <VoteModal
          username={activeAccount.username}
          skinHead={activeSkinHead}
          isOnline={isOnline}
          hub={serverHub}
          loading={loadingServerHub}
          onRefresh={refreshServerHub}
          onOpenExternal={onOpenExternal}
          onClose={() => setVoteModalOpen(false)}
        />
      )}
    </div>
  );
}

const MAX_VISIBLE_ONLINE_PLAYERS = 6;

function OnlinePlayerHead({
  name,
  sizeClass = "w-7 h-7",
  showTooltip = true,
}: {
  name: string;
  sizeClass?: string;
  showTooltip?: boolean;
}) {
  const lookupName = name.startsWith(".") ? name.slice(1) : name;
  const skinHead = useSkinHead(lookupName);

  return (
    <div className="relative group/player shrink-0">
      <div
        className={`${sizeClass} bg-[#141418]/90 border border-white/25 group-hover/player:border-orange-400 shadow-[0_3px_10px_rgba(0,0,0,0.75)] p-[1px] transition-colors overflow-hidden`}
      >
        <img
          src={skinHead ?? "/assets/default_avatar.png"}
          alt={name}
          className="w-full h-full pixelated object-cover"
        />
      </div>
      {showTooltip && (
        <div className="pointer-events-none opacity-0 group-hover/player:opacity-100 transition-opacity absolute bottom-full left-1/2 -translate-x-1/2 mb-1.5 px-2 py-0.5 bg-[#121216]/95 border border-orange-500/70 text-[10.5px] text-white whitespace-nowrap shadow-[0_6px_16px_rgba(0,0,0,0.85)] z-30">
          {name}
        </div>
      )}
    </div>
  );
}

function OnlinePlayersStrip({
  playersOnline,
  playersMax,
  players,
}: {
  playersOnline: number;
  playersMax: number | null;
  players: OnlinePlayerInfo[];
}) {
  const [popoverOpen, setPopoverOpen] = useState(false);
  const [hoverOpen, setHoverOpen] = useState(false);
  const boxRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!popoverOpen) return;
    const onOutside = (e: MouseEvent) => {
      if (boxRef.current && !boxRef.current.contains(e.target as Node)) {
        setPopoverOpen(false);
      }
    };
    document.addEventListener("mousedown", onOutside);
    return () => document.removeEventListener("mousedown", onOutside);
  }, [popoverOpen]);

  const totalOnline = Math.max(playersOnline, players.length);
  if (totalOnline <= 0) {
    return null;
  }

  const visible = players.slice(0, MAX_VISIBLE_ONLINE_PLAYERS);
  const remaining = Math.max(0, totalOnline - visible.length);
  const hiddenFromSample = Math.max(0, totalOnline - players.length);
  const showPopover = popoverOpen || hoverOpen;

  return (
    <div className="pt-1.5 flex items-center gap-1.5">
      {visible.map((p) => (
        <OnlinePlayerHead key={p.name} name={p.name} />
      ))}

      {(remaining > 0 || visible.length === 0) && (
        <div
          ref={boxRef}
          className="relative shrink-0"
          onMouseEnter={() => setHoverOpen(true)}
          onMouseLeave={() => setHoverOpen(false)}
        >
          <button
            type="button"
            data-sfx="tab"
            onClick={() => setPopoverOpen((v) => !v)}
            className="h-7 min-w-[34px] px-2 bg-[#141418]/90 hover:bg-[#202028] border border-orange-500/70 hover:border-orange-400 text-[11px] text-orange-200 inline-flex items-center justify-center gap-1.5 shadow-[0_3px_10px_rgba(0,0,0,0.75)] transition-colors"
            title="Lihat daftar player yang sedang online"
          >
            {visible.length === 0 && (
              <span className="w-1.5 h-1.5 rounded-full bg-emerald-400 shrink-0" />
            )}
            <span>{visible.length === 0 ? `+${totalOnline} Online` : `+${remaining}`}</span>
          </button>

          {showPopover && (
            <div className="absolute bottom-full left-0 mb-2 w-60 bg-[#14141a]/98 border-2 border-[#3c3c48] shadow-[0_14px_36px_rgba(0,0,0,0.9)] z-40">
              <div className="px-3 py-2 border-b border-[#2a2a34] flex items-center justify-between text-[10px] tracking-wider">
                <span className="text-emerald-400 inline-flex items-center gap-1.5">
                  <span className="w-1.5 h-1.5 rounded-full bg-emerald-400" />
                  <span>PLAYER ONLINE</span>
                </span>
                <span className="text-stone-300">
                  {totalOnline}
                  {playersMax ? `/${playersMax}` : ""}
                </span>
              </div>

              {players.length > 0 ? (
                <div className="max-h-52 overflow-y-auto p-2 space-y-1">
                  {players.map((p) => (
                    <div
                      key={p.name}
                      className="flex items-center gap-2 px-1.5 py-1 bg-[#1b1b23]/80 border border-[#2a2a34]"
                    >
                      <OnlinePlayerHead
                        name={p.name}
                        sizeClass="w-5 h-5"
                        showTooltip={false}
                      />
                      <span className="text-[11px] text-stone-100 truncate">{p.name}</span>
                    </div>
                  ))}
                  {hiddenFromSample > 0 && (
                    <div className="px-1.5 pt-1 text-[10px] text-stone-400">
                      +{hiddenFromSample} player lainnya tidak ditampilkan oleh server
                    </div>
                  )}
                </div>
              ) : (
                <div className="p-3 text-[10.5px] text-stone-400 leading-relaxed">
                  Ada <span className="text-white">{totalOnline}</span> player online, namun
                  server menyembunyikan daftar nama player.
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
