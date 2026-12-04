//! Official player - orchestrates NetEase Open Platform playback.
//!
//! HARD CONSTRAINTS:
//! - Streaming stays on official path: Open Platform API + official playback service + mpv
//! - Never send streaming audio into a self-built audio engine
//! - No unofficial APIs, no browser/HTMLAudio direct stream URLs

use crate::auth::AuthService;
use crate::credentials::CredentialStore;
use crate::mpv::MpvManager;
use aloud_types::{
    OfficialPlayerState, OfficialTrack, PlayState, PlaybackError, QueueItem, QueueState, TrackId,
};
use chrono::Utc;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tracing::{debug, error, info, warn};
use uuid::Uuid;

/// Official player state events.
#[derive(Debug, Clone)]
pub enum PlayerEvent {
    StateChanged(OfficialPlayerState),
    TrackStarted(OfficialTrack),
    TrackEnded(OfficialTrack),
    Error(String),
}

/// Official player - manages playback via official service + mpv.
pub struct OfficialPlayer {
    mpv: Arc<MpvManager>,
    auth: Arc<AuthService>,
    credentials: Arc<CredentialStore>,
    state: RwLock<OfficialPlayerState>,
    queue: RwLock<QueueState>,
    event_tx: broadcast::Sender<PlayerEvent>,
}

impl OfficialPlayer {
    /// Create a new official player.
    pub fn new(
        mpv: Arc<MpvManager>,
        auth: Arc<AuthService>,
        credentials: Arc<CredentialStore>,
    ) -> Self {
        let (event_tx, _) = broadcast::channel(100);

        Self {
            mpv,
            auth,
            credentials,
            state: RwLock::new(OfficialPlayerState::default()),
            queue: RwLock::new(QueueState::default()),
            event_tx,
        }
    }

    /// Subscribe to player events.
    pub fn subscribe(&self) -> broadcast::Receiver<PlayerEvent> {
        self.event_tx.subscribe()
    }

    /// Get current player state.
    pub async fn get_state(&self) -> OfficialPlayerState {
        self.state.read().await.clone()
    }

    /// Get current queue state.
    pub async fn get_queue(&self) -> QueueState {
        self.queue.read().await.clone()
    }

    /// Play a track by encrypted ID.
    ///
    /// Official play via ncm-cli+mpv is intentionally **unwired** in this build
    /// until PM confirms mpv shows neither a desktop window nor a Dock icon on
    /// the target Mac. No mpv wrapper and no Tauri/libmpv embed are introduced.
    /// Existing `/v1/official-player/*` contract is preserved; clients receive a
    /// clear non-success error.
    pub async fn play(&self, track_id: &str) -> Result<(), PlaybackError> {
        if !self.credentials.keychain_available() || !self.credentials.has_app_credentials() {
            return Err(PlaybackError::ServiceUnavailable(
                "App credentials not configured".to_string(),
            ));
        }

        let auth_status = self.auth.status().await;
        if !auth_status.logged_in {
            return Err(PlaybackError::ServiceUnavailable(
                "Not logged in".to_string(),
            ));
        }

        warn!(
            "Official play left unwired pending headless mpv confirmation (no window/Dock). track_len={}",
            track_id.len()
        );

        Err(PlaybackError::ServiceUnavailable(
            "Official play unwired until headless mpv is confirmed (no window/Dock icon)"
                .to_string(),
        ))
    }

    /// Pause playback.
    pub async fn pause(&self) -> Result<(), PlaybackError> {
        self.check_active_session()?;
        self.mpv.pause().await?;
        self.update_state(PlayState::Paused).await;
        Ok(())
    }

    /// Resume playback.
    pub async fn resume(&self) -> Result<(), PlaybackError> {
        self.check_active_session()?;
        self.mpv.resume().await?;
        self.update_state(PlayState::Playing).await;
        Ok(())
    }

    /// Stop playback.
    pub async fn stop(&self) -> Result<(), PlaybackError> {
        if self.mpv.is_healthy() {
            self.mpv.stop_playback().await?;
        }

        let mut state = self.state.write().await;
        state.state = PlayState::Stopped;
        state.current_track = None;
        state.position_ms = 0;
        state.timestamp = Utc::now();

        let _ = self.event_tx.send(PlayerEvent::StateChanged(state.clone()));
        Ok(())
    }

    /// Seek to position.
    ///
    /// NOTE: Seek may not be supported by official service.
    /// If not supported, returns PLAYBACK_SEEK_UNSUPPORTED error.
    pub async fn seek(&self, position_ms: u64) -> Result<(), PlaybackError> {
        self.check_active_session()?;

        warn!("Seek stability with official service is unverified");

        self.mpv.seek(position_ms as f64 / 1000.0).await?;

        let mut state = self.state.write().await;
        state.position_ms = position_ms;
        state.timestamp = Utc::now();

        Ok(())
    }

    /// Set volume.
    pub async fn set_volume(&self, volume: f32) -> Result<(), PlaybackError> {
        let vol = (volume.clamp(0.0, 1.0) * 100.0) as f64;
        self.mpv.set_volume(vol).await?;

        let mut state = self.state.write().await;
        state.volume = volume;

        Ok(())
    }

    /// Add track to queue.
    pub async fn queue_add(&self, track: OfficialTrack) -> Result<(), PlaybackError> {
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

    /// Clear queue.
    pub async fn queue_clear(&self) -> Result<(), PlaybackError> {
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
            queue.total_duration_ms = queue.total_duration_ms.saturating_sub(removed.track.duration_ms);

            for (i, item) in queue.items.iter_mut().enumerate() {
                item.position = i;
            }
        }

        Ok(())
    }

    /// Check mpv and service health.
    pub async fn health_check(&self) -> Result<bool, PlaybackError> {
        let mpv_healthy = self.mpv.health_check().await.unwrap_or(false);

        let mut state = self.state.write().await;
        state.mpv_healthy = mpv_healthy;
        state.service_connected = self.credentials.has_app_credentials();

        Ok(mpv_healthy)
    }

    /// Start the player (initialize mpv).
    pub async fn start(&self) -> Result<(), PlaybackError> {
        self.mpv.start().await?;

        let mut state = self.state.write().await;
        state.mpv_healthy = true;
        state.service_connected = self.credentials.has_app_credentials();

        Ok(())
    }

    /// Stop the player (shutdown mpv).
    pub async fn shutdown(&self) -> Result<(), PlaybackError> {
        self.mpv.stop().await?;

        let mut state = self.state.write().await;
        state.mpv_healthy = false;
        state.state = PlayState::Stopped;

        Ok(())
    }

    fn check_active_session(&self) -> Result<(), PlaybackError> {
        if !self.mpv.is_healthy() {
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
        let mpv = Arc::new(MpvManager::new(None));

        OfficialPlayer::new(mpv, auth, credentials)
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
        let result = player.play("test_track_id").await;

        assert!(matches!(result, Err(PlaybackError::ServiceUnavailable(_))));
    }
}
