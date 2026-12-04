//! Aloud Official Service - NetEase Cloud Music Open Platform integration.
//!
//! HARD CONSTRAINTS (never violate):
//! - Official streaming stays on official path: Open Platform API + official playback service + mpv
//! - No unofficial APIs, no reverse-engineered clients, no unauthorized third-party APIs
//! - AppID/PrivateKey and user tokens stay in OS keychain, never in logs/frontend/repo/SQLite
//! - The UI process must not hold keys, stream URLs, or absolute filesystem paths

pub mod auth;
pub mod credentials;
pub mod mpv;
pub mod player;
pub mod service;

pub use auth::{AuthService, QrLoginSession};
pub use credentials::CredentialStore;
pub use mpv::MpvManager;
pub use player::OfficialPlayer;
pub use service::{OfficialService, OfficialServiceConfig};
