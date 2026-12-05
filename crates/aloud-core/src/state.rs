//! Application state shared across handlers.

use aloud_library::{Database, ImportService, MatcherService};
use aloud_official::OfficialService;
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
        let scrobble = Arc::new(ScrobbleClient::new(config.scrobble_url()));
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
    ///
    /// Keychain is probed with a fail-fast timeout inside official.start().
    /// HTTP/WS still come up when keychain is denied or official play is not ready.
    /// File-engine readiness is probed at the configured / default address.
    pub async fn initialize(&self) -> Result<(), anyhow::Error> {
        self.official.start().await?;

        let official_available = self.refresh_official_availability().await;
        let file_available = self.refresh_file_availability().await;

        tracing::info!(
            "Services initialized. Official playback available: {}. File engine available: {} ({}). Scrobble: {}",
            official_available,
            file_available,
            self.config.file_engine_url(),
            self.config.scrobble_url()
        );

        Ok(())
    }

    /// Recompute official layer availability from live login / credentials / ncm-cli / mpv.
    pub async fn refresh_official_availability(&self) -> bool {
        let official_available = self.official.playback_target_ready().await;
        self.playback
            .layer
            .set_official_available(official_available)
            .await;
        official_available
    }

    /// Recompute file layer availability by probing Wesley's documented health routes.
    pub async fn refresh_file_availability(&self) -> bool {
        let file_available =
            crate::file_engine::probe_healthy(&self.config.file_engine_url()).await;
        self.playback
            .layer
            .set_file_available(file_available)
            .await;
        file_available
    }

    /// Shutdown services.
    pub async fn shutdown(&self) -> Result<(), anyhow::Error> {
        self.official.stop().await?;
        tracing::info!("Services shut down");
        Ok(())
    }
}
