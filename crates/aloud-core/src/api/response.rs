//! Helpers that map `ApiError` / `ErrorCode` onto real HTTP status codes.
//!
//! Peers must be able to trust non-2xx. Returning HTTP 200 with an error envelope
//! caused clients to treat hand-off failures as success.

use aloud_types::{ApiError, ApiResponse, ErrorCode};
use axum::http::StatusCode;
use axum::Json;

/// Success response with HTTP 200.
pub fn ok<T: serde::Serialize>(data: T) -> (StatusCode, Json<ApiResponse<T>>) {
    (StatusCode::OK, Json(ApiResponse::success(data)))
}

/// Error response using the status implied by `ErrorCode`.
pub fn err<T: serde::Serialize>(error: ApiError) -> (StatusCode, Json<ApiResponse<T>>) {
    let status = StatusCode::from_u16(error.code.http_status())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(ApiResponse::error(error)))
}

/// Error from a known code + message.
pub fn err_code<T: serde::Serialize>(
    code: ErrorCode,
    message: impl Into<String>,
) -> (StatusCode, Json<ApiResponse<T>>) {
    err(ApiError::new(code, message))
}
