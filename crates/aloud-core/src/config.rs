//! Configuration for aloud-core.

use std::net::SocketAddr;
use std::path::PathBuf;

/// Server configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// Address to bind the HTTP server.
    pub bind_addr: SocketAddr,
    /// Path to SQLite database.
    pub db_path: PathBuf,
    /// Path to mpv binary (or None to auto-detect).
    pub mpv_path: Option<PathBuf>,
    /// Enable CORS for development.
    pub cors_enabled: bool,
    /// Log level.
    pub log_level: String,
}

impl Default for Config {
    fn default() -> Self {
        let data_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("aloud");

        Self {
            bind_addr: "127.0.0.1:19876".parse().unwrap(),
            db_path: data_dir.join("aloud.db"),
            mpv_path: None,
            cors_enabled: true,
            log_level: "info".to_string(),
        }
    }
}

impl Config {
    /// Create config from environment variables.
    pub fn from_env() -> Self {
        let mut config = Self::default();

        if let Ok(addr) = std::env::var("ALOUD_BIND_ADDR") {
            if let Ok(parsed) = addr.parse() {
                config.bind_addr = parsed;
            }
        }

        if let Ok(path) = std::env::var("ALOUD_DB_PATH") {
            config.db_path = PathBuf::from(path);
        }

        if let Ok(path) = std::env::var("ALOUD_MPV_PATH") {
            config.mpv_path = Some(PathBuf::from(path));
        }

        if let Ok(cors) = std::env::var("ALOUD_CORS_ENABLED") {
            config.cors_enabled = cors.parse().unwrap_or(true);
        }

        if let Ok(level) = std::env::var("ALOUD_LOG_LEVEL") {
            config.log_level = level;
        }

        config
    }

    /// Create config for testing (in-memory database).
    pub fn for_testing() -> Self {
        Self {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            db_path: PathBuf::from(":memory:"),
            mpv_path: None,
            cors_enabled: true,
            log_level: "debug".to_string(),
        }
    }

    /// Ensure data directory exists.
    pub fn ensure_data_dir(&self) -> std::io::Result<()> {
        if let Some(parent) = self.db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = Config::default();
        assert_eq!(config.bind_addr.port(), 19876);
        assert!(config.cors_enabled);
    }

    #[test]
    fn test_testing_config() {
        let config = Config::for_testing();
        assert_eq!(config.bind_addr.port(), 0);
    }
}
