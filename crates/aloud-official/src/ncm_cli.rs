//! Official NetEase path via `@music163/ncm-cli` only.
//!
//! Login / logout / login-check and official play controls (play / pause /
//! resume / stop / volume / state) go through this CLI. Default player is mpv
//! (owned by ncm-cli's PlayerDaemon). Aloud owns the UX controls via `/v1`.
//!
//! HARD CONSTRAINTS:
//! - Personal developer apps must not call Open Platform HTTP APIs directly.
//! - Never put PrivateKey / tokens on argv or in logs.
//! - No orpheus / NeteaseMusic.app GUI.
//! - Do not invent mpv wrapper scripts; do not embed mpv in the Aloud window.

use aloud_types::{
    AuthError, OfficialPlaylist, OfficialPlaylistKind, OfficialTrack, PlaybackError, TrackId,
    TrackLyricsResponse, UserInfo,
};
use crate::playability::evaluate_playability;
use chrono::{Duration, Utc};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration as StdDuration;
use tokio::process::Command;
use tracing::{debug, info};

const DEFAULT_CLI: &str = "ncm-cli";
const CREDENTIALS_FILE: &str = "credentials.enc.json";
const CONFIG_FILE: &str = "config.json";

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

/// Parsed `ncm-cli state --output json` snapshot (no stream URLs / secrets).
#[derive(Debug, Clone, Default)]
pub struct CliPlayerState {
    pub status: String,
    pub position_secs: f64,
    pub duration_secs: Option<f64>,
    pub volume: Option<f64>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub encrypted_id: Option<String>,
    pub original_id: Option<i64>,
}

/// Thin wrapper around the official `ncm-cli` binary (auth + play controls).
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

    /// Ensure ncm-cli's config selects mpv (never orpheus / NetEase GUI).
    /// Writes `config.json` only — no credentials on argv.
    pub fn ensure_player_mpv(&self) -> Result<(), PlaybackError> {
        let config_dir = ncm_config_dir().map_err(|_| {
            PlaybackError::ServiceUnavailable("ncm-cli config dir unavailable".into())
        })?;
        std::fs::create_dir_all(&config_dir).map_err(|e| {
            PlaybackError::ServiceUnavailable(format!("ncm-cli config dir: {e}"))
        })?;

        let path = config_dir.join(CONFIG_FILE);
        let mut obj = if path.exists() {
            let bytes = std::fs::read(&path).unwrap_or_default();
            serde_json::from_slice::<Value>(&bytes).unwrap_or_else(|_| serde_json::json!({}))
        } else {
            serde_json::json!({})
        };
        if !obj.is_object() {
            obj = serde_json::json!({});
        }
        if let Some(map) = obj.as_object_mut() {
            map.insert("player".into(), Value::String("mpv".into()));
        }
        let bytes = serde_json::to_vec_pretty(&obj).map_err(|e| {
            PlaybackError::ServiceUnavailable(format!("config serialize: {e}"))
        })?;
        atomic_write_0600(&path, &bytes).map_err(|e| {
            PlaybackError::ServiceUnavailable(format!("config write: {e}"))
        })?;
        debug!(target: "aloud_official::ncm_cli", "ensured ncm-cli player=mpv");
        Ok(())
    }

    /// Play a single song via official CLI (ncm-cli starts its own headless mpv).
    pub async fn play_song(
        &self,
        encrypted_id: &str,
        original_id: i64,
    ) -> Result<(), PlaybackError> {
        self.ensure_player_mpv()?;
        let original = original_id.to_string();
        let (status, stdout, stderr) = self
            .run(
                &[
                    "play",
                    "--song",
                    "--encrypted-id",
                    encrypted_id,
                    "--original-id",
                    &original,
                    "--output",
                    "json",
                ],
                StdDuration::from_secs(60),
            )
            .await
            .map_err(|e| PlaybackError::ServiceUnavailable(sanitize_cli_message(&Some(e))))?;

        if let Some(v) = parse_json_output(&stdout).or_else(|| parse_json_output(&stderr)) {
            if v.get("success") == Some(&Value::Bool(false)) {
                let msg = first_string(&v, &["message", "error", "reason"])
                    .unwrap_or_else(|| "ncm-cli play failed".into());
                return Err(classify_play_failure(&msg));
            }
        } else if status != 0 {
            return Err(PlaybackError::ServiceUnavailable(sanitize_cli_message(
                &stderr.or(stdout),
            )));
        }

        info!(
            target: "aloud_official::ncm_cli",
            encrypted_id_len = encrypted_id.len(),
            "ncm-cli play --song accepted"
        );
        Ok(())
    }

    pub async fn pause(&self) -> Result<(), PlaybackError> {
        self.control_ok(&["pause", "--output", "json"]).await
    }

    pub async fn resume(&self) -> Result<(), PlaybackError> {
        self.control_ok(&["resume", "--output", "json"]).await
    }

    pub async fn stop(&self) -> Result<(), PlaybackError> {
        self.control_ok(&["stop", "--output", "json"]).await
    }

    /// Volume level 0–100 (ncm-cli scale).
    pub async fn volume(&self, level: u8) -> Result<(), PlaybackError> {
        let level = level.min(100).to_string();
        self.control_ok(&["volume", &level, "--output", "json"])
            .await
    }

    /// Official next track (`ncm-cli next`).
    pub async fn next(&self) -> Result<(), PlaybackError> {
        self.control_ok(&["next", "--output", "json"]).await
    }

    /// Official previous track (`ncm-cli prev`).
    pub async fn prev(&self) -> Result<(), PlaybackError> {
        self.control_ok(&["prev", "--output", "json"]).await
    }

    /// Official seek (`ncm-cli seek <seconds>`). Present in `ncm-cli commands`.
    pub async fn seek_seconds(&self, seconds: f64) -> Result<(), PlaybackError> {
        let secs = if seconds.is_finite() && seconds >= 0.0 {
            format!("{:.3}", seconds)
        } else {
            return Err(PlaybackError::ServiceUnavailable(
                "Invalid seek position".into(),
            ));
        };
        self.control_ok(&["seek", &secs, "--output", "json"]).await
    }

    /// Append a song to the official ncm-cli queue.
    pub async fn queue_add_song(
        &self,
        encrypted_id: &str,
        original_id: i64,
    ) -> Result<(), PlaybackError> {
        let original = original_id.to_string();
        self.control_ok(&[
            "queue",
            "add",
            "--encrypted-id",
            encrypted_id,
            "--original-id",
            &original,
            "--output",
            "json",
        ])
        .await
    }

    /// Clear the official ncm-cli queue (`ncm-cli queue clear`).
    pub async fn queue_clear(&self) -> Result<(), PlaybackError> {
        self.control_ok(&["queue", "clear", "--output", "json"])
            .await
    }

    /// Official catalog search: `ncm-cli search song --keyword … --userInput …`.
    ///
    /// Requires a logged-in ncm-cli session (dynamic command tree). Returns parsed
    /// tracks with playability already evaluated from official fields.
    pub async fn search_songs(
        &self,
        keyword: &str,
        limit: u32,
        offset: u32,
    ) -> Result<(Vec<OfficialTrack>, u32), PlaybackError> {
        let keyword = keyword.trim();
        if keyword.is_empty() {
            return Err(PlaybackError::ServiceUnavailable(
                "Search query is required".into(),
            ));
        }

        // Intent summary for ncm-cli (no secrets). Keep short.
        let user_input = format!("搜索歌曲 {}", truncate_chars(keyword, 40));
        let limit_s = limit.clamp(1, 100).to_string();
        let offset_s = offset.to_string();

        // Prefer documented flags; some builds also accept --limit/--offset.
        let (status, stdout, stderr) = self
            .run(
                &[
                    "search",
                    "song",
                    "--keyword",
                    keyword,
                    "--userInput",
                    &user_input,
                    "--output",
                    "json",
                    "--limit",
                    &limit_s,
                    "--offset",
                    &offset_s,
                ],
                StdDuration::from_secs(45),
            )
            .await
            .map_err(|e| PlaybackError::ServiceUnavailable(sanitize_cli_message(&Some(e))))?;

        // Retry without limit/offset if the build rejects unknown options.
        let (status, stdout, stderr) = if status != 0
            && stderr
                .as_deref()
                .or(stdout.as_deref())
                .is_some_and(|m| {
                    let l = m.to_lowercase();
                    l.contains("unknown option") || l.contains("unknown command")
                })
        {
            // If the whole `search` command is missing, surface clearly.
            if stderr
                .as_deref()
                .or(stdout.as_deref())
                .is_some_and(|m| m.to_lowercase().contains("unknown command"))
            {
                return Err(PlaybackError::ServiceUnavailable(
                    "ncm-cli search is unavailable (login and use @music163/ncm-cli with search enabled)"
                        .into(),
                ));
            }
            self.run(
                &[
                    "search",
                    "song",
                    "--keyword",
                    keyword,
                    "--userInput",
                    &user_input,
                    "--output",
                    "json",
                ],
                StdDuration::from_secs(45),
            )
            .await
            .map_err(|e| PlaybackError::ServiceUnavailable(sanitize_cli_message(&Some(e))))?
        } else {
            (status, stdout, stderr)
        };

        let v = parse_json_output(&stdout)
            .or_else(|| parse_json_output(&stderr))
            .ok_or_else(|| {
                PlaybackError::ServiceUnavailable(sanitize_cli_message(
                    &stderr.clone().or(stdout.clone()),
                ))
            })?;

        if v.get("success") == Some(&Value::Bool(false)) {
            let msg = first_string(&v, &["message", "error", "reason"])
                .unwrap_or_else(|| "ncm-cli search failed".into());
            return Err(PlaybackError::ServiceUnavailable(sanitize_cli_message(
                &Some(msg),
            )));
        }

        if status != 0 && v.get("songs").is_none() && v.get("data").is_none() {
            return Err(PlaybackError::ServiceUnavailable(sanitize_cli_message(
                &stderr.or(stdout),
            )));
        }

        let (tracks, total) = parse_search_tracks(&v, limit);
        Ok((tracks, total))
    }

    /// User-created playlists (`ncm-cli playlist created`). Login-gated dynamic command.
    pub async fn playlist_created(&self) -> Result<Vec<OfficialPlaylist>, PlaybackError> {
        let v = self
            .run_catalog_json(
                &[
                    "playlist",
                    "created",
                    "--userInput",
                    "列出我创建的歌单",
                    "--output",
                    "json",
                ],
                "playlist created",
            )
            .await?;
        Ok(parse_playlists(&v, OfficialPlaylistKind::Created))
    }

    /// User-collected playlists (`ncm-cli playlist collected`). Login-gated dynamic command.
    pub async fn playlist_collected(&self) -> Result<Vec<OfficialPlaylist>, PlaybackError> {
        let v = self
            .run_catalog_json(
                &[
                    "playlist",
                    "collected",
                    "--userInput",
                    "列出我收藏的歌单",
                    "--output",
                    "json",
                ],
                "playlist collected",
            )
            .await?;
        Ok(parse_playlists(&v, OfficialPlaylistKind::Collected))
    }

    /// Playlist tracks (`ncm-cli playlist tracks --playlistId`). Login-gated dynamic command.
    pub async fn playlist_tracks(
        &self,
        playlist_id: &str,
    ) -> Result<Vec<OfficialTrack>, PlaybackError> {
        let playlist_id = playlist_id.trim();
        if playlist_id.is_empty() {
            return Err(PlaybackError::ServiceUnavailable(
                "Playlist id is required".into(),
            ));
        }
        let user_input = format!("获取歌单 {} 曲目", truncate_chars(playlist_id, 24));
        let v = self
            .run_catalog_json(
                &[
                    "playlist",
                    "tracks",
                    "--playlistId",
                    playlist_id,
                    "--userInput",
                    &user_input,
                    "--output",
                    "json",
                ],
                "playlist tracks",
            )
            .await?;
        let (tracks, _) = parse_search_tracks(&v, 500);
        Ok(tracks)
    }

    /// Daily recommend (`ncm-cli recommend daily`). Login-gated dynamic command.
    pub async fn recommend_daily(&self) -> Result<Vec<OfficialTrack>, PlaybackError> {
        let v = self
            .run_catalog_json(
                &[
                    "recommend",
                    "daily",
                    "--userInput",
                    "获取每日推荐",
                    "--output",
                    "json",
                ],
                "recommend daily",
            )
            .await?;
        let (tracks, _) = parse_search_tracks(&v, 50);
        Ok(tracks)
    }

    /// Track lyrics (`ncm-cli song lyric --songId`). Official product page documents this shape.
    pub async fn song_lyric(&self, song_id: &str) -> Result<TrackLyricsResponse, PlaybackError> {
        let song_id = song_id.trim();
        if song_id.is_empty() {
            return Err(PlaybackError::ServiceUnavailable(
                "Song id is required for lyrics".into(),
            ));
        }
        let user_input = format!("获取歌词 {}", truncate_chars(song_id, 24));
        let v = self
            .run_catalog_json(
                &[
                    "song",
                    "lyric",
                    "--songId",
                    song_id,
                    "--userInput",
                    &user_input,
                    "--output",
                    "json",
                ],
                "song lyric",
            )
            .await?;
        Ok(parse_lyrics(&v, song_id))
    }

    /// Run a login-gated catalog command and parse JSON (no secrets on argv).
    async fn run_catalog_json(
        &self,
        args: &[&str],
        label: &str,
    ) -> Result<Value, PlaybackError> {
        let (status, stdout, stderr) = self
            .run(args, StdDuration::from_secs(45))
            .await
            .map_err(|e| PlaybackError::ServiceUnavailable(sanitize_cli_message(&Some(e))))?;

        if status != 0 {
            let msg = stderr.clone().or(stdout.clone()).unwrap_or_default();
            let lower = msg.to_lowercase();
            if lower.contains("unknown command") {
                return Err(PlaybackError::ServiceUnavailable(format!(
                    "ncm-cli {label} is unavailable (login so dynamic commands register; use @music163/ncm-cli)"
                )));
            }
        }

        let v = parse_json_output(&stdout)
            .or_else(|| parse_json_output(&stderr))
            .ok_or_else(|| {
                PlaybackError::ServiceUnavailable(sanitize_cli_message(
                    &stderr.clone().or(stdout.clone()),
                ))
            })?;

        if v.get("success") == Some(&Value::Bool(false)) {
            let msg = first_string(&v, &["message", "error", "reason"])
                .unwrap_or_else(|| format!("ncm-cli {label} failed"));
            return Err(PlaybackError::ServiceUnavailable(sanitize_cli_message(
                &Some(msg),
            )));
        }

        if status != 0
            && v.get("data").is_none()
            && v.get("playlists").is_none()
            && v.get("songs").is_none()
            && v.get("tracks").is_none()
            && v.get("lrc").is_none()
            && v.get("lyric").is_none()
            && v.get("lyrics").is_none()
        {
            return Err(PlaybackError::ServiceUnavailable(sanitize_cli_message(
                &stderr.or(stdout),
            )));
        }

        Ok(v)
    }

    pub async fn player_state(&self) -> Result<CliPlayerState, PlaybackError> {
        let (status, stdout, stderr) = self
            .run(&["state", "--output", "json"], StdDuration::from_secs(15))
            .await
            .map_err(|e| PlaybackError::ServiceUnavailable(sanitize_cli_message(&Some(e))))?;

        let v = parse_json_output(&stdout)
            .or_else(|| parse_json_output(&stderr))
            .ok_or_else(|| {
                if status != 0 {
                    PlaybackError::ServiceUnavailable(sanitize_cli_message(&stderr.or(stdout)))
                } else {
                    PlaybackError::ServiceUnavailable("ncm-cli state returned no JSON".into())
                }
            })?;

        if v.get("success") == Some(&Value::Bool(false)) {
            let msg = first_string(&v, &["message"]).unwrap_or_else(|| "state failed".into());
            return Err(PlaybackError::ServiceUnavailable(sanitize_cli_message(
                &Some(msg),
            )));
        }

        Ok(parse_cli_player_state(&v))
    }

    async fn control_ok(&self, args: &[&str]) -> Result<(), PlaybackError> {
        let (status, stdout, stderr) = self
            .run(args, StdDuration::from_secs(30))
            .await
            .map_err(|e| PlaybackError::ServiceUnavailable(sanitize_cli_message(&Some(e))))?;

        if let Some(v) = parse_json_output(&stdout).or_else(|| parse_json_output(&stderr)) {
            if v.get("success") == Some(&Value::Bool(false)) {
                let msg = first_string(&v, &["message", "error"])
                    .unwrap_or_else(|| format!("ncm-cli {} failed", args.first().unwrap_or(&"")));
                return Err(PlaybackError::ServiceUnavailable(sanitize_cli_message(
                    &Some(msg),
                )));
            }
            return Ok(());
        }
        if status != 0 {
            return Err(PlaybackError::ServiceUnavailable(sanitize_cli_message(
                &stderr.or(stdout),
            )));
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
    // Same resolution as mpv health/teardown: prefer live ~/.config/ncm-cli
    // (ncm-cli's real XDG path on macOS), not Application Support alone.
    crate::mpv::ncm_config_dir().ok_or(())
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
        "http://",
        "https://",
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

fn classify_play_failure(message: &str) -> PlaybackError {
    let lower = message.to_lowercase();
    if lower.contains("不可播")
        || lower.contains("unplayable")
        || lower.contains("no copyright")
        || lower.contains("版权")
        || lower.contains("playflag")
        || lower.contains("visible")
    {
        return PlaybackError::TrackUnavailable(sanitize_cli_message(&Some(message.to_string())));
    }
    if lower.contains("未登录") || lower.contains("not login") || lower.contains("not logged") {
        return PlaybackError::ServiceUnavailable("Not logged in".into());
    }
    PlaybackError::ServiceUnavailable(sanitize_cli_message(&Some(message.to_string())))
}

fn parse_cli_player_state(v: &Value) -> CliPlayerState {
    let state = v.get("state").unwrap_or(v);
    let current = state
        .get("current")
        .or_else(|| state.get("track"))
        .or_else(|| state.get("song"))
        .or_else(|| v.get("current"))
        .unwrap_or(state);

    let status = first_string(state, &["status", "state", "playState", "playbackState"])
        .or_else(|| first_string(v, &["status"]))
        .unwrap_or_else(|| "stopped".into())
        .to_lowercase();

    let position_secs = first_f64(state, &["position", "positionSecs", "currentTime", "time"])
        .or_else(|| first_f64(v, &["position"]))
        .unwrap_or(0.0);
    // ncm-cli may report position in ms when value is large.
    let position_secs = if position_secs > 10_000.0 {
        position_secs / 1000.0
    } else {
        position_secs
    };

    let duration_secs = first_f64(state, &["duration", "durationSecs", "length"])
        .or_else(|| first_f64(current, &["duration", "durationSecs", "dt"]))
        .map(|d| if d > 10_000.0 { d / 1000.0 } else { d });

    let volume = first_f64(state, &["volume", "vol"]);

    CliPlayerState {
        status,
        position_secs,
        duration_secs,
        volume,
        title: first_string(current, &["title", "name", "songName"]),
        artist: first_string(current, &["artist", "artists", "arName", "singer"]),
        encrypted_id: first_string(
            current,
            &["encryptedId", "encrypted_id", "id", "songId"],
        )
        .filter(|s| s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit())),
        original_id: first_i64(current, &["originalId", "original_id", "id", "songId"]),
    }
}

fn first_f64(v: &Value, keys: &[&str]) -> Option<f64> {
    for key in keys {
        if let Some(n) = v.get(*key).and_then(|x| x.as_f64()) {
            return Some(n);
        }
        if let Some(n) = v.get(*key).and_then(|x| x.as_i64()) {
            return Some(n as f64);
        }
        if let Some(s) = v.get(*key).and_then(|x| x.as_str()) {
            if let Ok(n) = s.parse::<f64>() {
                return Some(n);
            }
        }
    }
    None
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn parse_search_tracks(v: &Value, limit: u32) -> (Vec<OfficialTrack>, u32) {
    let items = extract_song_array(v);
    // Live ncm-cli 0.1.7 search envelope: { code, data: { recordCount, records } }.
    let total = first_i64(v, &["total", "songCount", "count", "recordCount"])
        .or_else(|| {
            v.get("data").and_then(|d| {
                first_i64(d, &["recordCount", "total", "songCount", "count"])
            })
        })
        .unwrap_or(items.len() as i64)
        .max(0) as u32;

    let mut tracks = Vec::new();
    for item in items.into_iter().take(limit.max(1) as usize) {
        if let Some(track) = parse_official_track(&item) {
            tracks.push(track);
        }
    }
    let n = tracks.len() as u32;
    (tracks, total.max(n))
}

fn extract_song_array(v: &Value) -> Vec<Value> {
    for key in ["songs", "tracks", "list", "items", "result"] {
        if let Some(arr) = v.get(key).and_then(|x| x.as_array()) {
            return arr.clone();
        }
    }
    if let Some(data) = v.get("data") {
        for key in ["songs", "tracks", "list", "items", "records"] {
            if let Some(arr) = data.get(key).and_then(|x| x.as_array()) {
                return arr.clone();
            }
        }
        if let Some(arr) = data.as_array() {
            return arr.clone();
        }
    }
    if let Some(arr) = v.as_array() {
        return arr.clone();
    }
    Vec::new()
}

pub fn parse_official_track(item: &Value) -> Option<OfficialTrack> {
    let encrypted_id = first_string(
        item,
        &["encryptedId", "encrypted_id", "id", "songId", "song_id"],
    )
    .filter(|s| s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit()))
    .or_else(|| {
        // Some payloads nest ids.
        item.get("id")
            .and_then(|id| first_string(id, &["encryptedId", "encrypted_id"]))
    })?;

    let original_id = first_i64(
        item,
        &["originalId", "original_id", "songId", "song_id", "id"],
    )
    .filter(|n| *n > 0 && *n < 10_000_000_000)
    .or_else(|| {
        item.get("id")
            .and_then(|id| first_i64(id, &["originalId", "original_id", "id"]))
    })
    .unwrap_or(0);

    let title = first_string(item, &["title", "name", "songName", "song_name"])
        .unwrap_or_default();
    let artist = extract_artist(item);
    let album = first_string(item, &["album", "albumName", "album_name"]).or_else(|| {
        item.get("album")
            .and_then(|a| first_string(a, &["name", "title"]))
    });

    let duration_ms = first_i64(item, &["durationMs", "duration_ms", "dt", "duration"])
        .map(|d| {
            // CLI sometimes reports seconds.
            if d > 0 && d < 10_000 {
                (d as u64) * 1000
            } else {
                d.max(0) as u64
            }
        })
        .unwrap_or(0);

    // Live track objects expose coverImgUrl (playlist summaries already mapped this).
    let cover_url = first_string(
        item,
        &[
            "coverUrl",
            "cover_url",
            "coverImgUrl",
            "albumPic",
            "picUrl",
            "cover",
        ],
    )
    .filter(|u| !u.is_empty());
    // Never pass through raw stream URLs if a cover field was mislabeled.
    let cover_url = cover_url.filter(|u| {
        let lower = u.to_lowercase();
        !lower.contains("/song/media") && !lower.contains("stream")
    });

    let (playable, unavailable_reason) = evaluate_playability(item);

    let aliases = item
        .get("alias")
        .or_else(|| item.get("aliases"))
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty());

    Some(OfficialTrack {
        id: TrackId::new(encrypted_id, original_id),
        title,
        artist,
        album,
        duration_ms,
        cover_url,
        playable,
        unavailable_reason,
        aliases,
    })
}

fn parse_playlists(v: &Value, kind: OfficialPlaylistKind) -> Vec<OfficialPlaylist> {
    let mut out = Vec::new();
    for item in extract_playlist_array(v) {
        if let Some(p) = parse_official_playlist(&item, kind) {
            out.push(p);
        }
    }
    out
}

fn extract_playlist_array(v: &Value) -> Vec<Value> {
    for key in ["playlists", "playlist", "list", "items", "records", "data"] {
        if let Some(arr) = v.get(key).and_then(|x| x.as_array()) {
            return arr.clone();
        }
    }
    if let Some(data) = v.get("data") {
        for key in ["playlists", "playlist", "list", "items", "records"] {
            if let Some(arr) = data.get(key).and_then(|x| x.as_array()) {
                return arr.clone();
            }
        }
        if let Some(arr) = data.as_array() {
            return arr.clone();
        }
    }
    if let Some(arr) = v.as_array() {
        return arr.clone();
    }
    Vec::new()
}

fn parse_official_playlist(item: &Value, kind: OfficialPlaylistKind) -> Option<OfficialPlaylist> {
    let id = first_string(
        item,
        &[
            "encryptedId",
            "encrypted_id",
            "playlistId",
            "playlist_id",
            "id",
        ],
    )
    .or_else(|| {
        item.get("id")
            .and_then(|id| first_string(id, &["encryptedId", "encrypted_id", "id"]))
    })
    .filter(|s| !s.is_empty())?;

    let name = first_string(item, &["name", "title", "playlistName", "playlist_name"])
        .unwrap_or_else(|| "Untitled playlist".into());

    let track_count = first_i64(
        item,
        &["trackCount", "track_count", "songCount", "song_count", "count"],
    )
    .map(|n| n.max(0) as u32);

    let cover_url = first_string(
        item,
        &["coverUrl", "cover_url", "coverImgUrl", "picUrl", "cover"],
    )
    .filter(|u| {
        let lower = u.to_lowercase();
        !u.is_empty() && !lower.contains("stream") && !lower.contains("/song/media")
    });

    // Live playlists include creatorNickName; plain "creator" is often empty.
    let creator = first_string(
        item,
        &["creatorNickName", "creator", "nickname", "userName", "owner"],
    )
    .or_else(|| {
        item.get("creator")
            .and_then(|c| first_string(c, &["nickname", "name", "userName"]))
    });

    Some(OfficialPlaylist {
        id,
        name,
        kind,
        track_count,
        cover_url,
        creator,
    })
}

fn parse_lyrics(v: &Value, track_id: &str) -> TrackLyricsResponse {
    // Live envelope: data.lyric (scrolling), data.transLyric (translation),
    // data.txtLyric (non-scrolling). Prefer lyric; txtLyric only when lyric is empty.
    let lyrics = first_string(
        v,
        &["lyrics", "lyric", "lrc", "lrcContent", "lrc_content", "text"],
    )
    .or_else(|| {
        v.get("data")
            .and_then(|d| first_string(d, &["lyrics", "lyric", "lrc", "lrcContent", "text"]))
    })
    .or_else(|| {
        v.get("lrc")
            .and_then(|d| first_string(d, &["lyric", "lyrics", "text"]))
    })
    .or_else(|| first_string(v, &["txtLyric"]))
    .or_else(|| v.get("data").and_then(|d| first_string(d, &["txtLyric"])))
    .unwrap_or_default();

    let translated_lyrics = first_string(
        v,
        &[
            "translatedLyrics",
            "translated_lyrics",
            "transLyric",
            "tlyric",
            "translatedLyric",
        ],
    )
    .or_else(|| {
        v.get("data").and_then(|d| {
            first_string(
                d,
                &[
                    "translatedLyrics",
                    "transLyric",
                    "tlyric",
                    "translatedLyric",
                    "translated",
                ],
            )
        })
    })
    .or_else(|| {
        v.get("tlyric")
            .and_then(|d| first_string(d, &["lyric", "lyrics", "text"]))
    })
    .filter(|s| !s.is_empty());

    TrackLyricsResponse {
        track_id: track_id.to_string(),
        lyrics,
        translated_lyrics,
    }
}

fn extract_artist(item: &Value) -> String {
    if let Some(s) = first_string(item, &["artist", "artists", "arName", "singer"]) {
        if !s.starts_with('[') {
            return s;
        }
    }
    if let Some(arr) = item
        .get("artists")
        .or_else(|| item.get("ar"))
        .and_then(|x| x.as_array())
    {
        let names: Vec<String> = arr
            .iter()
            .filter_map(|a| first_string(a, &["name", "nickname", "artistName"]))
            .collect();
        if !names.is_empty() {
            return names.join(" / ");
        }
    }
    String::new()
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
    fn parse_playlist_summary() {
        let v = serde_json::json!({
            "playlists": [{
                "id": "12345",
                "name": "跑步",
                "trackCount": 12,
                "coverUrl": "https://example.com/cover.jpg"
            }]
        });
        let list = parse_playlists(&v, OfficialPlaylistKind::Created);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "12345");
        assert_eq!(list[0].name, "跑步");
        assert_eq!(list[0].track_count, Some(12));
    }

    #[test]
    fn parse_playlist_maps_creator_nick_name() {
        // Live ncm-cli playlist objects: creator empty, creatorNickName set.
        let v = serde_json::json!({
            "code": 200,
            "data": {
                "records": [{
                    "encryptedId": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "name": "晨跑歌单",
                    "trackCount": 8,
                    "coverImgUrl": "https://example.com/pl-cover.jpg",
                    "creator": "",
                    "creatorNickName": "ExampleUser"
                }]
            }
        });
        let list = parse_playlists(&v, OfficialPlaylistKind::Created);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].creator.as_deref(), Some("ExampleUser"));
        assert_eq!(
            list[0].cover_url.as_deref(),
            Some("https://example.com/pl-cover.jpg")
        );
    }

    #[test]
    fn parse_lyrics_lrc_shape() {
        let v = serde_json::json!({
            "lrc": { "lyric": "[00:01.00] hello" },
            "tlyric": { "lyric": "[00:01.00] 你好" }
        });
        let lyrics = parse_lyrics(&v, "abc");
        assert!(lyrics.lyrics.contains("hello"));
        assert_eq!(lyrics.translated_lyrics.as_deref(), Some("[00:01.00] 你好"));
    }

    #[test]
    fn parse_lyrics_official_data_envelope() {
        // Live: data.lyric, data.transLyric, data.txtLyric.
        let v = serde_json::json!({
            "code": 200,
            "data": {
                "lyric": "[00:01.00] scrolling line",
                "transLyric": "[00:01.00] translated line",
                "txtLyric": "plain non-scrolling"
            }
        });
        let lyrics = parse_lyrics(&v, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert_eq!(lyrics.lyrics, "[00:01.00] scrolling line");
        assert_eq!(
            lyrics.translated_lyrics.as_deref(),
            Some("[00:01.00] translated line")
        );
    }

    #[test]
    fn parse_lyrics_txt_lyric_fallback_when_lyric_empty() {
        let v = serde_json::json!({
            "code": 200,
            "data": {
                "lyric": "",
                "transLyric": null,
                "txtLyric": "plain lyrics only"
            }
        });
        let lyrics = parse_lyrics(&v, "cccccccccccccccccccccccccccccccc");
        assert_eq!(lyrics.lyrics, "plain lyrics only");
        assert!(lyrics.translated_lyrics.is_none());
    }

    #[test]
    fn encrypt_credentials_produces_json() {
        let blob = encrypt_credentials(br#"{"appId":"a","privateKey":"b"}"#).unwrap();
        let v: Value = serde_json::from_slice(&blob).unwrap();
        assert!(v.get("iv").and_then(|x| x.as_str()).is_some());
        assert!(v.get("data").and_then(|x| x.as_str()).is_some());
    }

    #[test]
    fn parse_state_stopped_snapshot() {
        let v = serde_json::json!({
            "success": true,
            "state": {
                "status": "stopped",
                "position": 0,
                "volume": null,
                "currentIndex": 0,
                "queueLength": 0
            }
        });
        let s = parse_cli_player_state(&v);
        assert_eq!(s.status, "stopped");
        assert_eq!(s.position_secs, 0.0);
    }

    #[test]
    fn sanitize_redacts_urls() {
        let msg = sanitize_cli_message(&Some("fail https://music.163.com/song/media/outer/url".into()));
        assert!(msg.contains("[redacted]"));
        assert!(!msg.contains("music.163.com"));
    }

    #[test]
    fn parse_search_playlist_daily_list_signals_are_advisory_not_entitlement() {
        // Same parser for search / playlist tracks / daily recommend. List
        // visible=false remains an advisory OfficialTrack.playable signal —
        // play/queue endpoints must still attempt ncm-cli play (covered in
        // aloud-core official_player tests).
        let item = serde_json::json!({
            "encryptedId": "563CB2ED085B5CBE6C8776A20DFF9991",
            "originalId": 1847219367,
            "title": "Beautiful",
            "artist": "THOME",
            "duration": 200000,
            "visible": false,
            "playFlag": false,
            "plLevel": "none",
            "userMaxBr": 0
        });
        let track = parse_official_track(&item).unwrap();
        assert!(!track.playable);
        assert!(track.unavailable_reason.is_some());
        assert_eq!(track.id.original_id, 1847219367);
    }

    #[test]
    fn parse_search_track_playable_baseline() {
        let item = serde_json::json!({
            "id": "563CB2ED085B5CBE6C8776A20DFF9991",
            "originalId": 1847219367,
            "name": "Beautiful",
            "artists": [{"name": "THOME"}],
            "duration": 200,
            "visible": true,
            "playFlag": true,
            "plLevel": "standard",
            "freeTrailFlag": false
        });
        let track = parse_official_track(&item).unwrap();
        assert!(track.playable);
        assert_eq!(track.duration_ms, 200_000);
        assert_eq!(track.artist, "THOME");
    }

    #[test]
    fn parse_official_track_maps_cover_img_url() {
        // Live search / daily / playlist-track objects use coverImgUrl.
        let item = serde_json::json!({
            "encryptedId": "563CB2ED085B5CBE6C8776A20DFF9991",
            "originalId": 1847219367,
            "name": "Beautiful",
            "artists": [{"name": "THOME"}],
            "duration": 200000,
            "coverImgUrl": "https://example.com/track-cover.jpg",
            "visible": true,
            "playFlag": true,
            "plLevel": "standard",
            "freeTrailFlag": false
        });
        let track = parse_official_track(&item).unwrap();
        assert_eq!(
            track.cover_url.as_deref(),
            Some("https://example.com/track-cover.jpg")
        );
        assert!(track.playable);
    }

    #[test]
    fn parse_search_uses_data_record_count_for_total() {
        // Live envelope: { code, data: { recordCount, records } }.
        // Without recordCount, total collapses to page size and hasMore stays false.
        let v = serde_json::json!({
            "code": 200,
            "data": {
                "recordCount": 305,
                "records": [
                    {
                        "encryptedId": "563CB2ED085B5CBE6C8776A20DFF9991",
                        "originalId": 1847219367,
                        "name": "Beautiful",
                        "artists": [{"name": "THOME"}],
                        "duration": 200000,
                        "coverImgUrl": "https://example.com/a.jpg",
                        "visible": true,
                        "playFlag": true,
                        "plLevel": "standard",
                        "freeTrailFlag": false
                    },
                    {
                        "encryptedId": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        "originalId": 1,
                        "name": "Other",
                        "artists": [{"name": "X"}],
                        "duration": 100000,
                        "coverImgUrl": "https://example.com/b.jpg",
                        "visible": true,
                        "playFlag": true,
                        "plLevel": "standard",
                        "freeTrailFlag": false
                    }
                ]
            }
        });
        let (tracks, total) = parse_search_tracks(&v, 2);
        assert_eq!(tracks.len(), 2);
        assert_eq!(total, 305);
        assert_eq!(
            tracks[0].cover_url.as_deref(),
            Some("https://example.com/a.jpg")
        );
        // Mimic CatalogSearchResponse has_more: offset 0 + page < total.
        let has_more = (0u64 + tracks.len() as u64) < total as u64;
        assert!(has_more);
    }
}
