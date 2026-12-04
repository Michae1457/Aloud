//! Catalog search and track info endpoints.

use aloud_types::{ApiResponse, CatalogSearchRequest, CatalogSearchResponse, OfficialTrack};
use axum::{
    extract::{Path, Query, State},
    Json,
};

use crate::state::AppState;

/// GET /v1/catalog/search
pub async fn search(
    State(state): State<AppState>,
    Query(params): Query<CatalogSearchRequest>,
) -> Json<ApiResponse<CatalogSearchResponse>> {
    match state
        .official
        .search(&params.query, params.limit, params.offset)
        .await
    {
        Ok(response) => Json(ApiResponse::success(response)),
        Err(e) => Json(ApiResponse::error(e)),
    }
}

/// GET /v1/catalog/track/:track_id
pub async fn get_track(
    State(state): State<AppState>,
    Path(track_id): Path<String>,
) -> Json<ApiResponse<OfficialTrack>> {
    match state.official.get_track(&track_id).await {
        Ok(track) => Json(ApiResponse::success(track)),
        Err(e) => Json(ApiResponse::error(e)),
    }
}
