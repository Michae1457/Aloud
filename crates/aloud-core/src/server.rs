//! HTTP + WebSocket server.

use axum::routing::get;
use std::io::ErrorKind;
use std::net::SocketAddr;
use tokio::net::TcpListener;
use tower_http::cors::{Any, CorsLayer};
use tracing::{info, warn};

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

    /// Preferred bind address from config (may not be the address that ends up listening).
    pub fn preferred_bind_addr(&self) -> SocketAddr {
        self.config.bind_addr
    }

    /// Bind a listener for this server's preferred address.
    ///
    /// On `AddrInUse`, falls back to an ephemeral loopback port instead of
    /// advertising a dead address. Never kills whatever already holds the port.
    pub async fn bind(&self) -> Result<(TcpListener, SocketAddr), anyhow::Error> {
        bind_with_fallback(self.config.bind_addr).await
    }

    /// Run the server: bind (with fallback), then serve.
    pub async fn run(self) -> Result<(), anyhow::Error> {
        let (listener, addr) = self.bind().await?;
        info!("aloud-core bound on http://{}", addr);
        self.serve(listener).await
    }

    /// Serve on an already-bound listener. Call [`Server::bind`] first and only
    /// publish the address after that succeeds.
    pub async fn serve(self, listener: TcpListener) -> Result<(), anyhow::Error> {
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

        let addr = listener.local_addr()?;
        info!("aloud-core listening on http://{}", addr);
        info!("WebSocket available at ws://{}/ws", addr);

        // ConnectInfo is required so localhost-only credential routes can reject
        // non-loopback clients even when CORS is open.
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
            .with_graceful_shutdown(shutdown_signal())
            .await?;

        self.state.shutdown().await?;
        info!("Server shut down gracefully");

        Ok(())
    }

    /// Get a reference to the app state.
    pub fn state(&self) -> &AppState {
        &self.state
    }
}

/// Bind `preferred`. If that address is already in use, bind `ip:0` on the same
/// loopback (or `127.0.0.1:0`) and return the OS-assigned address.
pub async fn bind_with_fallback(
    preferred: SocketAddr,
) -> Result<(TcpListener, SocketAddr), anyhow::Error> {
    match TcpListener::bind(preferred).await {
        Ok(listener) => {
            let addr = listener.local_addr()?;
            Ok((listener, addr))
        }
        Err(err) if err.kind() == ErrorKind::AddrInUse && preferred.port() != 0 => {
            let fallback = SocketAddr::new(loopback_ip(preferred), 0);
            warn!(
                "Bind address {} already in use; falling back to ephemeral {}",
                preferred, fallback
            );
            let listener = TcpListener::bind(fallback).await?;
            let addr = listener.local_addr()?;
            info!("aloud-core fallback bind succeeded on http://{}", addr);
            Ok((listener, addr))
        }
        Err(err) => Err(err.into()),
    }
}

fn loopback_ip(preferred: SocketAddr) -> std::net::IpAddr {
    if preferred.ip().is_loopback() {
        preferred.ip()
    } else {
        std::net::IpAddr::from([127, 0, 0, 1])
    }
}

/// Probe whether `base` answers like aloud-core (`GET /v1/health` with `{success:true}`).
pub async fn probe_core_health(base: &str) -> bool {
    let url = format!("{}/v1/health", base.trim_end_matches('/'));
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(500))
        .build()
    {
        Ok(client) => client,
        Err(_) => return false,
    };
    match client.get(&url).send().await {
        Ok(response) if response.status().is_success() => response
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|body| body.get("success").and_then(|flag| flag.as_bool()))
            == Some(true),
        _ => false,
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
    use std::net::TcpListener as StdListener;

    #[tokio::test]
    async fn test_server_creation() {
        let config = Config::for_testing();
        let server = Server::new(config).await.unwrap();
        assert_eq!(server.preferred_bind_addr().port(), 0);
    }

    #[tokio::test]
    async fn bind_returns_actual_ephemeral_port_not_zero() {
        let preferred: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let (listener, addr) = bind_with_fallback(preferred).await.unwrap();
        assert_ne!(addr.port(), 0, "OS must assign a real port");
        assert_eq!(listener.local_addr().unwrap(), addr);
    }

    #[tokio::test]
    async fn bind_falls_back_when_preferred_port_is_taken() {
        let holder = StdListener::bind("127.0.0.1:0").unwrap();
        let preferred = holder.local_addr().unwrap();
        assert_ne!(preferred.port(), 0);

        let (listener, actual) = bind_with_fallback(preferred).await.unwrap();
        assert_ne!(
            actual.port(),
            preferred.port(),
            "must not reuse the occupied port"
        );
        assert_ne!(actual.port(), 0);
        assert_eq!(listener.local_addr().unwrap(), actual);

        // Occupied listener is still held — we never killed it.
        assert!(holder.local_addr().is_ok());
        drop(listener);
        drop(holder);
    }

    #[tokio::test]
    async fn bind_prefers_free_configured_address() {
        // Grab a free port, release it, then bind the same address.
        let port = {
            let tmp = StdListener::bind("127.0.0.1:0").unwrap();
            tmp.local_addr().unwrap().port()
        };
        let preferred: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        let (listener, actual) = bind_with_fallback(preferred).await.unwrap();
        assert_eq!(actual, preferred);
        drop(listener);
    }

    #[tokio::test]
    async fn failed_preferred_bind_does_not_invent_listening_addr() {
        // Simulate the bug: reading config.bind_addr before bind succeeds.
        let holder = StdListener::bind("127.0.0.1:0").unwrap();
        let preferred = holder.local_addr().unwrap();

        // The preferred address is occupied — advertising it would be wrong.
        assert!(
            StdListener::bind(preferred).is_err(),
            "preferred must still be occupied"
        );

        let (_listener, actual) = bind_with_fallback(preferred).await.unwrap();
        assert_ne!(actual, preferred);
    }

    #[tokio::test]
    async fn probe_core_health_accepts_success_envelope() {
        use axum::{routing::get, Json, Router};

        async fn ok_health() -> Json<serde_json::Value> {
            Json(serde_json::json!({
                "success": true,
                "data": { "status": "healthy" }
            }))
        }

        let app = Router::new().route("/v1/health", get(ok_health));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.ok();
        });

        let base = format!("http://{addr}");
        assert!(probe_core_health(&base).await);
        assert!(!probe_core_health("http://127.0.0.1:1").await);
    }

    #[tokio::test]
    async fn probe_core_health_rejects_ok_envelope() {
        use axum::{routing::get, Json, Router};

        // File-engine style `{ok:true}` must not be trusted as aloud-core.
        async fn ok_health() -> Json<serde_json::Value> {
            Json(serde_json::json!({ "ok": true }))
        }

        let app = Router::new().route("/v1/health", get(ok_health));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.ok();
        });

        let base = format!("http://{addr}");
        assert!(!probe_core_health(&base).await);
    }
}
