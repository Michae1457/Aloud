//! Aloud Library - Local audio asset management.
//!
//! This crate handles:
//! - SQLite database for asset indexing
//! - Audio file import (files and folders)
//! - Metadata extraction
//! - Match candidate management
//! - Content deduplication

pub mod db;
pub mod import;
pub mod matcher;
pub mod metadata;

pub use db::Database;
pub use import::ImportService;
pub use matcher::MatcherService;
pub use metadata::MetadataExtractor;

use aloud_types::LibraryError;
use std::path::Path;

/// Check if a path is a supported audio format.
pub fn is_supported_format(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            aloud_types::SUPPORTED_FORMATS
                .iter()
                .any(|&f| f.eq_ignore_ascii_case(ext))
        })
        .unwrap_or(false)
}

/// Validate that a path exists and is accessible.
pub fn validate_path(path: &Path) -> Result<(), LibraryError> {
    if !path.exists() {
        return Err(LibraryError::PathNotFound(
            path.display().to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_supported_formats() {
        assert!(is_supported_format(Path::new("test.mp3")));
        assert!(is_supported_format(Path::new("test.MP3")));
        assert!(is_supported_format(Path::new("test.flac")));
        assert!(is_supported_format(Path::new("test.wav")));
        assert!(is_supported_format(Path::new("test.m4a")));
        assert!(!is_supported_format(Path::new("test.txt")));
        assert!(!is_supported_format(Path::new("test.pdf")));
        assert!(!is_supported_format(Path::new("noextension")));
    }
}
