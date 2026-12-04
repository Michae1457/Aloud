//! Stable error codes from the cross-module contract (§6.3) plus engine-local rejects.

use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};

#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct EngineError {
    pub code: &'static str,
    pub message: String,
    pub status: u16,
}

impl EngineError {
    pub fn new(code: &'static str, message: impl Into<String>, status: u16) -> Self {
        Self {
            code,
            message: message.into(),
            status,
        }
    }

    pub fn stream_rejected() -> Self {
        Self::new(
            "STREAM_NOT_ALLOWED_IN_FILE_ENGINE",
            "文件引擎只接受你自己的本地或已挂载文件，不接收流媒体。",
            409,
        )
    }

    pub fn file_missing(message: impl Into<String>) -> Self {
        Self::new("FILE_MISSING", message, 404)
    }

    pub fn format_unsupported() -> Self {
        Self::new(
            "FORMAT_UNSUPPORTED",
            "这个格式还不能练，换一个能用的文件。",
            422,
        )
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new("ENGINE_CONFLICT", message, 409)
    }

    pub fn handoff_failed(message: impl Into<String>) -> Self {
        Self::new("ENGINE_HANDOFF_FAILED", message, 409)
    }

    pub fn analysis_pending() -> Self {
        Self::new("ANALYSIS_PENDING", "分析还没做完", 409)
    }

    pub fn analysis_failed() -> Self {
        Self::new("ANALYSIS_FAILED", "没能分析这首，先用普通双盘练习。", 422)
    }

    pub fn stems_unavailable() -> Self {
        Self::new("STEMS_UNAVAILABLE", "分轨没做成，先用普通双盘练习。", 422)
    }

    pub fn storage(message: impl Into<String>) -> Self {
        Self::new("ENGINE_HANDOFF_FAILED", message, 500)
    }

    pub fn status_code(&self) -> StatusCode {
        StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
    }

    pub fn json(&self) -> Json<Value> {
        Json(json!({
            "ok": false,
            "error": { "code": self.code, "message": self.message }
        }))
    }
}

impl From<sqlx::Error> for EngineError {
    fn from(value: sqlx::Error) -> Self {
        EngineError::storage(format!("本地库写入失败：{value}"))
    }
}

pub fn ok_json(data: Value) -> (StatusCode, Json<Value>) {
    (StatusCode::OK, Json(json!({ "ok": true, "data": data })))
}

pub fn err_tuple(err: &EngineError) -> (StatusCode, Json<Value>) {
    (err.status_code(), err.json())
}
