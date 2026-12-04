//! Official player endpoints.

use aloud_types::{
    ApiError, ApiResponse, EmptyResponse, ErrorCode, OfficialPlayerState, OfficialTrack,
    PlayRequest, QueueState, SeekRequest, VolumeRequest,
};
use axum::{extract::State, Json};

use crate::state::AppState;

/// POST /v1/official-player/play
pub async fn play(
    State(state): State<AppState>,
    Json(request): Json<PlayRequest>,
) -> Json<ApiResponse<EmptyResponse>> {
    match state.official.player.play(&request.track_id).await {
        Ok(()) => Json(ApiResponse::success(EmptyResponse {})),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// POST /v1/official-player/pause
pub async fn pause(State(state): State<AppState>) -> Json<ApiResponse<EmptyResponse>> {
    match state.official.player.pause().await {
        Ok(()) => Json(ApiResponse::success(EmptyResponse {})),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// POST /v1/official-player/resume
pub async fn resume(State(state): State<AppState>) -> Json<ApiResponse<EmptyResponse>> {
    match state.official.player.resume().await {
        Ok(()) => Json(ApiResponse::success(EmptyResponse {})),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// POST /v1/official-player/stop
pub async fn stop(State(state): State<AppState>) -> Json<ApiResponse<EmptyResponse>> {
    match state.official.player.stop().await {
        Ok(()) => Json(ApiResponse::success(EmptyResponse {})),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// POST /v1/official-player/seek
pub async fn seek(
    State(state): State<AppState>,
    Json(request): Json<SeekRequest>,
) -> Json<ApiResponse<EmptyResponse>> {
    match state.official.player.seek(request.position_ms).await {
        Ok(()) => Json(ApiResponse::success(EmptyResponse {})),
        Err(aloud_types::PlaybackError::SeekUnsupported) => Json(ApiResponse::error(ApiError::new(
            ErrorCode::PlaybackSeekUnsupported,
            "Seek is not supported by the official playback service.",
        ))),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// POST /v1/official-player/volume
pub async fn volume(
    State(state): State<AppState>,
    Json(request): Json<VolumeRequest>,
) -> Json<ApiResponse<EmptyResponse>> {
    match state.official.player.set_volume(request.volume).await {
        Ok(()) => Json(ApiResponse::success(EmptyResponse {})),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// GET /v1/official-player/state
pub async fn state(State(state): State<AppState>) -> Json<ApiResponse<OfficialPlayerState>> {
    let player_state = state.official.player.get_state().await;
    Json(ApiResponse::success(player_state))
}

/// GET /v1/official-player/queue
pub async fn queue(State(state): State<AppState>) -> Json<ApiResponse<QueueState>> {
    let queue_state = state.official.player.get_queue().await;
    Json(ApiResponse::success(queue_state))
}

/// POST /v1/official-player/queue/add
pub async fn queue_add(
    State(state): State<AppState>,
    Json(track): Json<OfficialTrack>,
) -> Json<ApiResponse<EmptyResponse>> {
    match state.official.player.queue_add(track).await {
        Ok(()) => Json(ApiResponse::success(EmptyResponse {})),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// POST /v1/official-player/queue/clear
pub async fn queue_clear(State(state): State<AppState>) -> Json<ApiResponse<EmptyResponse>> {
    match state.official.player.queue_clear().await {
        Ok(()) => Json(ApiResponse::success(EmptyResponse {})),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}
