//! Library management endpoints.

use aloud_types::{
    ApiError, ApiResponse, Asset, AssetList, AssetQuery, EmptyResponse, ErrorCode,
    ImportFilesRequest, ImportFolderRequest, ImportJob, MatchCandidate, ResolveMatchRequest,
    ResolveSourceRequest, ResolvedSource,
};
use axum::{
    extract::{Path, Query, State},
    Json,
};
use std::path::PathBuf;
use uuid::Uuid;

use crate::state::AppState;

/// POST /v1/library/import-files
pub async fn import_files(
    State(state): State<AppState>,
    Json(request): Json<ImportFilesRequest>,
) -> Json<ApiResponse<ImportJob>> {
    if request.path_tokens.is_empty() {
        return Json(ApiResponse::error(ApiError::new(
            ErrorCode::LibraryInvalidPath,
            "No files provided",
        )));
    }

    let path = PathBuf::from(&request.path_tokens[0]);

    match state.library.import.import_file(&path).await {
        Ok(job) => Json(ApiResponse::success(job)),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// POST /v1/library/import-folder
pub async fn import_folder(
    State(state): State<AppState>,
    Json(request): Json<ImportFolderRequest>,
) -> Json<ApiResponse<ImportJob>> {
    let path = PathBuf::from(&request.path_token);

    match state
        .library
        .import
        .import_folder(&path, request.recursive)
        .await
    {
        Ok(job) => Json(ApiResponse::success(job)),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// GET /v1/library/assets
pub async fn list_assets(
    State(state): State<AppState>,
    Query(query): Query<AssetQuery>,
) -> Json<ApiResponse<AssetList>> {
    match state.db.list_assets(&query).await {
        Ok(list) => Json(ApiResponse::success(list)),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// GET /v1/library/assets/:asset_id
pub async fn get_asset(
    State(state): State<AppState>,
    Path(asset_id): Path<Uuid>,
) -> Json<ApiResponse<Asset>> {
    match state.db.get_asset(asset_id).await {
        Ok(Some(asset)) => Json(ApiResponse::success(asset)),
        Ok(None) => Json(ApiResponse::error(ApiError::new(
            ErrorCode::LibraryAssetNotFound,
            format!("Asset not found: {}", asset_id),
        ))),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// DELETE /v1/library/assets/:asset_id
pub async fn delete_asset(
    State(state): State<AppState>,
    Path(asset_id): Path<Uuid>,
) -> Json<ApiResponse<EmptyResponse>> {
    match state.db.delete_asset(asset_id).await {
        Ok(true) => Json(ApiResponse::success(EmptyResponse {})),
        Ok(false) => Json(ApiResponse::error(ApiError::new(
            ErrorCode::LibraryAssetNotFound,
            format!("Asset not found: {}", asset_id),
        ))),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// GET /v1/library/matches
pub async fn list_matches(
    State(state): State<AppState>,
    Query(params): Query<ListMatchesParams>,
) -> Json<ApiResponse<Vec<MatchCandidate>>> {
    let asset_id = match params.asset_id {
        Some(id) => id,
        None => {
            return Json(ApiResponse::error(ApiError::new(
                ErrorCode::LibraryInvalidPath,
                "asset_id query parameter required",
            )));
        }
    };

    match state.library.matcher.get_pending_matches(asset_id).await {
        Ok(matches) => Json(ApiResponse::success(matches)),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct ListMatchesParams {
    pub asset_id: Option<Uuid>,
}

/// POST /v1/library/matches/resolve
pub async fn resolve_match(
    State(state): State<AppState>,
    Json(request): Json<ResolveMatchRequest>,
) -> Json<ApiResponse<MatchCandidate>> {
    let result = if request.confirm {
        state.library.matcher.confirm_match(request.match_id).await
    } else {
        state.library.matcher.reject_match(request.match_id).await
    };

    match result {
        Ok(m) => Json(ApiResponse::success(m)),
        Err(e) => Json(ApiResponse::error(e.into())),
    }
}

/// POST /v1/library/resolve
pub async fn resolve_source(
    State(state): State<AppState>,
    Json(request): Json<ResolveSourceRequest>,
) -> Json<ApiResponse<ResolvedSource>> {
    match state.official.get_track(&request.track_id).await {
        Ok(track) => match state.library.matcher.resolve_source(&track).await {
            Ok(resolved) => Json(ApiResponse::success(resolved)),
            Err(e) => Json(ApiResponse::error(e.into())),
        },
        Err(e) => {
            let resolved = ResolvedSource {
                official_track: None,
                local_asset: None,
                can_handoff_to_file: false,
                pending_matches: vec![],
            };
            Json(ApiResponse::success(resolved))
        }
    }
}
