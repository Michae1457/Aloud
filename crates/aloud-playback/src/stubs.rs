//! Typed client stubs for other team members' modules.
//!
//! These stubs define the interface that Hayden's module expects.
//! Actual implementations are provided by Wesley (file engine) and Nolan (listen service).

use aloud_types::{FileEngineCommand, FileEngineDeckState, PlayState};
use async_trait::async_trait;
use uuid::Uuid;

/// Wesley's file engine deck API stub.
///
/// The file engine provides dual-deck local file playback with
/// features like variable rate and loop regions (for practice).
/// 
/// HARD CONSTRAINT: Streaming audio NEVER enters this engine.
/// Only user-owned local files or OS-mounted cloud folders.
#[async_trait]
pub trait FileEngineClient: Send + Sync {
    /// Get deck state.
    async fn get_deck_state(&self, deck_id: &str) -> Result<FileEngineDeckState, FileEngineError>;

    /// Load an asset into a deck.
    async fn load(&self, deck_id: &str, asset_id: Uuid, file_path: &str) -> Result<(), FileEngineError>;

    /// Start playback on a deck.
    async fn play(&self, deck_id: &str) -> Result<(), FileEngineError>;

    /// Pause playback on a deck.
    async fn pause(&self, deck_id: &str) -> Result<(), FileEngineError>;

    /// Stop and unload a deck.
    async fn stop(&self, deck_id: &str) -> Result<(), FileEngineError>;

    /// Seek to position.
    async fn seek(&self, deck_id: &str, position_ms: u64) -> Result<(), FileEngineError>;

    /// Set playback rate.
    async fn set_rate(&self, deck_id: &str, rate: f32) -> Result<(), FileEngineError>;

    /// Set volume.
    async fn set_volume(&self, deck_id: &str, volume: f32) -> Result<(), FileEngineError>;

    /// Check if file engine is available.
    async fn is_available(&self) -> bool;
}

/// File engine error types.
#[derive(Debug, Clone, thiserror::Error)]
pub enum FileEngineError {
    #[error("File engine not available")]
    NotAvailable,

    #[error("Deck not found: {0}")]
    DeckNotFound(String),

    #[error("Asset not loaded")]
    AssetNotLoaded,

    #[error("Invalid file: {0}")]
    InvalidFile(String),

    #[error("Playback error: {0}")]
    PlaybackError(String),
}

/// Stub implementation that returns "not available".
/// Wesley will provide the real implementation.
pub struct FileEngineStub;

impl FileEngineStub {
    pub fn new() -> Self {
        Self
    }
}

impl Default for FileEngineStub {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl FileEngineClient for FileEngineStub {
    async fn get_deck_state(&self, deck_id: &str) -> Result<FileEngineDeckState, FileEngineError> {
        Err(FileEngineError::NotAvailable)
    }

    async fn load(&self, _deck_id: &str, _asset_id: Uuid, _file_path: &str) -> Result<(), FileEngineError> {
        Err(FileEngineError::NotAvailable)
    }

    async fn play(&self, _deck_id: &str) -> Result<(), FileEngineError> {
        Err(FileEngineError::NotAvailable)
    }

    async fn pause(&self, _deck_id: &str) -> Result<(), FileEngineError> {
        Err(FileEngineError::NotAvailable)
    }

    async fn stop(&self, _deck_id: &str) -> Result<(), FileEngineError> {
        Err(FileEngineError::NotAvailable)
    }

    async fn seek(&self, _deck_id: &str, _position_ms: u64) -> Result<(), FileEngineError> {
        Err(FileEngineError::NotAvailable)
    }

    async fn set_rate(&self, _deck_id: &str, _rate: f32) -> Result<(), FileEngineError> {
        Err(FileEngineError::NotAvailable)
    }

    async fn set_volume(&self, _deck_id: &str, _volume: f32) -> Result<(), FileEngineError> {
        Err(FileEngineError::NotAvailable)
    }

    async fn is_available(&self) -> bool {
        false
    }
}

/// Nolan's listen service API stub.
///
/// The listen service tracks listening history and handles scrobbling.
/// Scrobble failure must NOT break playback.
#[async_trait]
pub trait ListenServiceClient: Send + Sync {
    /// Post a scrobble event.
    /// This is fire-and-forget - failures should be logged but not propagate.
    async fn scrobble(&self, event: aloud_types::ScrobbleEvent) -> Result<(), ListenServiceError>;

    /// Check if listen service is available.
    async fn is_available(&self) -> bool;
}

/// Listen service error types.
#[derive(Debug, Clone, thiserror::Error)]
pub enum ListenServiceError {
    #[error("Listen service not available")]
    NotAvailable,

    #[error("Network error: {0}")]
    NetworkError(String),

    #[error("Invalid event: {0}")]
    InvalidEvent(String),
}

/// Stub implementation that logs and succeeds.
/// Nolan will provide the real implementation.
pub struct ListenServiceStub;

impl ListenServiceStub {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ListenServiceStub {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl ListenServiceClient for ListenServiceStub {
    async fn scrobble(&self, event: aloud_types::ScrobbleEvent) -> Result<(), ListenServiceError> {
        tracing::debug!(
            "ListenServiceStub: scrobble {:?} for {}",
            event.event_type,
            event.track_id
        );
        Ok(())
    }

    async fn is_available(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_file_engine_stub() {
        let stub = FileEngineStub::new();
        assert!(!stub.is_available().await);

        let result = stub.play("A").await;
        assert!(matches!(result, Err(FileEngineError::NotAvailable)));
    }

    #[tokio::test]
    async fn test_listen_service_stub() {
        let stub = ListenServiceStub::new();
        assert!(stub.is_available().await);

        let event = aloud_types::ScrobbleEvent {
            event_type: aloud_types::ScrobbleEventType::Start,
            track_id: "test".to_string(),
            track_original_id: 123,
            title: "Test".to_string(),
            artist: "Artist".to_string(),
            duration_ms: 180000,
            position_ms: 0,
            layer: aloud_types::PlaybackLayer::Official,
            timestamp: chrono::Utc::now(),
        };

        let result = stub.scrobble(event).await;
        assert!(result.is_ok());
    }
}
