//! Single exit for official catalog calls: auth gate, dedupe, cache, throttle, quota.
//!
//! HARD CONSTRAINT: when quota is exceeded, stop further official requests and
//! return `QUOTA_EXCEEDED`. Never fall back to unofficial APIs.

use aloud_types::{
    CatalogSearchResponse, DailyRecommendResponse, OfficialTrack, PlaylistListResponse,
    PlaylistTracksResponse, QuotaStatus, TrackLyricsResponse,
};
use chrono::{Duration as ChronoDuration, Utc};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock};
use tracing::{info, warn};

const SEARCH_TTL: Duration = Duration::from_secs(60);
const TRACK_TTL: Duration = Duration::from_secs(300);
const PLAYABILITY_TTL: Duration = Duration::from_secs(300);
const PLAYLIST_TTL: Duration = Duration::from_secs(120);
const DAILY_TTL: Duration = Duration::from_secs(300);
const LYRICS_TTL: Duration = Duration::from_secs(600);
const MIN_CLI_GAP: Duration = Duration::from_millis(120);
fn quota_cooldown() -> ChronoDuration {
    ChronoDuration::minutes(15)
}

#[derive(Clone)]
struct CacheEntry<T> {
    value: T,
    expires_at: Instant,
}

/// In-memory official catalog gateway (one process exit).
pub struct OfficialGateway {
    search_cache: Mutex<HashMap<String, CacheEntry<CatalogSearchResponse>>>,
    track_cache: Mutex<HashMap<String, CacheEntry<OfficialTrack>>>,
    playability_cache: Mutex<HashMap<String, CacheEntry<(bool, Option<String>)>>>,
    playlist_list_cache: Mutex<Option<CacheEntry<PlaylistListResponse>>>,
    playlist_tracks_cache: Mutex<HashMap<String, CacheEntry<PlaylistTracksResponse>>>,
    daily_cache: Mutex<Option<CacheEntry<DailyRecommendResponse>>>,
    lyrics_cache: Mutex<HashMap<String, CacheEntry<TrackLyricsResponse>>>,
    /// In-flight search futures keyed by cache key.
    inflight_search: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Option<CatalogSearchResponse>>>>>,
    last_cli_call: Mutex<Option<Instant>>,
    quota: RwLock<QuotaStatus>,
}

impl Default for OfficialGateway {
    fn default() -> Self {
        Self::new()
    }
}

impl OfficialGateway {
    pub fn new() -> Self {
        Self {
            search_cache: Mutex::new(HashMap::new()),
            track_cache: Mutex::new(HashMap::new()),
            playability_cache: Mutex::new(HashMap::new()),
            playlist_list_cache: Mutex::new(None),
            playlist_tracks_cache: Mutex::new(HashMap::new()),
            daily_cache: Mutex::new(None),
            lyrics_cache: Mutex::new(HashMap::new()),
            inflight_search: Mutex::new(HashMap::new()),
            last_cli_call: Mutex::new(None),
            quota: RwLock::new(QuotaStatus::default()),
        }
    }

    pub async fn quota_status(&self) -> QuotaStatus {
        self.refresh_quota_if_cooled().await;
        self.quota.read().await.clone()
    }

    pub async fn is_quota_exceeded(&self) -> bool {
        self.refresh_quota_if_cooled().await;
        self.quota.read().await.exceeded
    }

    /// Mark quota exceeded and start cooldown. Message must not contain secrets.
    pub async fn trip_quota(&self, message: &str) {
        let mut status = self.quota.write().await;
        status.exceeded = true;
        status.error_message = Some(message.to_string());
        status.resets_at = Some(Utc::now() + quota_cooldown());
        warn!(
            target: "aloud_official::gateway",
            "Official quota exceeded — cooling down further official requests"
        );
    }

    pub async fn reset_quota(&self) {
        *self.quota.write().await = QuotaStatus::default();
        info!(target: "aloud_official::gateway", "Official quota status reset");
    }

    async fn refresh_quota_if_cooled(&self) {
        let mut status = self.quota.write().await;
        if status.exceeded {
            if let Some(reset) = status.resets_at {
                if Utc::now() >= reset {
                    *status = QuotaStatus::default();
                    info!(target: "aloud_official::gateway", "Official quota cooldown elapsed");
                }
            }
        }
    }

    pub fn search_cache_key(query: &str, limit: u32, offset: u32) -> String {
        format!(
            "search:{}:{}:{}",
            normalize_query(query),
            limit.min(100),
            offset
        )
    }

    pub async fn get_cached_search(&self, key: &str) -> Option<CatalogSearchResponse> {
        let mut cache = self.search_cache.lock().await;
        if let Some(entry) = cache.get(key) {
            if entry.expires_at > Instant::now() {
                return Some(entry.value.clone());
            }
            cache.remove(key);
        }
        None
    }

    pub async fn put_search(&self, key: String, value: CatalogSearchResponse) {
        self.search_cache.lock().await.insert(
            key,
            CacheEntry {
                value: value.clone(),
                expires_at: Instant::now() + SEARCH_TTL,
            },
        );
        for track in value.tracks {
            self.put_track(track).await;
        }
    }

    pub async fn get_cached_track(&self, id: &str) -> Option<OfficialTrack> {
        let mut cache = self.track_cache.lock().await;
        // Direct key
        if let Some(entry) = cache.get(id) {
            if entry.expires_at > Instant::now() {
                return Some(entry.value.clone());
            }
            cache.remove(id);
        }
        // Scan by encrypted / original
        let now = Instant::now();
        cache.retain(|_, e| e.expires_at > now);
        cache.values().find_map(|e| {
            if e.value.id.encrypted_id == id
                || e.value.id.original_id.to_string() == id
            {
                Some(e.value.clone())
            } else {
                None
            }
        })
    }

    pub async fn put_track(&self, track: OfficialTrack) {
        let expires = Instant::now() + TRACK_TTL;
        let mut cache = self.track_cache.lock().await;
        cache.insert(
            track.id.encrypted_id.clone(),
            CacheEntry {
                value: track.clone(),
                expires_at: expires,
            },
        );
        if track.id.original_id != 0 {
            cache.insert(
                track.id.original_id.to_string(),
                CacheEntry {
                    value: track.clone(),
                    expires_at: expires,
                },
            );
        }
        self.put_playability(
            &track.id.encrypted_id,
            track.playable,
            track.unavailable_reason.clone(),
        )
        .await;
    }

    pub async fn get_playability(&self, encrypted_id: &str) -> Option<(bool, Option<String>)> {
        let mut cache = self.playability_cache.lock().await;
        if let Some(entry) = cache.get(encrypted_id) {
            if entry.expires_at > Instant::now() {
                return Some(entry.value.clone());
            }
            cache.remove(encrypted_id);
        }
        None
    }

    pub async fn put_playability(
        &self,
        encrypted_id: &str,
        playable: bool,
        reason: Option<String>,
    ) {
        self.playability_cache.lock().await.insert(
            encrypted_id.to_string(),
            CacheEntry {
                value: (playable, reason),
                expires_at: Instant::now() + PLAYABILITY_TTL,
            },
        );
    }

    /// Acquire an in-flight slot for identical search keys (server-side coalesce).
    pub async fn begin_search_inflight(
        &self,
        key: &str,
    ) -> (bool, Arc<tokio::sync::Mutex<Option<CatalogSearchResponse>>>) {
        let mut map = self.inflight_search.lock().await;
        if let Some(existing) = map.get(key) {
            return (false, existing.clone());
        }
        let slot = Arc::new(tokio::sync::Mutex::new(None));
        map.insert(key.to_string(), slot.clone());
        (true, slot)
    }

    pub async fn end_search_inflight(&self, key: &str) {
        self.inflight_search.lock().await.remove(key);
    }

    /// Throttle CLI invocations so identical bursts don't stampede ncm-cli.
    pub async fn throttle_cli(&self) {
        let mut last = self.last_cli_call.lock().await;
        if let Some(prev) = *last {
            let elapsed = prev.elapsed();
            if elapsed < MIN_CLI_GAP {
                tokio::time::sleep(MIN_CLI_GAP - elapsed).await;
            }
        }
        *last = Some(Instant::now());
    }

    pub async fn get_cached_playlist_list(&self) -> Option<PlaylistListResponse> {
        let mut slot = self.playlist_list_cache.lock().await;
        if let Some(entry) = slot.as_ref() {
            if entry.expires_at > Instant::now() {
                return Some(entry.value.clone());
            }
        }
        *slot = None;
        None
    }

    pub async fn put_playlist_list(&self, value: PlaylistListResponse) {
        *self.playlist_list_cache.lock().await = Some(CacheEntry {
            value,
            expires_at: Instant::now() + PLAYLIST_TTL,
        });
    }

    pub async fn get_cached_playlist_tracks(
        &self,
        playlist_id: &str,
    ) -> Option<PlaylistTracksResponse> {
        let mut cache = self.playlist_tracks_cache.lock().await;
        if let Some(entry) = cache.get(playlist_id) {
            if entry.expires_at > Instant::now() {
                return Some(entry.value.clone());
            }
            cache.remove(playlist_id);
        }
        None
    }

    pub async fn put_playlist_tracks(&self, value: PlaylistTracksResponse) {
        for track in &value.tracks {
            self.put_track(track.clone()).await;
        }
        self.playlist_tracks_cache.lock().await.insert(
            value.playlist_id.clone(),
            CacheEntry {
                value,
                expires_at: Instant::now() + PLAYLIST_TTL,
            },
        );
    }

    pub async fn get_cached_daily(&self) -> Option<DailyRecommendResponse> {
        let mut slot = self.daily_cache.lock().await;
        if let Some(entry) = slot.as_ref() {
            if entry.expires_at > Instant::now() {
                return Some(entry.value.clone());
            }
        }
        *slot = None;
        None
    }

    pub async fn put_daily(&self, value: DailyRecommendResponse) {
        for track in &value.tracks {
            self.put_track(track.clone()).await;
        }
        *self.daily_cache.lock().await = Some(CacheEntry {
            value,
            expires_at: Instant::now() + DAILY_TTL,
        });
    }

    pub async fn get_cached_lyrics(&self, track_id: &str) -> Option<TrackLyricsResponse> {
        let mut cache = self.lyrics_cache.lock().await;
        if let Some(entry) = cache.get(track_id) {
            if entry.expires_at > Instant::now() {
                return Some(entry.value.clone());
            }
            cache.remove(track_id);
        }
        None
    }

    pub async fn put_lyrics(&self, value: TrackLyricsResponse) {
        self.lyrics_cache.lock().await.insert(
            value.track_id.clone(),
            CacheEntry {
                value,
                expires_at: Instant::now() + LYRICS_TTL,
            },
        );
    }
}

fn normalize_query(q: &str) -> String {
    q.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Detect official quota exhaustion wording (no secrets).
pub fn looks_like_quota_exceeded(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("请求总量超限")
        || lower.contains("quota")
        || lower.contains("rate limit")
        || lower.contains("too many requests")
        || lower.contains("超限")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_message_detection() {
        assert!(looks_like_quota_exceeded("请求总量超限"));
        assert!(looks_like_quota_exceeded("API quota exceeded"));
        assert!(!looks_like_quota_exceeded("not logged in"));
    }

    #[tokio::test]
    async fn search_cache_roundtrip() {
        let gw = OfficialGateway::new();
        let key = OfficialGateway::search_cache_key("hello", 20, 0);
        let resp = CatalogSearchResponse {
            tracks: vec![],
            total: 0,
            offset: 0,
            has_more: false,
        };
        gw.put_search(key.clone(), resp.clone()).await;
        let hit = gw.get_cached_search(&key).await.unwrap();
        assert_eq!(hit.total, 0);
    }
}
