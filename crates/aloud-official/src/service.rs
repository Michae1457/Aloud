//! Official service - unified access to NetEase Open Platform features.
//!
//! This module provides catalog search, track info, and playback coordination.
//! All features require official AppID credentials.

use crate::auth::AuthService;
use crate::credentials::CredentialStore;
use crate::mpv::MpvManager;
use crate::player::OfficialPlayer;
use aloud_types::{
    ApiError, AuthError, CatalogError, CatalogSearchResponse, ErrorCode, OfficialTrack,
    QuotaStatus, TrackId,
};
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, error, info, warn};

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
    mpv: Arc<MpvManager>,
    config: OfficialServiceConfig,
    quota_status: RwLock<QuotaStatus>,
}

impl OfficialService {
    /// Create a new official service.
    pub fn new(config: OfficialServiceConfig) -> Self {
        let credentials = Arc::new(CredentialStore::new());
        let auth = Arc::new(AuthService::new(credentials.clone()));
        let mpv = Arc::new(MpvManager::new(None));
        let player = Arc::new(OfficialPlayer::new(mpv.clone(), auth.clone(), credentials.clone()));

        Self {
            auth,
            player,
            credentials,
            mpv,
            config,
            quota_status: RwLock::new(QuotaStatus::default()),
        }
    }

    /// Create with custom components (for testing).
    pub fn with_components(
        credentials: Arc<CredentialStore>,
        auth: Arc<AuthService>,
        mpv: Arc<MpvManager>,
        player: Arc<OfficialPlayer>,
        config: OfficialServiceConfig,
    ) -> Self {
        Self {
            auth,
            player,
            credentials,
            mpv,
            config,
            quota_status: RwLock::new(QuotaStatus::default()),
        }
    }

    /// Start the service (initialize components).
    pub async fn start(&self) -> Result<(), ApiError> {
        info!("Starting official service");

        if !self.credentials.has_app_credentials() {
            warn!("App credentials not configured - official features unavailable");
        }

        Ok(())
    }

    /// Stop the service.
    pub async fn stop(&self) -> Result<(), ApiError> {
        info!("Stopping official service");
        self.player.shutdown().await.map_err(|e| ApiError::new(
            ErrorCode::InternalError,
            e.to_string(),
        ))?;
        Ok(())
    }

    /// Get current quota status.
    pub async fn quota_status(&self) -> QuotaStatus {
        self.quota_status.read().await.clone()
    }

    /// Check if quota is exceeded.
    pub async fn is_quota_exceeded(&self) -> bool {
        self.quota_status.read().await.exceeded
    }

    /// Search the official catalog.
    ///
    /// Requires app credentials and user login.
    /// Returns CATALOG_SERVICE_UNAVAILABLE if credentials missing.
    /// Returns QUOTA_EXCEEDED if API quota exceeded.
    pub async fn search(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<CatalogSearchResponse, ApiError> {
        self.check_prerequisites().await?;

        if self.is_quota_exceeded().await {
            return Err(ApiError::new(
                ErrorCode::QuotaExceeded,
                "API quota exceeded. Official requests have been stopped.",
            ));
        }

        warn!("Catalog search not implemented - requires AppID onboarding");

        Err(ApiError::new(
            ErrorCode::CatalogServiceUnavailable,
            "Catalog search requires official API credentials. Please configure AppID.",
        ))
    }

    /// Get track info by encrypted ID.
    ///
    /// Uses cache when available, falls back to API.
    pub async fn get_track(&self, encrypted_id: &str) -> Result<OfficialTrack, ApiError> {
        self.check_prerequisites().await?;

        if self.is_quota_exceeded().await {
            return Err(ApiError::new(
                ErrorCode::QuotaExceeded,
                "API quota exceeded. Official requests have been stopped.",
            ));
        }

        warn!("Track lookup not implemented - requires AppID onboarding");

        Err(ApiError::new(
            ErrorCode::CatalogServiceUnavailable,
            format!("Track lookup requires official API credentials. Track: {}", encrypted_id),
        ))
    }

    /// Get track info by original (numeric) ID.
    pub async fn get_track_by_original_id(&self, original_id: i64) -> Result<OfficialTrack, ApiError> {
        self.check_prerequisites().await?;

        warn!("Track lookup by original ID not implemented - requires AppID onboarding");

        Err(ApiError::new(
            ErrorCode::CatalogServiceUnavailable,
            format!("Track lookup requires official API credentials. Original ID: {}", original_id),
        ))
    }

    /// Check if a track is playable.
    ///
    /// A track must have visible=true and pass official playability checks.
    pub async fn is_track_playable(&self, encrypted_id: &str) -> Result<bool, ApiError> {
        match self.get_track(encrypted_id).await {
            Ok(track) => Ok(track.playable),
            Err(e) if e.code == ErrorCode::CatalogServiceUnavailable => {
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    /// Set quota exceeded status.
    ///
    /// Called when official API returns quota error.
    /// Stops official requests until quota resets.
    pub async fn set_quota_exceeded(&self, error_message: &str) {
        let mut status = self.quota_status.write().await;
        status.exceeded = true;
        status.error_message = Some(error_message.to_string());

        error!("API quota exceeded: {}", error_message);
    }

    /// Reset quota status.
    pub async fn reset_quota(&self) {
        let mut status = self.quota_status.write().await;
        *status = QuotaStatus::default();
        info!("Quota status reset");
    }

    /// Check prerequisites for official API calls.
    async fn check_prerequisites(&self) -> Result<(), ApiError> {
        if !self.credentials.has_app_credentials() {
            return Err(ApiError::new(
                ErrorCode::AuthCredentialsMissing,
                "App credentials (AppID/PrivateKey) not configured",
            ));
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

    /// Configure app credentials.
    ///
    /// Stores AppID and PrivateKey in OS keychain.
    /// Never store in logs, frontend, repo, or SQLite.
    pub async fn configure_credentials(
        &self,
        app_id: &str,
        private_key: &str,
    ) -> Result<(), ApiError> {
        use aloud_types::AppCredentials;

        let creds = AppCredentials {
            app_id: app_id.to_string(),
            private_key: private_key.to_string(),
        };

        self.credentials.set_app_credentials(&creds).map_err(|e| {
            ApiError::new(ErrorCode::AuthCredentialsInvalid, e.to_string())
        })?;

        info!("App credentials configured");
        Ok(())
    }

    /// Clear app credentials.
    pub async fn clear_credentials(&self) -> Result<(), ApiError> {
        self.credentials.clear_app_credentials().map_err(|e| {
            ApiError::new(ErrorCode::InternalError, e.to_string())
        })?;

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
        let mpv = Arc::new(MpvManager::new(None));
        let player = Arc::new(OfficialPlayer::new(mpv.clone(), auth.clone(), credentials.clone()));

        OfficialService::with_components(
            credentials,
            auth,
            mpv,
            player,
            OfficialServiceConfig::default(),
        )
    }

    #[tokio::test]
    async fn test_search_without_credentials() {
        let service = create_test_service();
        let result = service.search("test", 20, 0).await;

        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(err.code, ErrorCode::AuthCredentialsMissing);
    }

    #[tokio::test]
    async fn test_quota_status() {
        let service = create_test_service();

        assert!(!service.is_quota_exceeded().await);

        service.set_quota_exceeded("Test quota exceeded").await;
        assert!(service.is_quota_exceeded().await);

        let status = service.quota_status().await;
        assert!(status.exceeded);
        assert_eq!(status.error_message, Some("Test quota exceeded".to_string()));

        service.reset_quota().await;
        assert!(!service.is_quota_exceeded().await);
    }
}
