//! Application state shared across handlers.

use aloud_library::{Database, ImportService, MatcherService};
use aloud_official::{AuthService, CredentialStore, MpvManager, OfficialPlayer, OfficialService};
use aloud_playback::{HandoffManager, LayerManager, ScrobbleClient};
use std::sync::Arc;
use tokio::sync::broadcast;

use crate::config::Config;

/// Shared application state.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: Arc<Database>,
    pub official: Arc<OfficialService>,
    pub library: LibraryState,
    pub playback: PlaybackState,
    pub ws_tx: broadcast::Sender<aloud_types::WsEvent>,
}

/// Library-related state.
#[derive(Clone)]
pub struct LibraryState {
    pub import: Arc<ImportService>,
    pub matcher: Arc<MatcherService>,
}

/// Playback-related state.
#[derive(Clone)]
pub struct PlaybackState {
    pub layer: Arc<LayerManager>,
    pub handoff: Arc<HandoffManager>,
    pub scrobble: Arc<ScrobbleClient>,
}

impl AppState {
    /// Create new application state.
    pub async fn new(config: Config) -> Result<Self, anyhow::Error> {
        config.ensure_data_dir()?;

        let db = if config.db_path.to_str() == Some(":memory:") {
            Arc::new(Database::in_memory().await?)
        } else {
            Arc::new(Database::new(&config.db_path).await?)
        };

        let official = Arc::new(OfficialService::new(
            aloud_official::OfficialServiceConfig::default(),
        ));

        let import = Arc::new(ImportService::new(db.clone()));
        let matcher = Arc::new(MatcherService::new(db.clone()));
        let library = LibraryState { import, matcher };

        let layer = Arc::new(LayerManager::new());
        let scrobble = Arc::new(ScrobbleClient::new(
            "http://localhost:19876/v1/listen/events/scrobble".to_string(),
        ));
        let handoff = Arc::new(HandoffManager::new(layer.clone(), scrobble.clone()));
        let playback = PlaybackState {
            layer,
            handoff,
            scrobble,
        };

        let (ws_tx, _) = broadcast::channel(1000);

        Ok(Self {
            config: Arc::new(config),
            db,
            official,
            library,
            playback,
            ws_tx,
        })
    }

    /// Subscribe to WebSocket events.
    pub fn subscribe_ws(&self) -> broadcast::Receiver<aloud_types::WsEvent> {
        self.ws_tx.subscribe()
    }

    /// Broadcast a WebSocket event.
    pub fn broadcast_ws(&self, event: aloud_types::WsEvent) {
        let _ = self.ws_tx.send(event);
    }

    /// Initialize services (called on server start).
    pub async fn initialize(&self) -> Result<(), anyhow::Error> {
        self.official.start().await?;

        let has_creds = self.official.credentials.has_app_credentials();
        self.playback
            .layer
            .set_official_available(has_creds)
            .await;

        tracing::info!(
            "Services initialized. Official available: {}",
            has_creds
        );

        Ok(())
    }

    /// Shutdown services.
    pub async fn shutdown(&self) -> Result<(), anyhow::Error> {
        self.official.stop().await?;
        tracing::info!("Services shut down");
        Ok(())
    }
}
