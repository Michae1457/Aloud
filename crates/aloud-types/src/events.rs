//! WebSocket event types for real-time state updates.
//!
//! Events are pushed to connected clients over WebSocket.
//! All events follow the pattern: { "event": "name", "data": {...} }

use serde::{Deserialize, Serialize};

use super::{
    AuthStatus, HandoffState, ImportJob, OfficialPlayerState, PlaybackLayer, PlaybackLayerState,
};

/// All WebSocket event types.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", content = "data", rename_all = "camelCase")]
pub enum WsEvent {
    /// Official player state changed.
    #[serde(rename = "official-player.state")]
    OfficialPlayerState(OfficialPlayerState),

    /// Playback layer state changed (hand-off, active layer).
    #[serde(rename = "playback.layer")]
    PlaybackLayer(PlaybackLayerState),

    /// Engine switching event (hand-off progress).
    #[serde(rename = "playback.engineSwitching")]
    EngineSwitching(EngineSwitchingEvent),

    /// Authentication state changed.
    #[serde(rename = "auth.status")]
    AuthStatus(AuthStatus),

    /// Quota state changed.
    #[serde(rename = "quota.status")]
    QuotaStatus(QuotaStatus),

    /// Import job progress.
    #[serde(rename = "library.importProgress")]
    ImportProgress(ImportJob),

    /// Library changed (asset added/removed/updated).
    #[serde(rename = "library.changed")]
    LibraryChanged(LibraryChangedEvent),

    /// Connection established.
    #[serde(rename = "connection.established")]
    ConnectionEstablished(ConnectionInfo),

    /// Error event.
    #[serde(rename = "error")]
    Error(ErrorEvent),
}

/// Engine switching (hand-off) progress event.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineSwitchingEvent {
    /// Current hand-off state.
    pub state: HandoffState,
    /// Source layer.
    pub from_layer: PlaybackLayer,
    /// Target layer.
    pub to_layer: PlaybackLayer,
    /// Progress message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Error if failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// API quota status.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaStatus {
    /// Whether quota is exceeded.
    pub exceeded: bool,
    /// Daily quota limit (if known).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_limit: Option<u32>,
    /// Requests used today (if known).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_today: Option<u32>,
    /// When quota resets (if known).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Error message from official API.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

impl Default for QuotaStatus {
    fn default() -> Self {
        Self {
            exceeded: false,
            daily_limit: None,
            used_today: None,
            resets_at: None,
            error_message: None,
        }
    }
}

/// Library change event.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryChangedEvent {
    /// Type of change.
    pub change_type: LibraryChangeType,
    /// Affected asset IDs.
    pub asset_ids: Vec<uuid::Uuid>,
}

/// Types of library changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LibraryChangeType {
    /// Assets added.
    Added,
    /// Assets removed.
    Removed,
    /// Assets updated (metadata changed).
    Updated,
    /// Match confirmed/rejected.
    MatchResolved,
}

/// Connection info sent on WebSocket connect.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    /// Server version.
    pub version: String,
    /// Connection ID.
    pub connection_id: String,
}

/// Error event.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorEvent {
    /// Error code.
    pub code: super::ErrorCode,
    /// Error message.
    pub message: String,
    /// Whether error is recoverable.
    pub recoverable: bool,
}

/// Client-to-server WebSocket messages.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum WsClientMessage {
    /// Subscribe to specific event types.
    Subscribe { events: Vec<String> },
    /// Unsubscribe from event types.
    Unsubscribe { events: Vec<String> },
    /// Ping (keepalive).
    Ping { timestamp: i64 },
}

/// Server response to client messages.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum WsServerMessage {
    /// Subscription confirmed.
    Subscribed { events: Vec<String> },
    /// Unsubscription confirmed.
    Unsubscribed { events: Vec<String> },
    /// Pong response.
    Pong { timestamp: i64 },
    /// Event broadcast.
    Event(WsEvent),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ws_event_serialization() {
        let event = WsEvent::QuotaStatus(QuotaStatus {
            exceeded: true,
            daily_limit: Some(1000),
            used_today: Some(1001),
            resets_at: None,
            error_message: Some("Quota exceeded".to_string()),
        });
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""event":"quota.status""#));
        assert!(json.contains(r#""exceeded":true"#));
    }

    #[test]
    fn test_engine_switching_event() {
        let event = WsEvent::EngineSwitching(EngineSwitchingEvent {
            state: super::HandoffState::Preparing,
            from_layer: super::PlaybackLayer::Official,
            to_layer: super::PlaybackLayer::File,
            message: Some("Stopping official playback".to_string()),
            error: None,
        });
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("engineSwitching"));
        assert!(json.contains("preparing"));
    }
}
