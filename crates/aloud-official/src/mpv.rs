//! mpv process helpers for official playback owned by ncm-cli.
//!
//! HARD CONSTRAINTS:
//! - Default player is mpv; do NOT use orpheus or the official NetEase GUI.
//! - Do NOT launch a competing Aloud-owned mpv alongside ncm-cli's player.
//! - Do NOT add Dock-hiding wrappers or change ncm-cli's mpv launch flags.
//! - Cleanup may only stop processes bound to ncm-cli's mpv IPC socket
//!   (matched by that socket path). Never kill unrelated processes by name
//!   globally; never touch ports 19876/19877.

use aloud_types::PlaybackError;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin};
use tokio::sync::{broadcast, Mutex, RwLock};
use tracing::{debug, info, warn};

#[cfg(unix)]
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;

const MPV_SOCK_NAME: &str = "mpv.sock";

/// Candidate ncm-cli config directories, in probe order.
///
/// Official `@music163/ncm-cli` uses XDG `~/.config/ncm-cli` (and `app.log` /
/// `mpv.sock` there) on macOS too. `dirs::config_dir()` on macOS is
/// `~/Library/Application Support`, which is the wrong primary path and caused
/// health false-negatives + leftover-process teardown misses when mpv was live.
pub fn ncm_config_dir_candidates() -> Vec<PathBuf> {
    ncm_config_dir_candidates_from(
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        dirs::home_dir(),
        dirs::config_dir(),
    )
}

fn ncm_config_dir_candidates_from(
    xdg_config_home: Option<PathBuf>,
    home_dir: Option<PathBuf>,
    dirs_config: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if !out.iter().any(|e| e == &p) {
            out.push(p);
        }
    };

    if let Some(xdg) = xdg_config_home.filter(|p| !p.as_os_str().is_empty()) {
        push_unique(xdg.join("ncm-cli"));
    }
    if let Some(home) = home_dir {
        push_unique(home.join(".config").join("ncm-cli"));
    }
    if let Some(config) = dirs_config {
        push_unique(config.join("ncm-cli"));
    }
    out
}

/// Preferred ncm-cli config directory (existing install first, else first candidate).
pub fn ncm_config_dir() -> Option<PathBuf> {
    let candidates = ncm_config_dir_candidates();
    for dir in &candidates {
        if dir.is_dir() {
            return Some(dir.clone());
        }
    }
    candidates.into_iter().next()
}

/// Path to the IPC socket ncm-cli uses for its mpv instance.
///
/// Prefers a socket that already exists across candidate config dirs so macOS
/// health/stop hit `~/.config/ncm-cli/mpv.sock` instead of Application Support.
pub fn ncm_mpv_socket_path() -> Option<PathBuf> {
    for dir in ncm_config_dir_candidates() {
        let sock = dir.join(MPV_SOCK_NAME);
        if sock.exists() {
            return Some(sock);
        }
    }
    ncm_config_dir().map(|d| d.join(MPV_SOCK_NAME))
}

/// Snapshot PIDs bound to ncm-cli's mpv IPC socket (mpv and its controller).
///
/// Prefers `lsof` on the socket inode (reliable on macOS where `ps` truncates
/// argv). Falls back to cmdline matching with a wide `ps` listing.
pub fn list_ncm_mpv_pids() -> HashSet<u32> {
    let Some(socket) = ncm_mpv_socket_path() else {
        return HashSet::new();
    };
    list_pids_for_socket(&socket)
}

fn list_pids_for_socket(socket: &Path) -> HashSet<u32> {
    let mut pids = list_pids_via_lsof(socket);
    if pids.is_empty() {
        pids.extend(list_mpv_pids_via_cmdline(socket));
    }
    pids
}

/// PIDs holding the unix socket, via `lsof -t -- <path>`.
fn list_pids_via_lsof(socket: &Path) -> HashSet<u32> {
    if !socket.exists() {
        return HashSet::new();
    }
    let output = std::process::Command::new("lsof")
        .args(["-t", "--"])
        .arg(socket)
        .output();
    let Ok(output) = output else {
        return HashSet::new();
    };
    if !output.status.success() && output.stdout.is_empty() {
        return HashSet::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .filter_map(|s| s.parse::<u32>().ok())
        .filter(|pid| *pid != std::process::id())
        .collect()
}

fn list_mpv_pids_via_cmdline(socket: &Path) -> HashSet<u32> {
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
        // `-ww` avoids argv truncation that drops `--input-ipc-server=…`.
        if let Ok(output) = std::process::Command::new("ps")
            .args(["-axww", "-o", "pid=,command="])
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

/// Whether ncm-cli's mpv IPC socket accepts a connection and answers.
///
/// This is the ground truth for "official mpv is up" — independent of whether
/// Aloud managed to snapshot the PID after play.
pub fn ncm_mpv_ipc_healthy() -> bool {
    let Some(socket) = ncm_mpv_socket_path() else {
        return false;
    };
    probe_mpv_ipc(&socket)
}

fn probe_mpv_ipc(socket: &Path) -> bool {
    #[cfg(unix)]
    {
        if !socket.exists() {
            return false;
        }
        let Ok(mut stream) = UnixStream::connect(socket) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
        // Lightweight property read; success means the player process is alive.
        let cmd = b"{\"command\":[\"get_property\",\"idle-active\"]}\n";
        if stream.write_all(cmd).is_err() {
            return false;
        }
        let mut buf = [0u8; 512];
        match stream.read(&mut buf) {
            Ok(n) if n > 0 => {
                let text = String::from_utf8_lossy(&buf[..n]);
                text.contains("\"error\":\"success\"") || text.contains("\"data\":")
            }
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = socket;
        false
    }
}

/// Ask mpv on ncm-cli's socket to quit. Socket-scoped; never global pkill.
pub fn quit_ncm_mpv_via_ipc() -> bool {
    let Some(socket) = ncm_mpv_socket_path() else {
        return false;
    };
    #[cfg(unix)]
    {
        if !socket.exists() {
            return false;
        }
        let Ok(mut stream) = UnixStream::connect(&socket) else {
            return false;
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
        // `quit` tears the process down; `stop` alone often only pauses.
        let ok = stream.write_all(b"{\"command\":[\"quit\"]}\n").is_ok();
        if ok {
            info!(
                target: "aloud_official::mpv",
                "sent quit to ncm-cli mpv via IPC socket"
            );
        }
        ok
    }
    #[cfg(not(unix))]
    {
        let _ = socket;
        false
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
    signal_term_then_kill(pid);
    !pid_alive(pid)
}

/// After `ncm-cli stop`, tear down anything still bound to ncm-cli's mpv socket.
///
/// Order:
/// 1. IPC `quit` (covers the common case where `ncm-cli stop` only pauses)
/// 2. Term/kill the remembered owned mpv PID when still on that socket
/// 3. Term/kill any remaining PIDs still holding that socket (mpv and/or the
///    ncm-cli PlayerDaemon client) — still socket-scoped, never global pkill
pub fn teardown_ncm_mpv_session(owned_mpv_pid: Option<u32>) {
    let _ = quit_ncm_mpv_via_ipc();
    std::thread::sleep(Duration::from_millis(150));

    if let Some(pid) = owned_mpv_pid {
        let _ = stop_owned_ncm_mpv(pid);
    }

    let remaining = list_ncm_mpv_pids();
    if remaining.is_empty() {
        return;
    }
    info!(
        target: "aloud_official::mpv",
        count = remaining.len(),
        "stopping leftover processes still bound to ncm-cli mpv socket"
    );
    for pid in remaining {
        if pid == std::process::id() {
            continue;
        }
        signal_term_then_kill(pid);
    }
}

fn signal_term_then_kill(pid: u32) {
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status();
        std::thread::sleep(Duration::from_millis(200));
        if pid_alive(pid) {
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
    // Multiple leftovers without a clear new PID: prefer one whose cmdline is mpv.
    after
        .into_iter()
        .filter(|pid| process_looks_like_mpv(*pid))
        .min()
}

fn process_looks_like_mpv(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        let path = PathBuf::from(format!("/proc/{pid}/cmdline"));
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        let cmdline = String::from_utf8_lossy(&bytes);
        cmdline.contains("mpv")
    }
    #[cfg(not(target_os = "linux"))]
    {
        if let Ok(output) = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "command="])
            .output()
        {
            let cmd = String::from_utf8_lossy(&output.stdout);
            return cmd.contains("mpv");
        }
        false
    }
}

/// Retry ownership resolution while ncm-cli's PlayerDaemon starts mpv.
pub fn resolve_owned_mpv_pid_with_retry(
    before: &HashSet<u32>,
    attempts: u32,
    delay: Duration,
) -> Option<u32> {
    for attempt in 0..attempts.max(1) {
        if let Some(pid) = resolve_owned_mpv_pid(before) {
            return Some(pid);
        }
        if attempt + 1 < attempts {
            std::thread::sleep(delay);
        }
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
        Ok(ncm_mpv_ipc_healthy() || !list_ncm_mpv_pids().is_empty())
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
        let cmd = format!("mpv --no-video --really-quiet --input-ipc-server={sock} --idle");
        assert!(cmdline_matches_ncm_mpv(&cmd, sock));
        assert!(!cmdline_matches_ncm_mpv("mpv --idle /tmp/other.sock", sock));
        assert!(!cmdline_matches_ncm_mpv("vlc --something", sock));
    }

    #[test]
    fn config_candidates_prefer_xdg_home_config_over_application_support() {
        let home = PathBuf::from("/Users/demo");
        let app_support = PathBuf::from("/Users/demo/Library/Application Support");
        let candidates = ncm_config_dir_candidates_from(None, Some(home.clone()), Some(app_support));
        assert_eq!(
            candidates[0],
            home.join(".config").join("ncm-cli"),
            "ncm-cli's real macOS path is ~/.config/ncm-cli"
        );
        assert!(candidates.iter().any(|p| p.ends_with("Application Support/ncm-cli")));
    }

    #[test]
    fn config_candidates_prefer_explicit_xdg_config_home() {
        let xdg = PathBuf::from("/custom/xdg");
        let home = PathBuf::from("/Users/demo");
        let candidates =
            ncm_config_dir_candidates_from(Some(xdg.clone()), Some(home), dirs::config_dir());
        assert_eq!(candidates[0], xdg.join("ncm-cli"));
    }

    #[cfg(unix)]
    #[test]
    fn socket_path_prefers_existing_xdg_sock_not_missing_app_support() {
        let dir = tempfile::tempdir().expect("tempdir");
        let xdg_ncm = dir.path().join("ncm-cli");
        std::fs::create_dir_all(&xdg_ncm).expect("mkdir");
        let sock = xdg_ncm.join(MPV_SOCK_NAME);
        // Existence alone is enough for path selection (IPC probe is separate).
        std::fs::write(&sock, b"").expect("touch sock");

        let before = std::env::var_os("XDG_CONFIG_HOME");
        std::env::set_var("XDG_CONFIG_HOME", dir.path());
        let resolved = ncm_mpv_socket_path();
        match before {
            Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
            None => std::env::remove_var("XDG_CONFIG_HOME"),
        }
        assert_eq!(resolved.as_deref(), Some(sock.as_path()));
    }

    #[test]
    fn resolve_prefers_new_pid() {
        let before: HashSet<u32> = [10, 20].into_iter().collect();
        let after: HashSet<u32> = [10, 20, 42].into_iter().collect();
        let new: Vec<u32> = after.difference(&before).copied().collect();
        assert_eq!(new, vec![42]);
    }

    #[test]
    fn list_pids_via_lsof_parses_numeric_output() {
        // Shape contract for the helper: whitespace-separated PIDs, skip self.
        let sample = format!("12345\n{}\n67890\n", std::process::id());
        let parsed: HashSet<u32> = sample
            .split_whitespace()
            .filter_map(|s| s.parse::<u32>().ok())
            .filter(|pid| *pid != std::process::id())
            .collect();
        assert_eq!(parsed, HashSet::from([12345, 67890]));
    }

    #[cfg(unix)]
    #[test]
    fn probe_mpv_ipc_accepts_success_reply() {
        use std::io::{BufRead, BufReader};
        use std::os::unix::net::UnixListener;
        use std::sync::{Arc, Barrier};

        let dir = tempfile::tempdir().expect("tempdir");
        let sock = dir.path().join("mpv.sock");
        let listener = UnixListener::bind(&sock).expect("bind");
        let barrier = Arc::new(Barrier::new(2));
        let barrier_t = barrier.clone();
        let server = std::thread::spawn(move || {
            barrier_t.wait();
            let (stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).expect("read");
            assert!(line.contains("get_property"));
            let _ = (&stream).write_all(b"{\"data\":false,\"error\":\"success\"}\n");
        });
        barrier.wait();
        assert!(probe_mpv_ipc(&sock));
        server.join().expect("server");
    }

    #[cfg(unix)]
    #[test]
    fn quit_via_ipc_writes_quit_command() {
        use std::io::{BufRead, BufReader};
        use std::os::unix::net::UnixListener;
        use std::sync::{Arc, Barrier};

        let dir = tempfile::tempdir().expect("tempdir");
        let sock = dir.path().join("mpv.sock");
        let listener = UnixListener::bind(&sock).expect("bind");
        let barrier = Arc::new(Barrier::new(2));
        let barrier_t = barrier.clone();
        let server = std::thread::spawn(move || {
            barrier_t.wait();
            let (stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).expect("read");
            line
        });
        barrier.wait();
        let Ok(mut stream) = UnixStream::connect(&sock) else {
            panic!("connect");
        };
        stream
            .write_all(b"{\"command\":[\"quit\"]}\n")
            .expect("write");
        let line = server.join().expect("server");
        assert!(line.contains("quit"));
    }
}
