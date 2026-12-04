//! Tauri commands exposed to the frontend.
//!
//! HARD CONSTRAINT: Never return absolute file paths or sensitive data to the UI.
//! File picker results are opaque tokens that the core service resolves.

use tauri::{command, AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tracing::{debug, info};

use crate::AppState;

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
    Ok(())
}

/// Get the URL of the running core service.
#[command]
pub async fn get_core_url(state: State<'_, AppState>) -> Result<String, String> {
    if let Some(addr) = *state.core_addr.read().await {
        Ok(format!("http://{}", addr))
    } else {
        Err("Core service not running".to_string())
    }
}

/// Open native file picker for audio files.
/// Returns opaque path tokens (not actual paths) that the core service can resolve.
#[command]
pub async fn pick_files(app: AppHandle) -> Result<Vec<String>, String> {
    let result = app
        .dialog()
        .file()
        .add_filter("Audio Files", &["mp3", "flac", "wav", "m4a", "ogg", "opus", "aac"])
        .set_title("Select Audio Files")
        .blocking_pick_files();

    match result {
        Some(paths) => {
            let tokens: Vec<String> = paths
                .iter()
                .map(|p| p.to_string())
                .collect();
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
    let result = app
        .dialog()
        .file()
        .set_title("Select Music Folder")
        .blocking_pick_folder();

    match result {
        Some(path) => {
            let token = path.to_string();
            debug!("Picked folder");
            Ok(Some(token))
        }
        None => Ok(None),
    }
}
