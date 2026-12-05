//! Authentication types for Aloud.
//!
//! Implements types for NetEase Cloud Music Open Platform authentication.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Outcome of the OS keychain probe for official AppID/PrivateKey slots.
///
/// Distinct from login state: this only describes whether the keychain is
/// readable and whether the documented credential slots are present.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeychainProbeState {
    /// Keychain readable and AppID/PrivateKey slots are present.
    Ready,
    /// Keychain readable but AppID/PrivateKey slots are missing.
    Empty,
    /// Keychain denied, timed out, or otherwise unreadable.
    Unavailable,
}

impl Default for KeychainProbeState {
    fn default() -> Self {
        Self::Empty
    }
}

/// Authentication status response.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatus {
    /// Whether user is currently logged in.
    pub logged_in: bool,
    /// User info if logged in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<UserInfo>,
    /// When the session expires (if logged in).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
    /// Whether AppID/PrivateKey are configured (`keychain_state == ready`).
    pub credentials_configured: bool,
    /// Keychain probe outcome: `ready` | `empty` | `unavailable`.
    #[serde(default)]
    pub keychain_state: KeychainProbeState,
}

/// Localhost-only request to store AppID/PrivateKey in the OS keychain.
///
/// Values must never be logged or returned in responses.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigureCredentialsRequest {
    /// NetEase Open Platform App ID (written to keychain only).
    pub app_id: String,
    /// NetEase Open Platform Private Key (written to keychain only).
    pub private_key: String,
}

/// Response after configuring credentials or re-probing the keychain.
///
/// Never includes secret values.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialsConfigResponse {
    /// Whether AppID/PrivateKey are configured after the operation.
    pub credentials_configured: bool,
    /// Keychain probe outcome: `ready` | `empty` | `unavailable`.
    pub keychain_state: KeychainProbeState,
}

/// User information from NetEase account.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInfo {
    /// NetEase user ID.
    pub user_id: i64,
    /// Display nickname.
    pub nickname: String,
    /// Avatar URL (if available).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    /// VIP type (0=none, 11=regular, 111=black).
    pub vip_type: i32,
}

/// Login flow state.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum LoginState {
    /// Login not started.
    Idle,
    /// QR code generated, waiting for scan.
    #[serde(rename_all = "camelCase")]
    QrPending {
        /// QR code data URL (base64 SVG/PNG).
        qr_data_url: String,
        /// QR code unique key for polling.
        qr_key: String,
        /// When this QR code expires.
        expires_at: DateTime<Utc>,
        /// Official clickable login link from ncm-cli (backward-compatible optional field).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        login_url: Option<String>,
    },
    /// QR scanned, waiting for confirmation.
    #[serde(rename_all = "camelCase")]
    QrScanned {
        /// User avatar from scan (may be shown to confirm identity).
        avatar_url: Option<String>,
    },
    /// Login successful.
    Success {
        /// User info.
        user: UserInfo,
    },
    /// Login failed.
    Failed {
        /// Error code.
        code: String,
        /// Error message.
        message: String,
    },
    /// Login cancelled by user.
    Cancelled,
}

/// Request to start login flow.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginStartRequest {
    /// Login method (currently only "qr" supported).
    #[serde(default = "default_login_method")]
    pub method: LoginMethod,
}

fn default_login_method() -> LoginMethod {
    LoginMethod::Qr
}

/// Supported login methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoginMethod {
    /// QR code scan via NetEase Music app.
    Qr,
}

/// Response from login start.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginStartResponse {
    /// Current login state.
    pub state: LoginState,
}

/// Response from login wait (polling).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginWaitResponse {
    /// Current login state.
    pub state: LoginState,
}

/// Internal token storage (never exposed to UI).
/// This struct is stored securely and contains sensitive data.
#[derive(Debug, Clone)]
pub struct AuthTokens {
    /// Access token for API calls.
    pub access_token: String,
    /// Refresh token for session renewal.
    pub refresh_token: String,
    /// When access token expires.
    pub access_expires_at: DateTime<Utc>,
    /// When refresh token expires.
    pub refresh_expires_at: DateTime<Utc>,
    /// Associated user ID.
    pub user_id: i64,
}

/// Credentials configuration (stored securely in keychain).
#[derive(Debug, Clone)]
pub struct AppCredentials {
    /// NetEase Open Platform App ID.
    pub app_id: String,
    /// NetEase Open Platform Private Key.
    pub private_key: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auth_status_serialization() {
        let status = AuthStatus {
            logged_in: false,
            user: None,
            expires_at: None,
            credentials_configured: false,
            keychain_state: KeychainProbeState::Empty,
        };
        let json = serde_json::to_string(&status).unwrap();
        assert!(json.contains("loggedIn"));
        assert!(json.contains("credentialsConfigured"));
        assert!(json.contains("keychainState"));
        assert!(json.contains("empty"));
    }

    #[test]
    fn test_keychain_probe_state_serialization() {
        let ready = serde_json::to_string(&KeychainProbeState::Ready).unwrap();
        let empty = serde_json::to_string(&KeychainProbeState::Empty).unwrap();
        let unavailable = serde_json::to_string(&KeychainProbeState::Unavailable).unwrap();
        assert_eq!(ready, r#""ready""#);
        assert_eq!(empty, r#""empty""#);
        assert_eq!(unavailable, r#""unavailable""#);
    }

    #[test]
    fn test_login_state_qr_pending() {
        let state = LoginState::QrPending {
            qr_data_url: "data:image/png;base64,test".to_string(),
            qr_key: "abc123".to_string(),
            expires_at: Utc::now(),
            login_url: Some("https://music.163.com/#/login".into()),
        };
        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains(r#""state":"qrPending""#));
        assert!(json.contains("qrDataUrl"));
        assert!(json.contains("loginUrl"));
    }
}
