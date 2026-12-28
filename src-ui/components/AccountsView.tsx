import {
  Check,
  ChevronLeft,
  ChevronRight,
  Copy,
  Crown,
  ExternalLink,
  Footprints,
  LogOut,
  Palette,
  Plus,
  RefreshCw,
  RotateCw,
  ShieldCheck,
  Shirt,
  SlidersHorizontal,
  Sparkles,
  Trash2,
  User,
  UserPlus,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api, getActiveAccount, validateOfflineUsername } from "../lib/api";
import { useSkinHead } from "../lib/sessionCache";
import { playSlide, playSuccess } from "../lib/sfx";
import type {
  AccountProfile,
  LauncherConfig,
  RuntimeSnapshot,
  SkinVariant,
} from "../types";
import { MinecraftSkin3D } from "./MinecraftSkin3D";

interface AccountsViewProps {
  config: LauncherConfig;
  snapshot: RuntimeSnapshot;
  onConfigReplaced: (cfg: LauncherConfig) => void;
  onLoginMicrosoft: (accountId?: string) => void;
  onLogoutMicrosoft: (accountId?: string) => void;
  onOpenExternal: (url: string) => void;
}

type CarouselItem =
  | { id: string; kind: "account"; account: AccountProfile }
  | { id: "__slot_add__"; kind: "add" };

const ACCENT_SWATCHES = [
  { hex: "#f97316", label: "Pumpkin" },
  { hex: "#46a832", label: "Emerald" },
  { hex: "#38bdf8", label: "Diamond" },
  { hex: "#a855f7", label: "Amethyst" },
  { hex: "#ef4444", label: "Redstone" },
];

function signedCarouselOffset(index: number, centerIndex: number, total: number): number {
  if (total <= 1) return 0;
  let diff = index - centerIndex;
  if (total >= 5) {
    const half = Math.floor(total / 2);
    if (diff > half) diff -= total;
    if (diff < -half) diff += total;
  }
  return diff;
}

export function AccountsView({
  config,
  snapshot,
  onConfigReplaced,
  onLoginMicrosoft,
  onLogoutMicrosoft,
  onOpenExternal,
}: AccountsViewProps) {
  const activeAccount = getActiveAccount(config);
  const [focusedId, setFocusedId] = useState<string>(activeAccount.id);
  const [facingBack, setFacingBack] = useState(false);
  const [walking, setWalking] = useState(false);
  const [skinRefreshNonce, setSkinRefreshNonce] = useState(0);
  const [styleOpen, setStyleOpen] = useState(false);
  const [copiedCode, setCopiedCode] = useState(false);
  const [addingModal, setAddingModal] = useState(false);
  const [addKind, setAddKind] = useState<"Offline" | "Microsoft">("Offline");
  const [newUsername, setNewUsername] = useState("");
  const [newSkinVariant, setNewSkinVariant] = useState<SkinVariant>("classic");
  const [newAccent, setNewAccent] = useState("#f97316");
  const [editNameDraft, setEditNameDraft] = useState("");
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const carouselItems: CarouselItem[] = useMemo(() => {
    const items: CarouselItem[] = config.accounts.map((account) => ({
      id: account.id,
      kind: "account",
      account,
    }));
    items.push({ id: "__slot_add__", kind: "add" });
    return items;
  }, [config.accounts]);

  const focusedAccount =
    config.accounts.find((a) => a.id === focusedId) ?? activeAccount;

  useEffect(() => {
    if (!config.accounts.some((a) => a.id === focusedId)) {
      setFocusedId(activeAccount.id);
    }
  }, [config.accounts, activeAccount.id, focusedId]);

  useEffect(() => {
    setEditNameDraft(focusedAccount.username);
  }, [focusedAccount.id, focusedAccount.username]);

  const focusedAccountIdx = useMemo(() => {
    const idx = config.accounts.findIndex((a) => a.id === focusedAccount.id);
    return idx >= 0 ? idx : 0;
  }, [config.accounts, focusedAccount.id]);

  const stepCarousel = (delta: -1 | 1) => {
    if (config.accounts.length <= 1) return;
    const nextIdx = (focusedAccountIdx + delta + config.accounts.length) % config.accounts.length;
    playSlide();
    setFocusedId(config.accounts[nextIdx].id);
    setFacingBack(false);
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && addingModal) {
        setAddingModal(false);
        return;
      }
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || addingModal) return;
      if (e.key === "ArrowLeft") {
        stepCarousel(-1);
      } else if (e.key === "ArrowRight") {
        stepCarousel(1);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [focusedAccountIdx, config.accounts, addingModal]);

  const isFocusedActive = focusedAccount.id === config.selected_account_id;
  const isFocusedMsSignedIn =
    focusedAccount.kind === "Microsoft" &&
    snapshot.authenticated_account_ids.includes(focusedAccount.id);

  const copyCode = (code: string) => {
    navigator.clipboard.writeText(code);
    setCopiedCode(true);
    setTimeout(() => setCopiedCode(false), 1800);
  };

  const handleSelectAccount = async (id: string) => {
    setErrorMsg(null);
    try {
      const updated = await api.selectAccount(id);
      onConfigReplaced(updated);
      setFocusedId(id);
    } catch (err) {
      setErrorMsg(String(err));
    }
  };

  const handleCreateOffline = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    const err = validateOfflineUsername(newUsername);
    if (err) {
      setErrorMsg(err);
      return;
    }
    try {
      const updated = await api.addOfflineAccount({
        username: newUsername,
        skinVariant: newSkinVariant,
        accentColor: newAccent,
        cape: "auto",
      });
      onConfigReplaced(updated);
      setFocusedId(updated.selected_account_id);
      setNewUsername("");
      setAddingModal(false);
    } catch (e2) {
      setErrorMsg(String(e2));
    }
  };

  const handleUpdateStyle = async (patch: {
    username?: string;
    skinVariant?: SkinVariant;
    accentColor?: string;
  }) => {
    setErrorMsg(null);
    try {
      const updated = await api.updateAccount({
        accountId: focusedAccount.id,
        ...patch,
      });
      onConfigReplaced(updated);
    } catch (err) {
      setErrorMsg(String(err));
    }
  };

  const handleSaveOfflineUsername = async () => {
    const err = validateOfflineUsername(editNameDraft);
    if (err) {
      setErrorMsg(err);
      return;
    }
    await handleUpdateStyle({ username: editNameDraft });
  };

  const handleDeleteAccount = async (id: string) => {
    setErrorMsg(null);
    try {
      const updated = await api.deleteAccount(id);
      onConfigReplaced(updated);
      setFocusedId(updated.selected_account_id);
    } catch (err) {
      setErrorMsg(String(err));
    }
  };

  const editNameErr =
    focusedAccount.kind === "Offline" ? validateOfflineUsername(editNameDraft) : null;

  return (
    <div className="flex-1 flex min-h-0 overflow-hidden bg-[#121216]">
      {/* MAIN MINECRAFT PIXEL BEDROCK CAROUSEL STAGE */}
      <section className="relative flex-1 min-w-0 flex flex-col justify-between overflow-hidden">
        <div className="pixel-checker-strip w-full shrink-0" aria-hidden="true" />

        {/* Atmospheric Spotlight Background */}
        <div
          className="absolute inset-0 pointer-events-none transition-all duration-500"
          style={{
            background: `radial-gradient(circle at 50% 48%, ${focusedAccount.accent_color}26 0%, rgba(18,18,24,0.92) 56%, rgba(10,10,14,1) 100%)`,
          }}
        />
        <div
          className="absolute inset-0 pointer-events-none opacity-[0.07]"
          style={{
            backgroundImage:
              "linear-gradient(to right, #ffffff 1px, transparent 1px), linear-gradient(to bottom, #ffffff 1px, transparent 1px)",
            backgroundSize: "24px 24px",
          }}
        />

        {/* Top Bar */}
        <div className="relative z-20 px-6 pt-3.5 pb-1 flex flex-wrap items-center justify-between gap-3">
          <div>
            <div className="text-[10.5px] tracking-widest text-orange-400">
              DRESSING ROOM • SLOT {focusedAccountIdx + 1} / {config.accounts.length}
            </div>
            <div className="text-xs text-stone-300 mt-0.5">
              Geser dengan panah/klik kartu • Drag karakter 3D untuk putar 360°
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2 text-xs">
            <button
              type="button"
              onClick={() => {
                setErrorMsg(null);
                setAddingModal(true);
              }}
              className="pixel-btn bg-[#3a8626] hover:bg-[#469d2f] px-4 py-2 text-white inline-flex items-center gap-1.5"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>Tambah Akun</span>
            </button>

            <button
              type="button"
              onClick={() => setStyleOpen((v) => !v)}
              className={`pixel-btn px-3.5 py-2 inline-flex items-center gap-1.5 ${
                styleOpen
                  ? "bg-orange-600 text-white"
                  : "bg-[#2a2a33] hover:bg-[#363642] text-stone-100"
              }`}
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
              <span>Edit Style</span>
            </button>
          </div>
        </div>

        {/* Inline Error / Device Code Alerts (Only when needed) */}
        {(errorMsg || snapshot.device_code) && (
          <div className="relative z-30 px-6 pt-2 space-y-2 max-w-2xl mx-auto w-full">
            {errorMsg && (
              <div className="bg-red-950/90 border-2 border-red-700 px-4 py-2 text-xs text-red-200 flex items-center justify-between gap-2">
                <span>⚠ {errorMsg}</span>
                <button type="button" onClick={() => setErrorMsg(null)}>
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
            )}

            {snapshot.device_code && (
              <div className="bg-stone-950/95 border-2 border-sky-500 p-3.5 space-y-2 text-xs">
                <div className="text-sky-300">
                  LOGIN MICROSOFT (PREMIUM) — Masukkan kode ini di browser Microsoft:
                </div>
                <div className="flex flex-wrap items-center gap-2.5">
                  <span className="text-lg text-white tracking-widest px-3 py-1 bg-[#1b1b22] border-2 border-sky-400">
                    {snapshot.device_code.user_code}
                  </span>
                  <button
                    type="button"
                    onClick={() => copyCode(snapshot.device_code!.user_code)}
                    className="pixel-btn px-3 py-1.5 bg-[#2a2a33] hover:bg-[#383844] text-white inline-flex items-center gap-1.5"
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
                    className="pixel-btn px-3 py-1.5 bg-sky-500 hover:bg-sky-400 text-black inline-flex items-center gap-1.5"
                  >
                    <ExternalLink className="w-3.5 h-3.5" />
                    <span>Buka Browser</span>
                  </button>
                </div>
              </div>
            )}
          </div>
        )}

        {/* SMOOTH SLIDING PIXEL 5-SLOT CARD DECK (Larger Uncropped Cards, No Pedestal Plate!) */}
        <div className="relative z-10 flex-1 flex items-center justify-center px-4 sm:px-6 overflow-hidden">
          <div className="relative w-full max-w-[1060px] h-[452px] flex items-center justify-between">
            {/* Pixel Left Arrow [←] */}
            <button
              type="button"
              data-sfx="none"
              disabled={config.accounts.length <= 1}
              onClick={() => stepCarousel(-1)}
              title="Akun sebelumnya (←)"
              className="relative z-40 w-12 h-12 shrink-0 pixel-btn bg-[#272731] hover:bg-[#353543] text-white flex items-center justify-center disabled:opacity-25 disabled:cursor-not-allowed"
            >
              <ChevronLeft className="w-6 h-6" />
            </button>

            {/* 3D Perspective Sliding Deck */}
            <div
              className="relative flex-1 h-full overflow-visible"
              style={{ perspective: "1250px" }}
            >
              {carouselItems.map((item, idx) => {
                const rel = signedCarouselOffset(idx, focusedAccountIdx, carouselItems.length);
                const absRel = Math.abs(rel);
                const isCenter = rel === 0;
                const isVisible = absRel <= 2;

                const xOffset =
                  rel === 0
                    ? 0
                    : rel === -1
                    ? -252
                    : rel === 1
                    ? 252
                    : rel === -2
                    ? -430
                    : rel === 2
                    ? 430
                    : rel < 0
                    ? -540
                    : 540;
                const yOffset = rel === 0 ? 4 : absRel === 1 ? -14 : -30;
                const scale = rel === 0 ? 1 : absRel === 1 ? 0.78 : absRel === 2 ? 0.6 : 0.45;
                const rotY =
                  rel === 0 ? 0 : rel < 0 ? (absRel === 1 ? 14 : 22) : absRel === 1 ? -14 : -22;
                const opacity = rel === 0 ? 1 : absRel === 1 ? 0.88 : absRel === 2 ? 0.56 : 0;
                const zIndex = rel === 0 ? 30 : absRel === 1 ? 20 : absRel === 2 ? 10 : 0;

                const cardTransformStyle: React.CSSProperties = {
                  position: "absolute",
                  left: "50%",
                  top: "50%",
                  width: 286,
                  height: 416,
                  transform: `translate3d(calc(-50% + ${xOffset}px), calc(-50% + ${yOffset}px), 0) scale(${scale}) rotateY(${rotY}deg)`,
                  opacity,
                  zIndex,
                  pointerEvents: isVisible ? "auto" : "none",
                  transition:
                    "transform 440ms cubic-bezier(0.22, 1, 0.36, 1), opacity 340ms ease, border-color 280ms ease, box-shadow 360ms ease",
                  willChange: "transform, opacity",
                };

                if (item.kind === "add") {
                  return (
                    <button
                      key={item.id}
                      type="button"
                      style={cardTransformStyle}
                      onClick={() => {
                        setErrorMsg(null);
                        setAddingModal(true);
                      }}
                      className="border-2 border-dashed border-stone-600 hover:border-[#52b83c] bg-stone-950/90 hover:bg-[#192418]/95 flex flex-col items-center justify-center gap-3 p-5 group shadow-2xl"
                    >
                      <div className="w-16 h-16 pixel-btn bg-[#272730] group-hover:bg-[#3a8626] flex items-center justify-center">
                        <Plus className="w-8 h-8 text-stone-200 group-hover:text-white" />
                      </div>
                      <div className="text-sm text-stone-200 group-hover:text-white">
                        Tambah Akun Baru
                      </div>
                      <div className="text-[11px] text-stone-500">Cracked / Premium</div>
                    </button>
                  );
                }

                const acc = item.account;
                const isSelectedGlobal = acc.id === config.selected_account_id;
                const isAuthedMs =
                  acc.kind === "Microsoft" && snapshot.authenticated_account_ids.includes(acc.id);

                return (
                  <div
                    key={item.id}
                    style={{
                      ...cardTransformStyle,
                      boxShadow: isCenter
                        ? `inset 0 3px 0 rgba(255,255,255,0.16), inset 0 -4px 0 rgba(0,0,0,0.6), 0 0 38px ${acc.accent_color}38, 0 22px 48px rgba(0,0,0,0.88)`
                        : "inset 0 2px 0 rgba(255,255,255,0.1), inset 0 -3px 0 rgba(0,0,0,0.55), 0 14px 32px rgba(0,0,0,0.75)",
                      borderColor: isCenter ? acc.accent_color : "#3f3f4a",
                    }}
                    onClick={() => {
                      if (!isCenter) {
                        playSlide();
                        setFocusedId(acc.id);
                        setFacingBack(false);
                      }
                    }}
                    onDoubleClick={() => {
                      playSuccess();
                      handleSelectAccount(acc.id);
                    }}
                    className={`flex flex-col items-center justify-between p-3.5 border-2 overflow-hidden select-none ${
                      isCenter
                        ? "bg-gradient-to-b from-[#23232c] via-[#18181f] to-[#111116]"
                        : "bg-[#1a1a22] hover:border-stone-300 cursor-pointer"
                    }`}
                  >
                    {/* Minecraft Pixel Corner Studs on Active Center Card */}
                    {isCenter && (
                      <>
                        <span
                          className="absolute top-1.5 left-1.5 w-2 h-2 border border-black z-20"
                          style={{ backgroundColor: acc.accent_color }}
                        />
                        <span
                          className="absolute top-1.5 right-1.5 w-2 h-2 border border-black z-20"
                          style={{ backgroundColor: acc.accent_color }}
                        />
                        <span
                          className="absolute bottom-1.5 left-1.5 w-2 h-2 border border-black z-20"
                          style={{ backgroundColor: acc.accent_color }}
                        />
                        <span
                          className="absolute bottom-1.5 right-1.5 w-2 h-2 border border-black z-20"
                          style={{ backgroundColor: acc.accent_color }}
                        />
                      </>
                    )}

                    {/* Subtle Inner Spotlight */}
                    <div
                      className="absolute inset-0 pointer-events-none"
                      style={{
                        background: `radial-gradient(circle at 50% 42%, ${acc.accent_color}${
                          isCenter ? "26" : "12"
                        } 0%, transparent 72%)`,
                      }}
                    />

                    {/* Top Pixel Badges */}
                    <div className="relative z-10 w-full flex items-center justify-between gap-1 px-1">
                      {acc.kind === "Microsoft" ? (
                        <span className="px-2 py-0.5 text-[10px] bg-sky-600/25 border-2 border-sky-400/60 text-sky-200 inline-flex items-center gap-1">
                          <Crown className="w-3 h-3" />
                          <span>PREMIUM</span>
                        </span>
                      ) : (
                        <span className="px-2 py-0.5 text-[10px] bg-orange-600/25 border-2 border-orange-500/60 text-orange-300 inline-flex items-center gap-1">
                          <User className="w-3 h-3" />
                          <span>CRACKED</span>
                        </span>
                      )}

                      {isSelectedGlobal && (
                        <span className="px-2 py-0.5 text-[10px] bg-[#3a8626] border-2 border-[#6ace4a]/80 text-white">
                          AKTIF
                        </span>
                      )}
                    </div>

                    {/* Full Uncropped 3D Minecraft Model (No Plate/Pedestal!) */}
                    <div className="relative z-10 flex-1 w-full flex items-center justify-center">
                      {isCenter ? (
                        <MinecraftSkin3D
                          account={acc}
                          facingBack={facingBack}
                          walking={walking}
                          paused={snapshot.running_pid !== null}
                          refreshNonce={skinRefreshNonce}
                          width={258}
                          height={320}
                        />
                      ) : (
                        <SideSkinPreview account={acc} isOnline={snapshot.is_online} />
                      )}
                    </div>

                    {/* Pixel Bottom Nameplate */}
                    <div className="relative z-10 w-full text-center pt-2 pb-0.5 border-t-2 border-stone-800 bg-black/35">
                      <div className="text-sm text-white truncate px-2">{acc.username}</div>
                      <div className="text-[10.5px] text-stone-400 mt-0.5 truncate px-2">
                        {acc.kind === "Microsoft"
                          ? isAuthedMs
                            ? "Sesi Microsoft Aktif"
                            : "Perlu Sign In Microsoft"
                          : "Offline • Siap Main"}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>

            {/* Pixel Right Arrow [→] */}
            <button
              type="button"
              data-sfx="none"
              disabled={config.accounts.length <= 1}
              onClick={() => stepCarousel(1)}
              title="Akun berikutnya (→)"
              className="relative z-40 w-12 h-12 shrink-0 pixel-btn bg-[#272731] hover:bg-[#353543] text-white flex items-center justify-center disabled:opacity-25 disabled:cursor-not-allowed"
            >
              <ChevronRight className="w-6 h-6" />
            </button>
          </div>
        </div>

        {/* Bottom Pixel Action Bar + Slot Indicator Dots */}
        <div className="relative z-20 px-6 py-3.5 bg-stone-950/95 border-t-2 border-stone-800 flex flex-col items-center gap-2.5">
          <div className="flex flex-wrap items-center justify-center gap-2.5">
            <button
              type="button"
              onClick={() => setFacingBack((v) => !v)}
              className="pixel-btn px-3.5 py-2 text-xs bg-[#282832] hover:bg-[#343442] text-stone-100 inline-flex items-center gap-1.5"
            >
              <RotateCw className="w-3.5 h-3.5 text-orange-400" />
              <span>{facingBack ? "Depan" : "Putar Cape"}</span>
            </button>

            <button
              type="button"
              onClick={() => setWalking((v) => !v)}
              className={`pixel-btn px-3.5 py-2 text-xs inline-flex items-center gap-1.5 ${
                walking
                  ? "bg-orange-600 text-white"
                  : "bg-[#282832] hover:bg-[#343442] text-stone-100"
              }`}
            >
              <Footprints className="w-3.5 h-3.5" />
              <span>{walking ? "Pose Idle" : "Pose Jalan"}</span>
            </button>

            <button
              type="button"
              disabled={!snapshot.is_online}
              onClick={() => setSkinRefreshNonce((n) => n + 1)}
              title={
                snapshot.is_online
                  ? "Perbarui cache skin & cape dari Mojang (tersimpan permanen untuk Mode Offline)"
                  : "Mode Offline: menampilkan skin dari cache lokal (cache/skins/)"
              }
              className="pixel-btn px-3.5 py-2 text-xs bg-[#282832] hover:bg-[#343442] text-stone-100 inline-flex items-center gap-1.5 disabled:opacity-40 disabled:cursor-not-allowed"
            >
              <RefreshCw className="w-3.5 h-3.5 text-sky-400" />
              <span>Refresh Skin</span>
            </button>

            <button
              type="button"
              data-sfx="success"
              disabled={isFocusedActive}
              onClick={() => handleSelectAccount(focusedAccount.id)}
              className={`pixel-btn px-6 py-2 text-xs tracking-wider inline-flex items-center gap-1.5 ${
                isFocusedActive
                  ? "bg-[#233a20] text-emerald-300 cursor-default"
                  : "bg-[#3a8626] hover:bg-[#469d2f] text-white"
              }`}
            >
              <Check className="w-4 h-4" />
              <span>{isFocusedActive ? "AKUN SEDANG AKTIF" : "PAKAI AKUN INI"}</span>
            </button>

            {focusedAccount.kind === "Microsoft" &&
              (isFocusedMsSignedIn ? (
                <button
                  type="button"
                  onClick={() => onLogoutMicrosoft(focusedAccount.id)}
                  className="pixel-btn px-3.5 py-2 text-xs bg-red-900 hover:bg-red-800 text-red-100 inline-flex items-center gap-1.5"
                >
                  <LogOut className="w-3.5 h-3.5" />
                  <span>Logout Sesi</span>
                </button>
              ) : (
                <button
                  type="button"
                  disabled={snapshot.busy || !snapshot.is_online}
                  title={
                    snapshot.is_online
                      ? undefined
                      : "Butuh koneksi internet untuk Sign In Microsoft"
                  }
                  onClick={() => onLoginMicrosoft(focusedAccount.id)}
                  className="pixel-btn px-4 py-2 text-xs bg-sky-600 hover:bg-sky-500 text-white inline-flex items-center gap-1.5 disabled:opacity-40"
                >
                  <ShieldCheck className="w-3.5 h-3.5" />
                  <span>{snapshot.is_online ? "Sign In Microsoft" : "Offline"}</span>
                </button>
              ))}
          </div>

          {config.accounts.length > 1 && (
            <div className="flex items-center gap-1.5">
              {config.accounts.map((acc) => {
                const isFoc = acc.id === focusedAccount.id;
                const isAct = acc.id === config.selected_account_id;
                return (
                  <button
                    key={acc.id}
                    type="button"
                    onClick={() => {
                      setFocusedId(acc.id);
                      setFacingBack(false);
                    }}
                    title={`${acc.username} (${acc.kind === "Microsoft" ? "Premium" : "Cracked"})`}
                    className={`h-2.5 transition-all duration-300 border border-black ${
                      isFoc
                        ? isAct
                          ? "w-7 bg-[#46a832]"
                          : "w-7 bg-orange-400"
                        : isAct
                        ? "w-3 bg-emerald-500/75"
                        : "w-2.5 bg-stone-600 hover:bg-stone-400"
                    }`}
                  />
                );
              })}
            </div>
          )}
        </div>
      </section>

      {/* COLLAPSIBLE RIGHT DRAWER: Bedrock Pixel Style & Profile Editor */}
      {styleOpen && (
        <aside className="w-[274px] shrink-0 bg-[#17171c] border-l-2 border-stone-800 overflow-y-auto p-4 space-y-5 text-xs">
          <div className="flex items-center justify-between text-orange-400 tracking-wider border-b-2 border-stone-800 pb-2.5">
            <span className="inline-flex items-center gap-2">
              <Sparkles className="w-4 h-4" />
              <span>STYLE &amp; PROFILE</span>
            </span>
            <button
              type="button"
              onClick={() => setStyleOpen(false)}
              className="text-stone-400 hover:text-white"
            >
              <X className="w-4 h-4" />
            </button>
          </div>

          <div className="space-y-2">
            <div className="text-[10.5px] text-stone-400 tracking-wider">IDENTITAS AKUN</div>
            {focusedAccount.kind === "Offline" ? (
              <div className="space-y-1.5">
                <div className="flex gap-1.5">
                  <input
                    type="text"
                    maxLength={16}
                    value={editNameDraft}
                    onChange={(e) => setEditNameDraft(e.target.value)}
                    className="flex-1 min-w-0 bg-stone-950 border-2 border-stone-700 px-2.5 py-1.5 text-white outline-none focus:border-[#46a832]"
                  />
                  <button
                    type="button"
                    disabled={
                      Boolean(editNameErr) || editNameDraft.trim() === focusedAccount.username
                    }
                    onClick={handleSaveOfflineUsername}
                    className="pixel-btn px-2.5 py-1.5 bg-[#3a8626] hover:bg-[#469d2f] text-white disabled:opacity-35"
                  >
                    Simpan
                  </button>
                </div>
                {editNameErr && <div className="text-[10.5px] text-red-400">{editNameErr}</div>}
              </div>
            ) : (
              <div className="bg-stone-950 border-2 border-stone-800 p-2.5 space-y-1">
                <div className="text-sky-300 inline-flex items-center gap-1.5">
                  <Crown className="w-3.5 h-3.5" />
                  <span>Microsoft Premium</span>
                </div>
                <div className="text-[10.5px] text-stone-400 font-mono break-all">
                  UUID: {focusedAccount.uuid || "(Belum login)"}
                </div>
              </div>
            )}
          </div>

          <div className="space-y-2">
            <div className="text-[10.5px] text-stone-400 tracking-wider inline-flex items-center gap-1.5">
              <Shirt className="w-3.5 h-3.5" />
              <span>MODEL FALLBACK</span>
            </div>
            <div className="grid grid-cols-2 gap-2">
              {(
                [
                  ["classic", "Classic", "Lengan 4px"],
                  ["slim", "Slim", "Lengan 3px"],
                ] as const
              ).map(([val, title, sub]) => {
                const active = focusedAccount.skin_variant === val;
                return (
                  <button
                    key={val}
                    type="button"
                    onClick={() => handleUpdateStyle({ skinVariant: val })}
                    className={`p-2.5 border-2 text-left transition-colors ${
                      active
                        ? "bg-[#223420] border-[#52b83c] text-white"
                        : "bg-stone-950 border-stone-800 text-stone-300 hover:bg-[#1e1e26]"
                    }`}
                  >
                    <div className="text-xs">{title}</div>
                    <div className="text-[10px] text-stone-400 mt-0.5">{sub}</div>
                  </button>
                );
              })}
            </div>
          </div>

          <div className="space-y-2">
            <div className="text-[10.5px] text-stone-400 tracking-wider inline-flex items-center gap-1.5">
              <Palette className="w-3.5 h-3.5" />
              <span>WARNA AURA KARTU</span>
            </div>
            <div className="flex flex-wrap gap-2">
              {ACCENT_SWATCHES.map((sw) => {
                const active = focusedAccount.accent_color.toLowerCase() === sw.hex;
                return (
                  <button
                    key={sw.hex}
                    type="button"
                    onClick={() => handleUpdateStyle({ accentColor: sw.hex })}
                    title={sw.label}
                    className={`w-8 h-8 border-2 transition-transform ${
                      active ? "border-white scale-110" : "border-black hover:scale-105"
                    }`}
                    style={{ backgroundColor: sw.hex }}
                  />
                );
              })}
            </div>
          </div>

          <div className="pt-4 border-t-2 border-stone-800">
            <button
              type="button"
              disabled={config.accounts.length <= 1}
              onClick={() => handleDeleteAccount(focusedAccount.id)}
              title={
                config.accounts.length <= 1
                  ? "Minimal harus ada 1 akun"
                  : "Hapus slot akun ini"
              }
              className="w-full pixel-btn py-2 px-3 bg-red-900 hover:bg-red-800 text-red-100 inline-flex items-center justify-center gap-1.5 disabled:opacity-35 disabled:cursor-not-allowed"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>Hapus Akun Ini</span>
            </button>
          </div>
        </aside>
      )}

      {/* CENTERED PIXEL MODAL: TAMBAH AKUN BARU */}
      {addingModal && (
        <div
          className="fixed inset-0 z-50 bg-black/78 backdrop-blur-sm flex items-center justify-center p-4"
          onClick={() => setAddingModal(false)}
        >
          <div
            className="relative w-full max-w-lg bg-[#191920] border-2 border-stone-600 shadow-[0_24px_60px_rgba(0,0,0,0.9)] overflow-hidden text-xs"
            onClick={(e) => e.stopPropagation()}
          >
            {/* Pixel Modal Header */}
            <div className="bg-[#23232c] border-b-2 border-stone-800 px-5 py-3.5 flex items-center justify-between">
              <div className="flex items-center gap-2 text-orange-400 tracking-wider">
                <UserPlus className="w-4 h-4" />
                <span>TAMBAH AKUN KE DRESSING ROOM</span>
              </div>
              <button
                type="button"
                onClick={() => setAddingModal(false)}
                className="p-1 text-stone-400 hover:text-white"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="p-5 space-y-4">
              {errorMsg && (
                <div className="bg-red-950/80 border-2 border-red-700 px-3 py-2 text-red-200">
                  ⚠ {errorMsg}
                </div>
              )}

              {/* Cracked vs Premium Account Type Selector */}
              <div className="grid grid-cols-2 gap-2.5">
                <button
                  type="button"
                  onClick={() => setAddKind("Offline")}
                  className={`p-3 border-2 text-left transition-colors ${
                    addKind === "Offline"
                      ? "bg-orange-600/20 border-orange-500 text-white"
                      : "bg-stone-950 border-stone-800 text-stone-300 hover:bg-[#202029]"
                  }`}
                >
                  <div className="flex items-center gap-1.5 text-orange-300">
                    <User className="w-4 h-4" />
                    <span>Cracked (Offline)</span>
                  </div>
                  <div className="text-[10.5px] text-stone-400 mt-1">
                    Username bebas untuk SkyCore-Auth
                  </div>
                </button>

                <button
                  type="button"
                  onClick={() => setAddKind("Microsoft")}
                  className={`p-3 border-2 text-left transition-colors ${
                    addKind === "Microsoft"
                      ? "bg-sky-600/20 border-sky-400 text-white"
                      : "bg-stone-950 border-stone-800 text-stone-300 hover:bg-[#202029]"
                  }`}
                >
                  <div className="flex items-center gap-1.5 text-sky-300">
                    <Crown className="w-4 h-4" />
                    <span>Premium (Microsoft)</span>
                  </div>
                  <div className="text-[10.5px] text-stone-400 mt-1">
                    Login resmi Microsoft + skin &amp; cape asli
                  </div>
                </button>
              </div>

              {addKind === "Offline" ? (
                <form onSubmit={handleCreateOffline} className="space-y-3.5">
                  <div className="space-y-1.5">
                    <label className="text-stone-300 block">Username Minecraft:</label>
                    <input
                      type="text"
                      maxLength={16}
                      required
                      autoFocus
                      value={newUsername}
                      onChange={(e) => setNewUsername(e.target.value)}
                      placeholder="Contoh: LowScarlet (3-16 karakter)"
                      className="w-full bg-stone-950 border-2 border-stone-700 px-3 py-2 text-white outline-none focus:border-[#46a832]"
                    />
                  </div>

                  <div className="space-y-1.5">
                    <label className="text-stone-300 block">Model Fallback:</label>
                    <select
                      value={newSkinVariant}
                      onChange={(e) => setNewSkinVariant(e.target.value as SkinVariant)}
                      className="w-full bg-stone-950 border-2 border-stone-700 px-2.5 py-2 text-white outline-none"
                    >
                      <option value="classic">Classic (Steve)</option>
                      <option value="slim">Slim (Alex)</option>
                    </select>
                  </div>

                  <div className="space-y-1.5">
                    <label className="text-stone-300 block">Warna Aura Kartu:</label>
                    <div className="flex items-center gap-2">
                      {ACCENT_SWATCHES.map((sw) => (
                        <button
                          key={sw.hex}
                          type="button"
                          onClick={() => setNewAccent(sw.hex)}
                          className={`w-7 h-7 border-2 ${
                            newAccent === sw.hex ? "border-white scale-110" : "border-black"
                          }`}
                          style={{ backgroundColor: sw.hex }}
                          title={sw.label}
                        />
                      ))}
                    </div>
                  </div>

                  <div className="flex items-center justify-end gap-2 pt-3 border-t-2 border-stone-800">
                    <button
                      type="button"
                      onClick={() => setAddingModal(false)}
                      className="pixel-btn px-4 py-2 bg-[#2b2b34] hover:bg-[#383844] text-stone-200"
                    >
                      Batal
                    </button>
                    <button
                      type="submit"
                      className="pixel-btn px-5 py-2 bg-[#3a8626] hover:bg-[#469d2f] text-white"
                    >
                      Simpan &amp; Pakai
                    </button>
                  </div>
                </form>
              ) : (
                <div className="space-y-4">
                  <div className="bg-stone-950 border-2 border-stone-800 p-3.5 text-stone-300 leading-relaxed">
                    {!snapshot.is_online ? (
                      <span className="text-red-300">
                        Perangkat sedang dalam <b>Mode Offline</b>. Login Microsoft membutuhkan
                        koneksi internet — gunakan tab <b>Cracked (Offline)</b>.
                      </span>
                    ) : (
                      <span>
                        Klik tombol di bawah untuk login langsung lewat browser Microsoft tanpa
                        perlu memasukkan kode. Akun akan otomatis disimpan sebagai slot Premium
                        baru lengkap dengan skin &amp; cape asli dari Mojang.
                      </span>
                    )}
                  </div>

                  <div className="flex items-center justify-end gap-2 pt-2 border-t-2 border-stone-800">
                    <button
                      type="button"
                      onClick={() => setAddingModal(false)}
                      className="pixel-btn px-4 py-2 bg-[#2b2b34] hover:bg-[#383844] text-stone-200"
                    >
                      Batal
                    </button>
                    <button
                      type="button"
                      disabled={snapshot.busy || !snapshot.is_online}
                      onClick={() => {
                        onLoginMicrosoft(undefined);
                        setAddingModal(false);
                      }}
                      className="pixel-btn px-5 py-2 bg-sky-600 hover:bg-sky-500 text-white disabled:opacity-40"
                    >
                      {snapshot.is_online ? "Login Microsoft Baru" : "Offline (Butuh Internet)"}
                    </button>
                  </div>
                </div>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

/**
 * Lightweight preview for side carousel cards: uses online 3D body render when connected,
 * and seamlessly falls back to the locally cached Mojang skin head when offline.
 */
function SideSkinPreview({ account, isOnline }: { account: AccountProfile; isOnline: boolean }) {
  const [fallback, setFallback] = useState(false);
  const cachedHead = useSkinHead(account.username);

  useEffect(() => {
    setFallback(false);
  }, [account.username, isOnline]);

  const url = `https://mc-heads.net/body/${encodeURIComponent(account.username || "Steve")}/240`;

  if (!isOnline || fallback) {
    return (
      <div className="h-[300px] flex flex-col items-center justify-center gap-3">
        <img
          src={cachedHead ?? "/assets/default_avatar.png"}
          alt={account.username}
          className="w-28 h-28 pixelated border-2 border-black/60 drop-shadow-[0_10px_18px_rgba(0,0,0,0.8)]"
        />
      </div>
    );
  }

  return (
    <div className="h-[300px] flex items-center justify-center">
      <img
        src={url}
        alt={account.username}
        onError={() => setFallback(true)}
        className="h-[268px] w-auto object-contain pixelated drop-shadow-[0_14px_22px_rgba(0,0,0,0.85)] pointer-events-none"
      />
    </div>
  );
}
