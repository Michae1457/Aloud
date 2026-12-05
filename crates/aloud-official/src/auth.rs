//! Authentication service for NetEase Cloud Music via official `ncm-cli`.
//!
//! QR login is started with `ncm-cli login --background --output json`.
//! Status / wait / logout mirror that same official session.
//! Tokens stay in the OS keychain / ncm-cli credential store — never in logs or UI payloads.

use crate::credentials::CredentialStore;
use crate::ncm_cli::{LoginCheck, NcmCli};
use aloud_types::{AuthError, AuthStatus, KeychainProbeState, LoginState, UserInfo};
use chrono::Utc;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, warn};
use uuid::Uuid;

/// QR login session state (Aloud-side tracking of an in-flight ncm-cli login).
#[derive(Debug, Clone)]
pub struct QrLoginSession {
    pub id: Uuid,
    pub qr_key: String,
    pub qr_data_url: String,
    pub login_url: Option<String>,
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
    cli: RwLock<Option<NcmCli>>,
    current_session: RwLock<Option<QrLoginSession>>,
    user_info: RwLock<Option<UserInfo>>,
}

impl AuthService {
    /// Create a new auth service.
    pub fn new(credentials: Arc<CredentialStore>) -> Self {
        Self {
            credentials,
            cli: RwLock::new(None),
            current_session: RwLock::new(None),
            user_info: RwLock::new(None),
        }
    }

    /// Attach a discovered ncm-cli (called during official service start).
    pub async fn set_cli(&self, cli: NcmCli) {
        *self.cli.write().await = Some(cli);
    }

    async fn require_cli(&self) -> Result<NcmCli, AuthError> {
        self.cli.read().await.clone().ok_or_else(|| {
            AuthError::RefreshFailed(
                "ncm-cli unavailable — install @music163/ncm-cli@0.1.7".to_string(),
            )
        })
    }

    /// Get current authentication status (reflects real ncm-cli login state).
    pub async fn status(&self) -> AuthStatus {
        let keychain_state = self.credentials.probe_state();
        let credentials_configured = keychain_state == KeychainProbeState::Ready;

        if !credentials_configured {
            return AuthStatus {
                logged_in: false,
                user: None,
                expires_at: None,
                credentials_configured: false,
                keychain_state,
            };
        }

        let cli = match self.cli.read().await.clone() {
            Some(c) => c,
            None => {
                return AuthStatus {
                    logged_in: false,
                    user: None,
                    expires_at: None,
                    credentials_configured,
                    keychain_state,
                };
            }
        };

        match cli.login_check().await {
            Ok(LoginCheck::LoggedIn { user }) => {
                if let Some(ref u) = user {
                    *self.user_info.write().await = Some(u.clone());
                }
                let cached = self.user_info.read().await.clone();
                AuthStatus {
                    logged_in: true,
                    user: user.or(cached),
                    expires_at: None,
                    credentials_configured,
                    keychain_state,
                }
            }
            Ok(LoginCheck::Expired { .. }) => AuthStatus {
                logged_in: false,
                user: None,
                expires_at: None,
                credentials_configured,
                keychain_state,
            },
            Ok(_) | Err(_) => AuthStatus {
                logged_in: false,
                user: None,
                expires_at: None,
                credentials_configured,
                keychain_state,
            },
        }
    }

    /// Start official QR login via ncm-cli.
    pub async fn start_login(&self) -> Result<LoginState, AuthError> {
        match self.credentials.probe_state() {
            KeychainProbeState::Unavailable => return Err(AuthError::KeychainUnavailable),
            KeychainProbeState::Empty => return Err(AuthError::CredentialsMissing),
            KeychainProbeState::Ready => {}
        }

        let cli = self.require_cli().await?;

        // Ensure ncm-cli has credentials without putting PrivateKey on argv.
        let creds = self.credentials.get_app_credentials()?;
        cli.sync_app_credentials(&creds.app_id, &creds.private_key)?;

        let qr = cli.start_background_login().await?;
        let session_id = Uuid::new_v4();

        let session = QrLoginSession {
            id: session_id,
            qr_key: qr.qr_key.clone(),
            qr_data_url: qr.qr_data_url.clone(),
            login_url: qr.login_url.clone(),
            expires_at: qr.expires_at,
            state: QrSessionState::Pending,
        };
        *self.current_session.write().await = Some(session);

        info!("Started official ncm-cli QR login session: {}", session_id);

        Ok(LoginState::QrPending {
            qr_data_url: qr.qr_data_url,
            qr_key: qr.qr_key,
            expires_at: qr.expires_at,
            login_url: qr.login_url,
        })
    }

    /// Poll login status against the live ncm-cli session.
    pub async fn wait_login(&self) -> Result<LoginState, AuthError> {
        let mut session_guard = self.current_session.write().await;
        let session = session_guard.as_mut().ok_or(AuthError::NotLoggedIn)?;

        if Utc::now() > session.expires_at {
            session.state = QrSessionState::Expired;
            return Err(AuthError::QrExpired);
        }

        if session.state == QrSessionState::Cancelled {
            return Err(AuthError::LoginCancelled);
        }

        let qr_data_url = session.qr_data_url.clone();
        let qr_key = session.qr_key.clone();
        let expires_at = session.expires_at;
        let login_url = session.login_url.clone();
        drop(session_guard);

        let cli = self.require_cli().await?;
        match cli.login_check().await? {
            LoginCheck::LoggedIn { user } => {
                if let Some(ref u) = user {
                    *self.user_info.write().await = Some(u.clone());
                }
                if let Some(s) = self.current_session.write().await.as_mut() {
                    s.state = QrSessionState::Confirmed;
                }
                let user = user.or_else(|| {
                    // Minimal placeholder if CLI omitted profile fields.
                    Some(UserInfo {
                        user_id: 0,
                        nickname: "netease".into(),
                        avatar_url: None,
                        vip_type: 0,
                    })
                });
                Ok(LoginState::Success {
                    user: user.expect("user placeholder"),
                })
            }
            LoginCheck::Expired { .. } => {
                if let Some(s) = self.current_session.write().await.as_mut() {
                    s.state = QrSessionState::Expired;
                }
                Err(AuthError::QrExpired)
            }
            LoginCheck::Pending { .. } | LoginCheck::NotLoggedIn { .. } => {
                Ok(LoginState::QrPending {
                    qr_data_url,
                    qr_key,
                    expires_at,
                    login_url,
                })
            }
            LoginCheck::Error { message } => {
                warn!("ncm-cli login --check error: {}", message);
                Ok(LoginState::QrPending {
                    qr_data_url,
                    qr_key,
                    expires_at,
                    login_url,
                })
            }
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

    /// Log out the official ncm-cli session (and clear any Aloud-side token cache).
    pub async fn logout(&self) -> Result<(), AuthError> {
        if let Some(cli) = self.cli.read().await.clone() {
            cli.logout().await?;
        }
        let _ = self.credentials.clear_user_tokens();
        *self.user_info.write().await = None;
        *self.current_session.write().await = None;
        info!("User logged out (official ncm-cli session)");
        Ok(())
    }

    /// Refresh is owned by ncm-cli 0.1.7 (`login --check` renews). Surface that here.
    pub async fn refresh_token(&self) -> Result<(), AuthError> {
        let cli = self.require_cli().await?;
        match cli.login_check().await? {
            LoginCheck::LoggedIn { user } => {
                if let Some(u) = user {
                    *self.user_info.write().await = Some(u);
                }
                Ok(())
            }
            LoginCheck::Expired { .. } => Err(AuthError::SessionExpired),
            other => Err(AuthError::RefreshFailed(format!(
                "ncm-cli session not refreshable: {other:?}"
            ))),
        }
    }

    /// Set user info (called after successful login).
    pub async fn set_user_info(&self, user: UserInfo) {
        *self.user_info.write().await = Some(user);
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
        let _ = service.credentials.probe_at_startup();
        let result = service.start_login().await;

        assert!(matches!(
            result,
            Err(AuthError::CredentialsMissing) | Err(AuthError::KeychainUnavailable)
        ));
    }

    #[tokio::test]
    async fn test_logout_when_not_logged_in() {
        let service = create_test_service();
        let result = service.logout().await;
        assert!(result.is_ok());
    }
}
