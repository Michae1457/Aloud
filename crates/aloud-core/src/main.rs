//! aloud-core - Local service backend for Aloud desktop app.
//!
//! Run with: cargo run -p aloud-core
//!
//! One-shot keychain provision (names only; values from the environment, never logged):
//!   ALOUD_NETEASE_APP_ID=… ALOUD_NETEASE_PRIVATE_KEY=… \
//!     cargo run -p aloud-core -- provision-credentials
//!
//! Environment variables (server mode):
//! - ALOUD_BIND_ADDR: Address to bind (default: 127.0.0.1:19876)
//! - ALOUD_DB_PATH: Path to SQLite database
//! - ALOUD_MPV_PATH: Path to mpv binary
//! - ALOUD_CORS_ENABLED: Enable CORS (default: true)
//! - ALOUD_LOG_LEVEL: Log level (default: info)
//! - ALOUD_NOLAN_BASE: Nolan listen base URL (default: http://127.0.0.1:8787)
//! - ALOUD_FILE_ENGINE_ADDR / ALOUD_FILE_ENGINE_URL: Wesley file-engine host:port
//!   (default: 127.0.0.1:8742; URL form accepted)

use aloud_core::{Config, Server};
use aloud_official::{CredentialStore, OfficialService, OfficialServiceConfig};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("provision-credentials") => provision_credentials().await,
        Some(other) => {
            eprintln!(
                "Unknown subcommand `{other}`. Use `provision-credentials` or run with no args."
            );
            std::process::exit(2);
        }
        None => run_server().await,
    }
}

async fn run_server() -> Result<(), Box<dyn std::error::Error>> {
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

/// Write AppID/PrivateKey into the OS keychain and exit.
///
/// Reads `ALOUD_NETEASE_APP_ID` and `ALOUD_NETEASE_PRIVATE_KEY` from the
/// environment. Values are never printed or logged.
async fn provision_credentials() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let app_id = std::env::var("ALOUD_NETEASE_APP_ID").unwrap_or_default();
    let private_key = std::env::var("ALOUD_NETEASE_PRIVATE_KEY").unwrap_or_default();
    if app_id.trim().is_empty() || private_key.trim().is_empty() {
        eprintln!(
            "Set ALOUD_NETEASE_APP_ID and ALOUD_NETEASE_PRIVATE_KEY in the environment \
             (values are written to keychain service `{}`, accounts `netease_app_id` / \
             `netease_private_key`; never commit them).",
            CredentialStore::service_name()
        );
        std::process::exit(2);
    }

    let service = OfficialService::new(OfficialServiceConfig::default());
    // Discover ncm-cli so configure can sync the encrypted credentials file.
    let _ = service.start().await;
    match service
        .configure_credentials(app_id.trim(), private_key.trim())
        .await
    {
        Ok(result) => {
            println!(
                "Credentials stored in keychain (service `{}`). keychainState={} credentialsConfigured={}",
                CredentialStore::service_name(),
                match result.keychain_state {
                    aloud_types::KeychainProbeState::Ready => "ready",
                    aloud_types::KeychainProbeState::Empty => "empty",
                    aloud_types::KeychainProbeState::Unavailable => "unavailable",
                },
                result.credentials_configured
            );
            Ok(())
        }
        Err(err) => {
            eprintln!("Failed to store credentials: {}", err.message);
            std::process::exit(1);
        }
    }
}
