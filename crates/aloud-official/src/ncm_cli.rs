//! Official NetEase path via `@music163/ncm-cli` only.
//!
//! This module currently wires **login / logout / login-check**. Official play
//! through ncm-cli+mpv is intentionally **not** wired here until PM confirms
//! that mpv shows neither a desktop window nor a Dock icon on the target Mac.
//!
//! HARD CONSTRAINTS:
//! - Personal developer apps must not call Open Platform HTTP APIs directly.
//! - Never put PrivateKey / tokens on argv or in logs.
//! - No orpheus / NeteaseMusic.app GUI.
//! - Do not invent mpv wrapper scripts in this PR.

use aloud_types::{AuthError, UserInfo};
use chrono::{Duration, Utc};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration as StdDuration;
use tokio::process::Command;
use tracing::{debug, info};

const DEFAULT_CLI: &str = "ncm-cli";
const CREDENTIALS_FILE: &str = "credentials.enc.json";

/// Result of starting a background QR login.
#[derive(Debug, Clone)]
pub struct LoginQr {
    pub qr_data_url: String,
    pub qr_key: String,
    pub login_url: Option<String>,
    pub expires_at: chrono::DateTime<Utc>,
    pub message: Option<String>,
}

/// Parsed `ncm-cli login --check` outcome.
#[derive(Debug, Clone)]
pub enum LoginCheck {
    LoggedIn { user: Option<UserInfo> },
    NotLoggedIn { message: String },
    Pending { message: String },
    Expired { message: String },
    Error { message: String },
}

/// Thin wrapper around the official `ncm-cli` binary (auth surface only).
#[derive(Debug, Clone)]
pub struct NcmCli {
    bin: PathBuf,
}

impl NcmCli {
    pub fn discover() -> Result<Self, AuthError> {
        let bin = which_bin(DEFAULT_CLI).ok_or_else(|| {
            AuthError::RefreshFailed(
                "ncm-cli not found on PATH (install @music163/ncm-cli@0.1.7)".to_string(),
            )
        })?;
        Ok(Self { bin })
    }

    pub fn with_bin(bin: PathBuf) -> Self {
        Self { bin }
    }

    pub fn bin_path(&self) -> &Path {
        &self.bin
    }

    pub fn is_available() -> bool {
        which_bin(DEFAULT_CLI).is_some()
    }

    /// Sync AppID/PrivateKey into ncm-cli's encrypted credentials file (mode 0600).
    /// Never passes PrivateKey on argv or logs credential values.
    pub fn sync_app_credentials(&self, app_id: &str, private_key: &str) -> Result<(), AuthError> {
        let config_dir = ncm_config_dir().map_err(|_| AuthError::CredentialsInvalid)?;
        std::fs::create_dir_all(&config_dir).map_err(|_| AuthError::CredentialsInvalid)?;

        let payload = serde_json::json!({
            "appId": app_id,
            "privateKey": private_key,
        });
        let plaintext = serde_json::to_vec(&payload).map_err(|_| AuthError::CredentialsInvalid)?;
        let encrypted = encrypt_credentials(&plaintext).map_err(|_| AuthError::CredentialsInvalid)?;
        let path = config_dir.join(CREDENTIALS_FILE);
        atomic_write_0600(&path, &encrypted).map_err(|_| AuthError::CredentialsInvalid)?;
        info!("Synced app credentials into ncm-cli config (values not logged)");
        Ok(())
    }

    pub async fn login_check(&self) -> Result<LoginCheck, AuthError> {
        let (status, stdout, stderr) = self
            .run(&["login", "--check", "--output", "json"], StdDuration::from_secs(30))
            .await
            .map_err(AuthError::RefreshFailed)?;

        let parsed = parse_json_output(&stdout).or_else(|| parse_json_output(&stderr));
        if let Some(v) = parsed {
            return Ok(classify_login_check(&v, status));
        }

        if status == 0 {
            Ok(LoginCheck::NotLoggedIn {
                message: "login --check returned no JSON".to_string(),
            })
        } else {
            Ok(LoginCheck::Error {
                message: sanitize_cli_message(&stderr.or(stdout)),
            })
        }
    }

    pub async fn start_background_login(&self) -> Result<LoginQr, AuthError> {
        let (_status, stdout, stderr) = self
            .run(
                &["login", "--background", "--output", "json"],
                StdDuration::from_secs(45),
            )
            .await
            .map_err(AuthError::RefreshFailed)?;

        let v = parse_json_output(&stdout)
            .or_else(|| parse_json_output(&stderr))
            .ok_or_else(|| AuthError::RefreshFailed(sanitize_cli_message(&stderr.or(stdout))))?;

        if v.get("success") == Some(&Value::Bool(false))
            && v.get("qrCodeUrl").is_none()
            && v.get("clickableUrl").is_none()
            && v.get("url").is_none()
        {
            let msg = v
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("Failed to start official login");
            return Err(AuthError::RefreshFailed(sanitize_cli_message(&Some(
                msg.to_string(),
            ))));
        }

        let login_url = first_string(&v, &["clickableUrl", "url", "loginUrl", "qrCodeUrl"]);
        let qr_key = first_string(&v, &["unikey", "qrKey", "key", "uniKey"])
            .or_else(|| login_url.clone())
            .unwrap_or_else(|| format!("ncm_login_{}", Utc::now().timestamp()));

        let qr_data_url = if let Some(raw) = first_string(&v, &["qrCodeUrl", "qrDataUrl", "qrcode"])
        {
            if raw.starts_with("data:") {
                raw
            } else {
                qr_svg_data_url(&raw)
            }
        } else if let Some(ref url) = login_url {
            qr_svg_data_url(url)
        } else {
            return Err(AuthError::RefreshFailed(
                "ncm-cli login did not return a QR/login URL".to_string(),
            ));
        };

        Ok(LoginQr {
            qr_data_url,
            qr_key,
            login_url,
            expires_at: Utc::now() + Duration::minutes(5),
            message: first_string(&v, &["message"]),
        })
    }

    pub async fn logout(&self) -> Result<(), AuthError> {
        let (_status, stdout, stderr) = self
            .run(&["logout", "--output", "json"], StdDuration::from_secs(30))
            .await
            .map_err(AuthError::RefreshFailed)?;

        if let Some(v) = parse_json_output(&stdout).or_else(|| parse_json_output(&stderr)) {
            if v.get("success") == Some(&Value::Bool(false)) {
                let msg = first_string(&v, &["message"]).unwrap_or_else(|| "logout failed".into());
                if msg.contains("未登录") || msg.to_lowercase().contains("not login") {
                    return Ok(());
                }
                return Err(AuthError::RefreshFailed(sanitize_cli_message(&Some(msg))));
            }
        }
        Ok(())
    }

    async fn run(
        &self,
        args: &[&str],
        timeout: StdDuration,
    ) -> Result<(i32, Option<String>, Option<String>), String> {
        let mut cmd = Command::new(&self.bin);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        debug!(target: "aloud_official::ncm_cli", args = ?args, "running ncm-cli");

        let child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn ncm-cli: {e}"))?;
        let output = tokio::time::timeout(timeout, child.wait_with_output())
            .await
            .map_err(|_| "ncm-cli timed out".to_string())?
            .map_err(|e| format!("ncm-cli wait failed: {e}"))?;

        let status = output.status.code().unwrap_or(1);
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Ok((
            status,
            nonempty(stdout),
            nonempty(stderr),
        ))
    }
}

fn nonempty(s: String) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn which_bin(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let candidate = dir.join(format!("{name}.exe"));
            if candidate.is_file() {
                return Some(candidate);
            }
            let candidate = dir.join(format!("{name}.cmd"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn ncm_config_dir() -> Result<PathBuf, ()> {
    if let Some(config) = dirs::config_dir() {
        Ok(config.join("ncm-cli"))
    } else {
        let home = dirs::home_dir().ok_or(())?;
        Ok(home.join(".config").join("ncm-cli"))
    }
}

/// Same fingerprint + AES-256-CBC scheme ncm-cli 0.1.7 uses for credentials.enc.json.
fn encrypt_credentials(plaintext: &[u8]) -> Result<Vec<u8>, ()> {
    use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
    use sha2::{Digest, Sha256};

    type Aes256CbcEnc = cbc::Encryptor<aes::Aes256>;

    let fp = credential_fingerprint();
    let d1 = hex::encode(Sha256::digest(fp.as_bytes()));
    let key = Sha256::digest(format!("ncmcli_{}", &d1[..24]).as_bytes());
    let mut iv = [0u8; 16];
    getrandom::getrandom(&mut iv).map_err(|_| ())?;

    let mut buf = vec![0u8; plaintext.len() + 16];
    buf[..plaintext.len()].copy_from_slice(plaintext);
    let encrypted = Aes256CbcEnc::new_from_slices(&key, &iv)
        .map_err(|_| ())?
        .encrypt_padded_mut::<Pkcs7>(&mut buf, plaintext.len())
        .map_err(|_| ())?;

    let body = serde_json::json!({
        "iv": hex::encode(iv),
        "data": hex::encode(encrypted),
    });
    serde_json::to_vec(&body).map_err(|_| ())
}

/// Match Node's `process.platform|process.arch|os.homedir()|os.type()|username|cpus`.
fn credential_fingerprint() -> String {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    let os_type = match std::env::consts::OS {
        "linux" => "Linux",
        "macos" => "Darwin",
        "windows" => "Windows_NT",
        other => other,
    };
    let username = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_else(|_| "unknown".into());
    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    format!(
        "{}|{}|{}|{}|{}|{}",
        platform,
        arch,
        home.display(),
        os_type,
        username,
        cpus
    )
}

fn atomic_write_0600(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&tmp)?.permissions();
        perms.set_mode(0o600);
        std::fs::set_permissions(&tmp, perms)?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn parse_json_output(text: &Option<String>) -> Option<Value> {
    let text = text.as_ref()?;
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        return Some(v);
    }
    let start = text.rfind('{')?;
    serde_json::from_str(&text[start..]).ok()
}

fn classify_login_check(v: &Value, _status: i32) -> LoginCheck {
    let success = v.get("success").and_then(|s| s.as_bool()).unwrap_or(false);
    let message = first_string(v, &["message"]).unwrap_or_default();
    let lower = message.to_lowercase();

    if success {
        return LoginCheck::LoggedIn {
            user: extract_user(v),
        };
    }

    if lower.contains("过期") || lower.contains("expired") {
        return LoginCheck::Expired { message };
    }
    if lower.contains("pending") || lower.contains("等待") || lower.contains("扫码") {
        return LoginCheck::Pending { message };
    }
    if lower.contains("未登录") || lower.contains("not login") || lower.contains("not logged") {
        return LoginCheck::NotLoggedIn { message };
    }
    if message.is_empty() {
        LoginCheck::NotLoggedIn {
            message: "not logged in".into(),
        }
    } else {
        LoginCheck::NotLoggedIn { message }
    }
}

fn extract_user(v: &Value) -> Option<UserInfo> {
    let user = v.get("user").or_else(|| v.get("data")).unwrap_or(v);
    let user_id = first_i64(user, &["userId", "user_id", "id", "accountId"])?;
    let nickname = first_string(user, &["nickname", "nickName", "name", "userName"])
        .unwrap_or_else(|| format!("user_{user_id}"));
    Some(UserInfo {
        user_id,
        nickname,
        avatar_url: first_string(user, &["avatarUrl", "avatar", "avatar_url"]),
        vip_type: first_i64(user, &["vipType", "vip_type"]).unwrap_or(0) as i32,
    })
}

fn first_string(v: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(s) = v.get(*key).and_then(|x| x.as_str()) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn first_i64(v: &Value, keys: &[&str]) -> Option<i64> {
    for key in keys {
        if let Some(n) = v.get(*key).and_then(|x| x.as_i64()) {
            return Some(n);
        }
        if let Some(s) = v.get(*key).and_then(|x| x.as_str()) {
            if let Ok(n) = s.parse::<i64>() {
                return Some(n);
            }
        }
    }
    None
}

fn sanitize_cli_message(msg: &Option<String>) -> String {
    let raw = msg.clone().unwrap_or_else(|| "ncm-cli error".into());
    let mut out = raw;
    for needle in [
        "privateKey",
        "PrivateKey",
        "access_token",
        "refresh_token",
        "Bearer ",
    ] {
        if let Some(idx) = out.find(needle) {
            out = format!("{}[redacted]", &out[..idx]);
            break;
        }
    }
    if let Some(home) = dirs::home_dir() {
        let home_s = home.to_string_lossy();
        out = out.replace(home_s.as_ref(), "~");
    }
    out
}

fn qr_svg_data_url(content: &str) -> String {
    match qrcode::QrCode::new(content.as_bytes()) {
        Ok(code) => {
            let svg = code
                .render::<qrcode::render::svg::Color>()
                .min_dimensions(200, 200)
                .build();
            format!(
                "data:image/svg+xml;base64,{}",
                base64_encode(svg.as_bytes())
            )
        }
        Err(_) => {
            let safe = xml_escape(&content.chars().take(80).collect::<String>());
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="240"><rect width="240" height="240" fill="#f5f5f5"/><text x="120" y="110" text-anchor="middle" font-family="sans-serif" font-size="12" fill="#333">Scan via NetEase app</text><text x="120" y="140" text-anchor="middle" font-family="sans-serif" font-size="9" fill="#666">{safe}</text></svg>"##
            );
            format!(
                "data:image/svg+xml;base64,{}",
                base64_encode(svg.as_bytes())
            )
        }
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_stable_shape() {
        let fp = credential_fingerprint();
        assert_eq!(fp.split('|').count(), 6);
    }

    #[test]
    fn sanitize_redacts_private_key_word() {
        let msg = sanitize_cli_message(&Some("failed privateKey=abc123".into()));
        assert!(msg.contains("[redacted]"));
        assert!(!msg.contains("abc123"));
    }

    #[test]
    fn qr_data_url_roundtrip_smoke() {
        let url = qr_svg_data_url("https://music.163.com/#/login");
        assert!(url.starts_with("data:image/svg+xml;base64,"));
    }

    #[test]
    fn classify_not_logged_in() {
        let v = serde_json::json!({
            "success": false,
            "message": "未登录，请执行 ncm-cli login 完成登录"
        });
        match classify_login_check(&v, 0) {
            LoginCheck::NotLoggedIn { .. } => {}
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn encrypt_credentials_produces_json() {
        let blob = encrypt_credentials(br#"{"appId":"a","privateKey":"b"}"#).unwrap();
        let v: Value = serde_json::from_slice(&blob).unwrap();
        assert!(v.get("iv").and_then(|x| x.as_str()).is_some());
        assert!(v.get("data").and_then(|x| x.as_str()).is_some());
    }
}
