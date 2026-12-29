//! Native DPI-independent PNG diagnosis card renderer for `WhyLag`.
//!
//! Renders sanitized [`whylag_schema::DiagnosisReport`] structures via an internal SVG layout
//! engine and `resvg`, remaining 100% platform-independent and free of `unsafe` code.

pub mod error;
pub mod layout;

pub use error::RenderError;
pub use layout::{CARD_LOGICAL_WIDTH, build_diagnosis_svg, escape_xml, wrap_text};

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use resvg::{tiny_skia, usvg};
use whylag_schema::{DiagnosisReport, ReportLocale};

/// Default cross-platform font fallback stack prioritizing Windows `Microsoft YaHei UI`
/// for crisp CJK + Latin typography without bloating the binary with embedded font files.
pub const DEFAULT_FONT_FAMILY: &str = "Microsoft YaHei UI, Microsoft YaHei, PingFang SC, Noto Sans CJK SC, SimHei, Segoe UI, sans-serif";

/// Default Latin-first font fallback stack used for English (`en-US`) diagnosis cards while
/// retaining CJK fallbacks so localized game titles never render as missing glyphs.
pub const DEFAULT_FONT_FAMILY_EN: &str =
    "Segoe UI, Inter, Arial, Microsoft YaHei UI, PingFang SC, Noto Sans CJK SC, sans-serif";

const PREFERRED_SANS_FAMILIES_ZH: [&str; 6] = [
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "PingFang SC",
    "Noto Sans CJK SC",
    "SimHei",
    "Segoe UI",
];

const PREFERRED_SANS_FAMILIES_EN: [&str; 6] = [
    "Segoe UI",
    "Arial",
    "DejaVu Sans",
    "Microsoft YaHei UI",
    "PingFang SC",
    "Noto Sans CJK SC",
];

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

/// Output of rasterizing a [`DiagnosisReport`] into PNG bytes.
#[derive(Debug, Clone)]
pub struct RenderedPng {
    /// Encoded PNG image bytes.
    pub bytes: Vec<u8>,
    /// Output image width in physical pixels.
    pub width: u32,
    /// Output image height in physical pixels.
    pub height: u32,
}

fn effective_font_family<'a>(report: &DiagnosisReport, config: &'a RenderConfig) -> &'a str {
    if report.locale.is_english() && config.font_family == DEFAULT_FONT_FAMILY {
        DEFAULT_FONT_FAMILY_EN
    } else {
        &config.font_family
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
    let font_family = effective_font_family(report, config);
    let (svg, _, _) = build_diagnosis_svg(report, font_family)?;
    Ok(svg)
}

/// Renders a sanitized [`DiagnosisReport`] into a `HiDPI` PNG byte buffer via `resvg`.
///
/// # Errors
///
/// Returns [`RenderError`] if privacy validation fails, `scale` is outside `0.5..=4.0`,
/// no system/extra fonts are available, or SVG parsing / PNG encoding fails.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn render_report_to_png(
    report: &DiagnosisReport,
    config: &RenderConfig,
) -> Result<RenderedPng, RenderError> {
    if !config.scale.is_finite() || !(0.5..=4.0).contains(&config.scale) {
        return Err(RenderError::InvalidScale {
            scale: config.scale,
        });
    }

    let font_family = effective_font_family(report, config);
    let (svg, logical_w, logical_h) = build_diagnosis_svg(report, font_family)?;
    let fontdb = load_font_database(&config.extra_font_paths)?;

    let primary_family = pick_primary_sans_family(&fontdb, report.locale)
        .unwrap_or("sans-serif")
        .to_owned();

    let options = usvg::Options {
        fontdb,
        font_family: primary_family,
        ..usvg::Options::default()
    };

    let tree =
        usvg::Tree::from_str(&svg, &options).map_err(|e| RenderError::SvgParse(e.to_string()))?;

    let width = (logical_w * config.scale).ceil().max(1.0) as u32;
    let height = (logical_h * config.scale).ceil().max(1.0) as u32;

    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or(RenderError::PixmapAllocation { width, height })?;

    let transform = tiny_skia::Transform::from_scale(config.scale, config.scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let bytes = pixmap
        .encode_png()
        .map_err(|e| RenderError::PngEncode(e.to_string()))?;

    Ok(RenderedPng {
        bytes,
        width,
        height,
    })
}

/// Renders a sanitized [`DiagnosisReport`] and writes the resulting PNG directly to `path`.
///
/// # Errors
///
/// Returns [`RenderError`] on rendering failure or filesystem I/O error.
pub fn render_report_to_png_file(
    report: &DiagnosisReport,
    config: &RenderConfig,
    path: impl AsRef<Path>,
) -> Result<RenderedPng, RenderError> {
    let rendered = render_report_to_png(report, config)?;
    let path_ref = path.as_ref();
    if let Some(parent) = path_ref.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(path_ref, &rendered.bytes)?;
    Ok(rendered)
}

fn load_font_database(
    extra_font_paths: &[PathBuf],
) -> Result<Arc<usvg::fontdb::Database>, RenderError> {
    static SYSTEM_FONTDB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();

    if extra_font_paths.is_empty() {
        let db = SYSTEM_FONTDB.get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            configure_generic_sans(&mut db);
            Arc::new(db)
        });
        if db.is_empty() {
            return Err(RenderError::NoFontsAvailable);
        }
        return Ok(Arc::clone(db));
    }

    let mut db = usvg::fontdb::Database::new();
    for path in extra_font_paths {
        db.load_font_file(path).map_err(|e| RenderError::FontLoad {
            path: path.display().to_string(),
            message: e.to_string(),
        })?;
    }
    db.load_system_fonts();
    configure_generic_sans(&mut db);
    if db.is_empty() {
        return Err(RenderError::NoFontsAvailable);
    }
    Ok(Arc::new(db))
}

fn configure_generic_sans(db: &mut usvg::fontdb::Database) {
    if let Some(family) = pick_primary_sans_family(db, ReportLocale::ZhCn) {
        db.set_sans_serif_family(family);
    }
}

fn pick_primary_sans_family(
    db: &usvg::fontdb::Database,
    locale: ReportLocale,
) -> Option<&'static str> {
    let candidates = if locale.is_english() {
        PREFERRED_SANS_FAMILIES_EN
    } else {
        PREFERRED_SANS_FAMILIES_ZH
    };
    for candidate in candidates {
        let query = usvg::fontdb::Query {
            families: &[usvg::fontdb::Family::Name(candidate)],
            ..usvg::fontdb::Query::default()
        };
        if db.query(&query).is_some() {
            return Some(candidate);
        }
    }
    None
}
