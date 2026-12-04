//! Aloud Official Service - NetEase Cloud Music via official `ncm-cli`.
//!
//! HARD CONSTRAINTS (never violate):
//! - Official path uses `@music163/ncm-cli` only (no direct Open Platform HTTP from personal apps)
//! - No unofficial APIs, no reverse-engineered clients, no unauthorized third-party APIs
//! - AppID/PrivateKey and user tokens stay in OS keychain, never in logs/frontend/repo/SQLite
//! - The UI process must not hold keys, stream URLs, or absolute filesystem paths
//! - Official play uses ncm-cli's headless mpv (no Aloud wrapper, no window embedding)

pub mod auth;
pub mod credentials;
pub mod gateway;
pub mod mpv;
pub mod ncm_cli;
pub mod playability;
pub mod player;
pub mod service;

pub use auth::{AuthService, QrLoginSession};
pub use credentials::{CredentialStore, KeychainProbeResult};
pub use mpv::{MpvManager, mpv_available};
pub use ncm_cli::NcmCli;
pub use player::OfficialPlayer;
pub use service::{OfficialService, OfficialServiceConfig};
