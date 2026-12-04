//! Playback layer and hand-off endpoints.

use aloud_types::{
    ApiError, ApiResponse, ErrorCode, HandoffResponse, HandoffToFileRequest,
    HandoffToOfficialRequest, PlaybackLayerState,
};
use axum::{extract::State, Json};

use crate::state::AppState;

/// GET /v1/playback/layer
pub async fn layer_state(State(state): State<AppState>) -> Json<ApiResponse<PlaybackLayerState>> {
    let layer_state = state.playback.layer.get_state().await;
    Json(ApiResponse::success(layer_state))
}

/// POST /v1/playback/hand-off/to-file
pub async fn handoff_to_file(
    State(state): State<AppState>,
    Json(request): Json<HandoffToFileRequest>,
) -> Json<ApiResponse<HandoffResponse>> {
    if state.playback.handoff.is_in_progress().await {
        return Json(ApiResponse::error(ApiError::new(
            ErrorCode::PlaybackHandoffInProgress,
            "A hand-off is already in progress",
        )));
    }

    let has_local_file = state
        .db
        .get_asset(request.asset_id)
        .await
        .ok()
        .flatten()
        .is_some();

    if !has_local_file {
        return Json(ApiResponse::error(ApiError::new(
            ErrorCode::PlaybackHandoffNoLocalFile,
            format!("No local file found for asset: {}", request.asset_id),
        )));
    }

    match state.playback.handoff.handoff_to_file(request).await {
        Ok(response) => Json(ApiResponse::success(response)),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// POST /v1/playback/hand-off/to-official
pub async fn handoff_to_official(
    State(state): State<AppState>,
    Json(request): Json<HandoffToOfficialRequest>,
) -> Json<ApiResponse<HandoffResponse>> {
    if state.playback.handoff.is_in_progress().await {
        return Json(ApiResponse::error(ApiError::new(
            ErrorCode::PlaybackHandoffInProgress,
            "A hand-off is already in progress",
        )));
    }

    if !state.official.credentials.has_app_credentials() {
        return Json(ApiResponse::error(ApiError::new(
            ErrorCode::PlaybackHandoffTargetNotReady,
            "Official service not available - credentials not configured",
        )));
    }

    match state.playback.handoff.handoff_to_official(request).await {
        Ok(response) => Json(ApiResponse::success(response)),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}
