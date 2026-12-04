//! Aloud Playback - Layer management and hand-off state machine.
//!
//! HARD CONSTRAINTS:
//! - Two playback layers (official shell vs file engine) must NEVER stack on same output
//! - Hand-off always goes through explicit /v1/playback/hand-off APIs
//! - Streaming NEVER enters the file engine

pub mod handoff;
pub mod layer;
pub mod scrobble;
pub mod stubs;

pub use handoff::HandoffManager;
pub use layer::LayerManager;
pub use scrobble::ScrobbleClient;
