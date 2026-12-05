//! Official service - unified access to NetEase features via ncm-cli.
//!
//! Login, official play controls, catalog search, playlists, daily recommend,
//! lyrics, seek, previous/next, and queue are wired through ncm-cli + mpv.
//! Official-import stays unconnected.

use crate::auth::AuthService;
use crate::credentials::{CredentialStore, KeychainProbeResult};
use crate::gateway::{looks_like_quota_exceeded, OfficialGateway};
use crate::mpv::mpv_available;
use crate::ncm_cli::NcmCli;
use crate::player::OfficialPlayer;
use aloud_types::{
    ApiError, CatalogSearchResponse, CredentialsConfigResponse, DailyRecommendResponse,
    ErrorCode, KeychainProbeState, OfficialTrack, PlaylistListResponse, PlaylistTracksResponse,
    QuotaStatus, TrackLyricsResponse,
};
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, warn};

/// Official service configuration.
#[derive(Debug, Clone)]
pub struct OfficialServiceConfig {
    /// Cache TTL for track metadata (seconds).
    pub track_cache_ttl_secs: i64,
    /// Search results limit.
    pub search_limit: u32,
}

impl Default for OfficialServiceConfig {
    fn default() -> Self {
        Self {
            track_cache_ttl_secs: 3600,
            search_limit: 20,
        }
    }
}

/// Official service - NetEase Cloud Music Open Platform integration.
pub struct OfficialService {
    pub auth: Arc<AuthService>,
    pub player: Arc<OfficialPlayer>,
    pub credentials: Arc<CredentialStore>,
    cli: RwLock<Option<NcmCli>>,
    config: OfficialServiceConfig,
    gateway: OfficialGateway,
    /// True when keychain is usable and app credentials exist (auth path).
    official_ready_for_auth: RwLock<bool>,
}

impl OfficialService {
    /// Create a new official service.
    pub fn new(config: OfficialServiceConfig) -> Self {
        let credentials = Arc::new(CredentialStore::new());
        let auth = Arc::new(AuthService::new(credentials.clone()));
        let player = Arc::new(OfficialPlayer::new(auth.clone(), credentials.clone()));

        Self {
            auth,
            player,
            credentials,
            cli: RwLock::new(None),
            config,
            gateway: OfficialGateway::new(),
            official_ready_for_auth: RwLock::new(false),
        }
    }

    /// Create with custom components (for testing).
    pub fn with_components(
        credentials: Arc<CredentialStore>,
        auth: Arc<AuthService>,
        player: Arc<OfficialPlayer>,
        config: OfficialServiceConfig,
    ) -> Self {
        Self {
            auth,
            player,
            credentials,
            cli: RwLock::new(None),
            config,
            gateway: OfficialGateway::new(),
            official_ready_for_auth: RwLock::new(false),
        }
    }

    /// Start the service (keychain probe + ncm-cli discovery). Never hangs on keychain.
    pub async fn start(&self) -> Result<(), ApiError> {
        info!("Starting official service");

        let probe = self.credentials.probe_at_startup();
        match probe {
            KeychainProbeResult::Ready => {
                info!("Keychain ready with app credentials");
            }
            KeychainProbeResult::Empty => {
                warn!("App credentials not configured — official login unavailable");
            }
            KeychainProbeResult::Unavailable => {
                warn!(
                    "Keychain unavailable (denied/timeout) — official features degraded; HTTP/WS continue"
                );
            }
        }

        match NcmCli::discover() {
            Ok(cli) => {
                if let Err(e) = cli.ensure_player_mpv() {
                    warn!("Could not ensure ncm-cli player=mpv: {e}");
                }
                if probe == KeychainProbeResult::Ready {
                    if let Ok(creds) = self.credentials.get_app_credentials() {
                        if let Err(e) = cli.sync_app_credentials(&creds.app_id, &creds.private_key)
                        {
                            warn!("Failed to sync credentials into ncm-cli config: {e}");
                        }
                    }
                }
                self.auth.set_cli(cli.clone()).await;
                self.player.set_cli(cli.clone()).await;
                *self.cli.write().await = Some(cli);
                info!("ncm-cli discovered for official login + play");
            }
            Err(e) => {
                warn!("ncm-cli not available: {e}");
            }
        }

        if !mpv_available() {
            warn!("mpv not found on PATH — official play will stay not-ready");
        }

        let auth_ready = probe == KeychainProbeResult::Ready
            && self.cli.read().await.is_some()
            && self.credentials.keychain_available();
        *self.official_ready_for_auth.write().await = auth_ready;

        let _ = self.player.start().await;

        Ok(())
    }

    /// Whether official auth path is usable (creds + keychain + ncm-cli).
    pub async fn auth_path_ready(&self) -> bool {
        *self.official_ready_for_auth.read().await
    }

    /// Official playback layer target readiness for hand-off and play.
    ///
    /// Ready when keychain + app credentials + ncm-cli + mpv + logged-in session.
    pub async fn playback_target_ready(&self) -> bool {
        self.playback_not_ready_detail().await.is_none()
    }

    /// Human-readable reason the official playback target is not ready (no secrets).
    pub async fn playback_target_not_ready_reason(&self) -> String {
        self.playback_not_ready_detail()
            .await
            .unwrap_or_else(|| "Official playback target not ready".into())
    }

    async fn playback_not_ready_detail(&self) -> Option<String> {
        if !self.credentials.keychain_available() {
            return Some("Keychain unavailable — official features degraded".into());
        }
        if !self.credentials.has_app_credentials() {
            return Some("Official service not available - credentials not configured".into());
        }
        if self.cli.read().await.is_none() {
            return Some("ncm-cli not available".into());
        }
        if !mpv_available() {
            return Some("mpv not available — required for official play".into());
        }
        let status = self.auth.status().await;
        if !status.logged_in {
            return Some("Official service not available - user not logged in".into());
        }
        None
    }

    /// Stop the service.
    pub async fn stop(&self) -> Result<(), ApiError> {
        info!("Stopping official service");
        let _ = self.player.shutdown().await;
        Ok(())
    }

    /// Get current quota status.
    pub async fn quota_status(&self) -> QuotaStatus {
        self.gateway.quota_status().await
    }

    /// Check if quota is exceeded.
    pub async fn is_quota_exceeded(&self) -> bool {
        self.gateway.is_quota_exceeded().await
    }

    /// Search the official catalog via ncm-cli (cached / coalesced / quota-gated).
    pub async fn search(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<CatalogSearchResponse, ApiError> {
        let query = query.trim();
        if query.is_empty() {
            return Err(ApiError::new(
                ErrorCode::CatalogNoResults,
                "Search query `q` is required",
            ));
        }

        self.check_prerequisites().await?;
        self.ensure_quota_allows().await?;

        let limit = limit.clamp(1, 100).min(self.config.search_limit.max(1));
        let key = OfficialGateway::search_cache_key(query, limit, offset);

        if let Some(cached) = self.gateway.get_cached_search(&key).await {
            return Ok(cached);
        }

        let (is_leader, slot) = self.gateway.begin_search_inflight(&key).await;
        if !is_leader {
            // Wait for the in-flight identical query instead of punching through.
            let guard = slot.lock().await;
            if let Some(resp) = guard.clone() {
                return Ok(resp);
            }
            drop(guard);
            // Leader failed without publishing — fall through only if still needed.
            if let Some(cached) = self.gateway.get_cached_search(&key).await {
                return Ok(cached);
            }
            return Err(ApiError::new(
                ErrorCode::CatalogServiceUnavailable,
                "Official search is busy; retry shortly",
            ));
        }

        let result = self.execute_search(query, limit, offset).await;
        match &result {
            Ok(resp) => {
                *slot.lock().await = Some(resp.clone());
                self.gateway.put_search(key.clone(), resp.clone()).await;
            }
            Err(e) if e.code == ErrorCode::QuotaExceeded => {
                // already tripped in execute_search
            }
            Err(_) => {}
        }
        self.gateway.end_search_inflight(&key).await;
        result
    }

    async fn execute_search(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<CatalogSearchResponse, ApiError> {
        let cli = self.require_cli().await?;
        self.gateway.throttle_cli().await;

        match cli.search_songs(query, limit, offset).await {
            Ok((tracks, total)) => {
                let has_more = (offset as u64 + tracks.len() as u64) < total as u64;
                Ok(CatalogSearchResponse {
                    tracks,
                    total,
                    offset,
                    has_more,
                })
            }
            Err(e) => Err(self.map_cli_catalog_error(e).await),
        }
    }

    /// Get track info by official ID (encrypted 32-hex or original numeric).
    ///
    /// Uses the gateway track cache filled by search. Does not call unofficial APIs.
    pub async fn get_track(&self, official_id: &str) -> Result<OfficialTrack, ApiError> {
        self.check_prerequisites().await?;
        self.ensure_quota_allows().await?;

        let id = official_id.trim();
        if id.is_empty() {
            return Err(ApiError::new(
                ErrorCode::CatalogTrackNotFound,
                "Track id is required",
            ));
        }

        if let Some(track) = self.gateway.get_cached_track(id).await {
            return Ok(track);
        }

        Err(ApiError::new(
            ErrorCode::CatalogTrackNotFound,
            "Track not in official catalog cache — search first, then fetch by id",
        ))
    }

    /// Get track info by original (numeric) ID.
    pub async fn get_track_by_original_id(&self, original_id: i64) -> Result<OfficialTrack, ApiError> {
        self.get_track(&original_id.to_string()).await
    }

    /// List user-created + user-collected playlists via ncm-cli (cached).
    pub async fn list_playlists(&self) -> Result<PlaylistListResponse, ApiError> {
        self.check_prerequisites().await?;
        self.ensure_quota_allows().await?;

        if let Some(cached) = self.gateway.get_cached_playlist_list().await {
            return Ok(cached);
        }

        let cli = self.require_cli().await?;
        self.gateway.throttle_cli().await;
        let mut playlists = match cli.playlist_created().await {
            Ok(p) => p,
            Err(e) => return Err(self.map_cli_catalog_error(e).await),
        };
        self.gateway.throttle_cli().await;
        match cli.playlist_collected().await {
            Ok(mut collected) => playlists.append(&mut collected),
            Err(e) => return Err(self.map_cli_catalog_error(e).await),
        }

        let response = PlaylistListResponse { playlists };
        self.gateway.put_playlist_list(response.clone()).await;
        Ok(response)
    }

    /// Playlist tracks via `ncm-cli playlist tracks` (playability marked; cached).
    pub async fn playlist_tracks(
        &self,
        playlist_id: &str,
    ) -> Result<PlaylistTracksResponse, ApiError> {
        self.check_prerequisites().await?;
        self.ensure_quota_allows().await?;

        let id = playlist_id.trim();
        if id.is_empty() {
            return Err(ApiError::new(
                ErrorCode::CatalogNoResults,
                "Playlist id is required",
            ));
        }

        if let Some(cached) = self.gateway.get_cached_playlist_tracks(id).await {
            return Ok(cached);
        }

        let cli = self.require_cli().await?;
        self.gateway.throttle_cli().await;
        let tracks = match cli.playlist_tracks(id).await {
            Ok(t) => t,
            Err(e) => return Err(self.map_cli_catalog_error(e).await),
        };
        let response = PlaylistTracksResponse {
            playlist_id: id.to_string(),
            tracks,
        };
        self.gateway.put_playlist_tracks(response.clone()).await;
        Ok(response)
    }

    /// Daily recommend via `ncm-cli recommend daily` (cached).
    pub async fn daily_recommend(&self) -> Result<DailyRecommendResponse, ApiError> {
        self.check_prerequisites().await?;
        self.ensure_quota_allows().await?;

        if let Some(cached) = self.gateway.get_cached_daily().await {
            return Ok(cached);
        }

        let cli = self.require_cli().await?;
        self.gateway.throttle_cli().await;
        let tracks = match cli.recommend_daily().await {
            Ok(t) => t,
            Err(e) => return Err(self.map_cli_catalog_error(e).await),
        };
        let response = DailyRecommendResponse { tracks };
        self.gateway.put_daily(response.clone()).await;
        Ok(response)
    }

    /// Lyrics via `ncm-cli song lyric --songId` (cached).
    pub async fn track_lyrics(&self, official_id: &str) -> Result<TrackLyricsResponse, ApiError> {
        self.check_prerequisites().await?;
        self.ensure_quota_allows().await?;

        let id = official_id.trim();
        if id.is_empty() {
            return Err(ApiError::new(
                ErrorCode::CatalogTrackNotFound,
                "Track id is required for lyrics",
            ));
        }

        if let Some(cached) = self.gateway.get_cached_lyrics(id).await {
            return Ok(cached);
        }

        let cli = self.require_cli().await?;
        self.gateway.throttle_cli().await;
        let lyrics = match cli.song_lyric(id).await {
            Ok(l) => l,
            Err(e) => return Err(self.map_cli_catalog_error(e).await),
        };
        self.gateway.put_lyrics(lyrics.clone()).await;
        Ok(lyrics)
    }

    /// Cached playability only (None = unknown / not searched yet).
    pub async fn cached_playability(
        &self,
        encrypted_id: &str,
    ) -> Option<(bool, Option<String>)> {
        if let Some(hit) = self.gateway.get_playability(encrypted_id).await {
            return Some(hit);
        }
        self.gateway
            .get_cached_track(encrypted_id)
            .await
            .map(|t| (t.playable, t.unavailable_reason))
    }

    /// Check if a track is playable (cache first).
    pub async fn is_track_playable(&self, encrypted_id: &str) -> Result<bool, ApiError> {
        if let Some((playable, _)) = self.cached_playability(encrypted_id).await {
            return Ok(playable);
        }
        match self.get_track(encrypted_id).await {
            Ok(track) => Ok(track.playable),
            Err(e) if e.code == ErrorCode::CatalogTrackNotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Ensure a track is playable before enqueue / play. Returns TrackUnavailable if not.
    pub async fn require_playable_track(
        &self,
        track: &OfficialTrack,
    ) -> Result<(), ApiError> {
        if let Some((playable, reason)) =
            self.gateway.get_playability(&track.id.encrypted_id).await
        {
            if !playable {
                return Err(ApiError::new(
                    ErrorCode::PlaybackTrackUnavailable,
                    reason.unwrap_or_else(|| "Track is not playable on the official catalog".into()),
                ));
            }
            return Ok(());
        }
        if !track.playable {
            return Err(ApiError::new(
                ErrorCode::PlaybackTrackUnavailable,
                track
                    .unavailable_reason
                    .clone()
                    .unwrap_or_else(|| "Track is not playable on the official catalog".into()),
            ));
        }
        Ok(())
    }

    /// Set quota exceeded status.
    pub async fn set_quota_exceeded(&self, error_message: &str) {
        self.gateway.trip_quota(error_message).await;
    }

    /// Reset quota status.
    pub async fn reset_quota(&self) {
        self.gateway.reset_quota().await;
    }

    async fn ensure_quota_allows(&self) -> Result<(), ApiError> {
        if self.gateway.is_quota_exceeded().await {
            let status = self.gateway.quota_status().await;
            return Err(ApiError::new(
                ErrorCode::QuotaExceeded,
                status.error_message.unwrap_or_else(|| {
                    "Official API quota exceeded. Try later, or listen to imported local files."
                        .into()
                }),
            ));
        }
        Ok(())
    }

    async fn require_cli(&self) -> Result<NcmCli, ApiError> {
        self.cli.read().await.clone().ok_or_else(|| {
            ApiError::new(
                ErrorCode::CatalogServiceUnavailable,
                "ncm-cli not available",
            )
        })
    }

    async fn map_cli_catalog_error(&self, err: aloud_types::PlaybackError) -> ApiError {
        let msg = err.to_string();
        if looks_like_quota_exceeded(&msg) {
            self.gateway
                .trip_quota(
                    "Official API quota exceeded. Try later, or listen to imported local files.",
                )
                .await;
            return ApiError::new(
                ErrorCode::QuotaExceeded,
                "Official API quota exceeded. Try later, or listen to imported local files.",
            );
        }
        let lower = msg.to_lowercase();
        if lower.contains("未登录") || lower.contains("not login") || lower.contains("not logged")
        {
            return ApiError::new(
                ErrorCode::AuthNotLoggedIn,
                "Please log in to search the official catalog",
            );
        }
        ApiError::new(
            ErrorCode::CatalogServiceUnavailable,
            // PlaybackError Display already sanitized via CLI path messages.
            msg,
        )
    }

    /// Current keychain probe state (no secret values).
    pub fn keychain_state(&self) -> KeychainProbeState {
        self.credentials.probe_state()
    }

    /// Re-probe the OS keychain after the user grants Keychain Allow.
    pub async fn reprobe_credentials(&self) -> CredentialsConfigResponse {
        let result = self.credentials.reprobe();
        let keychain_state = result.as_state();
        let credentials_configured = keychain_state == KeychainProbeState::Ready;

        if credentials_configured {
            if let Some(cli) = self.cli.read().await.clone() {
                if let Ok(creds) = self.credentials.get_app_credentials() {
                    let _ = cli.sync_app_credentials(&creds.app_id, &creds.private_key);
                    let _ = cli.ensure_player_mpv();
                }
            }
        }

        *self.official_ready_for_auth.write().await =
            credentials_configured && self.cli.read().await.is_some();

        CredentialsConfigResponse {
            credentials_configured,
            keychain_state,
        }
    }

    async fn check_prerequisites(&self) -> Result<(), ApiError> {
        match self.credentials.probe_state() {
            KeychainProbeState::Unavailable => {
                return Err(ApiError::new(
                    ErrorCode::AuthKeychainUnavailable,
                    "OS keychain unavailable — grant access and re-probe",
                ));
            }
            KeychainProbeState::Empty => {
                return Err(ApiError::new(
                    ErrorCode::AuthCredentialsMissing,
                    "App credentials (AppID/PrivateKey) not configured",
                ));
            }
            KeychainProbeState::Ready => {}
        }

        let auth_status = self.auth.status().await;
        if !auth_status.logged_in {
            return Err(ApiError::new(
                ErrorCode::AuthNotLoggedIn,
                "Please log in to access the official catalog",
            ));
        }

        Ok(())
    }

    /// Configure app credentials (stores in OS keychain only).
    ///
    /// Never logs AppID/PrivateKey values. Returns probe state only.
    pub async fn configure_credentials(
        &self,
        app_id: &str,
        private_key: &str,
    ) -> Result<CredentialsConfigResponse, ApiError> {
        use aloud_types::AppCredentials;

        let creds = AppCredentials {
            app_id: app_id.to_string(),
            private_key: private_key.to_string(),
        };

        self.credentials.set_app_credentials(&creds).map_err(|e| {
            let code = match e {
                aloud_types::AuthError::KeychainUnavailable => ErrorCode::AuthKeychainUnavailable,
                _ => ErrorCode::AuthCredentialsInvalid,
            };
            ApiError::new(code, e.to_string())
        })?;

        if let Some(cli) = self.cli.read().await.clone() {
            let _ = cli.sync_app_credentials(&creds.app_id, &creds.private_key);
            let _ = cli.ensure_player_mpv();
        }

        *self.official_ready_for_auth.write().await =
            self.credentials.keychain_available() && self.cli.read().await.is_some();

        info!("App credentials configured");
        Ok(CredentialsConfigResponse {
            credentials_configured: true,
            keychain_state: KeychainProbeState::Ready,
        })
    }

    /// Clear app credentials.
    pub async fn clear_credentials(&self) -> Result<(), ApiError> {
        self.credentials.clear_app_credentials().map_err(|e| {
            ApiError::new(ErrorCode::InternalError, e.to_string())
        })?;
        *self.official_ready_for_auth.write().await = false;
        info!("App credentials cleared");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_service() -> OfficialService {
        let credentials = Arc::new(CredentialStore::with_service_name("com.aloud.test"));
        let auth = Arc::new(AuthService::new(credentials.clone()));
        let player = Arc::new(OfficialPlayer::new(auth.clone(), credentials.clone()));

        OfficialService::with_components(
            credentials,
            auth,
            player,
            OfficialServiceConfig::default(),
        )
    }

    #[tokio::test]
    async fn test_search_without_credentials() {
        let service = create_test_service();
        let _ = service.credentials.probe_at_startup();
        let result = service.search("test", 20, 0).await;

        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(
            matches!(
                err.code,
                ErrorCode::AuthCredentialsMissing | ErrorCode::AuthKeychainUnavailable
            ),
            "unexpected code {:?}",
            err.code
        );
    }

    #[tokio::test]
    async fn test_playback_target_not_ready_without_login() {
        let service = create_test_service();
        assert!(!service.playback_target_ready().await);
        let reason = service.playback_target_not_ready_reason().await;
        assert!(!reason.is_empty());
    }

    #[tokio::test]
    async fn test_quota_status() {
        let service = create_test_service();

        assert!(!service.is_quota_exceeded().await);

        service.set_quota_exceeded("Test quota exceeded").await;
        assert!(service.is_quota_exceeded().await);

        let status = service.quota_status().await;
        assert!(status.exceeded);
        assert_eq!(
            status.error_message,
            Some("Test quota exceeded".to_string())
        );

        service.reset_quota().await;
        assert!(!service.is_quota_exceeded().await);
    }
}
