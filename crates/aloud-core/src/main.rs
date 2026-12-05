//! aloud-core - Local service backend for Aloud desktop app.
//!
//! Run with: cargo run -p aloud-core
//!
//! Environment variables:
//! - ALOUD_BIND_ADDR: Address to bind (default: 127.0.0.1:19876)
//! - ALOUD_DB_PATH: Path to SQLite database
//! - ALOUD_MPV_PATH: Path to mpv binary
//! - ALOUD_CORS_ENABLED: Enable CORS (default: true)
//! - ALOUD_LOG_LEVEL: Log level (default: info)
//! - ALOUD_NOLAN_BASE: Nolan listen base URL (default: http://127.0.0.1:8787)
//! - ALOUD_FILE_ENGINE_ADDR / ALOUD_FILE_ENGINE_URL: Wesley file-engine host:port
//!   (default: 127.0.0.1:8742; URL form accepted)

use aloud_core::{Config, Server};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env();

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| config.log_level.clone().into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    tracing::info!("Starting aloud-core v{}", env!("CARGO_PKG_VERSION"));
    tracing::info!("Database: {:?}", config.db_path);
    tracing::info!("Bind address: {}", config.bind_addr);
    tracing::info!("File engine: {}", config.file_engine_url());

    let server = Server::new(config).await?;
    server.run().await?;

    Ok(())
}
