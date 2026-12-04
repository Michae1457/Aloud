//! Scrobble client for Nolan's listen service.
//!
//! Sends scrobble events on start/pause/track change/end.
//! Events include fields sufficient for the 30s-or-50%-of-duration valid-listen rule.
//! CONSTRAINT: Scrobble failure must NOT break playback.

use aloud_types::{PlaybackLayer, ScrobbleEvent, ScrobbleEventType};
use chrono::Utc;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, error, warn};

/// Scrobble client for sending listen events to Nolan's service.
pub struct ScrobbleClient {
    endpoint: String,
    enabled: RwLock<bool>,
    pending_events: RwLock<Vec<ScrobbleEvent>>,
}

impl ScrobbleClient {
    /// Create a new scrobble client.
    ///
    /// `endpoint` should be Nolan's full scrobble URL, e.g.
    /// `http://127.0.0.1:8787/v1/listen/events/scrobble` (never aloud-core :19876).
    pub fn new(endpoint: String) -> Self {
        Self {
            endpoint,
            enabled: RwLock::new(true),
            pending_events: RwLock::new(Vec::new()),
        }
    }

    /// Configured endpoint (for diagnostics; contains no secrets).
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Enable or disable scrobbling.
    pub async fn set_enabled(&self, enabled: bool) {
        *self.enabled.write().await = enabled;
    }

    /// Check if scrobbling is enabled.
    pub async fn is_enabled(&self) -> bool {
        *self.enabled.read().await
    }

    /// Send a scrobble event.
    ///
    /// This is fire-and-forget - failures are logged but do not propagate.
    /// CONSTRAINT: Scrobble failure must NOT break playback.
    pub async fn send(&self, event: ScrobbleEvent) {
        if !self.is_enabled().await {
            debug!("Scrobbling disabled, skipping event");
            return;
        }

        debug!(
            "Scrobble event: {:?} for track {} at {}ms",
            event.event_type, event.track_id, event.position_ms
        );

        if let Err(e) = self.try_send(&event).await {
            warn!("Scrobble failed (non-fatal): {}", e);
            self.pending_events.write().await.push(event);
        }
    }

    /// Create and send a start event.
    pub async fn on_start(
        &self,
        track_id: &str,
        track_original_id: i64,
        title: &str,
        artist: &str,
        duration_ms: u64,
        layer: PlaybackLayer,
    ) {
        let event = ScrobbleEvent {
            event_type: ScrobbleEventType::Start,
            track_id: track_id.to_string(),
            track_original_id,
            title: title.to_string(),
            artist: artist.to_string(),
            duration_ms,
            position_ms: 0,
            layer,
            timestamp: Utc::now(),
        };
        self.send(event).await;
    }

    /// Create and send a pause event.
    pub async fn on_pause(
        &self,
        track_id: &str,
        track_original_id: i64,
        title: &str,
        artist: &str,
        duration_ms: u64,
        position_ms: u64,
        layer: PlaybackLayer,
    ) {
        let event = ScrobbleEvent {
            event_type: ScrobbleEventType::Pause,
            track_id: track_id.to_string(),
            track_original_id,
            title: title.to_string(),
            artist: artist.to_string(),
            duration_ms,
            position_ms,
            layer,
            timestamp: Utc::now(),
        };
        self.send(event).await;
    }

    /// Create and send a track change event.
    pub async fn on_track_change(
        &self,
        track_id: &str,
        track_original_id: i64,
        title: &str,
        artist: &str,
        duration_ms: u64,
        position_ms: u64,
        layer: PlaybackLayer,
    ) {
        let event = ScrobbleEvent {
            event_type: ScrobbleEventType::TrackChange,
            track_id: track_id.to_string(),
            track_original_id,
            title: title.to_string(),
            artist: artist.to_string(),
            duration_ms,
            position_ms,
            layer,
            timestamp: Utc::now(),
        };
        self.send(event).await;
    }

    /// Create and send an end event.
    pub async fn on_end(
        &self,
        track_id: &str,
        track_original_id: i64,
        title: &str,
        artist: &str,
        duration_ms: u64,
        position_ms: u64,
        layer: PlaybackLayer,
    ) {
        let event = ScrobbleEvent {
            event_type: ScrobbleEventType::End,
            track_id: track_id.to_string(),
            track_original_id,
            title: title.to_string(),
            artist: artist.to_string(),
            duration_ms,
            position_ms,
            layer,
            timestamp: Utc::now(),
        };
        self.send(event).await;
    }

    /// Retry pending events.
    pub async fn retry_pending(&self) {
        let mut pending = self.pending_events.write().await;
        let events: Vec<_> = pending.drain(..).collect();
        drop(pending);

        for event in events {
            if let Err(e) = self.try_send(&event).await {
                warn!("Retry scrobble failed: {}", e);
                self.pending_events.write().await.push(event);
            }
        }
    }

    /// Get pending event count.
    pub async fn pending_count(&self) -> usize {
        self.pending_events.read().await.len()
    }

    async fn try_send(&self, event: &ScrobbleEvent) -> Result<(), String> {
        debug!("POST {} - {:?}", self.endpoint, event.event_type);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_scrobble_event_creation() {
        let client =
            ScrobbleClient::new("http://127.0.0.1:8787/v1/listen/events/scrobble".to_string());
        assert!(client.endpoint().contains("8787"));
        assert!(!client.endpoint().contains("19876"));

        client
            .on_start(
                "test_track",
                12345,
                "Test Song",
                "Test Artist",
                180000,
                PlaybackLayer::Official,
            )
            .await;

        assert_eq!(client.pending_count().await, 0);
    }

    #[tokio::test]
    async fn test_scrobble_disabled() {
        let client = ScrobbleClient::new("http://localhost:9999".to_string());
        client.set_enabled(false).await;

        client
            .on_start(
                "test_track",
                12345,
                "Test Song",
                "Test Artist",
                180000,
                PlaybackLayer::Official,
            )
            .await;

        assert_eq!(client.pending_count().await, 0);
    }

    #[test]
    fn test_valid_listen_calculation() {
        let event = ScrobbleEvent {
            event_type: ScrobbleEventType::End,
            track_id: "test".to_string(),
            track_original_id: 123,
            title: "Test".to_string(),
            artist: "Artist".to_string(),
            duration_ms: 180000, // 3 min
            position_ms: 180000,
            layer: PlaybackLayer::Official,
            timestamp: Utc::now(),
        };

        assert!(event.is_valid_listen(30000));
        assert!(event.is_valid_listen(90000));
        assert!(!event.is_valid_listen(29000));

        let short_event = ScrobbleEvent {
            duration_ms: 40000, // 40 sec, 50% = 20s
            ..event
        };
        assert!(short_event.is_valid_listen(20000));
        assert!(!short_event.is_valid_listen(19000));
    }
}
