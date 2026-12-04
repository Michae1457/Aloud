//! Platform slots endpoint (placeholder for multi-platform support).

use aloud_types::{ApiResponse, PlatformSlot, PlatformSlotsResponse};
use axum::{extract::State, Json};

use crate::state::AppState;

/// GET /v1/platform/slots
pub async fn list_slots(State(state): State<AppState>) -> Json<ApiResponse<PlatformSlotsResponse>> {
    let has_creds = state.official.credentials.has_app_credentials();
    let auth_status = state.official.auth.status().await;

    let slots = vec![PlatformSlot {
        id: "netease".to_string(),
        platform: "NetEase Cloud Music".to_string(),
        active: has_creds,
        authenticated: auth_status.logged_in,
    }];

    Json(ApiResponse::success(PlatformSlotsResponse { slots }))
}
