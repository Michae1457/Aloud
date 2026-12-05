//! File dual-deck practice engine for Aloud After Hours.
//!
//! This crate plays only user-owned local files (or files that are already
//! fully present in a mounted cloud folder). Streaming identifiers are rejected
//! with `STREAM_NOT_ALLOWED_IN_FILE_ENGINE`. Official-shell playback and the
//! file engine never sound or accept transport at the same time; switching goes
//! through `POST /v1/playback/hand-off/to-file` and `to-official`.
//!
//! When the file layer is current, playback goes to the default output device.
//! One stereo device stays split-cue: left is main, right is cue.

mod audio;
mod db;
mod engine;
mod error;
mod http;
mod output;

pub use audio::{
    choose_route, equal_power_mono, route_block, write_wav_mono, DeviceProfile, OutputRoute,
    SplitCueParams, BUFFER_FRAMES, BUFFER_MS, PARTNER_NEEDS_FILE, SAMPLE_RATE, SPLIT_NOTE,
};
pub use engine::{
    default_core_library_db, route_name, set_devices, AssetRecord, ControlOp, CreateSession,
    DeckId, EngineOptions, EngineState, FileEngine, HandoffFile, HandoffOfficial, Progress,
};
pub use error::EngineError;
pub use http::{router, serve_on};
pub use output::AudioPreference;

pub const STREAM_NOT_ALLOWED: &str = "STREAM_NOT_ALLOWED_IN_FILE_ENGINE";
