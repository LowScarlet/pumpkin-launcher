//! Portable 1-click self-updater for Pumpkin Launcher.
//! Supports both portable `.zip` packages and direct `.exe` binaries, optional SHA-256
//! integrity verification (pure-Rust RFC 6234), live download progress via RuntimeSnapshot,
//! and safe Windows swap-and-restart preserving all portable data (`instances/`, `configs/`, etc.).

use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::AppHandle;

use crate::backend::{BackendInner, emit_inner_snapshot};
use crate::config::LauncherConfig;
use crate::patch_notes::CURRENT_LAUNCHER_VERSION;

const MAX_UPDATE_BYTES: usize = 150 * 1024 * 1024; // 150 MB safety cap

#[derive(Debug)]
pub struct ExtractedUpdate {
    pub exe_bytes: Vec<u8>,
    pub webview_dll_bytes: Option<Vec<u8>>,
}

/// Pure-Rust SHA-256 (RFC 6234 / FIPS 180-4) returning the raw 32-byte digest.
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut digest = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

/// Pure-Rust SHA-256 (RFC 6234 / FIPS 180-4) returning lowercase 64-char hex.
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = sha256_bytes(data);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn extract_or_validate_update(payload: &[u8]) -> anyhow::Result<ExtractedUpdate> {
    extract_or_validate_update_for(payload, cfg!(target_os = "windows"))
}

pub fn extract_or_validate_update_for(
    payload: &[u8],
    is_windows: bool,
) -> anyhow::Result<ExtractedUpdate> {
    if payload.len() < 64 {
        anyhow::bail!("File update terlalu kecil atau kosong.");
    }

    // Case 1: Portable ZIP archive (`PK\x03\x04`)
    if payload.starts_with(b"PK\x03\x04") {
        let mut archive = zip::ZipArchive::new(Cursor::new(payload))
            .map_err(|e| anyhow::anyhow!("Gagal membuka arsip ZIP update: {e}"))?;

        let mut preferred_idx: Option<usize> = None;
        let mut fallback_bin_idx: Option<usize> = None;
        let mut webview_dll_idx: Option<usize> = None;

        for i in 0..archive.len() {
            let Ok(entry) = archive.by_index(i) else {
                continue;
            };
            if entry.is_dir() {
                continue;
            }
            let lower = entry.name().replace('\\', "/").to_ascii_lowercase();
            let base = lower.rsplit('/').next().unwrap_or(&lower);
            if is_windows {
                if base == "plauncher.exe"
                    || base == "pumpkinlauncher.exe"
                    || base == "pumpkincraft-tauri.exe"
                {
                    preferred_idx = Some(i);
                } else if base.ends_with(".exe") && fallback_bin_idx.is_none() {
                    fallback_bin_idx = Some(i);
                } else if base == "webview2loader.dll" {
                    webview_dll_idx = Some(i);
                }
            } else if base == "plauncher"
                || base == "plauncher-linux-x86_64"
                || base == "pumpkinlauncher"
                || base == "pumpkincraft-tauri"
                || base == "pumpkinlauncher-linux-x86_64"
            {
                preferred_idx = Some(i);
            } else if !base.ends_with(".txt")
                && !base.ends_with(".md")
                && !base.ends_with(".exe")
                && !base.ends_with(".dll")
                && !base.ends_with(".json")
                && fallback_bin_idx.is_none()
            {
                fallback_bin_idx = Some(i);
            }
        }

        let Some(exe_idx) = preferred_idx.or(fallback_bin_idx) else {
            anyhow::bail!(
                "Arsip ZIP tidak berisi file executable PumpkinLauncher yang sesuai untuk sistem operasi ini."
            );
        };

        let mut exe_bytes = Vec::new();
        {
            let mut entry = archive.by_index(exe_idx)?;
            if entry.size() > MAX_UPDATE_BYTES as u64 {
                anyhow::bail!("Ukuran executable di dalam ZIP terlalu besar.");
            }
            entry.read_to_end(&mut exe_bytes)?;
        }

        if is_windows {
            if exe_bytes.len() < 64 || !exe_bytes.starts_with(b"MZ") {
                anyhow::bail!("Executable di dalam ZIP bukan binary Windows (.exe) yang valid.");
            }
        } else if exe_bytes.len() < 64 || !exe_bytes.starts_with(b"\x7fELF") {
            anyhow::bail!("Executable di dalam ZIP bukan binary Linux (ELF) yang valid.");
        }

        let webview_dll_bytes = if is_windows
            && let Some(dll_idx) = webview_dll_idx
        {
            let mut buf = Vec::new();
            if let Ok(mut entry) = archive.by_index(dll_idx)
                && entry.size() <= 16 * 1024 * 1024
                && entry.read_to_end(&mut buf).is_ok()
                && buf.starts_with(b"MZ")
            {
                Some(buf)
            } else {
                None
            }
        } else {
            None
        };

        return Ok(ExtractedUpdate {
            exe_bytes,
            webview_dll_bytes,
        });
    }

    // Case 2: Direct native executable (Windows PE `MZ` or Linux ELF `\x7fELF`)
    if is_windows && payload.starts_with(b"MZ") {
        return Ok(ExtractedUpdate {
            exe_bytes: payload.to_vec(),
            webview_dll_bytes: None,
        });
    }
    if !is_windows && payload.starts_with(b"\x7fELF") {
        return Ok(ExtractedUpdate {
            exe_bytes: payload.to_vec(),
            webview_dll_bytes: None,
        });
    }

    anyhow::bail!(
        "File update tidak valid untuk sistem operasi ini. Pastikan Link Download sesuai OS (.zip portable / executable langsung), bukan halaman HTML."
    )
}

fn finish_update_error(
    app: &AppHandle,
    inner: &Arc<Mutex<BackendInner>>,
    message: &str,
) {
    if let Ok(mut s) = inner.lock() {
        s.busy = false;
        s.progress = None;
        s.downloaded_bytes = 0;
        s.total_bytes = 0;
        s.phase = "Update gagal".to_string();
        s.last_error = Some(message.to_string());
        s.push_log(format!("[Updater/ERR] {message}"));
    }
    emit_inner_snapshot(inner, app);
}

pub async fn perform_self_update(
    app: AppHandle,
    inner: Arc<Mutex<BackendInner>>,
    download_url: String,
    expected_sha256: Option<String>,
) -> anyhow::Result<()> {
    let url = download_url.trim().to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        anyhow::bail!("Link download update belum dikonfigurasi oleh admin.");
    }

    let expected_hash = expected_sha256
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if !expected_hash.is_empty()
        && (expected_hash.len() != 64
            || !expected_hash.chars().all(|c| c.is_ascii_hexdigit()))
    {
        anyhow::bail!("Format SHA-256 dari server tidak valid.");
    }

    {
        let mut s = inner
            .lock()
            .map_err(|_| anyhow::anyhow!("Gagal mengunci state launcher."))?;
        if s.running_pid.is_some() {
            anyhow::bail!("Hentikan Minecraft terlebih dahulu sebelum mengupdate launcher.");
        }
        if s.busy {
            anyhow::bail!("Launcher sedang menjalankan proses lain. Tunggu hingga selesai.");
        }
        s.busy = true;
        s.phase = "Menghubungkan ke server update...".to_string();
        s.progress = Some(0.0);
        s.downloaded_bytes = 0;
        s.total_bytes = 0;
        s.last_error = None;
        s.push_log(format!("[Updater] Memulai unduhan update dari {url}"));
    }
    emit_inner_snapshot(&inner, &app);

    let result = run_update_pipeline(&app, &inner, &url, &expected_hash).await;
    if let Err(ref err) = result {
        finish_update_error(&app, &inner, &err.to_string());
    }
    result
}

async fn run_update_pipeline(
    app: &AppHandle,
    inner: &Arc<Mutex<BackendInner>>,
    url: &str,
    expected_hash: &str,
) -> anyhow::Result<()> {
    let client = reqwest::Client::builder()
        .user_agent(format!("PumpkinLauncher/{CURRENT_LAUNCHER_VERSION}"))
        .timeout(Duration::from_secs(300))
        .build()?;

    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Gagal terhubung ke server download: {e}"))?;

    if !resp.status().is_success() {
        anyhow::bail!(
            "Server download menolak permintaan (HTTP {}).",
            resp.status().as_u16()
        );
    }

    let total_bytes = resp.content_length().unwrap_or(0);
    if total_bytes > MAX_UPDATE_BYTES as u64 {
        anyhow::bail!("Ukuran file update melebihi batas aman (150 MB).");
    }

    if let Ok(mut s) = inner.lock() {
        s.phase = "Mengunduh update Pumpkin Launcher...".to_string();
        s.total_bytes = total_bytes;
        s.downloaded_bytes = 0;
        s.progress = if total_bytes > 0 { Some(0.0) } else { None };
    }
    emit_inner_snapshot(inner, app);

    let mut downloaded = Vec::with_capacity(if total_bytes > 0 {
        total_bytes as usize
    } else {
        8 * 1024 * 1024
    });
    let mut last_emit = Instant::now();

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| anyhow::anyhow!("Koneksi terputus saat mengunduh update: {e}"))?
    {
        if downloaded.len() + chunk.len() > MAX_UPDATE_BYTES {
            anyhow::bail!("Ukuran file update melebihi batas aman (150 MB).");
        }
        downloaded.extend_from_slice(&chunk);

        if last_emit.elapsed() >= Duration::from_millis(120) {
            last_emit = Instant::now();
            if let Ok(mut s) = inner.lock() {
                s.downloaded_bytes = downloaded.len() as u64;
                if total_bytes > 0 {
                    s.progress = Some((downloaded.len() as f32 / total_bytes as f32).min(0.95));
                }
            }
            emit_inner_snapshot(inner, app);
        }
    }

    if let Ok(mut s) = inner.lock() {
        s.downloaded_bytes = downloaded.len() as u64;
        if s.total_bytes == 0 {
            s.total_bytes = downloaded.len() as u64;
        }
        s.progress = Some(0.96);
    }
    emit_inner_snapshot(inner, app);

    // Optional strict SHA-256 verification
    if !expected_hash.is_empty() {
        if let Ok(mut s) = inner.lock() {
            s.phase = "Memverifikasi checksum SHA-256...".to_string();
        }
        emit_inner_snapshot(inner, app);

        let actual_hash = sha256_hex(&downloaded);
        if actual_hash != expected_hash {
            anyhow::bail!(
                "Verifikasi SHA-256 gagal! File unduhan tidak cocok dengan checksum resmi (dapat: {}..., harap: {}...).",
                &actual_hash[..12],
                &expected_hash[..12]
            );
        }
    }

    if let Ok(mut s) = inner.lock() {
        s.phase = "Mengekstrak & memvalidasi binary...".to_string();
        s.progress = Some(0.98);
    }
    emit_inner_snapshot(inner, app);

    let extracted = extract_or_validate_update(&downloaded)?;

    let current_exe: PathBuf = std::env::current_exe()
        .map_err(|e| anyhow::anyhow!("Gagal mendeteksi lokasi executable saat ini: {e}"))?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Folder executable tidak valid."))?;

    let staged_exe = exe_dir.join(format!(
        "{}.new",
        current_exe
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("PumpkinLauncher.exe")
    ));

    std::fs::write(&staged_exe, &extracted.exe_bytes).map_err(|e| {
        anyhow::anyhow!(
            "Tidak dapat menulis file update di folder launcher ({e}). Coba gunakan tombol Download Manual."
        )
    })?;

    if let Some(dll_bytes) = extracted.webview_dll_bytes {
        let dll_path = exe_dir.join("WebView2Loader.dll");
        if !dll_path.exists() {
            let _ = std::fs::write(&dll_path, &dll_bytes);
        }
    }

    if let Ok(mut s) = inner.lock() {
        s.phase = "Menerapkan update & memulai ulang launcher...".to_string();
        s.progress = Some(1.0);
        s.push_log("[Updater] File update siap, memulai ulang Pumpkin Launcher...");
    }
    emit_inner_snapshot(inner, app);

    spawn_swap_and_restart(&current_exe, &staged_exe)?;

    // Exit gracefully shortly after returning Ok(()) so the Windows helper can swap the locked .exe
    let exit_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(350)).await;
        exit_handle.exit(0);
    });

    Ok(())
}

fn spawn_swap_and_restart(current_exe: &PathBuf, staged_exe: &PathBuf) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;

        let script_dir = LauncherConfig::patch_notes_dir();
        let _ = std::fs::create_dir_all(&script_dir);
        let script_path = script_dir.join("apply_update.cmd");

        let cur = current_exe.display().to_string();
        let new = staged_exe.display().to_string();
        let bak = format!("{cur}.bak");

        // Loop up to 30 times (1s interval) until the running process releases the .exe lock,
        // then swap atomically, clean up backup, relaunch, and self-delete this helper script.
        let script = format!(
            "@echo off\r\n\
setlocal\r\n\
set \"CUR={cur}\"\r\n\
set \"NEW={new}\"\r\n\
set \"BAK={bak}\"\r\n\
for /L %%i in (1,1,30) do (\r\n\
  timeout /t 1 /nobreak >nul\r\n\
  if exist \"%BAK%\" del /f /q \"%BAK%\" >nul 2>&1\r\n\
  move /Y \"%CUR%\" \"%BAK%\" >nul 2>&1\r\n\
  if not errorlevel 1 (\r\n\
    move /Y \"%NEW%\" \"%CUR%\" >nul 2>&1\r\n\
    if errorlevel 1 (\r\n\
      move /Y \"%BAK%\" \"%CUR%\" >nul 2>&1\r\n\
    ) else (\r\n\
      del /f /q \"%BAK%\" >nul 2>&1\r\n\
      start \"\" \"%CUR%\"\r\n\
      goto :cleanup\r\n\
    )\r\n\
  )\r\n\
)\r\n\
:cleanup\r\n\
del /f /q \"%~f0\" >nul 2>&1\r\n"
        );

        std::fs::write(&script_path, script)?;

        const CREATE_NO_WINDOW: u32 = 0x08000000;
        Command::new("cmd")
            .args(["/C", &script_path.display().to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| anyhow::anyhow!("Gagal menjalankan helper updater Windows: {e}"))?;

        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(staged_exe, perms)?;
        }
        std::fs::rename(staged_exe, current_exe)?;
        // Wait briefly so the current process exits & releases the single-instance lock
        // before relaunching the updated Linux/Unix executable.
        let exe_str = current_exe.display().to_string();
        let _ = Command::new("sh")
            .args(["-c", "sleep 1; exec \"$1\"", "_", &exe_str])
            .spawn();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn extracts_exe_from_portable_zip_and_rejects_corrupt_payload() {
        // Direct MZ executable (Windows)
        let mut fake_exe = vec![0u8; 128];
        fake_exe[0] = b'M';
        fake_exe[1] = b'Z';
        let direct =
            extract_or_validate_update_for(&fake_exe, true).expect("accept direct MZ exe");
        assert_eq!(direct.exe_bytes, fake_exe);

        // Portable ZIP containing PumpkinLauncher.exe (Windows)
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut cursor);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("PumpkinLauncher.exe", opts).unwrap();
            zw.write_all(&fake_exe).unwrap();
            zw.finish().unwrap();
        }
        let zip_bytes = cursor.into_inner();
        let from_zip =
            extract_or_validate_update_for(&zip_bytes, true).expect("extract exe from zip");
        assert_eq!(from_zip.exe_bytes, fake_exe);

        // HTML page should be rejected cleanly
        let html = b"<!DOCTYPE html><html><body>Not a binary file at all - 12345678901234567890</body></html>";
        assert!(extract_or_validate_update_for(html, true).is_err());
        assert!(extract_or_validate_update_for(html, false).is_err());

        // Linux ELF direct binary & portable ZIP
        let mut fake_elf = vec![0u8; 128];
        fake_elf[0..4].copy_from_slice(b"\x7fELF");
        let direct_linux =
            extract_or_validate_update_for(&fake_elf, false).expect("accept direct ELF binary");
        assert_eq!(direct_linux.exe_bytes, fake_elf);
        // Windows should reject Linux ELF and Linux should reject Windows MZ
        assert!(extract_or_validate_update_for(&fake_elf, true).is_err());
        assert!(extract_or_validate_update_for(&fake_exe, false).is_err());

        let mut linux_cursor = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut linux_cursor);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("README-PORTABLE.txt", opts).unwrap();
            zw.write_all(b"readme").unwrap();
            zw.start_file("PumpkinLauncher", opts).unwrap();
            zw.write_all(&fake_elf).unwrap();
            zw.finish().unwrap();
        }
        let linux_zip = linux_cursor.into_inner();
        let from_linux_zip = extract_or_validate_update_for(&linux_zip, false)
            .expect("extract Linux ELF binary from zip");
        assert_eq!(from_linux_zip.exe_bytes, fake_elf);
    }
}
