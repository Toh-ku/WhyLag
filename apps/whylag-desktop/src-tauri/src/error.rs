//! Structured error types returned by `WhyLag` desktop IPC commands.

use serde::Serialize;
use thiserror::Error;
use whylag_engine::EngineError;
use whylag_render::RenderError;
use whylag_schema::{ReportLocale, SchemaError};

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
    #[error("诊断分析失败：{}", format_engine_error(.0, ReportLocale::ZhCn))]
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

    /// Formats this error message in the requested [`ReportLocale`].
    #[must_use]
    pub fn display_localized(&self, locale: ReportLocale) -> String {
        if !locale.is_english() {
            return self.to_string();
        }
        match self {
            Self::NotFound(detail) => format!("File or history record not found: {detail}"),
            Self::InvalidInput(detail) => format!("Invalid argument: {detail}"),
            Self::Schema(err) => format!("Archive validation failed: {err}"),
            Self::Engine(err) => {
                format!(
                    "Diagnosis failed: {}",
                    format_engine_error(err, ReportLocale::EnUs)
                )
            }
            Self::Render(err) => format!("PNG card rendering failed: {err}"),
            Self::Io(err) => format!("Local file I/O failed: {err}"),
            Self::Json(err) => format!("Failed to parse local data: {err}"),
            Self::Internal(detail) => format!("Internal error: {detail}"),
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

/// Formats an [`EngineError`] with structured dirty-segment cleaning breakdown in `locale`.
#[must_use]
pub fn format_engine_error(err: &EngineError, locale: ReportLocale) -> String {
    let en = locale.is_english();
    match err {
        EngineError::InvalidArchive(schema_err) => {
            if en {
                format!("archive schema or privacy check failed: {schema_err}")
            } else {
                format!("回放包格式或脱敏校验失败：{schema_err}")
            }
        }
        EngineError::NoValidFrames => if en {
            "no valid game display frames captured (ensure the game is focused and not minimized, or relaunch as Administrator for elevated/anti-cheat games)"
        } else {
            "未捕获到有效的游戏显示帧（请确认游戏处于前台非最小化状态，或以管理员身份重启以适配提权/反作弊游戏）"
        }
        .to_owned(),
        EngineError::InsufficientEffectiveDuration {
            effective_secs,
            min_required_secs,
            breakdown,
        } => {
            let mut parts = Vec::new();
            if breakdown.trim_secs >= 0.05 {
                parts.push(if en {
                    format!("edge trim {:.1}s", breakdown.trim_secs)
                } else {
                    format!("首尾过渡 {:.1}s", breakdown.trim_secs)
                });
            }
            if breakdown.focus_loss_secs >= 0.05 {
                parts.push(if en {
                    format!("focus loss {:.1}s", breakdown.focus_loss_secs)
                } else {
                    format!("切屏失焦 {:.1}s", breakdown.focus_loss_secs)
                });
            }
            if breakdown.mode_switch_secs >= 0.05 {
                parts.push(if en {
                    format!("display/mode switch {:.1}s", breakdown.mode_switch_secs)
                } else {
                    format!("分辨率/呈现模式切换 {:.1}s", breakdown.mode_switch_secs)
                });
            }
            if breakdown.static_menu_secs >= 0.05 {
                parts.push(if en {
                    format!("low-FPS static menu {:.1}s", breakdown.static_menu_secs)
                } else {
                    format!("低帧静态加载 {:.1}s", breakdown.static_menu_secs)
                });
            }
            if breakdown.frame_gap_secs >= 0.05 {
                parts.push(if en {
                    format!("frame stream gap {:.1}s", breakdown.frame_gap_secs)
                } else {
                    format!("画面断流 {:.1}s", breakdown.frame_gap_secs)
                });
            }

            if en {
                let filter_summary = if parts.is_empty() {
                    String::new()
                } else {
                    format!(", filtered: {}", parts.join(", "))
                };
                format!(
                    "insufficient effective gameplay ({effective_secs:.1}s remaining, need at least {min_required_secs:.1}s; captured {:.1}s / {} frames{filter_summary}). Record 1-3 minutes of active gameplay before stopping",
                    breakdown.total_duration_secs, breakdown.total_frames
                )
            } else {
                let filter_summary = if parts.is_empty() {
                    String::new()
                } else {
                    format!("，已过滤：{}", parts.join("、"))
                };
                format!(
                    "有效游玩时长不足（剩余 {effective_secs:.1}s，至少需要 {min_required_secs:.1}s；原始录制 {:.1}s / {} 帧{filter_summary}）。建议切入实战画面后连续录制 1~3 分钟再按热键结束",
                    breakdown.total_duration_secs, breakdown.total_frames
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use whylag_engine::CleaningBreakdown;

    use super::*;

    #[test]
    fn formats_insufficient_duration_with_chinese_and_english_breakdown() {
        let err = DesktopError::Engine(EngineError::InsufficientEffectiveDuration {
            effective_secs: 4.5,
            min_required_secs: 15.0,
            breakdown: CleaningBreakdown {
                total_frames: 1500,
                total_duration_secs: 25.0,
                filtered_dirty_secs: 20.5,
                trim_secs: 3.0,
                focus_loss_secs: 17.5,
                mode_switch_secs: 0.0,
                static_menu_secs: 0.0,
                frame_gap_secs: 0.0,
            },
        });

        let zh = err.to_string();
        assert!(zh.contains("有效游玩时长不足"));
        assert!(zh.contains("原始录制 25.0s / 1500 帧"));
        assert!(zh.contains("首尾过渡 3.0s"));
        assert!(zh.contains("切屏失焦 17.5s"));
        assert!(!zh.contains("低帧静态加载"));

        let en = err.display_localized(ReportLocale::EnUs);
        assert!(en.contains("insufficient effective gameplay"));
        assert!(en.contains("captured 25.0s / 1500 frames"));
        assert!(en.contains("edge trim 3.0s"));
        assert!(en.contains("focus loss 17.5s"));
    }

    #[test]
    fn formats_no_valid_frames_in_chinese_and_english() {
        let err = DesktopError::Engine(EngineError::NoValidFrames);
        assert!(err.to_string().contains("未捕获到有效的游戏显示帧"));
        assert!(
            err.display_localized(ReportLocale::EnUs)
                .contains("no valid game display frames captured")
        );
    }
}
