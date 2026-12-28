//! 1-Click Microsoft OAuth 2.0 Authorization Code Flow with PKCE (S256) and
//! ephemeral localhost callback (`http://localhost:<port>`), eliminating manual
//! 8-character Device Code entry.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use secrecy::SecretString;
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::updater::sha256_bytes;

const MS_AUTHORIZE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const MS_TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const MS_SCOPE: &str = "XboxLive.signin offline_access";
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Debug, Deserialize)]
struct MsTokenResp {
    refresh_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

fn base64url_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4).div_ceil(3));
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        }
    }
    out
}

fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                use std::fmt::Write;
                let _ = write!(&mut out, "%{byte:02X}");
            }
        }
    }
    out
}

fn url_decode_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(val) = u8::from_str_radix(hex_str, 16)
            {
                out.push(val);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn generate_random_bytes_32(salt: u64) -> [u8; 32] {
    let mut seed = Vec::with_capacity(96);
    let now_nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    seed.extend_from_slice(&now_nanos.to_le_bytes());
    seed.extend_from_slice(&std::process::id().to_le_bytes());
    seed.extend_from_slice(&salt.to_le_bytes());
    // Each RandomState draws fresh OS CSPRNG entropy in Rust std.
    for i in 0u64..8 {
        let rs = RandomState::new();
        let mut h = rs.build_hasher();
        h.write_u64(i);
        h.write_u64(salt);
        seed.extend_from_slice(&h.finish().to_le_bytes());
    }
    sha256_bytes(&seed)
}

fn build_pkce_challenge(verifier: &str) -> String {
    base64url_encode(&sha256_bytes(verifier.as_bytes()))
}

fn parse_query_params(request_target: &str) -> Vec<(String, String)> {
    let Some((_, query)) = request_target.split_once('?') else {
        return Vec::new();
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((k, v)) => (url_decode_component(k), url_decode_component(v)),
            None => (url_decode_component(pair), String::new()),
        })
        .collect()
}

fn build_callback_html(success: bool, title: &str, subtitle: &str) -> String {
    let accent = if success { "#46a832" } else { "#ef4444" };
    let badge = if success { "LOGIN BERHASIL" } else { "LOGIN GAGAL" };
    let body = format!(
        r#"<!doctype html>
<html lang="id">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>{title} — Pumpkin Launcher</title>
<style>
  *{{box-sizing:border-box;margin:0;padding:0}}
  body{{background:#121216;color:#f4f4f6;font-family:system-ui,-apple-system,Segoe UI,sans-serif;min-height:100vh;display:flex;align-items:center;justify-content:center;padding:24px}}
  .card{{max-width:460px;width:100%;background:#1a1a21;border:2px solid {accent};padding:28px;box-shadow:0 20px 50px rgba(0,0,0,.65);text-align:center}}
  .badge{{display:inline-block;padding:4px 10px;font-size:11px;font-weight:700;letter-spacing:.12em;border:1px solid {accent};color:{accent};margin-bottom:14px}}
  h1{{font-size:20px;margin-bottom:10px;color:#fff}}
  p{{font-size:13px;line-height:1.6;color:#b8b8c4}}
  .hint{{margin-top:18px;font-size:12px;color:#8e8e9c}}
</style>
</head>
<body>
  <div class="card">
    <div class="badge">{badge}</div>
    <h1>{title}</h1>
    <p>{subtitle}</p>
    <p class="hint">Kamu bisa menutup tab browser ini sekarang.</p>
  </div>
</body>
</html>"#
    );
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
}

/// Runs 1-click Microsoft OAuth 2.0 Authorization Code + PKCE flow via an ephemeral
/// `http://localhost:<port>` callback and returns the Microsoft `refresh_token` ready to
/// be finalized by `lighty-auth`'s Xbox/XSTS/Minecraft chain.
pub async fn authenticate_microsoft_pkce<F>(
    client_id: &str,
    open_browser: F,
) -> anyhow::Result<SecretString>
where
    F: FnOnce(&str),
{
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| anyhow::anyhow!("Gagal membuka port callback lokal: {e}"))?;
    let port = listener.local_addr()?.port();
    let redirect_uri = format!("http://localhost:{port}");

    let verifier = base64url_encode(&generate_random_bytes_32(1));
    let challenge = build_pkce_challenge(&verifier);
    let expected_state = base64url_encode(&generate_random_bytes_32(2));

    let auth_url = format!(
        "{MS_AUTHORIZE_URL}?client_id={}&response_type=code&redirect_uri={}&response_mode=query&scope={}&state={}&code_challenge={}&code_challenge_method=S256&prompt=select_account",
        url_encode_component(client_id),
        url_encode_component(&redirect_uri),
        url_encode_component(MS_SCOPE),
        url_encode_component(&expected_state),
        url_encode_component(&challenge),
    );

    open_browser(&auth_url);

    let auth_code = tokio::time::timeout(CALLBACK_TIMEOUT, async {
        loop {
            let (mut stream, _) = listener
                .accept()
                .await
                .map_err(|e| anyhow::anyhow!("Gagal menerima callback login: {e}"))?;

            let mut buf = vec![0u8; 8192];
            let n = match tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buf)).await
            {
                Ok(Ok(n)) if n > 0 => n,
                _ => continue,
            };

            let req_text = String::from_utf8_lossy(&buf[..n]);
            let first_line = req_text.lines().next().unwrap_or("");
            let target = first_line.split_whitespace().nth(1).unwrap_or("/");

            // Ignore unrelated browser probes such as /favicon.ico
            if target.starts_with("/favicon") {
                let _ = stream
                    .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
                continue;
            }

            let params = parse_query_params(target);
            let get_param = |key: &str| {
                params
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.clone())
            };

            if let Some(err) = get_param("error") {
                let desc = get_param("error_description").unwrap_or_else(|| err.clone());
                let resp = build_callback_html(
                    false,
                    "Login Microsoft Dibatalkan",
                    "Otorisasi tidak diselesaikan. Kamu bisa mencoba lagi dari Pumpkin Launcher.",
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
                anyhow::bail!("Microsoft OAuth error ({err}): {desc}");
            }

            let Some(code) = get_param("code") else {
                let resp = build_callback_html(
                    false,
                    "Callback Tidak Lengkap",
                    "Kode otorisasi tidak ditemukan. Silakan ulangi login dari Pumpkin Launcher.",
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
                continue;
            };

            let state = get_param("state").unwrap_or_default();
            if state != expected_state {
                let resp = build_callback_html(
                    false,
                    "Verifikasi State Gagal",
                    "Permintaan login tidak cocok. Silakan coba login ulang dari Pumpkin Launcher.",
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
                anyhow::bail!("State OAuth tidak cocok (kemungkinan sesi lama).");
            }

            let resp = build_callback_html(
                true,
                "Akun Microsoft Terhubung!",
                "Pumpkin Launcher sedang menyelesaikan verifikasi akun Minecraft kamu.",
            );
            let _ = stream.write_all(resp.as_bytes()).await;
            let _ = stream.shutdown().await;
            return Ok::<String, anyhow::Error>(code);
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("Waktu tunggu login Microsoft habis (3 menit). Silakan coba lagi."))??;

    let client = reqwest::Client::builder()
        .user_agent("PumpkinLauncher/1.0")
        .timeout(Duration::from_secs(20))
        .build()?;

    let token_resp = client
        .post(MS_TOKEN_URL)
        .form(&[
            ("client_id", client_id),
            ("grant_type", "authorization_code"),
            ("code", auth_code.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("code_verifier", verifier.as_str()),
            ("scope", MS_SCOPE),
        ])
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Gagal menukar token Microsoft: {e}"))?;

    let status = token_resp.status();
    let parsed: MsTokenResp = token_resp
        .json()
        .await
        .map_err(|e| anyhow::anyhow!("Respons token Microsoft tidak valid (HTTP {status}): {e}"))?;

    if !status.is_success() {
        let err = parsed.error.unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
        let desc = parsed.error_description.unwrap_or_default();
        anyhow::bail!("Gagal menukar kode Microsoft ({err}): {desc}");
    }

    let refresh = parsed
        .refresh_token
        .filter(|t| !t.trim().is_empty())
        .ok_or_else(|| {
            anyhow::anyhow!("Microsoft tidak mengembalikan refresh_token (pastikan scope offline_access aktif).")
        })?;

    Ok(SecretString::from(refresh))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_rfc7636_vector() {
        // RFC 7636 Appendix B test vector
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = build_pkce_challenge(verifier);
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn parses_callback_query_params_and_decodes() {
        let params = parse_query_params("/?code=M.C512_ABC%2B123&state=xyz_99&foo=bar+baz");
        assert!(params.contains(&("code".to_string(), "M.C512_ABC+123".to_string())));
        assert!(params.contains(&("state".to_string(), "xyz_99".to_string())));
        assert!(params.contains(&("foo".to_string(), "bar baz".to_string())));
    }
}
