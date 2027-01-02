import type { InstanceProfile } from "../types";

export interface CrashDiagnosis {
  id: string;
  severity: "error" | "warn";
  title: string;
  summary: string;
  suggestion: string;
  matchedLines: string[];
}

function collectContextLines(logs: string[], matchIndex: number, before = 0, after = 3): string[] {
  const start = Math.max(0, matchIndex - before);
  const end = Math.min(logs.length, matchIndex + after + 1);
  return logs.slice(start, end).filter((l) => l.trim().length > 0);
}

/**
 * Inspects launcher + Minecraft runtime logs and `lastError` to produce a plain-Indonesian
 * crash summary with actionable fix suggestions.
 */
export function analyzeCrashLogs(
  logs: string[],
  lastError?: string | null
): CrashDiagnosis | null {
  const combined = lastError ? [...logs, `[Launcher Error] ${lastError}`] : logs;
  if (combined.length === 0) return null;

  // Scan from newest to oldest so the most recent failure wins.
  for (let i = combined.length - 1; i >= 0; i -= 1) {
    const line = combined[i];
    const lower = line.toLowerCase();

    // 1. Fabric Loader missing dependency or version conflict
    if (
      lower.includes("incompatible mods found") ||
      lower.includes("mod resolution failed") ||
      lower.includes("could not find required mod") ||
      lower.includes("uncaught exception in thread \"main\" net.fabricmc.loader.impl.formattedexception")
    ) {
      return {
        id: "fabric-mod-conflict",
        severity: "error",
        title: "Mod Bentrok atau Kekurangan Dependency (Fabric)",
        summary:
          "Fabric Loader mendeteksi ada mod yang versi Minecraft-nya tidak cocok, bentrok dengan mod lain, atau membutuhkan library/dependency wajib yang belum terpasang.",
        suggestion:
          "Buka Edit Mods → periksa nama mod yang disebut di cuplikan log di bawah, pasang dependency-nya, atau nonaktifkan / ubah versi mod tersebut.",
        matchedLines: collectContextLines(combined, i, 0, 5),
      };
    }

    // 2. Modrinth loader/version query mismatch
    if (lower.includes("on modrinth has no version compatible with minecraft")) {
      return {
        id: "modrinth-compat",
        severity: "error",
        title: "Versi Mod Tidak Kompatibel di Modrinth",
        summary:
          "Salah satu mod atau dependency-nya tidak memiliki rilis yang cocok untuk versi Minecraft & Fabric instance ini.",
        suggestion:
          "Buka Edit Mods → klik Cek Versi / Rollback atau Ubah Versi pada mod yang baru di-update, lalu coba PLAY lagi.",
        matchedLines: collectContextLines(combined, i, 0, 1),
      };
    }

    // 3. Out of Memory
    if (
      lower.includes("java.lang.outofmemoryerror") ||
      lower.includes("out of memory") ||
      lower.includes("gc overhead limit exceeded")
    ) {
      return {
        id: "oom",
        severity: "error",
        title: "RAM Minecraft Habis (OutOfMemoryError)",
        summary:
          "Alokasi RAM untuk instance ini tidak mencukupi jumlah mod, shader, atau render distance yang dipakai.",
        suggestion:
          "Buka tab Instances → klik Edit pada instance ini → naikkan slider Alokasi RAM (disarankan 4096 MB – 6144 MB untuk modpack).",
        matchedLines: collectContextLines(combined, i, 1, 2),
      };
    }

    // 4. Mixin crash (mod conflict at runtime)
    if (
      lower.includes("mixinapplyerror") ||
      lower.includes("mixintransformererror") ||
      lower.includes("critical injection failure")
    ) {
      const mixinMod =
        /from mod ([a-z0-9_-]+)/i.exec(line)?.[1] ??
        /([a-z0-9_-]+)\.mixins\.json/i.exec(line)?.[1];
      return {
        id: "mixin-conflict",
        severity: "error",
        title: mixinMod
          ? `Bentrok Mixin pada Mod "${mixinMod}"`
          : "Bentrok Mod saat Memuat Game (Mixin Error)",
        summary: mixinMod
          ? `Mod "${mixinMod}" gagal menyuntikkan kode (Mixin) karena bentrok dengan mod lain atau tidak cocok dengan versi Minecraft/Fabric ini.`
          : "Terjadi bentrok Mixin antar mod saat memuat Minecraft.",
        suggestion: mixinMod
          ? `Coba nonaktifkan sementara atau ubah versi mod "${mixinMod}" di menu Edit Mods, lalu jalankan ulang.`
          : "Coba nonaktifkan mod yang terakhir kamu pasang/update atau klik Rollback di Edit Mods.",
        matchedLines: collectContextLines(combined, i, 0, 3),
      };
    }

    // 5. Java version mismatch
    if (
      lower.includes("unsupportedclassversionerror") ||
      lower.includes("compiled by a more recent version of the java runtime")
    ) {
      return {
        id: "java-version",
        severity: "error",
        title: "Versi Java Tidak Cocok",
        summary:
          "Versi Minecraft atau salah satu mod membutuhkan versi Java Runtime (JRE) yang lebih baru.",
        suggestion:
          "Pastikan Java Runtime di tab Instances → Edit memakai Temurin terbaru, atau cek apakah mod sesuai dengan versi MC instance ini.",
        matchedLines: collectContextLines(combined, i, 0, 2),
      };
    }

    // 6. Graphics / OpenGL / Shader Driver Crash
    if (
      lower.includes("glfw error") ||
      lower.includes("exception_access_violation") ||
      lower.includes("nvoglv64") ||
      lower.includes("atio6axx") ||
      lower.includes("igxelpicd") ||
      lower.includes("opengl error")
    ) {
      return {
        id: "gpu-opengl",
        severity: "error",
        title: "Error Driver Grafis / OpenGL / Shader",
        summary:
          "Minecraft crash di layer grafis (OpenGL/GPU driver), sering terjadi karena driver GPU usang atau Shader Pack berat tidak cocok.",
        suggestion:
          "Coba nonaktifkan Shader Pack / Iris Shaders sementara di Edit Mods, atau perbarui driver VGA (NVIDIA/AMD/Intel) kamu.",
        matchedLines: collectContextLines(combined, i, 0, 3),
      };
    }

    // 7. Corrupt JAR / ZIP archive
    if (
      lower.includes("zipexception") ||
      lower.includes("invalid cen header") ||
      lower.includes("error in opening zip file") ||
      lower.includes("bukan arsip .jar yang valid")
    ) {
      return {
        id: "corrupt-jar",
        severity: "error",
        title: "File Mod (.jar) Rusak / Korup",
        summary:
          "Ada file mod atau arsip yang unduhannya terpotong sehingga tidak bisa dibaca oleh Java/Fabric.",
        suggestion:
          "Buka Edit Mods → tab File di mods/ → hapus file .jar yang rusak lalu klik PLAY agar diunduh ulang otomatis.",
        matchedLines: collectContextLines(combined, i, 0, 2),
      };
    }
  }

  // Fallback: show diagnosis if launcher reported last_error or fatal crash line
  if (lastError && lastError.trim().length > 0) {
    const errLines = logs
      .filter((l) => {
        const u = l.toUpperCase();
        return (
          u.includes("[ERROR]") ||
          u.includes("[MC/ERR]") ||
          u.includes("FATAL") ||
          u.includes("EXCEPTION") ||
          u.includes("CRASH")
        );
      })
      .slice(-4);
    return {
      id: "launcher-error",
      severity: "error",
      title: "Gagal Menjalankan atau Game Berhenti dengan Error",
      summary: lastError.trim(),
      suggestion:
        "Salin log di bawah ini dan kirim ke Discord PumpkinCraft jika butuh bantuan pengecekan lebih lanjut.",
      matchedLines: errLines.length > 0 ? errLines : [lastError.trim()],
    };
  }

  for (let i = combined.length - 1; i >= 0; i -= 1) {
    const u = combined[i].toUpperCase();
    if (
      u.includes("MINECRAFT CRASH REPORT") ||
      u.includes("SAVED CRASH REPORT TO") ||
      u.includes("/FATAL]")
    ) {
      return {
        id: "mc-crash-report",
        severity: "error",
        title: "Minecraft Mengalami Crash",
        summary:
          "Minecraft berhenti secara tidak normal dan menghasilkan laporan crash.",
        suggestion:
          "Klik 'Salin Log' untuk membagikan log ke Discord, atau buka folder crash-reports/ untuk melihat laporan lengkap.",
        matchedLines: collectContextLines(combined, i, 0, 3),
      };
    }
  }

  return null;
}

export function buildDiscordCrashReport(
  instance: InstanceProfile,
  diagnosis: CrashDiagnosis | null,
  logs: string[],
  lastError?: string | null
): string {
  const header = [
    "=== Pumpkin Launcher Crash / Log Report ===",
    `Instance : ${instance.name} (${instance.id})`,
    `Edition  : ${instance.edition} | MC ${instance.minecraft_version} | Loader: ${instance.loader_mode}`,
    `RAM      : ${instance.ram_mb} MB | Java: ${instance.java_distribution}`,
  ];
  if (diagnosis) {
    header.push(`Diagnosa : ${diagnosis.title}`);
    header.push(`Ringkasan: ${diagnosis.summary}`);
  } else if (lastError) {
    header.push(`Error    : ${lastError}`);
  }
  header.push("");
  header.push("--- Log Terakhir (maks 80 baris) ---");
  const tail = logs.slice(-80);
  if (tail.length === 0 && lastError) {
    tail.push(`[Launcher Error] ${lastError}`);
  }
  return [...header, ...tail].join("\n");
}
