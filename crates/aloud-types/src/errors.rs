//! Error types and codes for Aloud API (§6.3).
//!
//! Error codes follow the format: DOMAIN_CATEGORY_SPECIFIC
//! All errors are user-facing and must have actionable messages.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Standard API error response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiError {
    /// Machine-readable error code (e.g., "AUTH_NOT_LOGGED_IN").
    pub code: ErrorCode,
    /// Human-readable error message suitable for display.
    pub message: String,
    /// Optional additional details (never contains secrets).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
    /// Whether this error is recoverable by retry.
    pub recoverable: bool,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ApiError {}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
            recoverable: code.is_recoverable(),
        }
    }

    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }
}

/// Error codes as specified in §6.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    // === Authentication Errors (AUTH_*) ===
    /// No valid session exists.
    AuthNotLoggedIn,
    /// Session expired, needs re-authentication.
    AuthSessionExpired,
    /// Token refresh failed.
    AuthRefreshFailed,
    /// QR code expired during login flow.
    AuthQrExpired,
    /// Login was cancelled by user.
    AuthLoginCancelled,
    /// AppID/PrivateKey not configured.
    AuthCredentialsMissing,
    /// Invalid AppID/PrivateKey.
    AuthCredentialsInvalid,
    /// OS keychain denied, timed out, or otherwise unreadable.
    AuthKeychainUnavailable,

    // === Quota Errors (QUOTA_*) ===
    /// API quota exceeded, official requests stopped.
    QuotaExceeded,
    /// Rate limited, should retry after delay.
    QuotaRateLimited,

    // === Playback Errors (PLAYBACK_*) ===
    /// Official play/queue failed (CLI/player denied). Not for catalog list signals.
    PlaybackTrackUnavailable,
    /// No active playback session.
    PlaybackNoSession,
    /// Seek is not supported by official service.
    PlaybackSeekUnsupported,
    /// mpv process failed to start or crashed.
    PlaybackMpvFailed,
    /// Official playback service unavailable.
    PlaybackServiceUnavailable,
    /// Hand-off in progress, command rejected.
    PlaybackHandoffInProgress,
    /// Cannot hand-off: target layer not ready.
    PlaybackHandoffTargetNotReady,
    /// Cannot hand-off: no matching local file.
    PlaybackHandoffNoLocalFile,

    // === Library Errors (LIBRARY_*) ===
    /// Import path does not exist or is not accessible.
    LibraryPathNotFound,
    /// Import path is not a valid audio file or directory.
    LibraryInvalidPath,
    /// File format not supported.
    LibraryUnsupportedFormat,
    /// Import job already in progress.
    LibraryImportInProgress,
    /// Asset not found in library.
    LibraryAssetNotFound,
    /// Match not found or already resolved.
    LibraryMatchNotFound,

    // === Catalog Errors (CATALOG_*) ===
    /// Track not found in official catalog.
    CatalogTrackNotFound,
    /// Search returned no results.
    CatalogNoResults,
    /// Catalog service unavailable.
    CatalogServiceUnavailable,

    // === Layer Errors (LAYER_*) ===
    /// Attempted to use two layers simultaneously.
    LayerConflict,
    /// File engine not available.
    LayerFileEngineUnavailable,
    /// Official engine not available.
    LayerOfficialEngineUnavailable,

    // === Internal Errors (INTERNAL_*) ===
    /// Database operation failed.
    InternalDatabaseError,
    /// Unexpected internal error.
    InternalError,
    /// Feature not yet implemented.
    InternalNotImplemented,
}

impl ErrorCode {
    /// Returns true if this error type is recoverable by retry.
    pub fn is_recoverable(&self) -> bool {
        matches!(
            self,
            ErrorCode::QuotaRateLimited
                | ErrorCode::AuthRefreshFailed
                | ErrorCode::AuthQrExpired
                | ErrorCode::PlaybackServiceUnavailable
                | ErrorCode::CatalogServiceUnavailable
        )
    }

    /// Returns the HTTP status code for this error.
    pub fn http_status(&self) -> u16 {
        match self {
            // 401 Unauthorized
            ErrorCode::AuthNotLoggedIn
            | ErrorCode::AuthSessionExpired
            | ErrorCode::AuthRefreshFailed
            | ErrorCode::AuthCredentialsMissing
            | ErrorCode::AuthCredentialsInvalid
            | ErrorCode::AuthKeychainUnavailable => 401,

            // 403 Forbidden
            ErrorCode::PlaybackTrackUnavailable | ErrorCode::QuotaExceeded => 403,

            // 404 Not Found
            ErrorCode::LibraryAssetNotFound
            | ErrorCode::LibraryMatchNotFound
            | ErrorCode::LibraryPathNotFound
            | ErrorCode::CatalogTrackNotFound
            | ErrorCode::PlaybackNoSession => 404,

            // 409 Conflict
            ErrorCode::LayerConflict
            | ErrorCode::PlaybackHandoffInProgress
            | ErrorCode::LibraryImportInProgress => 409,

            // 429 Too Many Requests
            ErrorCode::QuotaRateLimited => 429,

            // 501 Not Implemented
            ErrorCode::PlaybackSeekUnsupported | ErrorCode::InternalNotImplemented => 501,

            // 503 Service Unavailable
            ErrorCode::PlaybackMpvFailed
            | ErrorCode::PlaybackServiceUnavailable
            | ErrorCode::CatalogServiceUnavailable
            | ErrorCode::LayerFileEngineUnavailable
            | ErrorCode::LayerOfficialEngineUnavailable
            | ErrorCode::PlaybackHandoffTargetNotReady
            | ErrorCode::PlaybackHandoffNoLocalFile => 503,

            // 400 Bad Request
            ErrorCode::LibraryInvalidPath
            | ErrorCode::LibraryUnsupportedFormat
            | ErrorCode::AuthQrExpired
            | ErrorCode::AuthLoginCancelled
            | ErrorCode::CatalogNoResults => 400,

            // 500 Internal Server Error
            ErrorCode::InternalDatabaseError | ErrorCode::InternalError => 500,
        }
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}

/// Domain-specific error types.
#[derive(Debug, Error)]
pub enum AloudError {
    #[error("Authentication error: {0}")]
    Auth(#[from] AuthError),

    #[error("Playback error: {0}")]
    Playback(#[from] PlaybackError),

    #[error("Library error: {0}")]
    Library(#[from] LibraryError),

    #[error("Catalog error: {0}")]
    Catalog(#[from] CatalogError),

    #[error("Internal error: {0}")]
    Internal(String),
}

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("Not logged in")]
    NotLoggedIn,

    #[error("Session expired")]
    SessionExpired,

    #[error("Token refresh failed: {0}")]
    RefreshFailed(String),

    #[error("QR code expired")]
    QrExpired,

    #[error("Login cancelled")]
    LoginCancelled,

    #[error("Credentials not configured")]
    CredentialsMissing,

    #[error("Invalid credentials")]
    CredentialsInvalid,

    #[error("Keychain unavailable")]
    KeychainUnavailable,
}

#[derive(Debug, Error)]
pub enum PlaybackError {
    #[error("Track unavailable: {0}")]
    TrackUnavailable(String),

    #[error("No active session")]
    NoSession,

    #[error("Seek not supported by official service")]
    SeekUnsupported,

    #[error("mpv failed: {0}")]
    MpvFailed(String),

    #[error("Official service unavailable: {0}")]
    ServiceUnavailable(String),

    #[error("Hand-off in progress")]
    HandoffInProgress,

    #[error("Hand-off target not ready: {0}")]
    HandoffTargetNotReady(String),

    #[error("No local file for hand-off")]
    HandoffNoLocalFile,
}

#[derive(Debug, Error)]
pub enum LibraryError {
    #[error("Path not found: {0}")]
    PathNotFound(String),

    #[error("Invalid path: {0}")]
    InvalidPath(String),

    #[error("Unsupported format: {0}")]
    UnsupportedFormat(String),

    #[error("Import already in progress")]
    ImportInProgress,

    #[error("Asset not found: {0}")]
    AssetNotFound(String),

    #[error("Match not found: {0}")]
    MatchNotFound(String),
}

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("Track not found: {0}")]
    TrackNotFound(String),

    #[error("No results for query: {0}")]
    NoResults(String),

    #[error("Service unavailable: {0}")]
    ServiceUnavailable(String),
}

impl From<AloudError> for ApiError {
    fn from(err: AloudError) -> Self {
        match err {
            AloudError::Auth(e) => e.into(),
            AloudError::Playback(e) => e.into(),
            AloudError::Library(e) => e.into(),
            AloudError::Catalog(e) => e.into(),
            AloudError::Internal(msg) => {
                ApiError::new(ErrorCode::InternalError, msg)
            }
        }
    }
}

impl From<AuthError> for ApiError {
    fn from(err: AuthError) -> Self {
        let (code, msg) = match &err {
            AuthError::NotLoggedIn => (ErrorCode::AuthNotLoggedIn, err.to_string()),
            AuthError::SessionExpired => (ErrorCode::AuthSessionExpired, err.to_string()),
            AuthError::RefreshFailed(_) => (ErrorCode::AuthRefreshFailed, err.to_string()),
            AuthError::QrExpired => (ErrorCode::AuthQrExpired, err.to_string()),
            AuthError::LoginCancelled => (ErrorCode::AuthLoginCancelled, err.to_string()),
            AuthError::CredentialsMissing => (ErrorCode::AuthCredentialsMissing, err.to_string()),
            AuthError::CredentialsInvalid => (ErrorCode::AuthCredentialsInvalid, err.to_string()),
            AuthError::KeychainUnavailable => {
                (ErrorCode::AuthKeychainUnavailable, err.to_string())
            }
        };
        ApiError::new(code, msg)
    }
}

impl From<PlaybackError> for ApiError {
    fn from(err: PlaybackError) -> Self {
        let (code, msg) = match &err {
            PlaybackError::TrackUnavailable(_) => {
                (ErrorCode::PlaybackTrackUnavailable, err.to_string())
            }
            PlaybackError::NoSession => (ErrorCode::PlaybackNoSession, err.to_string()),
            PlaybackError::SeekUnsupported => (ErrorCode::PlaybackSeekUnsupported, err.to_string()),
            PlaybackError::MpvFailed(_) => (ErrorCode::PlaybackMpvFailed, err.to_string()),
            PlaybackError::ServiceUnavailable(_) => {
                (ErrorCode::PlaybackServiceUnavailable, err.to_string())
            }
            PlaybackError::HandoffInProgress => {
                (ErrorCode::PlaybackHandoffInProgress, err.to_string())
            }
            PlaybackError::HandoffTargetNotReady(_) => {
                (ErrorCode::PlaybackHandoffTargetNotReady, err.to_string())
            }
            PlaybackError::HandoffNoLocalFile => {
                (ErrorCode::PlaybackHandoffNoLocalFile, err.to_string())
            }
        };
        ApiError::new(code, msg)
    }
}

impl From<LibraryError> for ApiError {
    fn from(err: LibraryError) -> Self {
        let (code, msg) = match &err {
            LibraryError::PathNotFound(_) => (ErrorCode::LibraryPathNotFound, err.to_string()),
            LibraryError::InvalidPath(_) => (ErrorCode::LibraryInvalidPath, err.to_string()),
            LibraryError::UnsupportedFormat(_) => {
                (ErrorCode::LibraryUnsupportedFormat, err.to_string())
            }
            LibraryError::ImportInProgress => (ErrorCode::LibraryImportInProgress, err.to_string()),
            LibraryError::AssetNotFound(_) => (ErrorCode::LibraryAssetNotFound, err.to_string()),
            LibraryError::MatchNotFound(_) => (ErrorCode::LibraryMatchNotFound, err.to_string()),
        };
        ApiError::new(code, msg)
    }
}

impl From<CatalogError> for ApiError {
    fn from(err: CatalogError) -> Self {
        let (code, msg) = match &err {
            CatalogError::TrackNotFound(_) => (ErrorCode::CatalogTrackNotFound, err.to_string()),
            CatalogError::NoResults(_) => (ErrorCode::CatalogNoResults, err.to_string()),
            CatalogError::ServiceUnavailable(_) => {
                (ErrorCode::CatalogServiceUnavailable, err.to_string())
            }
        };
        ApiError::new(code, msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_code_serialization() {
        let code = ErrorCode::AuthNotLoggedIn;
        let json = serde_json::to_string(&code).unwrap();
        assert_eq!(json, r#""AUTH_NOT_LOGGED_IN""#);
    }

    #[test]
    fn test_api_error_serialization() {
        let err = ApiError::new(ErrorCode::AuthNotLoggedIn, "Please log in to continue");
        let json = serde_json::to_string(&err).unwrap();
        assert!(json.contains("AUTH_NOT_LOGGED_IN"));
        assert!(json.contains("Please log in to continue"));
    }

    #[test]
    fn test_recoverable_errors() {
        assert!(ErrorCode::QuotaRateLimited.is_recoverable());
        assert!(!ErrorCode::AuthNotLoggedIn.is_recoverable());
        assert!(!ErrorCode::QuotaExceeded.is_recoverable());
    }

    #[test]
    fn test_http_status_codes() {
        assert_eq!(ErrorCode::AuthNotLoggedIn.http_status(), 401);
        assert_eq!(ErrorCode::QuotaExceeded.http_status(), 403);
        assert_eq!(ErrorCode::LibraryAssetNotFound.http_status(), 404);
        assert_eq!(ErrorCode::LayerConflict.http_status(), 409);
        assert_eq!(ErrorCode::QuotaRateLimited.http_status(), 429);
        assert_eq!(ErrorCode::InternalError.http_status(), 500);
    }
}
