//! Aloud Core - Local service backend for Aloud desktop app.
//!
//! Provides HTTP + WebSocket API on localhost with /v1 prefix.
//! 
//! HARD CONSTRAINTS:
//! - Two playback layers must NEVER stack on the same output
//! - Streaming stays on official path: Open Platform API + official service + mpv
//! - No unofficial APIs, no reverse-engineered clients
//! - Credentials stay in OS keychain, never in logs/frontend/repo/SQLite

pub mod api;
pub mod config;
pub mod file_engine;
pub mod server;
pub mod state;
pub mod ws;

pub use config::Config;
pub use server::{bind_with_fallback, probe_core_health, Server};
pub use state::AppState;
