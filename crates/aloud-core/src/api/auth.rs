//! Authentication endpoints.

use aloud_types::{
    ApiError, ApiResponse, AuthStatus, EmptyResponse, ErrorCode, LoginStartRequest,
    LoginStartResponse, LoginState, LoginWaitResponse,
};
use axum::{extract::State, Json};

use crate::state::AppState;

/// GET /v1/auth/status
pub async fn status(State(state): State<AppState>) -> Json<ApiResponse<AuthStatus>> {
    let status = state.official.auth.status().await;
    Json(ApiResponse::success(status))
}

/// POST /v1/auth/login/start
pub async fn login_start(
    State(state): State<AppState>,
    Json(request): Json<LoginStartRequest>,
) -> Json<ApiResponse<LoginStartResponse>> {
    match state.official.auth.start_login().await {
        Ok(login_state) => Json(ApiResponse::success(LoginStartResponse {
            state: login_state,
        })),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// GET /v1/auth/login/wait
pub async fn login_wait(State(state): State<AppState>) -> Json<ApiResponse<LoginWaitResponse>> {
    match state.official.auth.wait_login().await {
        Ok(login_state) => Json(ApiResponse::success(LoginWaitResponse {
            state: login_state,
        })),
        Err(aloud_types::AuthError::QrExpired) => Json(ApiResponse::error(ApiError::new(
            ErrorCode::AuthQrExpired,
            "QR code expired. Please start a new login.",
        ))),
        Err(aloud_types::AuthError::LoginCancelled) => Json(ApiResponse::error(ApiError::new(
            ErrorCode::AuthLoginCancelled,
            "Login was cancelled.",
        ))),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// POST /v1/auth/logout
pub async fn logout(State(state): State<AppState>) -> Json<ApiResponse<EmptyResponse>> {
    match state.official.auth.logout().await {
        Ok(()) => Json(ApiResponse::success(EmptyResponse {})),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}
