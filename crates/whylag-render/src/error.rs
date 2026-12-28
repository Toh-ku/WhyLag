//! Structured error types for `whylag-render`.

use thiserror::Error;

/// Errors returned when generating SVG or PNG diagnosis cards.
#[derive(Debug, Error)]
pub enum RenderError {
    /// Refused to render text containing an unsanitized local/personal filesystem path.
    #[error("refusing to render unsanitized personal path in `{field}`")]
    UnsanitizedContent {
        /// Report field that failed privacy validation.
        field: String,
    },

    /// Render scale factor was non-finite or outside the supported range (`0.5..=4.0`).
    #[error("invalid render scale factor `{scale}` (expected finite value in 0.5..=4.0)")]
    InvalidScale {
        /// Requested scale factor.
        scale: f32,
    },

    /// No usable font faces were discovered in the system or configured font paths.
    #[error(
        "no fonts available for text rasterization; install system fonts or provide `extra_font_paths`"
    )]
    NoFontsAvailable,

    /// Failed to load a user-specified font file.
    #[error("failed to load font `{path}`: {message}")]
    FontLoad {
        /// Path to the font file.
        path: String,
        /// Underlying error reason.
        message: String,
    },

    /// Parsing the generated SVG into a `usvg` scene tree failed.
    #[error("SVG parse error: {0}")]
    SvgParse(String),

    /// Creating a `tiny-skia` rasterization buffer failed (e.g., invalid dimensions).
    #[error("failed to allocate {width}x{height} raster pixmap")]
    PixmapAllocation {
        /// Requested pixel width.
        width: u32,
        /// Requested pixel height.
        height: u32,
    },

    /// Encoding the rasterized pixmap into PNG bytes failed.
    #[error("PNG encoding error: {0}")]
    PngEncode(String),

    /// Filesystem I/O failure while reading fonts or writing rendered output.
    #[error("render I/O error: {0}")]
    Io(#[from] std::io::Error),
}
