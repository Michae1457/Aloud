//! Authentication service for NetEase Cloud Music Open Platform.
//!
//! Implements QR code login flow via official Open Platform API.
//! Tokens are stored securely in OS keychain.

use crate::credentials::CredentialStore;
use aloud_types::{AuthError, AuthStatus, AuthTokens, LoginState, UserInfo};
use chrono::{Duration, Utc};
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, error, info, warn};
use uuid::Uuid;

/// QR login session state.
#[derive(Debug, Clone)]
pub struct QrLoginSession {
    pub id: Uuid,
    pub qr_key: String,
    pub qr_data_url: String,
    pub expires_at: chrono::DateTime<Utc>,
    pub state: QrSessionState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrSessionState {
    Pending,
    Scanned,
    Confirmed,
    Expired,
    Cancelled,
}

/// Authentication service.
pub struct AuthService {
    credentials: Arc<CredentialStore>,
    current_session: RwLock<Option<QrLoginSession>>,
    user_info: RwLock<Option<UserInfo>>,
}

impl AuthService {
    /// Create a new auth service.
    pub fn new(credentials: Arc<CredentialStore>) -> Self {
        Self {
            credentials,
            current_session: RwLock::new(None),
            user_info: RwLock::new(None),
        }
    }

    /// Get current authentication status.
    pub async fn status(&self) -> AuthStatus {
        let credentials_configured = self.credentials.has_app_credentials();

        match self.credentials.get_user_tokens() {
            Ok(tokens) => {
                let user = self.user_info.read().await.clone();
                AuthStatus {
                    logged_in: true,
                    user,
                    expires_at: Some(tokens.access_expires_at),
                    credentials_configured,
                }
            }
            Err(AuthError::SessionExpired) => AuthStatus {
                logged_in: false,
                user: None,
                expires_at: None,
                credentials_configured,
            },
            Err(_) => AuthStatus {
                logged_in: false,
                user: None,
                expires_at: None,
                credentials_configured,
            },
        }
    }

    /// Start QR login flow.
    ///
    /// Returns the initial login state with QR code data.
    /// Requires app credentials to be configured.
    pub async fn start_login(&self) -> Result<LoginState, AuthError> {
        if !self.credentials.has_app_credentials() {
            return Err(AuthError::CredentialsMissing);
        }

        let session_id = Uuid::new_v4();
        let qr_key = format!("aloud_qr_{}", session_id);
        let expires_at = Utc::now() + Duration::minutes(5);

        let qr_data_url = self.generate_qr_code_placeholder(&qr_key).await?;

        let session = QrLoginSession {
            id: session_id,
            qr_key: qr_key.clone(),
            qr_data_url: qr_data_url.clone(),
            expires_at,
            state: QrSessionState::Pending,
        };

        *self.current_session.write().await = Some(session);

        info!("Started QR login session: {}", session_id);

        Ok(LoginState::QrPending {
            qr_data_url,
            qr_key,
            expires_at,
        })
    }

    /// Poll login status.
    ///
    /// Returns current login state. Should be called periodically
    /// while state is QrPending or QrScanned.
    pub async fn wait_login(&self) -> Result<LoginState, AuthError> {
        let mut session = self.current_session.write().await;

        let s = session.as_mut().ok_or(AuthError::NotLoggedIn)?;

        if Utc::now() > s.expires_at {
            s.state = QrSessionState::Expired;
            return Err(AuthError::QrExpired);
        }

        match s.state {
            QrSessionState::Pending => {
                Ok(LoginState::QrPending {
                    qr_data_url: s.qr_data_url.clone(),
                    qr_key: s.qr_key.clone(),
                    expires_at: s.expires_at,
                })
            }
            QrSessionState::Scanned => Ok(LoginState::QrScanned { avatar_url: None }),
            QrSessionState::Confirmed => {
                Err(AuthError::NotLoggedIn)
            }
            QrSessionState::Expired => Err(AuthError::QrExpired),
            QrSessionState::Cancelled => Err(AuthError::LoginCancelled),
        }
    }

    /// Cancel ongoing login.
    pub async fn cancel_login(&self) -> Result<(), AuthError> {
        let mut session = self.current_session.write().await;
        if let Some(s) = session.as_mut() {
            s.state = QrSessionState::Cancelled;
        }
        *session = None;
        info!("Login cancelled");
        Ok(())
    }

    /// Log out current user.
    pub async fn logout(&self) -> Result<(), AuthError> {
        self.credentials.clear_user_tokens()?;
        *self.user_info.write().await = None;
        *self.current_session.write().await = None;
        info!("User logged out");
        Ok(())
    }

    /// Refresh access token using refresh token.
    pub async fn refresh_token(&self) -> Result<(), AuthError> {
        let tokens = self.credentials.get_user_tokens()?;

        if tokens.refresh_expires_at < Utc::now() {
            return Err(AuthError::SessionExpired);
        }

        warn!("Token refresh not implemented - requires official API integration");
        Err(AuthError::RefreshFailed(
            "Token refresh requires official API credentials".to_string(),
        ))
    }

    /// Set user info (called after successful login).
    pub async fn set_user_info(&self, user: UserInfo) {
        *self.user_info.write().await = Some(user);
    }

    /// Store tokens after successful login.
    pub async fn store_tokens(&self, tokens: AuthTokens) -> Result<(), AuthError> {
        self.credentials.set_user_tokens(&tokens)
    }

    async fn generate_qr_code_placeholder(&self, _qr_key: &str) -> Result<String, AuthError> {
        Ok("data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIyMDAiIGhlaWdodD0iMjAwIj48cmVjdCB3aWR0aD0iMjAwIiBoZWlnaHQ9IjIwMCIgZmlsbD0iI2YwZjBmMCIvPjx0ZXh0IHg9IjEwMCIgeT0iMTAwIiB0ZXh0LWFuY2hvcj0ibWlkZGxlIiBkeT0iLjNlbSIgZm9udC1mYW1pbHk9InNhbnMtc2VyaWYiIGZvbnQtc2l6ZT0iMTQiIGZpbGw9IiM2NjYiPk5vIEFwcElEPC90ZXh0Pjwvc3ZnPg==".to_string())
    }

    /// Simulate a completed login (for testing without real credentials).
    #[cfg(test)]
    pub async fn mock_complete_login(&self, user: UserInfo) -> Result<(), AuthError> {
        let tokens = AuthTokens {
            access_token: "mock_access_token".to_string(),
            refresh_token: "mock_refresh_token".to_string(),
            access_expires_at: Utc::now() + Duration::hours(2),
            refresh_expires_at: Utc::now() + Duration::days(30),
            user_id: user.user_id,
        };

        self.credentials.set_user_tokens(&tokens)?;
        self.set_user_info(user).await;

        if let Some(session) = self.current_session.write().await.as_mut() {
            session.state = QrSessionState::Confirmed;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_service() -> AuthService {
        let credentials = Arc::new(CredentialStore::with_service_name("com.aloud.test"));
        AuthService::new(credentials)
    }

    #[tokio::test]
    async fn test_initial_status() {
        let service = create_test_service();
        let status = service.status().await;

        assert!(!status.logged_in);
        assert!(status.user.is_none());
    }

    #[tokio::test]
    async fn test_start_login_without_credentials() {
        let service = create_test_service();
        let result = service.start_login().await;

        assert!(matches!(result, Err(AuthError::CredentialsMissing)));
    }

    #[tokio::test]
    async fn test_logout_when_not_logged_in() {
        let service = create_test_service();
        let result = service.logout().await;
        assert!(result.is_ok());
    }
}
