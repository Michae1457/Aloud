//! Secure credential storage using OS keychain.
//!
//! HARD CONSTRAINT: AppID/PrivateKey and user tokens stay in the OS keychain
//! or equivalent secure store, never in logs, never in the frontend, never
//! in the repo, never in SQLite as plaintext.
//!
//! Startup must fail-fast if keychain access is denied or would block
//! (e.g. SecKeychainFindGenericPassword hanging on a permission prompt).
//!
//! Documented keychain slots (names only — never commit values):
//! - service: `com.aloud.app`
//! - account: `netease_app_id`
//! - account: `netease_private_key`

use aloud_types::{AppCredentials, AuthError, AuthTokens, KeychainProbeState};
use chrono::{DateTime, Utc};
use keyring::Entry;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use tracing::{debug, info, warn};

const SERVICE_NAME: &str = "com.aloud.app";
const APP_ID_KEY: &str = "netease_app_id";
const PRIVATE_KEY_KEY: &str = "netease_private_key";
const ACCESS_TOKEN_KEY: &str = "netease_access_token";
const REFRESH_TOKEN_KEY: &str = "netease_refresh_token";
const TOKEN_METADATA_KEY: &str = "netease_token_metadata";

/// Default probe budget. Long enough for a healthy keychain read, short enough
/// to avoid the multi-minute SecKeychainFindGenericPassword hang.
const KEYCHAIN_PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// Secure credential store using OS keychain.
pub struct CredentialStore {
    service_name: String,
    /// When false, keychain access was denied/timed out — official features degrade.
    keychain_available: AtomicBool,
    /// Cached result of a successful credentials probe (avoids re-hitting keychain).
    credentials_present: AtomicBool,
    probed: AtomicBool,
}

impl Default for CredentialStore {
    fn default() -> Self {
        Self::new()
    }
}

impl CredentialStore {
    /// Create a new credential store.
    pub fn new() -> Self {
        Self {
            service_name: SERVICE_NAME.to_string(),
            keychain_available: AtomicBool::new(true),
            credentials_present: AtomicBool::new(false),
            probed: AtomicBool::new(false),
        }
    }

    /// Create a credential store with custom service name (for testing).
    pub fn with_service_name(service_name: &str) -> Self {
        Self {
            service_name: service_name.to_string(),
            keychain_available: AtomicBool::new(true),
            credentials_present: AtomicBool::new(false),
            probed: AtomicBool::new(false),
        }
    }

    /// Documented keychain service name (public name only).
    pub fn service_name() -> &'static str {
        SERVICE_NAME
    }

    /// Whether the OS keychain is reachable (false after deny/timeout).
    pub fn keychain_available(&self) -> bool {
        self.keychain_available.load(Ordering::SeqCst)
    }

    /// Current probe outcome without secret values.
    pub fn probe_state(&self) -> KeychainProbeState {
        if !self.probed.load(Ordering::SeqCst) {
            return KeychainProbeState::Empty;
        }
        if !self.keychain_available() {
            return KeychainProbeState::Unavailable;
        }
        if self.credentials_present.load(Ordering::SeqCst) {
            KeychainProbeState::Ready
        } else {
            KeychainProbeState::Empty
        }
    }

    /// Probe keychain once at startup with a hard timeout.
    ///
    /// On timeout or denial, marks the store degraded and returns without hanging
    /// the HTTP/WS bring-up. Non-official features remain available.
    pub fn probe_at_startup(&self) -> KeychainProbeResult {
        if self.probed.swap(true, Ordering::SeqCst) {
            return KeychainProbeResult::from_state(self.probe_state());
        }
        self.run_probe()
    }

    /// Force a fresh keychain probe (after the user grants Keychain Allow).
    pub fn reprobe(&self) -> KeychainProbeResult {
        self.probed.store(false, Ordering::SeqCst);
        self.keychain_available.store(true, Ordering::SeqCst);
        self.credentials_present.store(false, Ordering::SeqCst);
        self.probe_at_startup()
    }

    fn run_probe(&self) -> KeychainProbeResult {
        let service = self.service_name.clone();
        let (tx, rx) = mpsc::channel();

        std::thread::Builder::new()
            .name("aloud-keychain-probe".into())
            .spawn(move || {
                let result = probe_keychain_blocking(&service);
                let _ = tx.send(result);
            })
            .ok();

        match rx.recv_timeout(KEYCHAIN_PROBE_TIMEOUT) {
            Ok(ProbeOutcome::HasCredentials) => {
                self.keychain_available.store(true, Ordering::SeqCst);
                self.credentials_present.store(true, Ordering::SeqCst);
                info!("Keychain probe OK — app credentials present");
                KeychainProbeResult::Ready
            }
            Ok(ProbeOutcome::Missing) => {
                self.keychain_available.store(true, Ordering::SeqCst);
                self.credentials_present.store(false, Ordering::SeqCst);
                info!("Keychain probe OK — no app credentials configured");
                KeychainProbeResult::Empty
            }
            Ok(ProbeOutcome::Denied) => {
                self.keychain_available.store(false, Ordering::SeqCst);
                self.credentials_present.store(false, Ordering::SeqCst);
                warn!(
                    "Keychain access denied — official features unavailable; HTTP/WS continue"
                );
                KeychainProbeResult::Unavailable
            }
            Err(_) => {
                self.keychain_available.store(false, Ordering::SeqCst);
                self.credentials_present.store(false, Ordering::SeqCst);
                warn!(
                    "Keychain probe timed out after {:?} — failing fast; official features unavailable",
                    KEYCHAIN_PROBE_TIMEOUT
                );
                KeychainProbeResult::Unavailable
            }
        }
    }

    // === App Credentials (AppID / PrivateKey) ===

    /// Check if app credentials are configured.
    pub fn has_app_credentials(&self) -> bool {
        matches!(self.probe_state(), KeychainProbeState::Ready)
            || (!self.probed.load(Ordering::SeqCst) && self.get_app_credentials().is_ok())
    }

    /// Get app credentials from keychain.
    pub fn get_app_credentials(&self) -> Result<AppCredentials, AuthError> {
        if self.probed.load(Ordering::SeqCst) && !self.keychain_available() {
            return Err(AuthError::KeychainUnavailable);
        }

        let app_id = self
            .get_secret_timed(APP_ID_KEY)
            .map_err(|e| map_keyring_read_error(e))?;
        let private_key = self
            .get_secret_timed(PRIVATE_KEY_KEY)
            .map_err(|e| map_keyring_read_error(e))?;

        if app_id.is_empty() || private_key.is_empty() {
            return Err(AuthError::CredentialsMissing);
        }

        self.credentials_present.store(true, Ordering::SeqCst);
        self.keychain_available.store(true, Ordering::SeqCst);
        Ok(AppCredentials {
            app_id,
            private_key,
        })
    }

    /// Store app credentials in keychain.
    ///
    /// Attempts the write even after a prior Unavailable probe so the user can
    /// provision after granting Keychain Allow without restarting the process.
    pub fn set_app_credentials(&self, credentials: &AppCredentials) -> Result<(), AuthError> {
        if credentials.app_id.trim().is_empty() || credentials.private_key.trim().is_empty() {
            return Err(AuthError::CredentialsInvalid);
        }

        self.set_secret(APP_ID_KEY, credentials.app_id.trim())
            .map_err(|e| map_keyring_write_error(e))?;
        self.set_secret(PRIVATE_KEY_KEY, credentials.private_key.trim())
            .map_err(|e| map_keyring_write_error(e))?;

        self.probed.store(true, Ordering::SeqCst);
        self.keychain_available.store(true, Ordering::SeqCst);
        self.credentials_present.store(true, Ordering::SeqCst);
        info!("App credentials stored in keychain");
        Ok(())
    }

    /// Clear app credentials from keychain.
    pub fn clear_app_credentials(&self) -> Result<(), AuthError> {
        let _ = self.delete_secret(APP_ID_KEY);
        let _ = self.delete_secret(PRIVATE_KEY_KEY);
        self.credentials_present.store(false, Ordering::SeqCst);
        info!("App credentials cleared from keychain");
        Ok(())
    }

    // === User Tokens ===

    /// Check if user tokens exist.
    pub fn has_user_tokens(&self) -> bool {
        self.get_user_tokens().is_ok()
    }

    /// Get user tokens from keychain.
    pub fn get_user_tokens(&self) -> Result<AuthTokens, AuthError> {
        if !self.keychain_available() {
            return Err(AuthError::NotLoggedIn);
        }

        let access_token = self
            .get_secret_timed(ACCESS_TOKEN_KEY)
            .map_err(|_| AuthError::NotLoggedIn)?;
        let refresh_token = self
            .get_secret_timed(REFRESH_TOKEN_KEY)
            .map_err(|_| AuthError::NotLoggedIn)?;

        if access_token.is_empty() || refresh_token.is_empty() {
            return Err(AuthError::NotLoggedIn);
        }

        let metadata = self
            .get_secret_timed(TOKEN_METADATA_KEY)
            .ok()
            .and_then(|s| serde_json::from_str::<TokenMetadata>(&s).ok())
            .ok_or(AuthError::NotLoggedIn)?;

        if metadata.access_expires_at < Utc::now() && metadata.refresh_expires_at < Utc::now() {
            return Err(AuthError::SessionExpired);
        }

        Ok(AuthTokens {
            access_token,
            refresh_token,
            access_expires_at: metadata.access_expires_at,
            refresh_expires_at: metadata.refresh_expires_at,
            user_id: metadata.user_id,
        })
    }

    /// Store user tokens in keychain.
    pub fn set_user_tokens(&self, tokens: &AuthTokens) -> Result<(), AuthError> {
        if !self.keychain_available() {
            return Err(AuthError::CredentialsInvalid);
        }
        self.set_secret(ACCESS_TOKEN_KEY, &tokens.access_token)
            .map_err(|_| AuthError::CredentialsInvalid)?;
        self.set_secret(REFRESH_TOKEN_KEY, &tokens.refresh_token)
            .map_err(|_| AuthError::CredentialsInvalid)?;

        let metadata = TokenMetadata {
            user_id: tokens.user_id,
            access_expires_at: tokens.access_expires_at,
            refresh_expires_at: tokens.refresh_expires_at,
        };
        let metadata_json = serde_json::to_string(&metadata).unwrap_or_default();
        self.set_secret(TOKEN_METADATA_KEY, &metadata_json)
            .map_err(|_| AuthError::CredentialsInvalid)?;

        debug!("User tokens stored in keychain");
        Ok(())
    }

    /// Clear user tokens from keychain.
    pub fn clear_user_tokens(&self) -> Result<(), AuthError> {
        let _ = self.delete_secret(ACCESS_TOKEN_KEY);
        let _ = self.delete_secret(REFRESH_TOKEN_KEY);
        let _ = self.delete_secret(TOKEN_METADATA_KEY);
        info!("User tokens cleared from keychain");
        Ok(())
    }

    /// Update access token (after refresh).
    pub fn update_access_token(
        &self,
        new_token: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<(), AuthError> {
        let mut tokens = self.get_user_tokens()?;
        tokens.access_token = new_token.to_string();
        tokens.access_expires_at = expires_at;
        self.set_user_tokens(&tokens)
    }

    // === Internal Helpers ===

    fn get_secret_timed(&self, key: &str) -> Result<String, keyring::Error> {
        let service = self.service_name.clone();
        let key = key.to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("aloud-keychain-read".into())
            .spawn(move || {
                let result = (|| {
                    let entry = Entry::new(&service, &key)?;
                    entry.get_password()
                })();
                let _ = tx.send(result);
            })
            .ok();

        match rx.recv_timeout(KEYCHAIN_PROBE_TIMEOUT) {
            Ok(result) => result,
            Err(_) => {
                self.keychain_available.store(false, Ordering::SeqCst);
                warn!("Keychain read timed out for account slot — degrading official features");
                Err(keyring::Error::NoEntry)
            }
        }
    }

    fn set_secret(&self, key: &str, value: &str) -> Result<(), keyring::Error> {
        let entry = Entry::new(&self.service_name, key)?;
        entry.set_password(value)
    }

    fn delete_secret(&self, key: &str) -> Result<(), keyring::Error> {
        let entry = Entry::new(&self.service_name, key)?;
        entry.delete_password()
    }
}

/// Outcome of the startup keychain probe (no secret values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeychainProbeResult {
    /// Credentials present and readable.
    Ready,
    /// Keychain reachable but empty.
    Empty,
    /// Denied or timed out — degrade official features.
    Unavailable,
}

impl KeychainProbeResult {
    pub fn as_state(self) -> KeychainProbeState {
        match self {
            Self::Ready => KeychainProbeState::Ready,
            Self::Empty => KeychainProbeState::Empty,
            Self::Unavailable => KeychainProbeState::Unavailable,
        }
    }

    fn from_state(state: KeychainProbeState) -> Self {
        match state {
            KeychainProbeState::Ready => Self::Ready,
            KeychainProbeState::Empty => Self::Empty,
            KeychainProbeState::Unavailable => Self::Unavailable,
        }
    }
}

#[derive(Debug)]
enum ProbeOutcome {
    HasCredentials,
    Missing,
    Denied,
}

fn probe_keychain_blocking(service: &str) -> ProbeOutcome {
    let app_id = match Entry::new(service, APP_ID_KEY).and_then(|e| e.get_password()) {
        Ok(v) if !v.is_empty() => v,
        Ok(_) => return ProbeOutcome::Missing,
        Err(keyring::Error::NoEntry) => return ProbeOutcome::Missing,
        Err(_) => {
            // Any other error (platform deny, locked, etc.) → degrade.
            return ProbeOutcome::Denied;
        }
    };

    match Entry::new(service, PRIVATE_KEY_KEY).and_then(|e| e.get_password()) {
        Ok(v) if !v.is_empty() && !app_id.is_empty() => ProbeOutcome::HasCredentials,
        Ok(_) | Err(keyring::Error::NoEntry) => ProbeOutcome::Missing,
        Err(_) => ProbeOutcome::Denied,
    }
}

fn map_keyring_read_error(err: keyring::Error) -> AuthError {
    match err {
        keyring::Error::NoEntry => AuthError::CredentialsMissing,
        _ => AuthError::KeychainUnavailable,
    }
}

fn map_keyring_write_error(err: keyring::Error) -> AuthError {
    match err {
        keyring::Error::NoEntry => AuthError::CredentialsInvalid,
        _ => AuthError::KeychainUnavailable,
    }
}

/// Token metadata stored alongside tokens.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct TokenMetadata {
    user_id: i64,
    access_expires_at: DateTime<Utc>,
    refresh_expires_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_token_metadata_serialization() {
        let metadata = TokenMetadata {
            user_id: 12345,
            access_expires_at: Utc::now(),
            refresh_expires_at: Utc::now() + chrono::Duration::days(30),
        };
        let json = serde_json::to_string(&metadata).unwrap();
        let parsed: TokenMetadata = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.user_id, 12345);
    }

    #[test]
    fn test_probe_marks_unavailable_on_custom_service() {
        // Custom service with no entries should report Empty (reachable), not hang.
        let store = CredentialStore::with_service_name("com.aloud.test.probe");
        let result = store.probe_at_startup();
        assert!(matches!(
            result,
            KeychainProbeResult::Empty | KeychainProbeResult::Unavailable
        ));
    }

    #[test]
    fn reprobe_resets_and_runs_again() {
        let store = CredentialStore::with_service_name("com.aloud.test.reprobe");
        let first = store.probe_at_startup();
        let second = store.reprobe();
        assert_eq!(first.as_state(), store.probe_state());
        assert!(matches!(
            second,
            KeychainProbeResult::Empty | KeychainProbeResult::Unavailable
        ));
    }

    #[test]
    fn service_name_is_documented_constant() {
        assert_eq!(CredentialStore::service_name(), "com.aloud.app");
    }
}
