//! Aloud desktop shell - Tauri application.
//!
//! The shell owns:
//! - Window management
//! - Native file/folder pickers
//! - Process lifetime of aloud-core, official playback, and mpv
//!
//! HARD CONSTRAINTS:
//! - The UI process must NOT hold keys, stream URLs, or absolute filesystem paths
//! - All sensitive operations go through aloud-core

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

use std::sync::Arc;
use tauri::Manager;
use tokio::sync::RwLock;
use tracing::{error, info};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use aloud_core::{Config, Server};

pub struct AppState {
    core_handle: RwLock<Option<tokio::task::JoinHandle<()>>>,
    core_addr: RwLock<Option<std::net::SocketAddr>>,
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
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::start_core,
            commands::stop_core,
            commands::get_core_url,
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
                if let Err(e) = start_core_service(&handle).await {
                    error!("Failed to start core service: {}", e);
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                info!("Window close requested");
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

async fn start_core_service(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let state = app.state::<AppState>();

    let config = Config::from_env();
    let bind_addr = config.bind_addr;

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
