//! Aloud shared types and error codes.
//!
//! This crate defines all shared types, API structures, and error codes
//! used across the Aloud application as specified in the engineering design.

pub mod api;
pub mod auth;
pub mod errors;
pub mod events;
pub mod library;
pub mod playback;

pub use api::*;
pub use auth::*;
pub use errors::*;
pub use events::*;
pub use library::*;
pub use playback::*;
