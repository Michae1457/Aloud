//! Official player endpoints.
//!
//! Play / pause / resume / stop / volume / seek / previous / next / queue are
//! wired through ncm-cli + mpv. Seek uses official `ncm-cli seek <seconds>`
//! (listed in `ncm-cli commands`).

use aloud_types::{
    ApiError, ApiResponse, EmptyResponse, ErrorCode, OfficialPlayerState, OfficialTrack,
    PlayRequest, QueueReplaceRequest, QueueState, SeekRequest, VolumeRequest,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use uuid::Uuid;

use super::response::{err, err_code, ok};
use crate::state::AppState;

async fn ensure_not_file_layer(
    state: &AppState,
) -> Result<(), (StatusCode, Json<ApiResponse<EmptyResponse>>)> {
    let active = state.playback.layer.active_layer().await;
    if active == aloud_types::PlaybackLayer::File {
        return Err(err_code(
            ErrorCode::LayerConflict,
            "File layer is active. Use /v1/playback/hand-off/to-official before official playback commands.",
        ));
    }
    Ok(())
}

/// POST /v1/official-player/play
pub async fn play(
    State(state): State<AppState>,
    Json(request): Json<PlayRequest>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    let _ = state.refresh_official_availability().await;
    if let Err(e) = ensure_not_file_layer(&state).await {
        return e;
    }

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
    if let Err(e) = ensure_not_file_layer(&state).await {
        return e;
    }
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

/// POST /v1/official-player/seek — official `ncm-cli seek <seconds>`.
pub async fn seek(
    State(state): State<AppState>,
    Json(request): Json<SeekRequest>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    if let Err(e) = ensure_not_file_layer(&state).await {
        return e;
    }
    match state.official.player.seek(request.position_ms).await {
        Ok(()) => ok(EmptyResponse {}),
        Err(aloud_types::PlaybackError::SeekUnsupported) => err_code(
            ErrorCode::PlaybackSeekUnsupported,
            "Seek is not supported by the official playback service.",
        ),
        Err(e) => err(e.into()),
    }
}

/// POST /v1/official-player/next — official `ncm-cli next` (skips unplayable).
pub async fn next(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    if let Err(e) = ensure_not_file_layer(&state).await {
        return e;
    }
    match state.official.player.next().await {
        Ok(()) => ok(EmptyResponse {}),
        Err(e) => err(e.into()),
    }
}

/// POST /v1/official-player/previous — official `ncm-cli prev` (skips unplayable).
pub async fn previous(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    if let Err(e) = ensure_not_file_layer(&state).await {
        return e;
    }
    match state.official.player.previous().await {
        Ok(()) => ok(EmptyResponse {}),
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

/// POST /v1/official-player/queue — replace entire queue (playable only).
pub async fn queue_replace(
    State(state): State<AppState>,
    Json(request): Json<QueueReplaceRequest>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    if let Err(e) = ensure_not_file_layer(&state).await {
        return e;
    }
    for track in &request.tracks {
        if let Err(e) = state.official.require_playable_track(track).await {
            return err(e);
        }
    }
    match state.official.player.queue_replace(request.tracks).await {
        Ok(()) => ok(EmptyResponse {}),
        Err(e) => err(e.into()),
    }
}

/// POST /v1/official-player/queue/add
pub async fn queue_add(
    State(state): State<AppState>,
    Json(track): Json<OfficialTrack>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    if let Err(e) = state.official.require_playable_track(&track).await {
        return err(e);
    }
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

/// DELETE /v1/official-player/queue/:queue_id
pub async fn queue_remove(
    State(state): State<AppState>,
    Path(queue_id): Path<Uuid>,
) -> (StatusCode, Json<ApiResponse<EmptyResponse>>) {
    match state.official.player.queue_remove(queue_id).await {
        Ok(()) => ok(EmptyResponse {}),
        Err(e) => err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::state::AppState;
    use aloud_types::SeekRequest;

    #[tokio::test]
    async fn seek_requires_active_session() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        let (status, Json(body)) = seek(
            State(state),
            Json(SeekRequest { position_ms: 1500 }),
        )
        .await;
        assert!(!status.is_success());
        assert!(!body.success);
        assert_eq!(
            body.error.expect("err").code,
            ErrorCode::PlaybackNoSession
        );
    }

    #[tokio::test]
    async fn next_refuses_when_file_layer_active() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");
        state.playback.layer.set_file_available(true).await;
        state
            .playback
            .layer
            .activate(aloud_types::PlaybackLayer::File)
            .await
            .expect("activate file");

        let (status, Json(body)) = next(State(state)).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body.error.expect("err").code, ErrorCode::LayerConflict);
    }
}
