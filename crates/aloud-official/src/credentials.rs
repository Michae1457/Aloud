//! Secure credential storage using OS keychain.
//!
//! HARD CONSTRAINT: AppID/PrivateKey and user tokens stay in the OS keychain
//! or equivalent secure store, never in logs, never in the frontend, never
//! in the repo, never in SQLite as plaintext.

use aloud_types::{AppCredentials, AuthError, AuthTokens};
use chrono::{DateTime, Utc};
use keyring::Entry;
use tracing::{debug, error, info, warn};

const SERVICE_NAME: &str = "com.aloud.app";
const APP_ID_KEY: &str = "netease_app_id";
const PRIVATE_KEY_KEY: &str = "netease_private_key";
const ACCESS_TOKEN_KEY: &str = "netease_access_token";
const REFRESH_TOKEN_KEY: &str = "netease_refresh_token";
const TOKEN_METADATA_KEY: &str = "netease_token_metadata";

/// Secure credential store using OS keychain.
pub struct CredentialStore {
    service_name: String,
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
        }
    }

    /// Create a credential store with custom service name (for testing).
    pub fn with_service_name(service_name: &str) -> Self {
        Self {
            service_name: service_name.to_string(),
        }
    }

    // === App Credentials (AppID / PrivateKey) ===

    /// Check if app credentials are configured.
    pub fn has_app_credentials(&self) -> bool {
        self.get_app_credentials().is_ok()
    }

    /// Get app credentials from keychain.
    pub fn get_app_credentials(&self) -> Result<AppCredentials, AuthError> {
        let app_id = self
            .get_secret(APP_ID_KEY)
            .map_err(|_| AuthError::CredentialsMissing)?;
        let private_key = self
            .get_secret(PRIVATE_KEY_KEY)
            .map_err(|_| AuthError::CredentialsMissing)?;

        if app_id.is_empty() || private_key.is_empty() {
            return Err(AuthError::CredentialsMissing);
        }

        Ok(AppCredentials {
            app_id,
            private_key,
        })
    }

    /// Store app credentials in keychain.
    pub fn set_app_credentials(&self, credentials: &AppCredentials) -> Result<(), AuthError> {
        self.set_secret(APP_ID_KEY, &credentials.app_id)
            .map_err(|e| AuthError::CredentialsInvalid)?;
        self.set_secret(PRIVATE_KEY_KEY, &credentials.private_key)
            .map_err(|e| AuthError::CredentialsInvalid)?;

        info!("App credentials stored in keychain");
        Ok(())
    }

    /// Clear app credentials from keychain.
    pub fn clear_app_credentials(&self) -> Result<(), AuthError> {
        let _ = self.delete_secret(APP_ID_KEY);
        let _ = self.delete_secret(PRIVATE_KEY_KEY);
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
        let access_token = self
            .get_secret(ACCESS_TOKEN_KEY)
            .map_err(|_| AuthError::NotLoggedIn)?;
        let refresh_token = self
            .get_secret(REFRESH_TOKEN_KEY)
            .map_err(|_| AuthError::NotLoggedIn)?;

        if access_token.is_empty() || refresh_token.is_empty() {
            return Err(AuthError::NotLoggedIn);
        }

        let metadata = self
            .get_secret(TOKEN_METADATA_KEY)
            .ok()
            .and_then(|s| serde_json::from_str::<TokenMetadata>(&s).ok())
            .ok_or(AuthError::NotLoggedIn)?;

        if metadata.access_expires_at < Utc::now() {
            if metadata.refresh_expires_at < Utc::now() {
                return Err(AuthError::SessionExpired);
            }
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

    fn get_secret(&self, key: &str) -> Result<String, keyring::Error> {
        let entry = Entry::new(&self.service_name, key)?;
        entry.get_password()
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
}
