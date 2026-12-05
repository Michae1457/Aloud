//! Playback types for Aloud.
//!
//! Defines the dual-layer playback model: official (streaming via mpv)
//! and file (local files via Wesley's file-engine).
//!
//! HARD CONSTRAINT: The two layers must NEVER stack on the same output.
//! Hand-off always goes through explicit /v1/playback/hand-off APIs.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The active playback layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackLayer {
    /// No playback active.
    None,
    /// Official streaming via mpv (NetEase Cloud Music).
    Official,
    /// Local file playback via Wesley's file-engine.
    File,
}

impl Default for PlaybackLayer {
    fn default() -> Self {
        Self::None
    }
}

/// Current state of playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayState {
    /// Nothing playing.
    Stopped,
    /// Currently playing.
    Playing,
    /// Paused.
    Paused,
    /// Buffering/loading.
    Buffering,
}

impl Default for PlayState {
    fn default() -> Self {
        Self::Stopped
    }
}

/// Track identifier types.
/// NetEase tracks have both encrypted and original IDs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackId {
    /// 32-character hex encrypted ID (from API).
    pub encrypted_id: String,
    /// Numeric original ID.
    pub original_id: i64,
}

impl TrackId {
    pub fn new(encrypted_id: String, original_id: i64) -> Self {
        Self {
            encrypted_id,
            original_id,
        }
    }
}

/// Track metadata for official catalog.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialTrack {
    /// Track identifiers.
    pub id: TrackId,
    /// Track title.
    pub title: String,
    /// Artist name(s).
    pub artist: String,
    /// Album name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// Duration in milliseconds.
    pub duration_ms: u64,
    /// Album art URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    /// Advisory catalog list signal (`visible` / `playFlag` / `plLevel`, etc.).
    /// Does not authorize or deny official `ncm-cli play`; final entitlement is
    /// the play command result.
    pub playable: bool,
    /// Advisory reason when list signals look unfavorable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
    /// Official aliases / alternate titles when provided by catalog search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
}

/// Official player state (pushed via WebSocket).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialPlayerState {
    /// Current play state.
    pub state: PlayState,
    /// Currently playing track (if any).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_track: Option<OfficialTrack>,
    /// Current position in milliseconds.
    pub position_ms: u64,
    /// Track duration in milliseconds.
    pub duration_ms: u64,
    /// Volume (0.0 - 1.0).
    pub volume: f32,
    /// Whether mpv process is healthy.
    pub mpv_healthy: bool,
    /// Whether official service is connected.
    pub service_connected: bool,
    /// Timestamp of this state.
    pub timestamp: DateTime<Utc>,
}

impl Default for OfficialPlayerState {
    fn default() -> Self {
        Self {
            state: PlayState::Stopped,
            current_track: None,
            position_ms: 0,
            duration_ms: 0,
            volume: 1.0,
            mpv_healthy: false,
            service_connected: false,
            timestamp: Utc::now(),
        }
    }
}

/// Play request for official player.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayRequest {
    /// Track to play (by encrypted ID).
    pub track_id: String,
    /// Numeric original ID required by `ncm-cli play --song`.
    /// Optional for backward compatibility; resolved from queue when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_id: Option<i64>,
}

/// Seek request (may not be supported).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeekRequest {
    /// Target position in milliseconds.
    pub position_ms: u64,
}

/// Volume request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeRequest {
    /// Target volume (0.0 - 1.0).
    pub volume: f32,
}

/// Replace the official queue in one shot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueReplaceRequest {
    /// Tracks to place in the queue (list `playable` signals are kept, not filtered).
    pub tracks: Vec<OfficialTrack>,
}

/// Queue item for official player.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    /// Unique ID for this queue entry.
    pub queue_id: Uuid,
    /// Track info.
    pub track: OfficialTrack,
    /// Position in queue (0-indexed).
    pub position: usize,
}

/// Queue state.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueState {
    /// All items in queue.
    pub items: Vec<QueueItem>,
    /// Current playing index (-1 if none).
    pub current_index: i32,
    /// Total queue duration in ms.
    pub total_duration_ms: u64,
}

impl Default for QueueState {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            current_index: -1,
            total_duration_ms: 0,
        }
    }
}

/// Hand-off state machine states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HandoffState {
    /// No hand-off in progress, normal operation.
    Idle,
    /// Preparing to switch layers (stopping current).
    Preparing,
    /// Stopping current layer's playback.
    StoppingSource,
    /// Starting target layer's playback.
    StartingTarget,
    /// Hand-off complete.
    Complete,
    /// Hand-off failed.
    Failed,
}

impl Default for HandoffState {
    fn default() -> Self {
        Self::Idle
    }
}

/// Hand-off request to file layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffToFileRequest {
    /// Asset ID of local file to play.
    pub asset_id: Uuid,
    /// Target position to resume from (ms).
    #[serde(default)]
    pub resume_position_ms: u64,
}

/// Hand-off request to official layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffToOfficialRequest {
    /// Track encrypted ID to play.
    pub track_id: String,
    /// Target position to resume from (ms).
    /// Note: Seek may not be supported by official service.
    #[serde(default)]
    pub resume_position_ms: u64,
}

/// Hand-off response.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffResponse {
    /// Whether hand-off was initiated successfully.
    pub success: bool,
    /// Current hand-off state.
    pub state: HandoffState,
    /// Source layer being switched from.
    pub from_layer: PlaybackLayer,
    /// Target layer being switched to.
    pub to_layer: PlaybackLayer,
    /// Error message if failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Current playback layer state (combined view).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackLayerState {
    /// Active layer.
    pub active_layer: PlaybackLayer,
    /// Hand-off state.
    pub handoff_state: HandoffState,
    /// Official layer available.
    pub official_available: bool,
    /// File layer available.
    pub file_available: bool,
}

impl Default for PlaybackLayerState {
    fn default() -> Self {
        Self {
            active_layer: PlaybackLayer::None,
            handoff_state: HandoffState::Idle,
            official_available: false,
            file_available: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_track_id() {
        let id = TrackId::new("abcd1234".repeat(4), 12345678);
        let json = serde_json::to_string(&id).unwrap();
        assert!(json.contains("encryptedId"));
        assert!(json.contains("originalId"));
    }

    #[test]
    fn test_playback_layer_serialization() {
        assert_eq!(
            serde_json::to_string(&PlaybackLayer::Official).unwrap(),
            r#""official""#
        );
        assert_eq!(
            serde_json::to_string(&PlaybackLayer::File).unwrap(),
            r#""file""#
        );
    }

    #[test]
    fn test_handoff_state_machine() {
        let states = [
            HandoffState::Idle,
            HandoffState::Preparing,
            HandoffState::StoppingSource,
            HandoffState::StartingTarget,
            HandoffState::Complete,
            HandoffState::Failed,
        ];
        for state in states {
            let json = serde_json::to_string(&state).unwrap();
            let parsed: HandoffState = serde_json::from_str(&json).unwrap();
            assert_eq!(state, parsed);
        }
    }
}
