//! Audio metadata extraction using lofty and symphonia.

use aloud_types::{Asset, LibraryError};
use chrono::{DateTime, TimeZone, Utc};
use lofty::prelude::*;
use lofty::probe::Probe;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use tracing::{debug, warn};
use uuid::Uuid;

/// Extracts metadata from audio files.
pub struct MetadataExtractor;

impl MetadataExtractor {
    /// Extract metadata from an audio file.
    pub fn extract(path: &Path) -> Result<(Asset, String), LibraryError> {
        let path_str = path.display().to_string();

        if !path.exists() {
            return Err(LibraryError::PathNotFound(path_str));
        }

        if !path.is_file() {
            return Err(LibraryError::InvalidPath(format!(
                "Not a file: {}",
                path_str
            )));
        }

        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();

        if !aloud_types::SUPPORTED_FORMATS.iter().any(|&f| f == extension) {
            return Err(LibraryError::UnsupportedFormat(extension));
        }

        let file_metadata = std::fs::metadata(path)
            .map_err(|e| LibraryError::InvalidPath(format!("Cannot read file: {}", e)))?;

        let file_size = file_metadata.len();
        let file_modified = file_metadata
            .modified()
            .ok()
            .and_then(|t| {
                t.duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .map(|d| Utc.timestamp_opt(d.as_secs() as i64, 0).single())
            })
            .flatten()
            .unwrap_or_else(Utc::now);

        let content_hash = Self::compute_hash(path)?;

        let tagged_file = Probe::open(path)
            .map_err(|e| LibraryError::InvalidPath(format!("Cannot probe file: {}", e)))?
            .read()
            .map_err(|e| LibraryError::InvalidPath(format!("Cannot read tags: {}", e)))?;

        let properties = tagged_file.properties();
        let duration_ms = properties.duration().as_millis() as u64;
        let sample_rate = properties.sample_rate();
        let bit_depth = properties.bit_depth();
        let bitrate_kbps = properties.audio_bitrate();

        let (title, artist, album) = Self::extract_tags(&tagged_file);

        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(String::from)
            .unwrap_or_else(|| "unknown".to_string());

        let asset = Asset {
            id: Uuid::new_v4(),
            filename,
            title,
            artist,
            album,
            duration_ms,
            format: extension,
            sample_rate,
            bit_depth: bit_depth.map(|b| b as u16),
            bitrate_kbps,
            file_size,
            imported_at: Utc::now(),
            file_modified_at: file_modified,
            content_hash: content_hash.clone(),
            file_exists: true,
        };

        debug!(
            "Extracted metadata: {} - {:?} by {:?}",
            asset.filename, asset.title, asset.artist
        );

        Ok((asset, path_str))
    }

    /// Extract title, artist, album from tagged file.
    fn extract_tags(tagged_file: &lofty::file::TaggedFile) -> (Option<String>, Option<String>, Option<String>) {
        let tag = tagged_file.primary_tag().or_else(|| tagged_file.first_tag());

        match tag {
            Some(t) => {
                let title = t.title().map(|s| s.to_string());
                let artist = t.artist().map(|s| s.to_string());
                let album = t.album().map(|s| s.to_string());
                (title, artist, album)
            }
            None => (None, None, None),
        }
    }

    /// Compute SHA-256 hash of file content for deduplication.
    fn compute_hash(path: &Path) -> Result<String, LibraryError> {
        let file = File::open(path)
            .map_err(|e| LibraryError::InvalidPath(format!("Cannot open file: {}", e)))?;

        let mut reader = BufReader::with_capacity(1024 * 1024, file);
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 8192];

        loop {
            let bytes_read = reader
                .read(&mut buffer)
                .map_err(|e| LibraryError::InvalidPath(format!("Read error: {}", e)))?;

            if bytes_read == 0 {
                break;
            }

            hasher.update(&buffer[..bytes_read]);
        }

        Ok(hex::encode(hasher.finalize()))
    }

    /// Normalize a string for matching (lowercase, remove punctuation, collapse whitespace).
    pub fn normalize_for_matching(s: &str) -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric() || c.is_whitespace())
            .collect::<String>()
            .to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Check if two durations match within tolerance.
    pub fn durations_match(local_ms: u64, official_ms: u64) -> bool {
        let diff = if local_ms > official_ms {
            local_ms - official_ms
        } else {
            official_ms - local_ms
        };
        diff <= aloud_types::DURATION_TOLERANCE_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_for_matching() {
        assert_eq!(
            MetadataExtractor::normalize_for_matching("Hello, World!"),
            "hello world"
        );
        assert_eq!(
            MetadataExtractor::normalize_for_matching("  Multiple   Spaces  "),
            "multiple spaces"
        );
        assert_eq!(
            MetadataExtractor::normalize_for_matching("Test (Remix) [2024]"),
            "test remix 2024"
        );
    }

    #[test]
    fn test_durations_match() {
        assert!(MetadataExtractor::durations_match(180000, 180000));
        assert!(MetadataExtractor::durations_match(180000, 181500));
        assert!(MetadataExtractor::durations_match(180000, 177500));
        assert!(!MetadataExtractor::durations_match(180000, 185000));
    }
}
