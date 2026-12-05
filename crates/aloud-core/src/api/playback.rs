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
    // File engine may come up after core; refresh before reporting.
    let _ = state.refresh_file_availability().await;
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

    // Engine may start after core; refresh before the readiness gate.
    let _ = state.refresh_file_availability().await;

    if !state
        .playback
        .layer
        .is_layer_available(aloud_types::PlaybackLayer::File)
    {
        return err(PlaybackError::HandoffTargetNotReady(
            "File engine not available".into(),
        )
        .into());
    }

    // HARD CONSTRAINT: layers must never stack. Stop official streaming
    // (ncm-cli stop + owned-mpv cleanup only) before the file layer becomes active.
    // Reuses the same path as POST /v1/official-player/stop; never global pkill.
    let _ = state.official.player.stop().await;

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
    use crate::api::health::health_check;
    use crate::api::official_player::{play, state as official_state};
    use crate::config::Config;
    use crate::state::AppState;
    use aloud_official::NcmCli;
    use aloud_types::{Asset, PlayRequest, PlayState, PlaybackLayer};
    use axum::http::StatusCode;
    use axum::{routing::get, Json as AxumJson, Router};
    use chrono::Utc;
    use serde_json::{json, Value};
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use tokio::net::TcpListener;
    use uuid::Uuid;

    async fn spawn_file_engine_health() -> String {
        async fn ok_health() -> AxumJson<Value> {
            AxumJson(json!({
                "ok": true,
                "data": { "service": "aloud-file-engine", "bufferMs": 10 }
            }))
        }
        let app = Router::new()
            .route("/v1/health", get(ok_health))
            .route("/health", get(ok_health));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("{addr}")
    }

    async fn insert_test_asset(state: &AppState) -> Uuid {
        let id = Uuid::new_v4();
        let asset = Asset {
            id,
            filename: "handoff-test.flac".to_string(),
            title: Some("Handoff Test".to_string()),
            artist: Some("Test Artist".to_string()),
            album: None,
            duration_ms: 180_000,
            format: "flac".to_string(),
            sample_rate: Some(44_100),
            bit_depth: Some(16),
            bitrate_kbps: None,
            file_size: 1_000_000,
            imported_at: Utc::now(),
            file_modified_at: Utc::now(),
            content_hash: format!("hash-{id}"),
            file_exists: true,
        };
        state
            .db
            .insert_asset(&asset, "/tmp/handoff-test.flac")
            .await
            .expect("insert asset");
        id
    }

    /// Fake `ncm-cli` that records `stop` argv and otherwise exits 0 with JSON ok.
    fn install_fake_ncm_cli(dir: &std::path::Path) -> (PathBuf, PathBuf) {
        let log = dir.join("ncm-cli-calls.log");
        let bin = dir.join("ncm-cli");
        let script = format!(
            r#"#!/bin/sh
log="{log}"
printf '%s\n' "$*" >> "$log"
if [ "$1" = "stop" ]; then
  printf '%s\n' '{{"success":true}}'
  exit 0
fi
printf '%s\n' '{{"success":true,"status":"stopped"}}'
exit 0
"#,
            log = log.display()
        );
        std::fs::write(&bin, script).expect("write fake ncm-cli");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755))
            .expect("chmod fake ncm-cli");
        (bin, log)
    }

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

    #[tokio::test]
    async fn unreachable_file_engine_keeps_health_layer_and_to_file_not_ready() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");

        let Json(health) = health_check(State(state.clone())).await;
        assert!(health.success);
        assert!(
            !health.data.expect("health data").components.file_engine,
            "fileEngine must be false when probe target is down"
        );

        let (status, Json(layer)) = layer_state(State(state.clone())).await;
        assert_eq!(status, StatusCode::OK);
        assert!(layer.success);
        assert!(
            !layer.data.expect("layer data").file_available,
            "fileAvailable must be false when probe target is down"
        );

        let asset_id = insert_test_asset(&state).await;
        let (status, Json(body)) = handoff_to_file(
            State(state),
            Json(HandoffToFileRequest {
                asset_id,
                resume_position_ms: 0,
            }),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(!body.success);
        let err = body.error.expect("error envelope");
        assert_eq!(err.code, ErrorCode::PlaybackHandoffTargetNotReady);
        assert!(
            err.message.contains("File engine not available"),
            "unexpected message: {}",
            err.message
        );
    }

    #[tokio::test]
    async fn healthy_file_engine_sets_flags_and_clears_to_file_readiness_gate() {
        let addr = spawn_file_engine_health().await;
        let mut config = Config::for_testing();
        config.file_engine_addr = addr;

        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");

        let Json(health) = health_check(State(state.clone())).await;
        assert!(health.success);
        assert!(
            health.data.expect("health data").components.file_engine,
            "fileEngine must be true when /v1/health returns ok"
        );

        let (status, Json(layer)) = layer_state(State(state.clone())).await;
        assert_eq!(status, StatusCode::OK);
        assert!(layer.success);
        assert!(
            layer.data.expect("layer data").file_available,
            "fileAvailable must be true when file engine is healthy"
        );

        let asset_id = insert_test_asset(&state).await;
        let (status, Json(body)) = handoff_to_file(
            State(state),
            Json(HandoffToFileRequest {
                asset_id,
                resume_position_ms: 0,
            }),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "to-file must clear readiness gate when engine is healthy; body={body:?}"
        );
        assert!(body.success);
        let response = body.data.expect("handoff response");
        assert!(response.success);
        assert_eq!(response.to_layer, aloud_types::PlaybackLayer::File);
    }

    #[tokio::test]
    async fn health_envelope_ok_false_does_not_mark_file_ready() {
        async fn bad_health() -> AxumJson<Value> {
            AxumJson(json!({ "ok": false, "data": { "service": "aloud-file-engine" } }))
        }
        let app = Router::new().route("/v1/health", get(bad_health));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let mut config = Config::for_testing();
        config.file_engine_addr = format!("{addr}");
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");

        let Json(health) = health_check(State(state.clone())).await;
        assert!(!health.data.expect("data").components.file_engine);

        let (_, Json(layer)) = layer_state(State(state)).await;
        assert!(!layer.data.expect("data").file_available);
    }

    #[tokio::test]
    async fn to_file_stops_official_playback_before_file_layer_active() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (fake_bin, call_log) = install_fake_ncm_cli(tmp.path());

        let addr = spawn_file_engine_health().await;
        let mut config = Config::for_testing();
        config.file_engine_addr = addr;
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");

        state
            .official
            .player
            .set_cli(NcmCli::with_bin(fake_bin))
            .await;
        state.playback.layer.set_official_available(true).await;
        state
            .playback
            .layer
            .activate(PlaybackLayer::Official)
            .await
            .expect("activate official");

        let asset_id = insert_test_asset(&state).await;
        let (status, Json(body)) = handoff_to_file(
            State(state.clone()),
            Json(HandoffToFileRequest {
                asset_id,
                resume_position_ms: 1_500,
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "body={body:?}");
        assert!(body.success);

        let log = std::fs::read_to_string(&call_log).expect("read ncm-cli log");
        assert!(
            log.lines()
                .any(|line| line.split_whitespace().next() == Some("stop")),
            "to-file must invoke official ncm-cli stop path; log={log:?}"
        );

        let (player_status, Json(player_body)) = official_state(State(state.clone())).await;
        assert_eq!(player_status, StatusCode::OK);
        let player_state = player_body.data.expect("player state");
        assert_eq!(
            player_state.state,
            PlayState::Stopped,
            "official must be silent after to-file"
        );

        assert_eq!(
            state.playback.layer.active_layer().await,
            PlaybackLayer::File
        );

        // LAYER_CONFLICT unchanged: direct official play while file layer is active.
        let (play_status, Json(play_body)) = play(
            State(state),
            Json(PlayRequest {
                track_id: "a".repeat(32),
                original_id: Some(1),
            }),
        )
        .await;
        assert_eq!(play_status, StatusCode::CONFLICT);
        assert_eq!(
            play_body.error.expect("err").code,
            ErrorCode::LayerConflict
        );
    }

    #[tokio::test]
    async fn to_file_readiness_gate_still_blocks_when_engine_down() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");

        let tmp = tempfile::tempdir().expect("tempdir");
        let (fake_bin, call_log) = install_fake_ncm_cli(tmp.path());
        state
            .official
            .player
            .set_cli(NcmCli::with_bin(fake_bin))
            .await;

        let asset_id = insert_test_asset(&state).await;
        let (status, Json(body)) = handoff_to_file(
            State(state),
            Json(HandoffToFileRequest {
                asset_id,
                resume_position_ms: 0,
            }),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body.error.expect("err").code,
            ErrorCode::PlaybackHandoffTargetNotReady
        );

        let log = std::fs::read_to_string(&call_log).unwrap_or_default();
        assert!(
            !log.lines().any(|line| line.split_whitespace().next() == Some("stop")),
            "must not stop official when to-file readiness gate fails; log={log:?}"
        );
    }
}
