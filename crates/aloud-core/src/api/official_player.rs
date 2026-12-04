//! Official player endpoints.
//!
//! Play / pause / resume / stop / volume / state are wired through ncm-cli + mpv.
//! Seek stays intentionally unconnected.

use aloud_types::{
    ApiError, ApiResponse, EmptyResponse, ErrorCode, OfficialPlayerState, OfficialTrack,
    PlayRequest, QueueState, SeekRequest, VolumeRequest,
};
use axum::{extract::State, http::StatusCode, Json};

use super::response::{err, err_code, ok};
use crate::state::AppState;

/// POST /v1/official-player/play
pub async fn play(
    State(state): State<AppState>,
    Json(request): Json<PlayRequest>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    // Keep layer availability in sync with live login / readiness.
    let _ = state.refresh_official_availability().await;

    // Two layers must never stack — require hand-off before crossing from file.
    let active = state.playback.layer.active_layer().await;
    if active == aloud_types::PlaybackLayer::File {
        return err_code(
            ErrorCode::LayerConflict,
            "File layer is active. Use /v1/playback/hand-off/to-official before official play.",
        );
    }

    // Playability gate when catalog cache knows the answer (do not invent misses as unplayable).
    if let Some((playable, reason)) = state.official.cached_playability(&request.track_id).await {
        if !playable {
            return err(ApiError::new(
                ErrorCode::PlaybackTrackUnavailable,
                reason.unwrap_or_else(|| "Track is not playable on the official catalog".into()),
            ));
        }
    }

    match state
        .official
        .player
        .play(&request.track_id, request.original_id)
        .await
    {
        Ok(()) => {
            let _ = state
                .playback
                .layer
                .activate(aloud_types::PlaybackLayer::Official)
                .await;
            ok(EmptyResponse {})
        }
        Err(e) => err(e.into()),
    }
}

/// POST /v1/official-player/pause
pub async fn pause(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    match state.official.player.pause().await {
        Ok(()) => ok(EmptyResponse {}),
        Err(e) => err(e.into()),
    }
}

/// POST /v1/official-player/resume
pub async fn resume(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    match state.official.player.resume().await {
        Ok(()) => ok(EmptyResponse {}),
        Err(e) => err(e.into()),
    }
}

/// POST /v1/official-player/stop
pub async fn stop(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    match state.official.player.stop().await {
        Ok(()) => {
            let _ = state.playback.layer.deactivate().await;
            ok(EmptyResponse {})
        }
        Err(e) => err(e.into()),
    }
}

/// POST /v1/official-player/seek — intentionally not hard-wired to official seek.
pub async fn seek(
    State(state): State<AppState>,
    Json(request): Json<SeekRequest>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    match state.official.player.seek(request.position_ms).await {
        Ok(()) => ok(EmptyResponse {}),
        Err(aloud_types::PlaybackError::SeekUnsupported) => err_code(
            ErrorCode::PlaybackSeekUnsupported,
            "Seek is not supported by the official playback service.",
        ),
        Err(e) => err(e.into()),
    }
}

/// POST /v1/official-player/volume
pub async fn volume(
    State(state): State<AppState>,
    Json(request): Json<VolumeRequest>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    match state.official.player.set_volume(request.volume).await {
        Ok(()) => ok(EmptyResponse {}),
        Err(e) => err(e.into()),
    }
}

/// GET /v1/official-player/state
pub async fn state(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<OfficialPlayerState>>) {
    let player_state = state.official.player.get_state().await;
    ok(player_state)
}

/// GET /v1/official-player/queue
pub async fn queue(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<QueueState>>) {
    let queue_state = state.official.player.get_queue().await;
    ok(queue_state)
}

/// POST /v1/official-player/queue/add
pub async fn queue_add(
    State(state): State<AppState>,
    Json(track): Json<OfficialTrack>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    if let Err(e) = state.official.require_playable_track(&track).await {
        return err(e);
    }
    // Prefer cached negative playability over a client lying with playable=true.
    if let Some((playable, reason)) = state
        .official
        .cached_playability(&track.id.encrypted_id)
        .await
    {
        if !playable {
            return err(ApiError::new(
                ErrorCode::PlaybackTrackUnavailable,
                reason.unwrap_or_else(|| "Track is not playable on the official catalog".into()),
            ));
        }
    }
    match state.official.player.queue_add(track).await {
        Ok(()) => ok(EmptyResponse {}),
        Err(e) => err(e.into()),
    }
}

/// POST /v1/official-player/queue/clear
pub async fn queue_clear(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    match state.official.player.queue_clear().await {
        Ok(()) => ok(EmptyResponse {}),
        Err(e) => err(e.into()),
    }
}
