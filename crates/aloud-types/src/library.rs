//! Library types for local asset management.
//!
//! The library indexes local audio files. It does NOT copy or modify
//! the original files - only indexes their metadata.
//!
//! HARD CONSTRAINT: Official member downloads are NOT dual-deck sources.
//! Only user-owned local files or OS-mounted cloud folders are valid.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A local audio asset.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    /// Unique asset ID.
    pub id: Uuid,
    /// Original filename (not full path - paths never sent to UI).
    pub filename: String,
    /// Extracted title from metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Extracted artist from metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// Extracted album from metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// Duration in milliseconds.
    pub duration_ms: u64,
    /// File format (mp3, flac, wav, etc.).
    pub format: String,
    /// Sample rate in Hz.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    /// Bit depth (if applicable).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<u16>,
    /// Bitrate in kbps (if applicable).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bitrate_kbps: Option<u32>,
    /// File size in bytes.
    pub file_size: u64,
    /// When the asset was imported.
    pub imported_at: DateTime<Utc>,
    /// When the file was last modified (filesystem mtime).
    pub file_modified_at: DateTime<Utc>,
    /// Content hash for deduplication.
    pub content_hash: String,
    /// Whether file still exists at indexed location.
    pub file_exists: bool,
}

/// Internal asset record with path (never sent to UI).
#[derive(Debug, Clone)]
pub struct AssetInternal {
    /// Public asset data.
    pub asset: Asset,
    /// Absolute file path (NEVER exposed to UI process).
    pub file_path: String,
}

/// Match candidate between local asset and official catalog track.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchCandidate {
    /// Unique match ID.
    pub id: Uuid,
    /// Local asset ID.
    pub asset_id: Uuid,
    /// Official track encrypted ID.
    pub track_encrypted_id: String,
    /// Official track original ID.
    pub track_original_id: i64,
    /// Match confidence (0.0 - 1.0).
    pub confidence: f32,
    /// Match reasons.
    pub reasons: Vec<MatchReason>,
    /// Whether user has confirmed this match.
    pub confirmed: bool,
    /// Whether user has rejected this match.
    pub rejected: bool,
    /// When match was created.
    pub created_at: DateTime<Utc>,
    /// When match was confirmed/rejected (if applicable).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<DateTime<Utc>>,
}

/// Reason for a match suggestion.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchReason {
    /// Title matches exactly.
    TitleExact,
    /// Title matches with normalization.
    TitleNormalized,
    /// Artist matches exactly.
    ArtistExact,
    /// Artist matches with normalization.
    ArtistNormalized,
    /// Duration within tolerance (default ±3s).
    DurationWithinTolerance {
        /// Local duration in ms.
        local_ms: u64,
        /// Official duration in ms.
        official_ms: u64,
        /// Difference in ms.
        diff_ms: u64,
    },
}

/// Import request for files.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFilesRequest {
    /// File paths to import (resolved by shell's native file picker).
    /// These are opaque tokens that the core service resolves.
    pub path_tokens: Vec<String>,
}

/// Import request for folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFolderRequest {
    /// Folder path token (from native folder picker).
    pub path_token: String,
    /// Whether to recursively import subfolders.
    #[serde(default = "default_recursive")]
    pub recursive: bool,
}

fn default_recursive() -> bool {
    true
}

/// Import job status.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportJob {
    /// Unique job ID.
    pub id: Uuid,
    /// Job state.
    pub state: ImportState,
    /// Total files found.
    pub total_files: u32,
    /// Files processed so far.
    pub processed_files: u32,
    /// Files successfully imported.
    pub imported_files: u32,
    /// Files skipped (duplicates, unsupported, etc.).
    pub skipped_files: u32,
    /// Files that failed to import.
    pub failed_files: u32,
    /// When job started.
    pub started_at: DateTime<Utc>,
    /// When job completed (if done).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<DateTime<Utc>>,
    /// Errors encountered.
    pub errors: Vec<ImportError>,
}

/// Import job state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportState {
    /// Job is queued.
    Pending,
    /// Scanning for files.
    Scanning,
    /// Importing files.
    Importing,
    /// Job completed successfully.
    Completed,
    /// Job failed.
    Failed,
    /// Job was cancelled.
    Cancelled,
}

/// Import error details.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportError {
    /// Filename (not full path).
    pub filename: String,
    /// Error type.
    pub error_type: ImportErrorType,
    /// Error message.
    pub message: String,
}

/// Types of import errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportErrorType {
    /// File not found or not accessible.
    NotFound,
    /// Format not supported.
    UnsupportedFormat,
    /// Could not read metadata.
    MetadataError,
    /// File is a duplicate.
    Duplicate,
    /// File is too large.
    TooLarge,
    /// Unknown error.
    Unknown,
}

/// Query parameters for asset listing.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetQuery {
    /// Search query (matches title, artist, album, filename).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Filter by format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Only show assets with/without confirmed matches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_match: Option<bool>,
    /// Sort field.
    #[serde(default)]
    pub sort_by: AssetSortField,
    /// Sort direction.
    #[serde(default)]
    pub sort_order: SortOrder,
    /// Pagination offset.
    #[serde(default)]
    pub offset: u32,
    /// Pagination limit (max 100).
    #[serde(default = "default_limit")]
    pub limit: u32,
}

fn default_limit() -> u32 {
    50
}

/// Asset sort fields.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AssetSortField {
    #[default]
    ImportedAt,
    Title,
    Artist,
    Album,
    Duration,
    Filename,
}

/// Sort order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortOrder {
    #[default]
    Desc,
    Asc,
}

/// Paginated asset response.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetList {
    /// Assets in this page.
    pub items: Vec<Asset>,
    /// Total count.
    pub total: u32,
    /// Current offset.
    pub offset: u32,
    /// Current limit.
    pub limit: u32,
}

/// Match confirmation/rejection request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveMatchRequest {
    /// Match ID to resolve.
    pub match_id: Uuid,
    /// True to confirm, false to reject.
    pub confirm: bool,
}

/// Source resolution result for a track.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedSource {
    /// Official track info (if from catalog).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub official_track: Option<super::OfficialTrack>,
    /// Local asset (if matched and confirmed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_asset: Option<Asset>,
    /// Whether hand-off to file is available.
    pub can_handoff_to_file: bool,
    /// Pending match candidates (if any).
    pub pending_matches: Vec<MatchCandidate>,
}

/// Supported audio formats.
pub const SUPPORTED_FORMATS: &[&str] = &[
    "mp3", "flac", "wav", "aac", "m4a", "ogg", "opus", "wma", "aiff", "alac",
];

/// Duration tolerance for matching (3 seconds).
pub const DURATION_TOLERANCE_MS: u64 = 3000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_asset_serialization() {
        let asset = Asset {
            id: Uuid::new_v4(),
            filename: "test.mp3".to_string(),
            title: Some("Test Song".to_string()),
            artist: Some("Test Artist".to_string()),
            album: None,
            duration_ms: 180000,
            format: "mp3".to_string(),
            sample_rate: Some(44100),
            bit_depth: None,
            bitrate_kbps: Some(320),
            file_size: 5000000,
            imported_at: Utc::now(),
            file_modified_at: Utc::now(),
            content_hash: "abc123".to_string(),
            file_exists: true,
        };
        let json = serde_json::to_string(&asset).unwrap();
        assert!(json.contains("durationMs"));
        assert!(!json.contains("album")); // skip_serializing_if = None
    }

    #[test]
    fn test_match_reason() {
        let reason = MatchReason::DurationWithinTolerance {
            local_ms: 180000,
            official_ms: 181500,
            diff_ms: 1500,
        };
        let json = serde_json::to_string(&reason).unwrap();
        assert!(json.contains("durationWithinTolerance"));
    }

    #[test]
    fn test_import_state_transitions() {
        let states = [
            ImportState::Pending,
            ImportState::Scanning,
            ImportState::Importing,
            ImportState::Completed,
            ImportState::Failed,
            ImportState::Cancelled,
        ];
        for state in states {
            let json = serde_json::to_string(&state).unwrap();
            let parsed: ImportState = serde_json::from_str(&json).unwrap();
            assert_eq!(state, parsed);
        }
    }
}
