//! Aloud desktop shell - Tauri application.
//!
//! The shell owns:
//! - Window management
//! - Native file/folder pickers
//! - Process lifetime of aloud-core, the bundled file dual-deck process, and mpv
//!
//! HARD CONSTRAINTS:
//! - The UI process must NOT hold keys, stream URLs, or absolute filesystem paths
//! - All sensitive operations go through aloud-core

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod file_engine;

use std::sync::Mutex;
use tauri::Manager;
use tokio::sync::Notify;
use tokio::sync::RwLock;
use tracing::{error, info};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use aloud_core::{Config, Server};

pub struct AppState {
    core_handle: RwLock<Option<tokio::task::JoinHandle<()>>>,
    core_addr: RwLock<Option<std::net::SocketAddr>>,
    /// Child we spawned. Empty when an existing listener was reused.
    file_engine: Mutex<Option<std::process::Child>>,
    /// `http://localhost:port` the packaged webview should call.
    file_engine_url: Mutex<Option<String>>,
    file_engine_ready: Notify,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,aloud=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    info!("Starting Aloud v{}", env!("CARGO_PKG_VERSION"));

    let app_state = AppState {
        core_handle: RwLock::new(None),
        core_addr: RwLock::new(None),
        file_engine: Mutex::new(None),
        file_engine_url: Mutex::new(None),
        file_engine_ready: Notify::new(),
    };

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::start_core,
            commands::stop_core,
            commands::get_core_url,
            commands::get_file_engine_url,
            commands::playback_layer,
            commands::handoff_to_file,
            commands::handoff_to_official,
            commands::official_player,
            commands::pick_files,
            commands::pick_folder,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let preferred = file_engine::normalize_bind_addr(
                    std::env::var("ALOUD_FILE_ENGINE_ADDR").ok().as_deref(),
                );
                // Choose the desk port before core starts so core probes the
                // same process the webview will call.
                let bind = file_engine::select_bind_addr(&preferred).await;
                publish_file_engine_url(&handle, &bind);
                if let Err(e) = start_core_service(&handle, &bind).await {
                    error!("Failed to start core service: {}", e);
                }
                // Failure here must not take down core or the official path.
                if let Err(err) = start_file_engine(&handle, &bind).await {
                    error!("{err}");
                }
            });
            Ok(())
        })
        .on_window_event(|_window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                info!("Window close requested");
            }
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            stop_file_engine(app_handle);
        }
    });
}

fn publish_file_engine_url(app: &tauri::AppHandle, bind_addr: &str) {
    let url = file_engine::webview_http_url(bind_addr);
    let state = app.state::<AppState>();
    {
        let mut guard = state
            .file_engine_url
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        *guard = Some(url);
    }
    state.file_engine_ready.notify_waiters();
}

async fn start_core_service(
    app: &tauri::AppHandle,
    file_engine_addr: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let state = app.state::<AppState>();

    let mut config = Config::from_env();
    config.file_engine_addr = file_engine_addr.to_string();

    let server = Server::new(config).await?;
    let actual_addr = server.bind_addr();

    let handle = tokio::spawn(async move {
        if let Err(e) = server.run().await {
            error!("Core service error: {}", e);
        }
    });

    *state.core_handle.write().await = Some(handle);
    *state.core_addr.write().await = Some(actual_addr);

    info!("Core service started on http://{}", actual_addr);

    Ok(())
}

async fn start_file_engine(app: &tauri::AppHandle, bind_addr: &str) -> Result<(), String> {
    let support = app
        .path()
        .app_data_dir()
        .map_err(|_| file_engine::DATA_DIR_FAILED.to_string())?;
    std::fs::create_dir_all(&support).map_err(|_| file_engine::DATA_DIR_FAILED.to_string())?;

    let mut extra_dirs = Vec::new();
    if let Ok(dir) = app.path().executable_dir() {
        extra_dirs.push(dir);
    }
    if let Ok(dir) = app.path().resource_dir() {
        extra_dirs.push(dir);
    }
    let binary = file_engine::locate_engine_binary(&extra_dirs)
        .ok_or_else(|| file_engine::BIN_MISSING.to_string())?;

    let core_url = {
        let state = app.state::<AppState>();
        let guard = state.core_addr.read().await;
        guard.as_ref().copied().map(file_engine::core_http_url)
    };
    let plan = file_engine::LaunchPlan {
        binary,
        db_path: file_engine::engine_db_path(&support),
        work_dir: support,
        bind_addr: bind_addr.to_string(),
        core_url,
        nolan_base: file_engine::choose_nolan_base([
            std::env::var("ALOUD_NOLAN_BASE").ok(),
            std::env::var("NEXT_PUBLIC_LISTEN_URL").ok(),
        ]),
        log_file: None,
    };
    let state = app.state::<AppState>();
    file_engine::ensure_running(&plan, &state.file_engine).await
}

fn stop_file_engine(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    let mut slot = state
        .file_engine
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    if let Some(mut child) = slot.take() {
        file_engine::stop_child(&mut child);
    }
}
