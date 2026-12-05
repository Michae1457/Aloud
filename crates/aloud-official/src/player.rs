//! Official player — Aloud-owned controls over ncm-cli + mpv.
//!
//! HARD CONSTRAINTS:
//! - Streaming stays on official path: ncm-cli (Open Platform) + mpv
//! - Never send streaming audio into a self-built audio engine
//! - No unofficial APIs, no browser/HTMLAudio direct stream URLs
//! - No competing Aloud-launched mpv; ncm-cli owns the player process
//! - No Dock-hiding wrappers / no window embedding

use crate::auth::AuthService;
use crate::credentials::CredentialStore;
use crate::mpv::{
    list_ncm_mpv_pids, mpv_available, ncm_mpv_ipc_healthy, pid_alive,
    resolve_owned_mpv_pid_with_retry, teardown_ncm_mpv_session,
};
use crate::ncm_cli::{CliPlayerState, NcmCli};
use aloud_types::{
    OfficialPlayerState, OfficialTrack, PlayState, PlaybackError, QueueItem, QueueState, TrackId,
};
use chrono::Utc;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock, broadcast};
use tracing::{debug, info, warn};
use uuid::Uuid;

/// Official player state events.
#[derive(Debug, Clone)]
pub enum PlayerEvent {
    StateChanged(OfficialPlayerState),
    TrackStarted(OfficialTrack),
    TrackEnded(OfficialTrack),
    Error(String),
}

/// Official player - manages playback via ncm-cli (mpv under the hood).
pub struct OfficialPlayer {
    auth: Arc<AuthService>,
    credentials: Arc<CredentialStore>,
    cli: RwLock<Option<NcmCli>>,
    /// mpv PID started for the current official play (ncm-cli socket only).
    owned_mpv_pid: Mutex<Option<u32>>,
    session_active: AtomicBool,
    state: RwLock<OfficialPlayerState>,
    queue: RwLock<QueueState>,
    event_tx: broadcast::Sender<PlayerEvent>,
}

impl OfficialPlayer {
    /// Create a new official player.
    pub fn new(auth: Arc<AuthService>, credentials: Arc<CredentialStore>) -> Self {
        let (event_tx, _) = broadcast::channel(100);

        Self {
            auth,
            credentials,
            cli: RwLock::new(None),
            owned_mpv_pid: Mutex::new(None),
            session_active: AtomicBool::new(false),
            state: RwLock::new(OfficialPlayerState::default()),
            queue: RwLock::new(QueueState::default()),
            event_tx,
        }
    }

    /// Attach discovered ncm-cli (called during official service start).
    pub async fn set_cli(&self, cli: NcmCli) {
        *self.cli.write().await = Some(cli);
    }

    async fn require_cli(&self) -> Result<NcmCli, PlaybackError> {
        self.cli.read().await.clone().ok_or_else(|| {
            PlaybackError::ServiceUnavailable(
                "ncm-cli unavailable — install @music163/ncm-cli@0.1.7".into(),
            )
        })
    }

    /// Subscribe to player events.
    pub fn subscribe(&self) -> broadcast::Receiver<PlayerEvent> {
        self.event_tx.subscribe()
    }

    /// Get current player state (refreshes from ncm-cli when a session is active).
    pub async fn get_state(&self) -> OfficialPlayerState {
        if self.session_active.load(Ordering::SeqCst) {
            self.ensure_owned_mpv_pid().await;
            if let Ok(cli) = self.require_cli().await {
                if let Ok(cli_state) = cli.player_state().await {
                    self.apply_cli_state(&cli_state).await;
                }
            }
        }
        let mut state = self.state.read().await.clone();
        state.mpv_healthy = if self.session_active.load(Ordering::SeqCst) {
            self.session_mpv_healthy().await
        } else {
            false
        };
        state.service_connected = self.credentials.has_app_credentials()
            && self.cli.read().await.is_some();
        state
    }

    /// Get current queue state.
    pub async fn get_queue(&self) -> QueueState {
        self.queue.read().await.clone()
    }

    /// Play a track by encrypted ID (and original ID when known).
    pub async fn play(
        &self,
        encrypted_id: &str,
        original_id: Option<i64>,
    ) -> Result<(), PlaybackError> {
        self.ensure_ready_for_play().await?;

        let original_id = self.resolve_original_id(encrypted_id, original_id).await?;
        let cli = self.require_cli().await?;

        // Snapshot ncm-cli mpv PIDs before play so cleanup only targets ours.
        let before = list_ncm_mpv_pids();

        info!(
            target: "aloud_official::player",
            encrypted_id_len = encrypted_id.len(),
            "starting official play via ncm-cli"
        );

        {
            let mut state = self.state.write().await;
            state.state = PlayState::Buffering;
            state.timestamp = Utc::now();
            let _ = self.event_tx.send(PlayerEvent::StateChanged(state.clone()));
        }

        if let Err(e) = cli.play_song(encrypted_id, original_id).await {
            self.update_state(PlayState::Stopped).await;
            return Err(e);
        }

        // Retry while ncm-cli's PlayerDaemon spawns mpv (cold start can exceed 400ms).
        let owned = tokio::task::spawn_blocking(move || {
            resolve_owned_mpv_pid_with_retry(
                &before,
                8,
                std::time::Duration::from_millis(250),
            )
        })
        .await
        .ok()
        .flatten();
        *self.owned_mpv_pid.lock().await = owned;
        self.session_active.store(true, Ordering::SeqCst);

        let track = self
            .track_from_queue_or_ids(encrypted_id, original_id)
            .await;

        let mpv_healthy = self.session_mpv_healthy().await;
        {
            let mut state = self.state.write().await;
            state.state = PlayState::Playing;
            state.current_track = Some(track.clone());
            state.position_ms = 0;
            state.duration_ms = track.duration_ms;
            // Do not treat "mpv on PATH" as a live player process.
            state.mpv_healthy = mpv_healthy;
            state.service_connected = true;
            state.timestamp = Utc::now();
            let _ = self.event_tx.send(PlayerEvent::StateChanged(state.clone()));
            let _ = self.event_tx.send(PlayerEvent::TrackStarted(track));
        }

        // Best-effort refresh from CLI state (title/artist/position).
        if let Ok(cli_state) = cli.player_state().await {
            self.apply_cli_state(&cli_state).await;
        }

        Ok(())
    }

    /// Pause playback.
    pub async fn pause(&self) -> Result<(), PlaybackError> {
        self.check_active_session()?;
        let cli = self.require_cli().await?;
        cli.pause().await?;
        self.update_state(PlayState::Paused).await;
        Ok(())
    }

    /// Resume playback.
    pub async fn resume(&self) -> Result<(), PlaybackError> {
        self.check_active_session()?;
        let cli = self.require_cli().await?;
        cli.resume().await?;
        self.update_state(PlayState::Playing).await;
        Ok(())
    }

    /// Stop playback and tear down session processes left behind by `ncm-cli stop`.
    ///
    /// `ncm-cli stop` often only pauses. Cleanup is socket-scoped (IPC quit +
    /// PIDs still bound to ncm-cli's mpv.sock under the resolved XDG config dir)
    /// — never global `pkill`. After teardown, socket-bound leftovers for this
    /// session must be gone (verified in tests / live stop checks).
    pub async fn stop(&self) -> Result<(), PlaybackError> {
        if let Ok(cli) = self.require_cli().await {
            if let Err(e) = cli.stop().await {
                warn!(
                    target: "aloud_official::player",
                    "ncm-cli stop returned error (continuing socket-scoped cleanup): {e}"
                );
            }
        }

        let owned = self.owned_mpv_pid.lock().await.take();
        tokio::task::spawn_blocking(move || {
            teardown_ncm_mpv_session(owned);
        })
        .await
        .ok();

        // Second pass: if the first teardown raced a late socket bind, clear again.
        let leftovers = tokio::task::spawn_blocking(list_ncm_mpv_pids)
            .await
            .unwrap_or_default();
        if !leftovers.is_empty() {
            warn!(
                target: "aloud_official::player",
                count = leftovers.len(),
                "official stop still sees socket-bound processes; retrying teardown"
            );
            tokio::task::spawn_blocking(|| teardown_ncm_mpv_session(None))
                .await
                .ok();
        }

        self.session_active.store(false, Ordering::SeqCst);

        let mut state = self.state.write().await;
        state.state = PlayState::Stopped;
        state.current_track = None;
        state.position_ms = 0;
        state.mpv_healthy = false;
        state.timestamp = Utc::now();
        let _ = self.event_tx.send(PlayerEvent::StateChanged(state.clone()));
        Ok(())
    }

    /// Seek via official `ncm-cli seek <seconds>` (listed in `ncm-cli commands`).
    pub async fn seek(&self, position_ms: u64) -> Result<(), PlaybackError> {
        self.check_active_session()?;
        let cli = self.require_cli().await?;
        let seconds = position_ms as f64 / 1000.0;
        cli.seek_seconds(seconds).await?;

        let mut state = self.state.write().await;
        state.position_ms = position_ms;
        state.timestamp = Utc::now();
        let _ = self.event_tx.send(PlayerEvent::StateChanged(state.clone()));
        Ok(())
    }

    /// Next track via `ncm-cli next`.
    ///
    /// Catalog list `playable` flags are advisory only — do not skip on them.
    pub async fn next(&self) -> Result<(), PlaybackError> {
        self.skip_direction(1).await
    }

    /// Previous track via `ncm-cli prev`.
    ///
    /// Catalog list `playable` flags are advisory only — do not skip on them.
    pub async fn previous(&self) -> Result<(), PlaybackError> {
        self.skip_direction(-1).await
    }

    async fn skip_direction(&self, direction: i32) -> Result<(), PlaybackError> {
        self.check_active_session()?;
        let cli = self.require_cli().await?;

        if direction >= 0 {
            cli.next().await?;
        } else {
            cli.prev().await?;
        }
        self.bump_queue_index(direction).await;

        if let Ok(cli_state) = cli.player_state().await {
            self.apply_cli_state(&cli_state).await;
        }

        self.update_state(PlayState::Playing).await;
        Ok(())
    }

    async fn bump_queue_index(&self, direction: i32) {
        let mut queue = self.queue.write().await;
        if queue.items.is_empty() {
            return;
        }
        let len = queue.items.len() as i32;
        let cur = if queue.current_index < 0 {
            0
        } else {
            queue.current_index
        };
        let next = (cur + direction).rem_euclid(len);
        queue.current_index = next;
        if let Some(item) = queue.items.get(next as usize) {
            let mut state = self.state.write().await;
            state.current_track = Some(item.track.clone());
            state.duration_ms = item.track.duration_ms;
            state.position_ms = 0;
            state.timestamp = Utc::now();
            let _ = self.event_tx.send(PlayerEvent::StateChanged(state.clone()));
        }
    }

    /// Set volume (0.0 – 1.0 → ncm-cli 0–100).
    pub async fn set_volume(&self, volume: f32) -> Result<(), PlaybackError> {
        let volume = volume.clamp(0.0, 1.0);
        let cli = self.require_cli().await?;
        let level = (volume * 100.0).round() as u8;
        cli.volume(level).await?;

        let mut state = self.state.write().await;
        state.volume = volume;
        state.timestamp = Utc::now();
        let _ = self.event_tx.send(PlayerEvent::StateChanged(state.clone()));
        Ok(())
    }

    /// Add track to Aloud queue and sync into ncm-cli queue.
    ///
    /// List `playable` is advisory — do not refuse enqueue on catalog list flags.
    pub async fn queue_add(&self, track: OfficialTrack) -> Result<(), PlaybackError> {
        if let Ok(cli) = self.require_cli().await {
            if track.id.original_id != 0 {
                // Best-effort sync so ncm-cli next/prev sees the same queue.
                if let Err(e) = cli
                    .queue_add_song(&track.id.encrypted_id, track.id.original_id)
                    .await
                {
                    warn!(
                        target: "aloud_official::player",
                        "ncm-cli queue add failed (keeping Aloud queue): {e}"
                    );
                }
            }
        }

        let mut queue = self.queue.write().await;

        let item = QueueItem {
            queue_id: Uuid::new_v4(),
            track: track.clone(),
            position: queue.items.len(),
        };

        queue.total_duration_ms += track.duration_ms;
        queue.items.push(item);

        debug!("Added to queue: {}", track.title);
        Ok(())
    }

    /// Replace the entire official queue.
    ///
    /// An empty `tracks` list clears the queue. Catalog list `playable` flags
    /// are kept on each track for display but do not filter the queue.
    pub async fn queue_replace(&self, tracks: Vec<OfficialTrack>) -> Result<(), PlaybackError> {
        self.queue_clear().await?;
        for track in tracks {
            self.queue_add(track).await?;
        }
        Ok(())
    }

    /// Clear Aloud + ncm-cli queues.
    pub async fn queue_clear(&self) -> Result<(), PlaybackError> {
        if let Ok(cli) = self.require_cli().await {
            if let Err(e) = cli.queue_clear().await {
                warn!(
                    target: "aloud_official::player",
                    "ncm-cli queue clear failed (clearing Aloud queue anyway): {e}"
                );
            }
        }

        let mut queue = self.queue.write().await;
        queue.items.clear();
        queue.current_index = -1;
        queue.total_duration_ms = 0;
        Ok(())
    }

    /// Remove from queue by queue ID.
    pub async fn queue_remove(&self, queue_id: Uuid) -> Result<(), PlaybackError> {
        let mut queue = self.queue.write().await;

        if let Some(pos) = queue.items.iter().position(|i| i.queue_id == queue_id) {
            let removed = queue.items.remove(pos);
            queue.total_duration_ms = queue
                .total_duration_ms
                .saturating_sub(removed.track.duration_ms);

            for (i, item) in queue.items.iter_mut().enumerate() {
                item.position = i;
            }
            if queue.current_index as usize >= queue.items.len() {
                queue.current_index = if queue.items.is_empty() {
                    -1
                } else {
                    queue.items.len() as i32 - 1
                };
            }
        }

        Ok(())
    }

    /// Health for the `mpv` component only.
    ///
    /// Outside a session: mpv binary on PATH.
    /// During a session: live socket/IPC / socket-bound PID (not PATH alone).
    /// Do not fold ncm-cli discovery into this bit — that belongs on
    /// `official_service` / `service_connected`. Folding CLI into `mpv` made
    /// GET /health report `mpv: false` even when the player process was up.
    pub async fn health_check(&self) -> Result<bool, PlaybackError> {
        let cli_ok = self.cli.read().await.is_some();
        if self.session_active.load(Ordering::SeqCst) {
            self.ensure_owned_mpv_pid().await;
        }
        let mpv_ok = if self.session_active.load(Ordering::SeqCst) {
            self.session_mpv_healthy().await
        } else {
            mpv_available()
        };

        let mut state = self.state.write().await;
        state.mpv_healthy = mpv_ok;
        state.service_connected = self.credentials.has_app_credentials() && cli_ok;

        Ok(mpv_ok)
    }

    /// Start path no longer launches a competing mpv.
    pub async fn start(&self) -> Result<(), PlaybackError> {
        let mut state = self.state.write().await;
        state.mpv_healthy = mpv_available();
        state.service_connected = self.credentials.has_app_credentials()
            && self.cli.read().await.is_some();
        Ok(())
    }

    /// Shutdown: stop playback + owned mpv cleanup.
    pub async fn shutdown(&self) -> Result<(), PlaybackError> {
        let _ = self.stop().await;
        let mut state = self.state.write().await;
        state.mpv_healthy = false;
        state.state = PlayState::Stopped;
        Ok(())
    }

    async fn ensure_ready_for_play(&self) -> Result<(), PlaybackError> {
        if !self.credentials.keychain_available() || !self.credentials.has_app_credentials() {
            return Err(PlaybackError::ServiceUnavailable(
                "App credentials not configured".to_string(),
            ));
        }
        if self.cli.read().await.is_none() {
            return Err(PlaybackError::ServiceUnavailable(
                "ncm-cli not available".to_string(),
            ));
        }
        if !mpv_available() {
            return Err(PlaybackError::MpvFailed(
                "mpv not found on PATH (required for official play)".into(),
            ));
        }
        let auth_status = self.auth.status().await;
        if !auth_status.logged_in {
            return Err(PlaybackError::ServiceUnavailable(
                "Not logged in".to_string(),
            ));
        }
        Ok(())
    }

    async fn resolve_original_id(
        &self,
        encrypted_id: &str,
        original_id: Option<i64>,
    ) -> Result<i64, PlaybackError> {
        if let Some(id) = original_id.filter(|v| *v != 0) {
            return Ok(id);
        }

        {
            let state = self.state.read().await;
            if let Some(track) = state.current_track.as_ref() {
                if track.id.encrypted_id == encrypted_id && track.id.original_id != 0 {
                    return Ok(track.id.original_id);
                }
            }
        }

        {
            let queue = self.queue.read().await;
            if let Some(item) = queue
                .items
                .iter()
                .find(|i| i.track.id.encrypted_id == encrypted_id)
            {
                if item.track.id.original_id != 0 {
                    return Ok(item.track.id.original_id);
                }
            }
        }

        Err(PlaybackError::ServiceUnavailable(
            "originalId is required for official play (pass PlayRequest.originalId or queue the track first)"
                .into(),
        ))
    }

    async fn track_from_queue_or_ids(&self, encrypted_id: &str, original_id: i64) -> OfficialTrack {
        if let Some(item) = self
            .queue
            .read()
            .await
            .items
            .iter()
            .find(|i| i.track.id.encrypted_id == encrypted_id)
        {
            return item.track.clone();
        }
        OfficialTrack {
            id: TrackId::new(encrypted_id.to_string(), original_id),
            title: String::new(),
            artist: String::new(),
            album: None,
            duration_ms: 0,
            cover_url: None,
            playable: true,
            unavailable_reason: None,
            aliases: None,
        }
    }

    async fn apply_cli_state(&self, cli_state: &CliPlayerState) {
        let play_state = match cli_state.status.as_str() {
            "playing" | "play" => PlayState::Playing,
            "paused" | "pause" => PlayState::Paused,
            "buffering" | "loading" => PlayState::Buffering,
            _ => {
                if self.session_active.load(Ordering::SeqCst) {
                    PlayState::Playing
                } else {
                    PlayState::Stopped
                }
            }
        };

        let mpv_healthy = self.session_mpv_healthy().await;

        let mut state = self.state.write().await;
        state.state = play_state;
        state.position_ms = (cli_state.position_secs * 1000.0).max(0.0) as u64;
        if let Some(d) = cli_state.duration_secs {
            state.duration_ms = (d * 1000.0).max(0.0) as u64;
        }
        if let Some(vol) = cli_state.volume {
            state.volume = (vol / 100.0).clamp(0.0, 1.0) as f32;
        }

        if let Some(track) = state.current_track.as_mut() {
            if let Some(ref title) = cli_state.title {
                if !title.is_empty() {
                    track.title = title.clone();
                }
            }
            if let Some(ref artist) = cli_state.artist {
                if !artist.is_empty() {
                    track.artist = artist.clone();
                }
            }
            if let Some(d) = cli_state.duration_secs {
                track.duration_ms = (d * 1000.0).max(0.0) as u64;
            }
        }

        state.mpv_healthy = mpv_healthy;
        state.timestamp = Utc::now();
        let _ = self.event_tx.send(PlayerEvent::StateChanged(state.clone()));
    }

    /// Live mpv health for an official session.
    ///
    /// Owned-PID matching alone is too strict: macOS `ps` can truncate argv so
    /// the socket never appears, and cold starts can miss the first snapshot.
    /// IPC responsiveness / socket-bound PIDs are the ground truth.
    async fn session_mpv_healthy(&self) -> bool {
        if let Some(pid) = *self.owned_mpv_pid.lock().await {
            if pid_alive(pid) && list_ncm_mpv_pids().contains(&pid) {
                return true;
            }
        }
        if ncm_mpv_ipc_healthy() {
            return true;
        }
        !list_ncm_mpv_pids().is_empty()
    }

    /// If play raced ahead of mpv spawn, adopt a socket-bound PID later.
    async fn ensure_owned_mpv_pid(&self) {
        {
            let mut guard = self.owned_mpv_pid.lock().await;
            if let Some(pid) = *guard {
                if pid_alive(pid) {
                    return;
                }
                *guard = None;
            }
        }
        let before = HashSet::new();
        let owned = tokio::task::spawn_blocking(move || {
            resolve_owned_mpv_pid_with_retry(
                &before,
                1,
                std::time::Duration::from_millis(0),
            )
        })
        .await
        .ok()
        .flatten();
        if let Some(pid) = owned {
            let mut guard = self.owned_mpv_pid.lock().await;
            if guard.is_none() {
                *guard = Some(pid);
            }
        }
    }

    fn check_active_session(&self) -> Result<(), PlaybackError> {
        if !self.session_active.load(Ordering::SeqCst) {
            return Err(PlaybackError::NoSession);
        }
        Ok(())
    }

    async fn update_state(&self, play_state: PlayState) {
        let mut state = self.state.write().await;
        state.state = play_state;
        state.timestamp = Utc::now();
        let _ = self.event_tx.send(PlayerEvent::StateChanged(state.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_player() -> OfficialPlayer {
        let credentials = Arc::new(CredentialStore::with_service_name("com.aloud.test"));
        let auth = Arc::new(AuthService::new(credentials.clone()));
        OfficialPlayer::new(auth, credentials)
    }

    #[tokio::test]
    async fn test_initial_state() {
        let player = create_test_player();
        let state = player.get_state().await;

        assert_eq!(state.state, PlayState::Stopped);
        assert!(state.current_track.is_none());
    }

    #[tokio::test]
    async fn test_queue_operations() {
        let player = create_test_player();

        let track = OfficialTrack {
            id: TrackId::new("a".repeat(32), 12345),
            title: "Test Song".to_string(),
            artist: "Test Artist".to_string(),
            album: Some("Test Album".to_string()),
            duration_ms: 180000,
            cover_url: None,
            playable: true,
            unavailable_reason: None,
            aliases: None,
        };

        player.queue_add(track.clone()).await.unwrap();

        let queue = player.get_queue().await;
        assert_eq!(queue.items.len(), 1);
        assert_eq!(queue.total_duration_ms, 180000);

        player.queue_clear().await.unwrap();
        let queue = player.get_queue().await;
        assert!(queue.items.is_empty());
    }

    #[tokio::test]
    async fn test_play_without_credentials() {
        let player = create_test_player();
        let result = player.play("test_track_id", Some(1)).await;

        assert!(matches!(result, Err(PlaybackError::ServiceUnavailable(_))));
    }

    #[tokio::test]
    async fn test_seek_requires_session() {
        let player = create_test_player();
        let result = player.seek(1000).await;
        assert!(matches!(result, Err(PlaybackError::NoSession)));
    }

    #[tokio::test]
    async fn test_queue_replace_accepts_list_unplayable_signals() {
        let player = create_test_player();
        let bad = OfficialTrack {
            id: TrackId::new("c".repeat(32), 1),
            title: "Nope".into(),
            artist: "X".into(),
            album: None,
            duration_ms: 60_000,
            cover_url: None,
            playable: false,
            unavailable_reason: Some("visible=false".into()),
            aliases: None,
        };
        player.queue_replace(vec![bad.clone()]).await.expect("enqueue");
        let queue = player.get_queue().await;
        assert_eq!(queue.items.len(), 1);
        assert!(!queue.items[0].track.playable);
        assert_eq!(
            queue.items[0].track.unavailable_reason.as_deref(),
            Some("visible=false")
        );
    }

    #[tokio::test]
    async fn test_queue_add_accepts_visible_false_list_signal() {
        let player = create_test_player();
        let track = OfficialTrack {
            id: TrackId::new("d".repeat(32), 2),
            title: "List-gated title".into(),
            artist: "Artist".into(),
            album: None,
            duration_ms: 90_000,
            cover_url: None,
            playable: false,
            unavailable_reason: Some(
                "Track is not visible/playable on the official catalog".into(),
            ),
            aliases: None,
        };
        player.queue_add(track).await.expect("add");
        assert_eq!(player.get_queue().await.items.len(), 1);
    }

    #[tokio::test]
    async fn apply_cli_state_updates_title_and_position_for_progress_checks() {
        // Live verification must use official player state (id/title + position),
        // not ncm-cli exit 0 / 「歌曲已发送到播放服务」 alone.
        let player = create_test_player();
        player.session_active.store(true, Ordering::SeqCst);
        {
            let mut state = player.state.write().await;
            state.current_track = Some(OfficialTrack {
                id: TrackId::new("e".repeat(32), 42),
                title: "before".into(),
                artist: "a".into(),
                album: None,
                duration_ms: 180_000,
                cover_url: None,
                playable: false,
                unavailable_reason: Some("visible=false".into()),
                aliases: None,
            });
            state.position_ms = 0;
        }

        player
            .apply_cli_state(&crate::ncm_cli::CliPlayerState {
                status: "playing".into(),
                title: Some("Tonight (I Wish I Was Your Boy)".into()),
                artist: Some("Artist".into()),
                position_secs: 1.25,
                duration_secs: Some(200.0),
                volume: Some(50.0),
                encrypted_id: None,
                original_id: None,
            })
            .await;

        let first = player.get_state().await;
        assert_eq!(
            first.current_track.as_ref().map(|t| t.title.as_str()),
            Some("Tonight (I Wish I Was Your Boy)")
        );
        assert_eq!(first.position_ms, 1250);

        player
            .apply_cli_state(&crate::ncm_cli::CliPlayerState {
                status: "playing".into(),
                title: Some("Tonight (I Wish I Was Your Boy)".into()),
                artist: Some("Artist".into()),
                position_secs: 3.5,
                duration_secs: Some(200.0),
                volume: Some(50.0),
                encrypted_id: None,
                original_id: None,
            })
            .await;

        let second = player.get_state().await;
        assert!(
            second.position_ms > first.position_ms,
            "position must advance to count as real progress (got {} then {})",
            first.position_ms,
            second.position_ms
        );
        assert_eq!(second.position_ms, 3500);
    }

    #[tokio::test]
    async fn test_resolve_original_id_from_queue() {
        let player = create_test_player();
        let enc = "B".repeat(32);
        player
            .queue_add(OfficialTrack {
                id: TrackId::new(enc.clone(), 1847219367),
                title: "THOME".into(),
                artist: "Beautiful".into(),
                album: None,
                duration_ms: 0,
                cover_url: None,
                playable: true,
                unavailable_reason: None,
                aliases: None,
            })
            .await
            .unwrap();

        let id = player.resolve_original_id(&enc, None).await.unwrap();
        assert_eq!(id, 1847219367);
    }

    #[tokio::test]
    async fn stop_clears_session_even_without_owned_pid() {
        let player = create_test_player();
        // Simulate an official session whose mpv PID was never resolved.
        player.session_active.store(true, Ordering::SeqCst);
        *player.owned_mpv_pid.lock().await = None;

        player.stop().await.expect("stop");

        assert!(!player.session_active.load(Ordering::SeqCst));
        let state = player.get_state().await;
        assert_eq!(state.state, PlayState::Stopped);
        assert!(!state.mpv_healthy);
        assert!(player.owned_mpv_pid.lock().await.is_none());
    }

    #[tokio::test]
    async fn get_state_mpv_healthy_false_when_session_inactive() {
        let player = create_test_player();
        let state = player.get_state().await;
        assert!(!state.mpv_healthy);
    }

    #[tokio::test]
    async fn health_check_reports_mpv_without_requiring_cli_when_idle() {
        let player = create_test_player();
        // CLI not attached — mpv component must still reflect PATH presence,
        // not fold into a false negative from missing ncm-cli handle.
        let mpv = player.health_check().await.expect("health");
        assert_eq!(mpv, mpv_available());
    }

    #[tokio::test]
    async fn stop_clears_session_and_reports_no_socket_bound_pids() {
        // Verification contract for quiet stop: after stop, list_ncm_mpv_pids
        // for the resolved socket must be empty. We cannot spawn real ncm-cli
        // here; assert session bookkeeping + that teardown left no PIDs on the
        // (likely absent) socket in the test environment.
        let player = create_test_player();
        player.session_active.store(true, Ordering::SeqCst);
        *player.owned_mpv_pid.lock().await = Some(9_999_999); // dead pid

        player.stop().await.expect("stop");

        assert!(!player.session_active.load(Ordering::SeqCst));
        assert!(player.owned_mpv_pid.lock().await.is_none());
        let leftovers = list_ncm_mpv_pids();
        assert!(
            leftovers.is_empty(),
            "quiet stop must leave no socket-bound ncm-cli/mpv PIDs (got {leftovers:?})"
        );
    }
}
