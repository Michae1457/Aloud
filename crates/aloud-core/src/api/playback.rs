//! Playback layer and hand-off endpoints.

use aloud_types::{
    ApiError, ApiResponse, ErrorCode, HandoffResponse, HandoffToFileRequest,
    HandoffToOfficialRequest, PlaybackError, PlaybackLayerState,
};
use axum::{extract::State, http::StatusCode, Json};

use super::response::{err, err_code, ok};
use crate::state::AppState;

/// GET /v1/playback/layer
pub async fn layer_state(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<PlaybackLayerState>>) {
    let layer_state = state.playback.layer.get_state().await;
    ok(layer_state)
}

/// POST /v1/playback/hand-off/to-file
pub async fn handoff_to_file(
    State(state): State<AppState>,
    Json(request): Json<HandoffToFileRequest>,
) -> (StatusCode, Json<ApiResponse<HandoffResponse>>) {
    if state.playback.handoff.is_in_progress().await {
        return err_code(
            ErrorCode::PlaybackHandoffInProgress,
            "A hand-off is already in progress",
        );
    }

    let has_local_file = state
        .db
        .get_asset(request.asset_id)
        .await
        .ok()
        .flatten()
        .is_some();

    if !has_local_file {
        return err_code(
            ErrorCode::PlaybackHandoffNoLocalFile,
            format!("No local file found for asset: {}", request.asset_id),
        );
    }

    match state.playback.handoff.handoff_to_file(request).await {
        Ok(response) if response.success => ok(response),
        Ok(response) => err(ApiError::new(
            ErrorCode::PlaybackHandoffTargetNotReady,
            response
                .error
                .unwrap_or_else(|| "Hand-off to file failed".into()),
        )),
        Err(e) => err(e.into()),
    }
}

/// POST /v1/playback/hand-off/to-official
///
/// Must not return HTTP 2xx when the official target is not ready (missing
/// credentials, keychain degraded, user not logged in, ncm-cli/mpv missing).
/// Keeps error code `PLAYBACK_HANDOFF_TARGET_NOT_READY` when applicable.
pub async fn handoff_to_official(
    State(state): State<AppState>,
    Json(request): Json<HandoffToOfficialRequest>,
) -> (StatusCode, Json<ApiResponse<HandoffResponse>>) {
    if state.playback.handoff.is_in_progress().await {
        return err_code(
            ErrorCode::PlaybackHandoffInProgress,
            "A hand-off is already in progress",
        );
    }

    // Login can flip readiness after startup — refresh before deciding.
    let _ = state.refresh_official_availability().await;

    if !state.official.playback_target_ready().await {
        let reason = state.official.playback_target_not_ready_reason().await;
        return err(ApiError::new(
            ErrorCode::PlaybackHandoffTargetNotReady,
            reason,
        ));
    }

    // Defensive: even if readiness flips, never 200 on layer-unavailable.
    if !state
        .playback
        .layer
        .is_layer_available(aloud_types::PlaybackLayer::Official)
    {
        return err(PlaybackError::HandoffTargetNotReady(
            "Official layer not available".into(),
        )
        .into());
    }

    match state.playback.handoff.handoff_to_official(request).await {
        Ok(response) if response.success => ok(response),
        Ok(response) => err(ApiError::new(
            ErrorCode::PlaybackHandoffTargetNotReady,
            response
                .error
                .unwrap_or_else(|| "Hand-off to official failed".into()),
        )),
        Err(e) => err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::state::AppState;
    use axum::http::StatusCode;

    #[tokio::test]
    async fn to_official_returns_non_2xx_when_target_not_ready() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");

        let request = HandoffToOfficialRequest {
            track_id: "a".repeat(32),
            resume_position_ms: 0,
        };
        let (status, Json(body)) = handoff_to_official(State(state), Json(request)).await;
        assert!(
            !status.is_success(),
            "expected non-2xx, got {status} body={body:?}"
        );
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(!body.success);
        let err = body.error.expect("error envelope");
        assert_eq!(err.code, ErrorCode::PlaybackHandoffTargetNotReady);
    }
}
