//! Health check endpoint.

use aloud_types::{ApiResponse, ComponentHealth, HealthResponse, ServiceStatus};
use axum::{extract::State, Json};
use std::time::Instant;

use crate::state::AppState;

static START_TIME: once_cell::sync::Lazy<Instant> = once_cell::sync::Lazy::new(Instant::now);

/// GET /health, GET /v1/health
pub async fn health_check(State(state): State<AppState>) -> Json<ApiResponse<HealthResponse>> {
    let _ = *START_TIME;

    let mpv_healthy = state
        .official
        .player
        .health_check()
        .await
        .unwrap_or(false);

    let db_healthy = state.db.get_config("schema_version").await.is_ok();
    let file_engine = state.refresh_file_availability().await;

    let components = ComponentHealth {
        database: db_healthy,
        official_service: state.official.credentials.has_app_credentials(),
        mpv: mpv_healthy,
        file_engine,
        auth_configured: state.official.credentials.has_app_credentials(),
    };

    let status = if db_healthy {
        if components.auth_configured && mpv_healthy {
            ServiceStatus::Healthy
        } else {
            ServiceStatus::Degraded
        }
    } else {
        ServiceStatus::Unhealthy
    };

    let response = HealthResponse {
        status,
        version: env!("CARGO_PKG_VERSION").to_string(),
        uptime_secs: START_TIME.elapsed().as_secs(),
        components,
    };

    Json(ApiResponse::success(response))
}
