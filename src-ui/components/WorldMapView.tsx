import { ExternalLink, LogIn, RefreshCw, WifiOff } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";

const WORLD_MAP_URL = "https://map.pumpkinproject.my.id/";

interface WorldMapViewProps {
  isOnline: boolean;
  onCheckConnectivity: () => void;
  onOpenExternal: (url: string) => void;
}

export function WorldMapView({
  isOnline,
  onCheckConnectivity,
  onOpenExternal,
}: WorldMapViewProps) {
  const [reloadNonce, setReloadNonce] = useState(0);
  const [loaded, setLoaded] = useState(false);

  const handleRefresh = () => {
    setLoaded(false);
    setReloadNonce((n) => n + 1);
  };

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    void api.onAtlasLoginUpdated(() => {
      setLoaded(false);
      setReloadNonce((n) => n + 1);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  if (!isOnline) {
    return (
      <div className="flex-1 flex items-center justify-center bg-[#141416] p-6">
        <div className="mc-card max-w-md w-full p-6 text-center space-y-4">
          <div className="w-12 h-12 mx-auto bg-red-950/70 border border-red-700/70 flex items-center justify-center">
            <WifiOff className="w-6 h-6 text-red-400" />
          </div>
          <div className="space-y-1.5">
            <h2 className="text-base text-white">Koneksi Internet Diperlukan</h2>
            <p className="text-xs text-stone-300 leading-relaxed">
              Peta dunia Pumpkincraft membutuhkan koneksi internet untuk memuat
              wilayah Spawn, Core Chunk, dan Warps secara langsung.
            </p>
          </div>
          <button
            type="button"
            onClick={onCheckConnectivity}
            className="mc-small-green-btn px-4 py-2 text-xs text-white inline-flex items-center gap-2"
          >
            <RefreshCw className="w-3.5 h-3.5" />
            <span>Cek Koneksi Ulang</span>
          </button>
        </div>
      </div>
    );
  }

  return (
    <div className="flex-1 min-h-0 flex flex-col bg-[#0b0b0d]">
      {/* Compact Launcher Toolbar */}
      <div className="px-4 py-2 bg-[#16161a] border-b border-stone-800 flex items-center justify-between gap-3 shrink-0">
        <div className="flex items-center gap-2.5 min-w-0">
          <span className="px-2 py-0.5 text-[10px] uppercase tracking-wider bg-[#212124] border border-stone-700 text-stone-200 shrink-0">
            Guest • Flat View
          </span>
          <span className="text-[11px] text-stone-400 truncate">
            Menampilkan SafeZone Spawn, Core Chunk &amp; Warps. Ketik{" "}
            <span className="text-orange-300">/map</span> di server atau login di browser
            untuk melacak Guild &amp; Pulau.
          </span>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={() => void api.openAtlasLogin()}
            title="Login World Atlas di jendela terpisah (tidak menutup launcher)"
            className="px-2.5 py-1.5 bg-[#212124] hover:bg-[#2c2c31] border border-emerald-700/70 text-[11px] text-emerald-300 inline-flex items-center gap-1.5 transition-colors"
          >
            <LogIn className="w-3.5 h-3.5" />
            <span>Login Atlas</span>
          </button>
          <button
            type="button"
            onClick={handleRefresh}
            title="Muat ulang / kembali ke peta utama"
            className="px-2.5 py-1.5 bg-[#212124] hover:bg-[#2c2c31] border border-stone-700 text-[11px] text-stone-200 inline-flex items-center gap-1.5 transition-colors"
          >
            <RefreshCw className="w-3.5 h-3.5" />
            <span>Segarkan Peta</span>
          </button>
          <button
            type="button"
            onClick={() => onOpenExternal(WORLD_MAP_URL)}
            title="Buka di browser eksternal"
            className="mc-small-green-btn px-2.5 py-1.5 text-[11px] text-white inline-flex items-center gap-1.5"
          >
            <ExternalLink className="w-3.5 h-3.5" />
            <span>Buka di Browser</span>
          </button>
        </div>
      </div>

      {/* Live Map Frame */}
      <div className="relative flex-1 min-h-0 bg-[#0b0b0d]">
        {!loaded && (
          <div className="absolute inset-0 z-10 bg-[#0b0b0d] flex items-center justify-center p-4">
            <div className="mc-card px-6 py-5 text-center space-y-3 max-w-xs w-full">
              <div className="text-sm text-white">Memuat World Atlas...</div>
              <div className="w-full h-2.5 bg-[#0b0b0d] border border-stone-700 p-0.5 overflow-hidden">
                <div className="h-full w-2/3 bg-[#3a8626] animate-pulse" />
              </div>
              <p className="text-[11px] text-stone-400">
                Menghubungkan ke map.pumpkinproject.my.id
              </p>
            </div>
          </div>
        )}

        <iframe
          key={reloadNonce}
          src={WORLD_MAP_URL}
          title="Pumpkincraft Live Map"
          onLoad={() => setLoaded(true)}
          sandbox="allow-scripts allow-same-origin allow-forms allow-popups allow-popups-to-escape-sandbox allow-top-navigation-by-user-activation"
          className="block w-full h-full border-0 bg-[#0b0b0d]"
          allowFullScreen
        />
      </div>
    </div>
  );
}
