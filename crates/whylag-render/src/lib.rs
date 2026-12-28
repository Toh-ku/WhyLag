//! Native DPI-independent PNG diagnosis card renderer for `WhyLag`.
//!
//! Renders sanitized [`whylag_schema::DiagnosisReport`] structures via an internal SVG layout
//! engine and `resvg`, remaining 100% platform-independent and free of `unsafe` code.

pub mod error;
pub mod layout;

pub use error::RenderError;
pub use layout::{CARD_LOGICAL_WIDTH, build_diagnosis_svg, escape_xml, wrap_text};

use std::path::PathBuf;

use resvg as _;
use whylag_schema::DiagnosisReport;

/// Default cross-platform font fallback stack prioritizing Windows `Microsoft YaHei UI`
/// for crisp CJK + Latin typography without bloating the binary with embedded font files.
pub const DEFAULT_FONT_FAMILY: &str = "Microsoft YaHei UI, Microsoft YaHei, PingFang SC, Noto Sans CJK SC, SimHei, Segoe UI, sans-serif";

/// Configuration options controlling diagnosis card rendering.
#[derive(Debug, Clone)]
pub struct RenderConfig {
    /// Rasterization scale factor (`2.0` outputs a crisp `1840 px` wide `HiDPI` PNG).
    pub scale: f32,
    /// CSS `font-family` fallback chain applied to SVG text nodes.
    pub font_family: String,
    /// Optional extra `.ttf` / `.otf` / `.ttc` font files loaded in addition to system fonts.
    pub extra_font_paths: Vec<PathBuf>,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            scale: 2.0,
            font_family: DEFAULT_FONT_FAMILY.to_owned(),
            extra_font_paths: Vec::new(),
        }
    }
}

/// Renders a sanitized [`DiagnosisReport`] to an SVG string using `config`.
///
/// # Errors
///
/// Returns [`RenderError::UnsanitizedContent`] if any report field leaks a personal path.
pub fn render_report_to_svg(
    report: &DiagnosisReport,
    config: &RenderConfig,
) -> Result<String, RenderError> {
    let (svg, _, _) = build_diagnosis_svg(report, &config.font_family)?;
    Ok(svg)
}
