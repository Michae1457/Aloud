//! Catalog search, playlists, daily recommend, and lyrics (official ncm-cli path).

use aloud_types::{
    ApiResponse, CatalogSearchRequest, CatalogSearchResponse, DailyRecommendResponse, ErrorCode,
    OfficialTrack, PlaylistListResponse, PlaylistTracksResponse, TrackLyricsResponse,
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};

use super::response::{err, err_code, ok};
use crate::state::AppState;

/// GET /v1/catalog/search?q=
pub async fn search(
    State(state): State<AppState>,
    Query(params): Query<CatalogSearchRequest>,
) -> (StatusCode, Json<ApiResponse<CatalogSearchResponse>>) {
    let Some(query) = params.query_text() else {
        return err_code(
            ErrorCode::CatalogNoResults,
            "Search query `q` is required",
        );
    };

    match state
        .official
        .search(query, params.limit, params.offset)
        .await
    {
        Ok(response) => ok(response),
        Err(e) => err(e),
    }
}

/// GET /v1/catalog/track/:track_id (legacy singular path).
pub async fn get_track(
    State(state): State<AppState>,
    Path(track_id): Path<String>,
) -> (StatusCode, Json<ApiResponse<OfficialTrack>>) {
    get_track_by_id(state, track_id).await
}

/// GET /v1/catalog/tracks/:official_id (design path).
pub async fn get_tracks_by_id(
    State(state): State<AppState>,
    Path(official_id): Path<String>,
) -> (StatusCode, Json<ApiResponse<OfficialTrack>>) {
    get_track_by_id(state, official_id).await
}

/// GET /v1/catalog/tracks/:official_id/lyrics
pub async fn get_track_lyrics(
    State(state): State<AppState>,
    Path(official_id): Path<String>,
) -> (StatusCode, Json<ApiResponse<TrackLyricsResponse>>) {
    match state.official.track_lyrics(&official_id).await {
        Ok(lyrics) => ok(lyrics),
        Err(e) => err(e),
    }
}

/// GET /v1/catalog/playlists — user created + collected (official shell only).
pub async fn list_playlists(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<PlaylistListResponse>>) {
    match state.official.list_playlists().await {
        Ok(response) => ok(response),
        Err(e) => err(e),
    }
}

/// GET /v1/catalog/playlists/:id — playlist tracks with playability.
pub async fn get_playlist_tracks(
    State(state): State<AppState>,
    Path(playlist_id): Path<String>,
) -> (StatusCode, Json<ApiResponse<PlaylistTracksResponse>>) {
    match state.official.playlist_tracks(&playlist_id).await {
        Ok(response) => ok(response),
        Err(e) => err(e),
    }
}

/// GET /v1/catalog/daily-recommend
pub async fn daily_recommend(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<DailyRecommendResponse>>) {
    match state.official.daily_recommend().await {
        Ok(response) => ok(response),
        Err(e) => err(e),
    }
}

async fn get_track_by_id(
    state: AppState,
    official_id: String,
) -> (StatusCode, Json<ApiResponse<OfficialTrack>>) {
    match state.official.get_track(&official_id).await {
        Ok(track) => ok(track),
        Err(e) => err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::state::AppState;

    #[tokio::test]
    async fn search_without_login_is_non_2xx_not_empty_hits() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");

        let params = CatalogSearchRequest {
            q: Some("test".into()),
            query: None,
            limit: 20,
            offset: 0,
        };
        let (status, Json(body)) = search(State(state), Query(params)).await;
        assert!(
            !status.is_success(),
            "expected non-2xx auth failure, got {status} body={body:?}"
        );
        assert!(!body.success);
        let err = body.error.expect("error");
        assert!(
            matches!(
                err.code,
                ErrorCode::AuthNotLoggedIn
                    | ErrorCode::AuthCredentialsMissing
                    | ErrorCode::AuthKeychainUnavailable
                    | ErrorCode::CatalogServiceUnavailable
            ),
            "unexpected code {:?}",
            err.code
        );
    }

    #[tokio::test]
    async fn search_requires_q() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        let params = CatalogSearchRequest {
            q: None,
            query: None,
            limit: 20,
            offset: 0,
        };
        let (status, Json(body)) = search(State(state), Query(params)).await;
        assert!(!status.is_success());
        assert_eq!(body.error.unwrap().code, ErrorCode::CatalogNoResults);
    }

    #[tokio::test]
    async fn playlists_without_login_is_non_2xx_not_empty_list() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");
        let (status, Json(body)) = list_playlists(State(state)).await;
        assert!(!status.is_success());
        assert!(!body.success);
        assert!(
            matches!(
                body.error.expect("err").code,
                ErrorCode::AuthNotLoggedIn
                    | ErrorCode::AuthCredentialsMissing
                    | ErrorCode::AuthKeychainUnavailable
                    | ErrorCode::CatalogServiceUnavailable
            )
        );
    }

    #[tokio::test]
    async fn daily_recommend_without_login_is_non_2xx() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");
        let (status, Json(body)) = daily_recommend(State(state)).await;
        assert!(!status.is_success());
        assert!(!body.success);
    }

    #[tokio::test]
    async fn lyrics_without_login_is_non_2xx() {
        let config = Config::for_testing();
        let state = AppState::new(config).await.expect("state");
        state.initialize().await.expect("init");
        let (status, Json(body)) =
            get_track_lyrics(State(state), Path("a".repeat(32))).await;
        assert!(!status.is_success());
        assert!(!body.success);
    }
}
