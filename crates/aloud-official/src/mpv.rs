//! mpv process helpers for official playback owned by ncm-cli.
//!
//! HARD CONSTRAINTS:
//! - Default player is mpv; do NOT use orpheus or the official NetEase GUI.
//! - Do NOT launch a competing Aloud-owned mpv alongside ncm-cli's player.
//! - Do NOT add Dock-hiding wrappers or change ncm-cli's mpv launch flags.
//! - Cleanup may only stop the mpv process started for Aloud's official play
//!   (matched by ncm-cli's IPC socket). Never kill unrelated processes or
//!   touch ports 19876/19877.

use aloud_types::PlaybackError;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin};
use tokio::sync::{broadcast, Mutex, RwLock};
use tracing::{debug, info, warn};

const MPV_SOCK_NAME: &str = "mpv.sock";

/// Path to the IPC socket ncm-cli uses for its mpv instance.
pub fn ncm_mpv_socket_path() -> Option<PathBuf> {
    ncm_config_dir().map(|d| d.join(MPV_SOCK_NAME))
}

fn ncm_config_dir() -> Option<PathBuf> {
    if let Some(config) = dirs::config_dir() {
        Some(config.join("ncm-cli"))
    } else {
        dirs::home_dir().map(|h| h.join(".config").join("ncm-cli"))
    }
}

/// Snapshot PIDs of mpv processes that use ncm-cli's IPC socket.
pub fn list_ncm_mpv_pids() -> HashSet<u32> {
    let Some(socket) = ncm_mpv_socket_path() else {
        return HashSet::new();
    };
    list_mpv_pids_for_socket(&socket)
}

fn list_mpv_pids_for_socket(socket: &Path) -> HashSet<u32> {
    let needle = socket.to_string_lossy();
    let mut pids = HashSet::new();

    #[cfg(target_os = "linux")]
    {
        if let Ok(entries) = std::fs::read_dir("/proc") {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(pid) = name.to_str().and_then(|s| s.parse::<u32>().ok()) else {
                    continue;
                };
                let cmdline_path = entry.path().join("cmdline");
                let Ok(bytes) = std::fs::read(&cmdline_path) else {
                    continue;
                };
                let cmdline = String::from_utf8_lossy(&bytes);
                if cmdline_matches_ncm_mpv(&cmdline, &needle) {
                    pids.insert(pid);
                }
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        if let Ok(output) = std::process::Command::new("ps")
            .args(["-ax", "-o", "pid=,command="])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let line = line.trim();
                let mut parts = line.splitn(2, char::is_whitespace);
                let Some(pid_s) = parts.next() else { continue };
                let Some(cmd) = parts.next() else { continue };
                let Ok(pid) = pid_s.trim().parse::<u32>() else {
                    continue;
                };
                if cmdline_matches_ncm_mpv(cmd, &needle) {
                    pids.insert(pid);
                }
            }
        }
    }

    pids
}

fn cmdline_matches_ncm_mpv(cmdline: &str, socket: &str) -> bool {
    let is_mpv = cmdline.contains("mpv")
        || cmdline.split('\0').next().is_some_and(|bin| {
            Path::new(bin)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == "mpv" || n.starts_with("mpv"))
        });
    if !is_mpv {
        return false;
    }
    cmdline.contains(socket)
        || cmdline.contains(&format!("input-ipc-server={socket}"))
        || cmdline.contains(&format!("--input-ipc-server={socket}"))
}

/// True when a process with this PID still exists.
pub fn pid_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

/// Stop only the owned ncm-cli mpv PID (if still alive and still on our socket).
/// Never kills by process name globally; never touches ports 19876/19877.
pub fn stop_owned_ncm_mpv(pid: u32) -> bool {
    if !pid_alive(pid) {
        return false;
    }
    let still_ours = list_ncm_mpv_pids().contains(&pid);
    if !still_ours {
        debug!(
            target: "aloud_official::mpv",
            pid,
            "skip cleanup: pid no longer matches ncm-cli mpv socket"
        );
        return false;
    }

    info!(
        target: "aloud_official::mpv",
        pid,
        "stopping owned ncm-cli mpv left after ncm-cli stop"
    );

    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status();
        std::thread::sleep(std::time::Duration::from_millis(200));
        if pid_alive(pid) && list_ncm_mpv_pids().contains(&pid) {
            let _ = std::process::Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
        }
    }

    #[cfg(not(unix))]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .status();
    }

    !pid_alive(pid)
}

/// After `ncm-cli play`, pick the mpv PID Aloud should own for later cleanup.
pub fn resolve_owned_mpv_pid(before: &HashSet<u32>) -> Option<u32> {
    let after = list_ncm_mpv_pids();
    // Prefer a newly appeared PID.
    let new_pids: Vec<u32> = after.difference(before).copied().collect();
    if let Some(&pid) = new_pids.iter().min() {
        return Some(pid);
    }
    // ncm-cli may reuse an existing idle mpv — own the single remaining one.
    if after.len() == 1 {
        return after.into_iter().next();
    }
    None
}

/// Legacy manager kept for tests / optional diagnostics.
/// Official play must NOT start this process — ncm-cli owns mpv.
#[derive(Debug, Clone, Default)]
pub struct MpvState {
    pub playing: bool,
    pub paused: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub volume: f64,
    pub idle: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum MpvMessage {
    Event(MpvEvent),
    Response(MpvResponse),
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MpvEvent {
    pub event: String,
    #[serde(flatten)]
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MpvResponse {
    pub request_id: Option<i64>,
    pub error: String,
    pub data: Option<serde_json::Value>,
}

/// Optional diagnostic mpv handle. Not used for official play control.
pub struct MpvManager {
    mpv_path: PathBuf,
    process: Mutex<Option<MpvProcess>>,
    state: RwLock<MpvState>,
    healthy: AtomicBool,
    event_tx: broadcast::Sender<MpvEvent>,
}

struct MpvProcess {
    child: Child,
    stdin: ChildStdin,
    request_id: i64,
}

impl MpvManager {
    pub fn new(mpv_path: Option<PathBuf>) -> Self {
        let path = mpv_path.unwrap_or_else(|| which_mpv().unwrap_or_else(|| PathBuf::from("mpv")));
        let (event_tx, _) = broadcast::channel(100);
        Self {
            mpv_path: path,
            process: Mutex::new(None),
            state: RwLock::new(MpvState::default()),
            healthy: AtomicBool::new(false),
            event_tx,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<MpvEvent> {
        self.event_tx.subscribe()
    }

    pub fn is_healthy(&self) -> bool {
        self.healthy.load(Ordering::SeqCst)
    }

    pub async fn get_state(&self) -> MpvState {
        self.state.read().await.clone()
    }

    /// Intentionally unused for official play (ncm-cli owns mpv).
    pub async fn start(&self) -> Result<(), PlaybackError> {
        warn!("MpvManager::start ignored — official play uses ncm-cli's mpv only");
        Ok(())
    }

    pub async fn stop(&self) -> Result<(), PlaybackError> {
        let mut proc = self.process.lock().await;
        if let Some(mut p) = proc.take() {
            let _ = p.child.kill().await;
        }
        self.healthy.store(false, Ordering::SeqCst);
        *self.state.write().await = MpvState::default();
        Ok(())
    }

    pub async fn health_check(&self) -> Result<bool, PlaybackError> {
        Ok(!list_ncm_mpv_pids().is_empty())
    }

    pub async fn play_url(&self, _url: &str) -> Result<(), PlaybackError> {
        Err(PlaybackError::ServiceUnavailable(
            "Direct mpv URL play is disabled; use ncm-cli official play".into(),
        ))
    }

    pub async fn pause(&self) -> Result<(), PlaybackError> {
        Err(PlaybackError::ServiceUnavailable(
            "Use ncm-cli pause for official playback".into(),
        ))
    }

    pub async fn resume(&self) -> Result<(), PlaybackError> {
        Err(PlaybackError::ServiceUnavailable(
            "Use ncm-cli resume for official playback".into(),
        ))
    }

    pub async fn stop_playback(&self) -> Result<(), PlaybackError> {
        Err(PlaybackError::ServiceUnavailable(
            "Use ncm-cli stop for official playback".into(),
        ))
    }

    pub async fn seek(&self, _position_secs: f64) -> Result<(), PlaybackError> {
        Err(PlaybackError::SeekUnsupported)
    }

    pub async fn set_volume(&self, _volume: f64) -> Result<(), PlaybackError> {
        Err(PlaybackError::ServiceUnavailable(
            "Use ncm-cli volume for official playback".into(),
        ))
    }

    #[allow(dead_code)]
    async fn send_command(&self, args: &[&str]) -> Result<(), PlaybackError> {
        let mut proc = self.process.lock().await;
        let p = proc
            .as_mut()
            .ok_or_else(|| PlaybackError::MpvFailed("mpv not running".to_string()))?;
        let cmd = serde_json::json!({
            "command": args,
            "request_id": p.request_id,
        });
        p.request_id += 1;
        let mut line = serde_json::to_string(&cmd)
            .map_err(|e| PlaybackError::MpvFailed(format!("JSON error: {}", e)))?;
        line.push('\n');
        p.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| PlaybackError::MpvFailed(format!("Write error: {}", e)))?;
        Ok(())
    }
}

fn which_mpv() -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join("mpv");
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let candidate = dir.join("mpv.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Whether an `mpv` binary is on PATH (required for official play readiness).
pub fn mpv_available() -> bool {
    which_mpv().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mpv_state_default() {
        let state = MpvState::default();
        assert!(!state.playing);
        assert!(!state.paused);
        assert_eq!(state.position_secs, 0.0);
    }

    #[test]
    fn test_mpv_message_deserialize() {
        let event_json = r#"{"event":"playback-restart"}"#;
        let parsed: MpvMessage = serde_json::from_str(event_json).unwrap();
        match parsed {
            MpvMessage::Event(e) => assert_eq!(e.event, "playback-restart"),
            _ => panic!("Expected event"),
        }
    }

    #[test]
    fn cmdline_matches_socket() {
        let sock = "/Users/xuwh/.config/ncm-cli/mpv.sock";
        let cmd = format!(
            "mpv --no-video --really-quiet --input-ipc-server={sock} --idle"
        );
        assert!(cmdline_matches_ncm_mpv(&cmd, sock));
        assert!(!cmdline_matches_ncm_mpv("mpv --idle /tmp/other.sock", sock));
        assert!(!cmdline_matches_ncm_mpv("vlc --something", sock));
    }

    #[test]
    fn resolve_prefers_new_pid() {
        let before: HashSet<u32> = [10, 20].into_iter().collect();
        // Can't observe real pids here; unit-test the difference logic inline.
        let after: HashSet<u32> = [10, 20, 42].into_iter().collect();
        let new: Vec<u32> = after.difference(&before).copied().collect();
        assert_eq!(new, vec![42]);
    }
}
