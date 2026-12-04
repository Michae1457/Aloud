//! HTTP + WebSocket server.

use axum::{
    routing::get,
    Router,
};
use std::net::SocketAddr;
use tokio::net::TcpListener;
use tower_http::cors::{Any, CorsLayer};
use tracing::{error, info};

use crate::{api, config::Config, state::AppState, ws};

/// The aloud-core server.
pub struct Server {
    config: Config,
    state: AppState,
}

impl Server {
    /// Create a new server with the given configuration.
    pub async fn new(config: Config) -> Result<Self, anyhow::Error> {
        let state = AppState::new(config.clone()).await?;
        Ok(Self { config, state })
    }

    /// Create a server with existing state (for testing).
    pub fn with_state(config: Config, state: AppState) -> Self {
        Self { config, state }
    }

    /// Run the server.
    pub async fn run(self) -> Result<(), anyhow::Error> {
        self.state.initialize().await?;

        let cors = if self.config.cors_enabled {
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any)
        } else {
            CorsLayer::new()
        };

        let app = api::create_router()
            .route("/ws", get(ws::ws_handler))
            .layer(cors)
            .layer(tower_http::trace::TraceLayer::new_for_http())
            .with_state(self.state.clone());

        let listener = TcpListener::bind(&self.config.bind_addr).await?;
        let addr = listener.local_addr()?;

        info!("aloud-core listening on http://{}", addr);
        info!("WebSocket available at ws://{}/ws", addr);

        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_signal())
            .await?;

        self.state.shutdown().await?;
        info!("Server shut down gracefully");

        Ok(())
    }

    /// Get the configured bind address.
    pub fn bind_addr(&self) -> SocketAddr {
        self.config.bind_addr
    }

    /// Get a reference to the app state.
    pub fn state(&self) -> &AppState {
        &self.state
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("Failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("Failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            info!("Received Ctrl+C, shutting down...");
        },
        _ = terminate => {
            info!("Received terminate signal, shutting down...");
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_server_creation() {
        let config = Config::for_testing();
        let server = Server::new(config).await.unwrap();
        assert_eq!(server.bind_addr().port(), 0);
    }
}
