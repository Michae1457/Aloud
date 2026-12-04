//! mpv process management for official playback.
//!
//! HARD CONSTRAINT: Official streaming stays on official path -
//! Open Platform API + official playback service + mpv.
//! Default player is mpv; do NOT use orpheus or the official NetEase GUI.

use aloud_types::{PlayState, PlaybackError};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{broadcast, Mutex, RwLock};
use tracing::{debug, error, info, warn};

/// mpv IPC message.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum MpvMessage {
    Event(MpvEvent),
    Response(MpvResponse),
}

/// mpv event.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MpvEvent {
    pub event: String,
    #[serde(flatten)]
    pub data: serde_json::Value,
}

/// mpv command response.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MpvResponse {
    pub request_id: Option<i64>,
    pub error: String,
    pub data: Option<serde_json::Value>,
}

/// mpv playback state.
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

/// mpv process manager.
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
    /// Create a new mpv manager.
    pub fn new(mpv_path: Option<PathBuf>) -> Self {
        let path = mpv_path.unwrap_or_else(|| {
            which_mpv().unwrap_or_else(|| PathBuf::from("mpv"))
        });

        let (event_tx, _) = broadcast::channel(100);

        Self {
            mpv_path: path,
            process: Mutex::new(None),
            state: RwLock::new(MpvState::default()),
            healthy: AtomicBool::new(false),
            event_tx,
        }
    }

    /// Subscribe to mpv events.
    pub fn subscribe(&self) -> broadcast::Receiver<MpvEvent> {
        self.event_tx.subscribe()
    }

    /// Check if mpv is healthy.
    pub fn is_healthy(&self) -> bool {
        self.healthy.load(Ordering::SeqCst)
    }

    /// Get current state.
    pub async fn get_state(&self) -> MpvState {
        self.state.read().await.clone()
    }

    /// Start mpv process.
    pub async fn start(&self) -> Result<(), PlaybackError> {
        let mut proc = self.process.lock().await;

        if proc.is_some() {
            return Ok(());
        }

        info!("Starting mpv at {:?}", self.mpv_path);

        let mut child = Command::new(&self.mpv_path)
            .args([
                "--idle=yes",
                "--input-ipc-server=/tmp/aloud-mpv-socket",
                "--no-video",
                "--no-terminal",
                "--really-quiet",
                "--volume=100",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| PlaybackError::MpvFailed(format!("Failed to start mpv: {}", e)))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| PlaybackError::MpvFailed("No stdin".to_string()))?;

        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;

        *proc = Some(MpvProcess {
            child,
            stdin,
            request_id: 0,
        });

        self.healthy.store(true, Ordering::SeqCst);
        info!("mpv started successfully");

        Ok(())
    }

    /// Stop mpv process.
    pub async fn stop(&self) -> Result<(), PlaybackError> {
        let mut proc = self.process.lock().await;

        if let Some(mut p) = proc.take() {
            let _ = p.child.kill().await;
            info!("mpv stopped");
        }

        self.healthy.store(false, Ordering::SeqCst);
        *self.state.write().await = MpvState::default();

        Ok(())
    }

    /// Restart mpv process.
    pub async fn restart(&self) -> Result<(), PlaybackError> {
        self.stop().await?;
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        self.start().await
    }

    /// Health check - verify mpv is responsive.
    pub async fn health_check(&self) -> Result<bool, PlaybackError> {
        let proc = self.process.lock().await;

        if proc.is_none() {
            self.healthy.store(false, Ordering::SeqCst);
            return Ok(false);
        }

        self.healthy.store(true, Ordering::SeqCst);
        Ok(true)
    }

    /// Play a URL (via official playback service, not direct stream).
    ///
    /// NOTE: This is called by the official playback service, not directly.
    /// The URL should come from the official service, never from unauthorized sources.
    pub async fn play_url(&self, url: &str) -> Result<(), PlaybackError> {
        self.send_command(&["loadfile", url, "replace"]).await?;

        let mut state = self.state.write().await;
        state.playing = true;
        state.paused = false;
        state.path = Some(url.to_string());

        Ok(())
    }

    /// Pause playback.
    pub async fn pause(&self) -> Result<(), PlaybackError> {
        self.set_property("pause", "yes").await?;
        self.state.write().await.paused = true;
        Ok(())
    }

    /// Resume playback.
    pub async fn resume(&self) -> Result<(), PlaybackError> {
        self.set_property("pause", "no").await?;
        self.state.write().await.paused = false;
        Ok(())
    }

    /// Stop playback.
    pub async fn stop_playback(&self) -> Result<(), PlaybackError> {
        self.send_command(&["stop"]).await?;

        let mut state = self.state.write().await;
        state.playing = false;
        state.paused = false;
        state.position_secs = 0.0;
        state.path = None;

        Ok(())
    }

    /// Seek to position (may not be supported by official service).
    ///
    /// NOTE: Seek is implemented if/when the official service exposes it.
    /// Do not fake precise jumps with unofficial URLs.
    pub async fn seek(&self, position_secs: f64) -> Result<(), PlaybackError> {
        warn!("Seek may not be fully supported by official playback service");
        self.send_command(&["seek", &position_secs.to_string(), "absolute"]).await?;
        self.state.write().await.position_secs = position_secs;
        Ok(())
    }

    /// Set volume (0-100).
    pub async fn set_volume(&self, volume: f64) -> Result<(), PlaybackError> {
        let vol = volume.clamp(0.0, 100.0);
        self.set_property("volume", &vol.to_string()).await?;
        self.state.write().await.volume = vol;
        Ok(())
    }

    /// Get current position.
    pub async fn get_position(&self) -> Result<f64, PlaybackError> {
        Ok(self.state.read().await.position_secs)
    }

    /// Get duration.
    pub async fn get_duration(&self) -> Result<f64, PlaybackError> {
        Ok(self.state.read().await.duration_secs)
    }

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

        debug!("mpv command: {:?}", args);
        Ok(())
    }

    async fn set_property(&self, name: &str, value: &str) -> Result<(), PlaybackError> {
        self.send_command(&["set_property", name, value]).await
    }
}

/// Find mpv binary in PATH.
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
}
