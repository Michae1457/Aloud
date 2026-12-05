//! Health check endpoint.

use aloud_types::{ApiResponse, ComponentHealth, HealthResponse, KeychainProbeState, ServiceStatus};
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

    let keychain_state = state.official.keychain_state();
    let auth_configured = keychain_state == KeychainProbeState::Ready;

    let components = ComponentHealth {
        database: db_healthy,
        official_service: auth_configured,
        mpv: mpv_healthy,
        file_engine,
        auth_configured,
        keychain_state,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::state::AppState;

    #[tokio::test]
    async fn health_reports_keychain_state_distinct_from_auth_configured() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");

        let Json(body) = health_check(State(state)).await;
        assert!(body.success);
        let health = body.data.expect("health data");
        assert!(matches!(
            health.components.keychain_state,
            KeychainProbeState::Empty | KeychainProbeState::Unavailable
        ));
        assert_eq!(
            health.components.auth_configured,
            health.components.keychain_state == KeychainProbeState::Ready
        );
        assert_eq!(
            health.components.official_service,
            health.components.auth_configured
        );
    }

    #[tokio::test]
    async fn health_mpv_matches_path_availability_when_no_official_session() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");

        let Json(body) = health_check(State(state)).await;
        let health = body.data.expect("health data");
        // Idle: mpv bit is PATH presence — must not stay false solely because
        // ncm-cli was not attached / list playability is unfavorable.
        assert_eq!(health.components.mpv, aloud_official::mpv_available());
    }
}
