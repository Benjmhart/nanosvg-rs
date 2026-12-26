//! Safe Rust port of Mikko Mononen's nanosvg SVG parser and scanline rasterizer.
//!
//! The public API mirrors the C structures and entry points closely so the
//! port can be checked differentially against the upstream C implementation.
//! See `PORTING.md` for the mapping and the documented resource limits.

#![forbid(unsafe_code)]

mod atof;
mod parse;
mod raster;
mod types;

pub use crate::types::*;

/// Parse an SVG document into an [`Image`].
///
/// `units` is the SVG CSS unit for the output image (for example `"px"`),
/// `dpi` the resolution used for physical units. Parsing never panics; the
/// parser stops at the first NUL byte in `input` like the C code does.
pub fn parse(input: &[u8], units: &str, dpi: f32) -> Image {
    let mut parser = parse::Parser::new(dpi);
    parser.parse_xml(input);
    parser.finish(units);
    parser.image
}

/// Read a file from disk and parse it.
///
/// This is a thin wrapper around [`std::fs::read`] followed by [`parse`],
/// corresponding to the C `nsvgParseFromFile` helper.
pub fn parse_file<P: AsRef<std::path::Path>>(
    path: P,
    units: &str,
    dpi: f32,
) -> std::io::Result<Image> {
    let data = std::fs::read(path)?;
    Ok(parse(&data, units, dpi))
}

/// Duplicate a single path.
pub fn duplicate_path(path: &Path) -> Path {
    path.clone()
}

/// Rasterization failures (resource limits or invalid target geometry).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RasterError {
    /// The destination size or stride is unusable.
    InvalidTarget,
    /// `scale`, `tx` or `ty` is not finite, or the transformed geometry is
    /// too large to represent.
    InvalidTransform,
    /// A rasterizer working buffer would exceed the documented cap.
    TooLarge,
}

/// Reusable scanline rasterizer.
pub struct Rasterizer {
    inner: raster::RasterizerState,
}

impl Default for Rasterizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Rasterizer {
    pub fn new() -> Self {
        Rasterizer {
            inner: raster::RasterizerState::new(),
        }
    }

    /// Rasterize `image` into an RGBA buffer.
    ///
    /// `dst` must contain `h * stride` bytes (the C API takes a width and
    /// height separately; the row stride lets callers use padded buffers).
    #[allow(clippy::too_many_arguments)]
    pub fn rasterize(
        &mut self,
        image: &Image,
        tx: f32,
        ty: f32,
        scale: f32,
        dst: &mut [u8],
        w: usize,
        h: usize,
        stride: usize,
    ) -> Result<(), RasterError> {
        self.inner
            .rasterize(image, tx, ty, scale, dst, w, h, stride)
    }
}
