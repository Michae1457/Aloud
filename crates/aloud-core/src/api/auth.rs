//! Authentication endpoints.

use aloud_types::{
    ApiResponse, AuthStatus, ConfigureCredentialsRequest, CredentialsConfigResponse,
    EmptyResponse, ErrorCode, LoginStartRequest, LoginStartResponse, LoginWaitResponse,
};
use axum::{
    extract::{ConnectInfo, State},
    http::StatusCode,
    Json,
};
use std::net::SocketAddr;

use super::response::{err, err_code, ok};
use crate::state::AppState;

/// GET /v1/auth/status
pub async fn status(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<AuthStatus>>) {
    let status = state.official.auth.status().await;
    ok(status)
}

/// POST /v1/auth/login/start
pub async fn login_start(
    State(state): State<AppState>,
    Json(_request): Json<LoginStartRequest>,
) -> (StatusCode, Json<ApiResponse<LoginStartResponse>>) {
    match state.official.auth.start_login().await {
        Ok(login_state) => ok(LoginStartResponse {
            state: login_state,
        }),
        Err(e) => err(e.into()),
    }
}

/// GET /v1/auth/login/wait
pub async fn login_wait(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<LoginWaitResponse>>) {
    match state.official.auth.wait_login().await {
        Ok(login_state) => {
            // Successful login can make official play ready for to-official.
            let _ = state.refresh_official_availability().await;
            ok(LoginWaitResponse {
                state: login_state,
            })
        }
        Err(aloud_types::AuthError::QrExpired) => err_code(
            ErrorCode::AuthQrExpired,
            "QR code expired. Please start a new login.",
        ),
        Err(aloud_types::AuthError::LoginCancelled) => err_code(
            ErrorCode::AuthLoginCancelled,
            "Login was cancelled.",
        ),
        Err(e) => err(e.into()),
    }
}

/// POST /v1/auth/logout
pub async fn logout(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    match state.official.auth.logout().await {
        Ok(()) => {
            let _ = state.official.player.stop().await;
            let _ = state.refresh_official_availability().await;
            ok(EmptyResponse {})
        }
        Err(e) => err(e.into()),
    }
}

/// POST /v1/auth/credentials — localhost-only; stores AppID/PrivateKey in keychain.
///
/// Request body values are never logged or echoed in the response.
pub async fn configure_credentials(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<AppState>,
    Json(request): Json<ConfigureCredentialsRequest>,
) -> (StatusCode, Json<ApiResponse<CredentialsConfigResponse>>) {
    if let Err(resp) = require_loopback(addr) {
        return resp;
    }

    match state
        .official
        .configure_credentials(&request.app_id, &request.private_key)
        .await
    {
        Ok(result) => {
            let _ = state.refresh_official_availability().await;
            ok(result)
        }
        Err(e) => err(e),
    }
}

/// POST /v1/auth/credentials/probe — localhost-only; re-probe keychain after Allow.
pub async fn probe_credentials(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<CredentialsConfigResponse>>) {
    if let Err(resp) = require_loopback(addr) {
        return resp;
    }

    let result = state.official.reprobe_credentials().await;
    let _ = state.refresh_official_availability().await;
    ok(result)
}

fn require_loopback<T: serde::Serialize>(
    addr: SocketAddr,
) -> Result<(), (StatusCode, Json<ApiResponse<T>>)> {
    if addr.ip().is_loopback() {
        Ok(())
    } else {
        Err(err_code(
            ErrorCode::InternalError,
            "Credential endpoints accept loopback clients only",
        ))
    }
}
