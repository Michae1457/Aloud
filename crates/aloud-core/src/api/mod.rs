//! HTTP API routes - all endpoints under /v1.

pub mod auth;
pub mod catalog;
pub mod health;
pub mod library;
pub mod official_player;
pub mod playback;
pub mod platform;
pub mod response;

use axum::{
    routing::{get, post},
    Router,
};

use crate::state::AppState;

/// API routes that still carry `AppState`.
///
/// `Server` adds `/ws` and then calls `with_state`. Applying state here would
/// make the WebSocket route's `State<AppState>` extractor fail to type-check.
pub fn create_router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health::health_check))
        .nest("/v1", v1_routes())
}

/// V1 API routes.
fn v1_routes() -> Router<AppState> {
    Router::new()
        // Health
        .route("/health", get(health::health_check))
        // Auth
        .route("/auth/status", get(auth::status))
        .route("/auth/login/start", post(auth::login_start))
        .route("/auth/login/wait", get(auth::login_wait))
        .route("/auth/logout", post(auth::logout))
        // Localhost-only AppID/PrivateKey keychain provision + re-probe
        .route("/auth/credentials", post(auth::configure_credentials))
        .route("/auth/credentials/probe", post(auth::probe_credentials))
        // Platform slots (placeholder)
        .route("/platform/slots", get(platform::list_slots))
        // Catalog (official ncm-cli)
        .route("/catalog/search", get(catalog::search))
        .route("/catalog/track/:track_id", get(catalog::get_track))
        .route("/catalog/tracks/:official_id", get(catalog::get_tracks_by_id))
        .route(
            "/catalog/tracks/:official_id/lyrics",
            get(catalog::get_track_lyrics),
        )
        .route("/catalog/playlists", get(catalog::list_playlists))
        .route(
            "/catalog/playlists/:playlist_id",
            get(catalog::get_playlist_tracks),
        )
        .route("/catalog/daily-recommend", get(catalog::daily_recommend))
        // Official player
        .route("/official-player/play", post(official_player::play))
        .route("/official-player/pause", post(official_player::pause))
        .route("/official-player/resume", post(official_player::resume))
        .route("/official-player/stop", post(official_player::stop))
        .route("/official-player/seek", post(official_player::seek))
        .route("/official-player/next", post(official_player::next))
        .route("/official-player/previous", post(official_player::previous))
        .route("/official-player/volume", post(official_player::volume))
        .route("/official-player/state", get(official_player::state))
        .route("/official-player/queue", get(official_player::queue))
        .route("/official-player/queue", post(official_player::queue_replace))
        .route(
            "/official-player/queue/:queue_id",
            axum::routing::delete(official_player::queue_remove),
        )
        .route("/official-player/queue/add", post(official_player::queue_add))
        .route("/official-player/queue/clear", post(official_player::queue_clear))
        // Library
        .route("/library/import-files", post(library::import_files))
        .route("/library/import-folder", post(library::import_folder))
        .route("/library/assets", get(library::list_assets))
        .route("/library/assets/:asset_id", get(library::get_asset))
        .route("/library/assets/:asset_id", axum::routing::delete(library::delete_asset))
        .route("/library/matches", get(library::list_matches))
        .route("/library/matches/resolve", post(library::resolve_match))
        .route("/library/resolve", post(library::resolve_source))
        // Playback layer & hand-off
        .route("/playback/layer", get(playback::layer_state))
        .route("/playback/hand-off/to-file", post(playback::handoff_to_file))
        .route("/playback/hand-off/to-official", post(playback::handoff_to_official))
}
