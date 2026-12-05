//! API request/response types for all /v1 endpoints.
//!
//! This module defines the HTTP API contract as specified in §2.7 and §6.2.

use serde::{Deserialize, Serialize};

/// Generic API response wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiResponse<T> {
    /// Whether the request succeeded.
    pub success: bool,
    /// Response data (if success).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    /// Error info (if failure).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<super::ApiError>,
}

impl<T> ApiResponse<T> {
    pub fn success(data: T) -> Self {
        Self {
            success: true,
            data: Some(data),
            error: None,
        }
    }

    pub fn error(err: super::ApiError) -> Self {
        Self {
            success: false,
            data: None,
            error: Some(err),
        }
    }
}

/// Empty response for commands that return no data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmptyResponse {}

/// Catalog search request (`GET /v1/catalog/search?q=`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSearchRequest {
    /// Search query (design: required `q`).
    #[serde(default)]
    pub q: Option<String>,
    /// Backward-compatible alias for `q`.
    #[serde(default)]
    pub query: Option<String>,
    /// Maximum results (default 20, max 100).
    #[serde(default = "default_search_limit")]
    pub limit: u32,
    /// Offset for pagination.
    #[serde(default)]
    pub offset: u32,
}

impl CatalogSearchRequest {
    /// Resolved non-empty query text (`q` preferred, then `query`).
    pub fn query_text(&self) -> Option<&str> {
        self.q
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.query
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
    }
}

fn default_search_limit() -> u32 {
    20
}

/// Catalog search response.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSearchResponse {
    /// Found tracks.
    pub tracks: Vec<super::OfficialTrack>,
    /// Total results available.
    pub total: u32,
    /// Current offset.
    pub offset: u32,
    /// Whether there are more results.
    pub has_more: bool,
}

/// How a playlist is associated with the logged-in user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OfficialPlaylistKind {
    /// User-created playlist (`ncm-cli playlist created`).
    Created,
    /// User-collected / subscribed playlist (`ncm-cli playlist collected`).
    Collected,
}

/// Official playlist summary (clean-shell catalog; not a local file import).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialPlaylist {
    /// Playlist id as returned by ncm-cli (encrypted and/or numeric string).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Created vs collected.
    pub kind: OfficialPlaylistKind,
    /// Track count when provided by CLI.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_count: Option<u32>,
    /// Cover art URL when provided (never a stream URL).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    /// Creator / owner display name when provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
}

/// `GET /v1/catalog/playlists` — user created + collected playlists.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistListResponse {
    pub playlists: Vec<OfficialPlaylist>,
}

/// `GET /v1/catalog/playlists/:id` — playlist tracks (playability marked).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistTracksResponse {
    pub playlist_id: String,
    pub tracks: Vec<super::OfficialTrack>,
}

/// `GET /v1/catalog/daily-recommend` — official daily recommend tracks.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyRecommendResponse {
    pub tracks: Vec<super::OfficialTrack>,
}

/// `GET /v1/catalog/tracks/:officialId/lyrics` — official lyrics for a track.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackLyricsResponse {
    pub track_id: String,
    /// LRC / plain lyrics text from official CLI (may be empty string when none).
    pub lyrics: String,
    /// Translated lyrics when the CLI provides them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translated_lyrics: Option<String>,
}

/// Get track by ID request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogTrackRequest {
    /// Track encrypted ID (32-hex).
    pub track_id: String,
}

/// Platform slots response (placeholder for multi-platform support).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformSlotsResponse {
    /// Available platform slots.
    pub slots: Vec<PlatformSlot>,
}

/// A platform slot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformSlot {
    /// Slot ID.
    pub id: String,
    /// Platform type.
    pub platform: String,
    /// Whether slot is active.
    pub active: bool,
    /// Whether slot has valid auth.
    pub authenticated: bool,
}

/// Source resolve request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveSourceRequest {
    /// Track encrypted ID to resolve.
    pub track_id: String,
}

/// Scrobble event payload (for Nolan's listen service).
/// This is the client stub - actual implementation is Nolan's module.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrobbleEvent {
    /// Event type.
    pub event_type: ScrobbleEventType,
    /// Track encrypted ID.
    pub track_id: String,
    /// Track original ID.
    pub track_original_id: i64,
    /// Track title.
    pub title: String,
    /// Track artist.
    pub artist: String,
    /// Track duration in ms.
    pub duration_ms: u64,
    /// Position when event occurred (ms).
    pub position_ms: u64,
    /// Playback layer.
    pub layer: super::PlaybackLayer,
    /// Timestamp.
    pub timestamp: chrono::DateTime<chrono::Utc>,
}

/// Scrobble event types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScrobbleEventType {
    /// Playback started.
    Start,
    /// Playback paused.
    Pause,
    /// Playback resumed.
    Resume,
    /// Track changed (previous track ended, new track started).
    TrackChange,
    /// Playback ended (track completed or stopped).
    End,
    /// Seek occurred.
    Seek,
}

impl ScrobbleEvent {
    /// Check if this event meets the 30s-or-50%-of-duration valid-listen rule.
    pub fn is_valid_listen(&self, listened_ms: u64) -> bool {
        let threshold = std::cmp::min(30_000, self.duration_ms / 2);
        listened_ms >= threshold
    }
}

/// File engine deck state (Wesley's module - typed stub).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEngineDeckState {
    /// Deck ID (A or B for dual-deck).
    pub deck_id: String,
    /// Whether deck is active.
    pub active: bool,
    /// Current asset ID (if loaded).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<uuid::Uuid>,
    /// Play state.
    pub state: super::PlayState,
    /// Position in ms.
    pub position_ms: u64,
    /// Duration in ms.
    pub duration_ms: u64,
    /// Playback rate (1.0 = normal).
    pub rate: f32,
}

/// File engine control command (Wesley's module - typed stub).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "camelCase")]
pub enum FileEngineCommand {
    /// Load asset into deck.
    Load {
        deck_id: String,
        asset_id: uuid::Uuid,
    },
    /// Start playback.
    Play { deck_id: String },
    /// Pause playback.
    Pause { deck_id: String },
    /// Stop and unload.
    Stop { deck_id: String },
    /// Seek to position.
    Seek { deck_id: String, position_ms: u64 },
    /// Set playback rate.
    SetRate { deck_id: String, rate: f32 },
    /// Set volume.
    SetVolume { deck_id: String, volume: f32 },
}

/// Health check response.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    /// Service status.
    pub status: ServiceStatus,
    /// Service version.
    pub version: String,
    /// Uptime in seconds.
    pub uptime_secs: u64,
    /// Component health.
    pub components: ComponentHealth,
}

/// Service status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceStatus {
    /// All systems operational.
    Healthy,
    /// Some components degraded.
    Degraded,
    /// Service unhealthy.
    Unhealthy,
}

/// Component health status.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentHealth {
    /// Database connection.
    pub database: bool,
    /// Official playback service.
    pub official_service: bool,
    /// mpv process.
    pub mpv: bool,
    /// File engine (Wesley's module).
    pub file_engine: bool,
    /// Auth status (`true` when keychain probe is `ready`).
    pub auth_configured: bool,
    /// Keychain probe outcome: `ready` | `empty` | `unavailable`.
    #[serde(default)]
    pub keychain_state: crate::KeychainProbeState,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_api_response_success() {
        let resp: ApiResponse<String> = ApiResponse::success("hello".to_string());
        let json = serde_json::to_string(&resp).unwrap();
        assert!(json.contains(r#""success":true"#));
        assert!(json.contains(r#""data":"hello""#));
        assert!(!json.contains("error"));
    }

    #[test]
    fn test_scrobble_valid_listen() {
        let event = ScrobbleEvent {
            event_type: ScrobbleEventType::End,
            track_id: "test".to_string(),
            track_original_id: 123,
            title: "Test".to_string(),
            artist: "Artist".to_string(),
            duration_ms: 180_000, // 3 minutes
            position_ms: 180_000,
            layer: super::super::PlaybackLayer::Official,
            timestamp: chrono::Utc::now(),
        };

        // 30s is the threshold for 180s track (50% = 90s, min(30s, 90s) = 30s)
        assert!(event.is_valid_listen(30_000));
        assert!(event.is_valid_listen(31_000));
        assert!(!event.is_valid_listen(29_000));
    }

    #[test]
    fn test_scrobble_valid_listen_short_track() {
        let event = ScrobbleEvent {
            event_type: ScrobbleEventType::End,
            track_id: "test".to_string(),
            track_original_id: 123,
            title: "Test".to_string(),
            artist: "Artist".to_string(),
            duration_ms: 40_000, // 40 seconds
            position_ms: 40_000,
            layer: super::super::PlaybackLayer::Official,
            timestamp: chrono::Utc::now(),
        };

        // 50% of 40s = 20s, min(30s, 20s) = 20s
        assert!(event.is_valid_listen(20_000));
        assert!(!event.is_valid_listen(19_000));
    }
}
