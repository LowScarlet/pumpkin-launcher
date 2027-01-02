import { Crown, ExternalLink, Loader2, ShieldCheck, User, UserPlus, WifiOff } from "lucide-react";
import { useEffect, useState } from "react";
import { api, validateOfflineUsername } from "../lib/api";
import { useSkinHead } from "../lib/sessionCache";
import { playSuccess } from "../lib/sfx";
import type { LauncherConfig, RuntimeSnapshot } from "../types";

interface AccountOnboardingViewProps {
  snapshot: RuntimeSnapshot;
  onConfigReplaced: (cfg: LauncherConfig) => void;
  onLoginMicrosoft: () => void;
  onOpenExternal?: (url: string) => void;
}

export function AccountOnboardingView({
  snapshot,
  onConfigReplaced,
  onLoginMicrosoft,
}: AccountOnboardingViewProps) {
  const [kind, setKind] = useState<"Offline" | "Microsoft">("Offline");
  const [username, setUsername] = useState("");
  const [debouncedName, setDebouncedName] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const trimmed = username.trim();
  const validationErr = trimmed.length > 0 ? validateOfflineUsername(trimmed) : null;
  const copyrightYear = Math.max(2026, new Date().getFullYear());

  useEffect(() => {
    if (trimmed.length < 3 || validateOfflineUsername(trimmed)) {
      setDebouncedName("");
      return;
    }
    const t = window.setTimeout(() => setDebouncedName(trimmed), 450);
    return () => window.clearTimeout(t);
  }, [trimmed]);

  const previewSkinHead = useSkinHead(debouncedName);

  const handleSubmitOffline = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    const err = validateOfflineUsername(trimmed);
    if (err) {
      setErrorMsg(err);
      return;
    }
    setSubmitting(true);
    try {
      const updated = await api.addOfflineAccount({
        username: trimmed,
        skinVariant: "classic",
        accentColor: "#f97316",
        cape: "auto",
      });
      playSuccess();
      onConfigReplaced(updated);
    } catch (e2) {
      setErrorMsg(String(e2));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="relative h-screen w-screen overflow-hidden bg-[#121216] text-stone-100 flex flex-col">
      {/* Full-bleed atmospheric pixel night sky backdrop */}
      <img
        src="/assets/discord_sky.png"
        alt=""
        className="absolute inset-0 w-full h-full object-cover object-center scale-[1.02] opacity-40 pixelated pointer-events-none"
      />
      <div
        className="absolute inset-0 pointer-events-none"
        style={{
          background:
            "radial-gradient(circle at 50% 42%, rgba(249,115,22,0.14) 0%, rgba(14,14,18,0.88) 58%, rgba(10,10,14,0.98) 100%)",
        }}
      />
      <div className="relative z-10 pixel-checker-strip w-full shrink-0" aria-hidden="true" />

      {/* Centered Clean Onboarding Card */}
      <div className="relative z-10 flex-1 overflow-y-auto flex items-center justify-center p-6">
        <div className="w-full max-w-[468px] bg-[#18181f]/95 border-2 border-[#3a3a46] shadow-[0_28px_70px_rgba(0,0,0,0.88),inset_0_2px_0_rgba(255,255,255,0.08)] overflow-hidden">
          {/* Header */}
          <div className="bg-[#202029] border-b-2 border-[#2d2d37] px-6 py-5 flex items-center gap-3.5">
            <img
              src="/assets/brand.png"
              alt="Pumpkin Launcher"
              className="w-11 h-11 object-contain pixelated shrink-0 drop-shadow-[0_4px_10px_rgba(0,0,0,0.8)]"
            />
            <div className="min-w-0">
              <div className="text-[10px] tracking-[0.18em] text-orange-400">
                SELAMAT DATANG
              </div>
              <h1 className="font-minecrafter text-[22px] leading-tight text-white tracking-wider mt-0.5">
                PUMPKIN LAUNCHER
              </h1>
              <p className="text-[11px] text-stone-400 mt-0.5">
                Pilih tipe akun untuk mulai bermain.
              </p>
            </div>
          </div>

          <div className="p-6 space-y-5 text-xs">
            {/* Compact Account Mode Switcher */}
            <div className="grid grid-cols-2 gap-2.5">
              <button
                type="button"
                data-sfx="tab"
                onClick={() => {
                  setKind("Offline");
                  setErrorMsg(null);
                }}
                className={`px-3.5 py-3 border-2 text-left transition-colors ${
                  kind === "Offline"
                    ? "bg-orange-500/15 border-orange-500 text-white"
                    : "bg-[#131318] border-[#2e2e38] text-stone-400 hover:text-stone-200 hover:bg-[#1c1c24]"
                }`}
              >
                <div className="flex items-center gap-2 text-orange-300">
                  <User className="w-4 h-4 shrink-0" />
                  <span>Cracked (Offline)</span>
                </div>
                <div className="text-[10.5px] text-stone-400 mt-1">
                  Masukkan username saja
                </div>
              </button>

              <button
                type="button"
                data-sfx="tab"
                onClick={() => {
                  setKind("Microsoft");
                  setErrorMsg(null);
                }}
                className={`px-3.5 py-3 border-2 text-left transition-colors ${
                  kind === "Microsoft"
                    ? "bg-sky-500/15 border-sky-400 text-white"
                    : "bg-[#131318] border-[#2e2e38] text-stone-400 hover:text-stone-200 hover:bg-[#1c1c24]"
                }`}
              >
                <div className="flex items-center gap-2 text-sky-300">
                  <Crown className="w-4 h-4 shrink-0" />
                  <span>Premium (Microsoft)</span>
                </div>
                <div className="text-[10.5px] text-stone-400 mt-1">
                  1-klik login via browser
                </div>
              </button>
            </div>

            {(errorMsg || snapshot.last_error) && (
              <div className="bg-red-950/85 border-2 border-red-700 px-3.5 py-2.5 text-red-200 leading-relaxed">
                ⚠ {errorMsg || snapshot.last_error}
              </div>
            )}

            {kind === "Offline" ? (
              <form onSubmit={handleSubmitOffline} className="space-y-4">
                <div className="flex items-center gap-3.5 bg-[#121217] border-2 border-[#2c2c36] p-4">
                  <div className="w-14 h-14 shrink-0 bg-[#1a1a22] border-2 border-orange-500/75 flex items-center justify-center overflow-hidden shadow-[0_0_16px_rgba(249,115,22,0.2)]">
                    <img
                      src={previewSkinHead ?? "/assets/default_avatar.png"}
                      alt="Preview Skin"
                      className="w-12 h-12 pixelated"
                    />
                  </div>
                  <div className="flex-1 min-w-0 space-y-1.5">
                    <label className="text-stone-200 block">Username Minecraft</label>
                    <input
                      type="text"
                      maxLength={16}
                      required
                      autoFocus
                      value={username}
                      onChange={(e) => {
                        setUsername(e.target.value);
                        setErrorMsg(null);
                      }}
                      placeholder="Contoh: LowScarlet"
                      className="w-full bg-[#181820] border-2 border-[#383846] px-3 py-2 text-white outline-none focus:border-[#46a832] transition-colors"
                    />
                    {validationErr ? (
                      <div className="text-[10.5px] text-red-400">{validationErr}</div>
                    ) : (
                      <div className="text-[10px] text-stone-500">
                        3–16 karakter • huruf, angka, atau underscore (_).
                      </div>
                    )}
                  </div>
                </div>

                <button
                  type="submit"
                  data-sfx="none"
                  disabled={submitting || trimmed.length < 3 || Boolean(validationErr)}
                  className="mc-play-btn w-full h-[48px] text-sm tracking-[0.12em] text-white inline-flex items-center justify-center gap-2 disabled:opacity-40"
                >
                  <UserPlus className="w-4 h-4" />
                  <span>{submitting ? "MENYIMPAN..." : "MASUK LAUNCHER"}</span>
                </button>
              </form>
            ) : (
              <div className="space-y-4">
                <div className="bg-[#121217] border-2 border-[#2c2c36] p-4 space-y-2.5">
                  {!snapshot.is_online ? (
                    <div className="flex items-start gap-2.5 text-red-300 leading-relaxed">
                      <WifiOff className="w-4 h-4 shrink-0 mt-0.5 text-red-400" />
                      <span>
                        Perangkat sedang dalam <b>Mode Offline</b>. Login Microsoft membutuhkan
                        koneksi internet — gunakan tab <b>Cracked (Offline)</b> untuk langsung
                        masuk.
                      </span>
                    </div>
                  ) : (
                    <>
                      <div className="flex items-center gap-2 text-sky-300">
                        <ShieldCheck className="w-4 h-4 shrink-0" />
                        <span>Login Resmi Microsoft (Tanpa Kode)</span>
                      </div>
                      <p className="text-[11px] text-stone-300 leading-relaxed">
                        Browser akan terbuka langsung ke halaman akun Microsoft. Setelah kamu klik{" "}
                        <b className="text-white">Accept</b>, akun Premium lengkap dengan skin
                        &amp; cape asli Mojang langsung terhubung otomatis ke launcher.
                      </p>
                    </>
                  )}

                  {snapshot.busy && snapshot.is_online && (
                    <div className="pt-1 flex items-center gap-2 text-[11px] text-sky-300 border-t border-[#262630]">
                      <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
                      <span className="truncate">{snapshot.phase}</span>
                    </div>
                  )}
                </div>

                <button
                  type="button"
                  disabled={snapshot.busy || !snapshot.is_online}
                  onClick={onLoginMicrosoft}
                  className="pixel-btn w-full h-[48px] bg-sky-600 hover:bg-sky-500 text-white text-sm tracking-wider inline-flex items-center justify-center gap-2 disabled:opacity-40"
                >
                  {snapshot.busy ? (
                    <Loader2 className="w-4 h-4 animate-spin" />
                  ) : (
                    <ExternalLink className="w-4 h-4" />
                  )}
                  <span>
                    {!snapshot.is_online
                      ? "OFFLINE (BUTUH INTERNET)"
                      : snapshot.busy
                      ? "MENUNGGU KONFIRMASI BROWSER..."
                      : "LOGIN DENGAN MICROSOFT"}
                  </span>
                </button>
              </div>
            )}
          </div>

          {/* Clean Footer */}
          <div className="bg-[#131318] border-t border-[#292932] px-6 py-2.5 text-[10px] text-stone-500 flex items-center justify-between gap-3">
            <span>Copyright PumpkinProject 2017 - {copyrightYear}</span>
            <span className="text-stone-400">Multi-akun tersedia di Profil</span>
          </div>
        </div>
      </div>
    </div>
  );
}
