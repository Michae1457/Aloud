//! Match suggestion service.
//!
//! Suggests matches between local assets and official catalog tracks.
//! Matches are SUGGESTIONS ONLY - user must confirm before a track
//! is considered to "have a local file".

use crate::{db::Database, metadata::MetadataExtractor};
use aloud_types::{
    Asset, LibraryError, MatchCandidate, MatchReason, OfficialTrack, ResolvedSource,
    DURATION_TOLERANCE_MS,
};
use chrono::Utc;
use std::sync::Arc;
use tracing::{debug, info};
use uuid::Uuid;

/// Service for matching local assets to official catalog tracks.
pub struct MatcherService {
    db: Arc<Database>,
}

impl MatcherService {
    /// Create a new matcher service.
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }

    /// Generate match candidates for an asset against official tracks.
    ///
    /// This compares title, artist, and duration to suggest potential matches.
    /// Match candidates are stored but NOT confirmed automatically.
    pub async fn generate_matches(
        &self,
        asset: &Asset,
        official_tracks: &[OfficialTrack],
    ) -> Result<Vec<MatchCandidate>, LibraryError> {
        let mut candidates = Vec::new();

        let local_title = asset.title.as_ref().map(|t| MetadataExtractor::normalize_for_matching(t));
        let local_artist = asset.artist.as_ref().map(|a| MetadataExtractor::normalize_for_matching(a));

        for track in official_tracks {
            let mut reasons = Vec::new();
            let mut score: f32 = 0.0;

            let official_title = MetadataExtractor::normalize_for_matching(&track.title);
            let official_artist = MetadataExtractor::normalize_for_matching(&track.artist);

            if let Some(ref lt) = local_title {
                if lt == &official_title {
                    reasons.push(MatchReason::TitleExact);
                    score += 0.4;
                } else if lt.contains(&official_title) || official_title.contains(lt) {
                    reasons.push(MatchReason::TitleNormalized);
                    score += 0.2;
                }
            }

            if let Some(ref la) = local_artist {
                if la == &official_artist {
                    reasons.push(MatchReason::ArtistExact);
                    score += 0.3;
                } else if la.contains(&official_artist) || official_artist.contains(la) {
                    reasons.push(MatchReason::ArtistNormalized);
                    score += 0.15;
                }
            }

            let duration_diff = if asset.duration_ms > track.duration_ms {
                asset.duration_ms - track.duration_ms
            } else {
                track.duration_ms - asset.duration_ms
            };

            if duration_diff <= DURATION_TOLERANCE_MS {
                reasons.push(MatchReason::DurationWithinTolerance {
                    local_ms: asset.duration_ms,
                    official_ms: track.duration_ms,
                    diff_ms: duration_diff,
                });
                score += 0.3;
            }

            if !reasons.is_empty() && score >= 0.4 {
                let candidate = MatchCandidate {
                    id: Uuid::new_v4(),
                    asset_id: asset.id,
                    track_encrypted_id: track.id.encrypted_id.clone(),
                    track_original_id: track.id.original_id,
                    confidence: score.min(1.0) as f32,
                    reasons,
                    confirmed: false,
                    rejected: false,
                    created_at: Utc::now(),
                    resolved_at: None,
                };

                self.db.insert_match(&candidate).await?;
                candidates.push(candidate);

                debug!(
                    "Generated match candidate: {} -> {} (confidence: {:.2})",
                    asset.filename, track.title, score
                );
            }
        }

        candidates.sort_by(|a, b| b.confidence.partial_cmp(&a.confidence).unwrap());

        Ok(candidates)
    }

    /// Confirm a match candidate.
    ///
    /// Once confirmed, the asset is considered to "have a local file"
    /// for the matched official track.
    pub async fn confirm_match(&self, match_id: Uuid) -> Result<MatchCandidate, LibraryError> {
        let m = self
            .db
            .get_match(match_id)
            .await?
            .ok_or_else(|| LibraryError::MatchNotFound(match_id.to_string()))?;

        if m.confirmed {
            return Ok(m);
        }

        if m.rejected {
            return Err(LibraryError::MatchNotFound(format!(
                "Match {} was already rejected",
                match_id
            )));
        }

        self.db.resolve_match(match_id, true).await?;

        info!(
            "Confirmed match: asset {} -> track {}",
            m.asset_id, m.track_encrypted_id
        );

        self.db
            .get_match(match_id)
            .await?
            .ok_or_else(|| LibraryError::MatchNotFound(match_id.to_string()))
    }

    /// Reject a match candidate.
    pub async fn reject_match(&self, match_id: Uuid) -> Result<MatchCandidate, LibraryError> {
        let m = self
            .db
            .get_match(match_id)
            .await?
            .ok_or_else(|| LibraryError::MatchNotFound(match_id.to_string()))?;

        if m.rejected {
            return Ok(m);
        }

        if m.confirmed {
            return Err(LibraryError::MatchNotFound(format!(
                "Match {} was already confirmed",
                match_id
            )));
        }

        self.db.resolve_match(match_id, false).await?;

        info!(
            "Rejected match: asset {} -> track {}",
            m.asset_id, m.track_encrypted_id
        );

        self.db
            .get_match(match_id)
            .await?
            .ok_or_else(|| LibraryError::MatchNotFound(match_id.to_string()))
    }

    /// Resolve a source for a track.
    ///
    /// Returns the official track info and any confirmed local match.
    pub async fn resolve_source(
        &self,
        track: &OfficialTrack,
    ) -> Result<ResolvedSource, LibraryError> {
        let confirmed_match = self
            .db
            .get_confirmed_match_by_track(&track.id.encrypted_id)
            .await?;

        let local_asset = if let Some(ref m) = confirmed_match {
            self.db.get_asset(m.asset_id).await?
        } else {
            None
        };

        let pending_matches = if confirmed_match.is_none() {
            vec![]
        } else {
            vec![]
        };

        Ok(ResolvedSource {
            official_track: Some(track.clone()),
            local_asset,
            can_handoff_to_file: confirmed_match.is_some(),
            pending_matches,
        })
    }

    /// Get pending matches for an asset.
    pub async fn get_pending_matches(
        &self,
        asset_id: Uuid,
    ) -> Result<Vec<MatchCandidate>, LibraryError> {
        self.db.get_pending_matches(asset_id).await
    }

    /// Get confirmed match for an asset.
    pub async fn get_confirmed_match(
        &self,
        asset_id: Uuid,
    ) -> Result<Option<MatchCandidate>, LibraryError> {
        self.db.get_confirmed_match(asset_id).await
    }

    /// Check if a track has a confirmed local file.
    pub async fn has_local_file(&self, track_encrypted_id: &str) -> Result<bool, LibraryError> {
        Ok(self
            .db
            .get_confirmed_match_by_track(track_encrypted_id)
            .await?
            .is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aloud_types::TrackId;

    async fn setup() -> (Arc<Database>, MatcherService) {
        let db = Arc::new(Database::in_memory().await.unwrap());
        let service = MatcherService::new(db.clone());
        (db, service)
    }

    fn create_asset(title: &str, artist: &str, duration_ms: u64) -> Asset {
        Asset {
            id: Uuid::new_v4(),
            filename: format!("{}.mp3", title),
            title: Some(title.to_string()),
            artist: Some(artist.to_string()),
            album: None,
            duration_ms,
            format: "mp3".to_string(),
            sample_rate: None,
            bit_depth: None,
            bitrate_kbps: None,
            file_size: 1000,
            imported_at: Utc::now(),
            file_modified_at: Utc::now(),
            content_hash: Uuid::new_v4().to_string(),
            file_exists: true,
        }
    }

    fn create_track(title: &str, artist: &str, duration_ms: u64) -> OfficialTrack {
        OfficialTrack {
            id: TrackId {
                encrypted_id: "a".repeat(32),
                original_id: 12345,
            },
            title: title.to_string(),
            artist: artist.to_string(),
            album: None,
            duration_ms,
            cover_url: None,
            playable: true,
            unavailable_reason: None,
            aliases: None,
        }
    }

    #[tokio::test]
    async fn test_exact_match() {
        let (db, service) = setup().await;

        let asset = create_asset("Test Song", "Test Artist", 180000);
        db.insert_asset(&asset, "/test.mp3").await.unwrap();

        let track = create_track("Test Song", "Test Artist", 180000);

        let matches = service.generate_matches(&asset, &[track]).await.unwrap();

        assert_eq!(matches.len(), 1);
        assert!(matches[0].confidence >= 0.9);
        assert!(matches[0].reasons.iter().any(|r| matches!(r, MatchReason::TitleExact)));
        assert!(matches[0].reasons.iter().any(|r| matches!(r, MatchReason::ArtistExact)));
    }

    #[tokio::test]
    async fn test_duration_tolerance() {
        let (db, service) = setup().await;

        let asset = create_asset("Song", "Artist", 180000);
        db.insert_asset(&asset, "/test.mp3").await.unwrap();

        let track_within = create_track("Song", "Artist", 181500);
        let track_outside = create_track("Song", "Artist", 190000);

        let matches_within = service.generate_matches(&asset, &[track_within]).await.unwrap();
        let matches_outside = service.generate_matches(&asset, &[track_outside]).await.unwrap();

        assert!(!matches_within.is_empty());
        assert!(matches_within[0]
            .reasons
            .iter()
            .any(|r| matches!(r, MatchReason::DurationWithinTolerance { .. })));

        let outside_duration_match = matches_outside.iter().any(|m| {
            m.reasons.iter().any(|r| matches!(r, MatchReason::DurationWithinTolerance { .. }))
        });
        assert!(!outside_duration_match);
    }

    #[tokio::test]
    async fn test_confirm_reject_match() {
        let (db, service) = setup().await;

        let asset = create_asset("Song", "Artist", 180000);
        db.insert_asset(&asset, "/test.mp3").await.unwrap();

        let track = create_track("Song", "Artist", 180000);
        let matches = service.generate_matches(&asset, &[track]).await.unwrap();

        let m = &matches[0];

        let confirmed = service.confirm_match(m.id).await.unwrap();
        assert!(confirmed.confirmed);
        assert!(!confirmed.rejected);

        let result = service.confirm_match(m.id).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_has_local_file() {
        let (db, service) = setup().await;

        let asset = create_asset("Song", "Artist", 180000);
        db.insert_asset(&asset, "/test.mp3").await.unwrap();

        let track = create_track("Song", "Artist", 180000);
        let matches = service.generate_matches(&asset, &[track.clone()]).await.unwrap();

        assert!(!service.has_local_file(&track.id.encrypted_id).await.unwrap());

        service.confirm_match(matches[0].id).await.unwrap();

        assert!(service.has_local_file(&track.id.encrypted_id).await.unwrap());
    }
}
