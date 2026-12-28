//! Structured error types returned by `WhyLag` desktop IPC commands.

use serde::Serialize;
use thiserror::Error;
use whylag_engine::EngineError;
use whylag_render::RenderError;
use whylag_schema::SchemaError;

/// Error type returned across the Tauri IPC boundary.
#[derive(Debug, Error)]
pub enum DesktopError {
    /// Requested file or history entry could not be found.
    #[error("未找到指定文件或历史记录：{0}")]
    NotFound(String),

    /// Invalid user input or unsupported argument value.
    #[error("参数无效：{0}")]
    InvalidInput(String),

    /// Trace archive failed schema or privacy sanitization checks.
    #[error("回放包校验失败：{0}")]
    Schema(#[from] SchemaError),

    /// Offline diagnosis engine could not analyze the archive.
    #[error("诊断分析失败：{0}")]
    Engine(#[from] EngineError),

    /// Native PNG renderer failed to produce a share card.
    #[error("PNG 长图渲染失败：{0}")]
    Render(#[from] RenderError),

    /// Local store or filesystem I/O failure.
    #[error("本地文件读写失败：{0}")]
    Io(#[from] std::io::Error),

    /// JSON serialization or deserialization failure in local store.
    #[error("本地数据解析失败：{0}")]
    Json(#[from] serde_json::Error),

    /// Internal lock or platform integration error.
    #[error("内部状态异常：{0}")]
    Internal(String),
}

impl DesktopError {
    /// Returns a stable machine-readable error code for frontend branching.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "not_found",
            Self::InvalidInput(_) => "invalid_input",
            Self::Schema(_) => "schema_error",
            Self::Engine(_) => "engine_error",
            Self::Render(_) => "render_error",
            Self::Io(_) => "io_error",
            Self::Json(_) => "json_error",
            Self::Internal(_) => "internal_error",
        }
    }
}

#[derive(Serialize)]
struct SerializedError<'a> {
    code: &'a str,
    message: String,
}

impl Serialize for DesktopError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        SerializedError {
            code: self.code(),
            message: self.to_string(),
        }
        .serialize(serializer)
    }
}
