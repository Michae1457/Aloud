//! Probe Wesley's aloud-file-engine for layer readiness.
//!
//! Uses the documented health routes (`GET /v1/health` and `GET /health`)
//! and the engine's `{ ok, data }` envelope — not core's `{ success, data }`.

use serde::Deserialize;
use std::time::Duration;
use tracing::debug;

/// Default bind used by aloud-file-engine / Tauri launcher.
pub const DEFAULT_FILE_ENGINE_ADDR: &str = "127.0.0.1:8742";

const PROBE_TIMEOUT: Duration = Duration::from_millis(400);

#[derive(Debug, Deserialize)]
struct FileEngineHealthEnvelope {
    ok: bool,
}

/// Normalize `ALOUD_FILE_ENGINE_ADDR` / URL-style values to `host:port`.
pub fn normalize_file_engine_addr(raw: Option<&str>) -> String {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return DEFAULT_FILE_ENGINE_ADDR.to_string();
    };
    let without_scheme = raw
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    let hostport = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(without_scheme)
        .trim();
    if hostport.is_empty() {
        DEFAULT_FILE_ENGINE_ADDR.to_string()
    } else {
        hostport.to_string()
    }
}

/// Base HTTP URL for the file engine (`http://host:port`).
pub fn file_engine_base_url(addr: &str) -> String {
    let addr = addr.trim().trim_end_matches('/');
    if addr.starts_with("http://") || addr.starts_with("https://") {
        addr.to_string()
    } else {
        format!("http://{addr}")
    }
}

/// Probe documented health paths; true when HTTP 200 and envelope `ok: true`.
pub async fn probe_healthy(base_url: &str) -> bool {
    let base = base_url.trim_end_matches('/');
    for path in ["/v1/health", "/health"] {
        if probe_path(&format!("{base}{path}")).await {
            return true;
        }
    }
    false
}

async fn probe_path(url: &str) -> bool {
    let client = match reqwest::Client::builder().timeout(PROBE_TIMEOUT).build() {
        Ok(client) => client,
        Err(err) => {
            debug!("file-engine probe client build failed: {err}");
            return false;
        }
    };

    match client.get(url).send().await {
        Ok(response) if response.status().is_success() => match response.json::<FileEngineHealthEnvelope>().await {
            Ok(body) if body.ok => true,
            Ok(_) => {
                debug!("file-engine health at {url} returned ok=false");
                false
            }
            Err(err) => {
                debug!("file-engine health at {url} had unexpected body: {err}");
                false
            }
        },
        Ok(response) => {
            debug!(
                "file-engine health at {url} returned HTTP {}",
                response.status()
            );
            false
        }
        Err(err) => {
            debug!("file-engine health probe failed for {url}: {err}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Json, Router};
    use serde_json::json;
    use tokio::net::TcpListener;

    #[test]
    fn normalize_defaults_and_strips_url() {
        assert_eq!(normalize_file_engine_addr(None), DEFAULT_FILE_ENGINE_ADDR);
        assert_eq!(normalize_file_engine_addr(Some("")), DEFAULT_FILE_ENGINE_ADDR);
        assert_eq!(
            normalize_file_engine_addr(Some("http://127.0.0.1:9000/v1/health")),
            "127.0.0.1:9000"
        );
        assert_eq!(
            normalize_file_engine_addr(Some("127.0.0.1:8742")),
            "127.0.0.1:8742"
        );
    }

    #[test]
    fn base_url_adds_scheme() {
        assert_eq!(
            file_engine_base_url("127.0.0.1:8742"),
            "http://127.0.0.1:8742"
        );
        assert_eq!(
            file_engine_base_url("http://127.0.0.1:8742/"),
            "http://127.0.0.1:8742"
        );
    }

    async fn serve_fixed_health(ok: bool) -> String {
        let app = if ok {
            Router::new()
                .route(
                    "/v1/health",
                    get(|| async {
                        Json(json!({
                            "ok": true,
                            "data": { "service": "aloud-file-engine", "bufferMs": 10 }
                        }))
                    }),
                )
                .route(
                    "/health",
                    get(|| async {
                        Json(json!({
                            "ok": true,
                            "data": { "service": "aloud-file-engine", "bufferMs": 10 }
                        }))
                    }),
                )
        } else {
            Router::new().route(
                "/v1/health",
                get(|| async { Json(json!({ "ok": false, "data": {} })) }),
            )
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.ok();
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn probe_accepts_ok_envelope() {
        let base = serve_fixed_health(true).await;
        assert!(probe_healthy(&base).await);
    }

    #[tokio::test]
    async fn probe_rejects_ok_false_and_unreachable() {
        let base = serve_fixed_health(false).await;
        assert!(!probe_healthy(&base).await);
        assert!(!probe_healthy("http://127.0.0.1:1").await);
    }
}
