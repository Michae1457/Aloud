//! Tauri commands exposed to the frontend.
//!
//! HARD CONSTRAINT: Never return absolute file paths or sensitive data to the UI.
//! File picker results are opaque tokens that the core service resolves.
//!
//! Playback / layer control for the Quiet Room shell goes through aloud-core's
//! existing `/v1` HTTP surface (official-player + playback hand-off). These
//! commands are a thin IPC bridge so the webview can discover the core URL and
//! optionally invoke the same contracts without inventing unofficial APIs.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use serde_json::Value;
use tauri::{command, AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tracing::{debug, info};

use crate::AppState;

/// One native panel at a time. A second click while the sheet is up must not
/// start another dialog behind it.
static PICK_BUSY: AtomicBool = AtomicBool::new(false);

struct PickGuard;

impl PickGuard {
    fn try_begin() -> Option<Self> {
        if PICK_BUSY.swap(true, Ordering::SeqCst) {
            None
        } else {
            Some(Self)
        }
    }
}

impl Drop for PickGuard {
    fn drop(&mut self) {
        PICK_BUSY.store(false, Ordering::SeqCst);
    }
}

fn shell_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    app.get_webview_window("main")
        .or_else(|| app.webview_windows().into_values().next())
}

/// Start the aloud-core service.
#[command]
pub async fn start_core(state: State<'_, AppState>) -> Result<String, String> {
    if let Some(addr) = *state.core_addr.read().await {
        return Ok(format!("http://{}", addr));
    }
    Err("Core service not started".to_string())
}

/// Stop the aloud-core service.
#[command]
pub async fn stop_core(state: State<'_, AppState>) -> Result<(), String> {
    if let Some(handle) = state.core_handle.write().await.take() {
        handle.abort();
        info!("Core service stopped");
    }
    *state.core_addr.write().await = None;
    {
        let mut guard = state
            .core_start_failed
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        *guard = true;
    }
    state.core_ready.notify_waiters();
    Ok(())
}

/// Get the URL of the running core service.
///
/// Uses `localhost` so the packaged WKWebView can fetch it (numeric
/// `127.0.0.1` is treated as mixed content from `tauri://localhost`).
/// Waits briefly for bind-first publish so cold start does not fall back to a
/// stale default port in the webview.
#[command]
pub async fn get_core_url(state: State<'_, AppState>) -> Result<String, String> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let notified = state.core_ready.notified();
        if let Some(addr) = *state.core_addr.read().await {
            return Ok(core_webview_url(addr));
        }
        let failed = *state
            .core_start_failed
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        if failed {
            return Err("Core service not running".to_string());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("Core service not running".to_string());
        }
        let _ = tokio::time::timeout_at(deadline, notified).await;
    }
}

fn core_webview_url(addr: std::net::SocketAddr) -> String {
    format!("http://localhost:{}", addr.port())
}

/// `http://localhost:port` for the practice desk. The packaged webview cannot
/// use the numeric loopback address, so this is not `get_core_url`'s shape.
#[command]
pub async fn get_file_engine_url(state: State<'_, AppState>) -> Result<String, String> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        // Subscribe before reading so a publish between the read and the wait
        // is not lost.
        let notified = state.file_engine_ready.notified();
        if let Some(url) = state
            .file_engine_url
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
        {
            return Ok(url);
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("file-engine url unavailable".into());
        }
        let _ = tokio::time::timeout_at(deadline, notified).await;
    }
}

/// GET /v1/playback/layer — active playback layer (official | file | none).
#[command]
pub async fn playback_layer(state: State<'_, AppState>) -> Result<Value, String> {
    core_get(&state, "/v1/playback/layer").await
}

/// POST /v1/playback/hand-off/to-file — switch exclusive output to the file engine.
/// Body must include `assetId` (local library asset). Never send streaming URLs.
#[command]
pub async fn handoff_to_file(state: State<'_, AppState>, body: Value) -> Result<Value, String> {
    core_post(&state, "/v1/playback/hand-off/to-file", body).await
}

/// POST /v1/playback/hand-off/to-official — switch exclusive output to official/mpv.
#[command]
pub async fn handoff_to_official(state: State<'_, AppState>, body: Value) -> Result<Value, String> {
    core_post(&state, "/v1/playback/hand-off/to-official", body).await
}

/// Official Quiet Room player controls — proxy Hayden's `/v1/official-player/*`.
#[command]
pub async fn official_player(
    state: State<'_, AppState>,
    action: String,
    body: Option<Value>,
) -> Result<Value, String> {
    let path = match action.as_str() {
        "state" => return core_get(&state, "/v1/official-player/state").await,
        "queue" => return core_get(&state, "/v1/official-player/queue").await,
        "play" => "/v1/official-player/play",
        "pause" => "/v1/official-player/pause",
        "resume" => "/v1/official-player/resume",
        "stop" => "/v1/official-player/stop",
        "seek" => "/v1/official-player/seek",
        "volume" => "/v1/official-player/volume",
        "queue_add" => "/v1/official-player/queue/add",
        "queue_clear" => "/v1/official-player/queue/clear",
        other => return Err(format!("Unknown official-player action: {other}")),
    };
    core_post(
        &state,
        path,
        body.unwrap_or(Value::Object(Default::default())),
    )
    .await
}

/// Open native file picker for audio files.
/// Returns opaque path tokens (not actual paths) that the core service can resolve.
///
/// The panel is a sheet on the shell window. In the packaged app, leaving the
/// parent unset lets AppKit attach that sheet to whichever `NSWindow` it finds
/// first — often not the visible webview — so the dialog never appears while
/// the click still returns. Name the window, and don't block the main thread
/// with `blocking_pick_*` (that freezes the event loop the sheet needs).
#[command]
pub async fn pick_files(app: AppHandle) -> Result<Vec<String>, String> {
    let Some(_guard) = PickGuard::try_begin() else {
        return Ok(vec![]);
    };
    let window =
        shell_window(&app).ok_or_else(|| "主窗口还没准备好，稍后再选文件。".to_string())?;
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();

    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter(
            "Audio Files",
            &["mp3", "flac", "wav", "m4a", "ogg", "opus", "aac"],
        )
        .set_title("Select Audio Files")
        .set_parent(&window)
        .pick_files(move |paths| {
            let _ = tx.send(paths);
        });

    let paths = rx.await.map_err(|_| "文件选择没有完成。".to_string())?;
    match paths {
        Some(paths) => {
            let tokens: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
            debug!("Picked {} files", tokens.len());
            Ok(tokens)
        }
        None => Ok(vec![]),
    }
}

/// Open native folder picker.
/// Returns an opaque path token that the core service can resolve.
#[command]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    let Some(_guard) = PickGuard::try_begin() else {
        return Ok(None);
    };
    let window =
        shell_window(&app).ok_or_else(|| "主窗口还没准备好，稍后再选文件。".to_string())?;
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();

    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Select Music Folder")
        .set_parent(&window)
        .pick_folder(move |path| {
            let _ = tx.send(path);
        });

    let path = rx.await.map_err(|_| "文件选择没有完成。".to_string())?;
    match path {
        Some(path) => {
            debug!("Picked folder");
            Ok(Some(path.to_string()))
        }
        None => Ok(None),
    }
}

async fn core_base(state: &State<'_, AppState>) -> Result<String, String> {
    if let Some(addr) = *state.core_addr.read().await {
        // Shell-side IPC can use the numeric loopback; either works on the host.
        Ok(format!("http://{}", addr))
    } else {
        Err("Core service not running".to_string())
    }
}

async fn core_get(state: &State<'_, AppState>, path: &str) -> Result<Value, String> {
    let url = format!("{}{}", core_base(state).await?, path);
    let response = reqwest::get(&url)
        .await
        .map_err(|e| format!("Core GET {path} failed: {e}"))?;
    response
        .json::<Value>()
        .await
        .map_err(|e| format!("Core GET {path} decode failed: {e}"))
}

async fn core_post(state: &State<'_, AppState>, path: &str, body: Value) -> Result<Value, String> {
    let url = format!("{}{}", core_base(state).await?, path);
    let client = reqwest::Client::new();
    let response = client
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Core POST {path} failed: {e}"))?;
    response
        .json::<Value>()
        .await
        .map_err(|e| format!("Core POST {path} decode failed: {e}"))
}

/// Shape returned to the UI for core readiness checks (no secrets).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreInfo {
    pub url: String,
    pub api_base: String,
}

#[cfg(test)]
mod tests {
    use super::PickGuard;

    #[test]
    fn pick_guard_rejects_a_second_dialog() {
        let first = PickGuard::try_begin().expect("first dialog");
        assert!(
            PickGuard::try_begin().is_none(),
            "a second panel must not open"
        );
        drop(first);
        let second = PickGuard::try_begin().expect("dialog after the first closed");
        drop(second);
    }
}
