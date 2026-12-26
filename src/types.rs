//! Public data types mirroring the C `NSVGimage`, `NSVGshape`, `NSVGpath`,
//! `NSVGpaint` and `NSVGgradient` structures.

pub const NSVG_PAINT_UNDEF: i8 = -1;
pub const NSVG_PAINT_NONE: i8 = 0;
pub const NSVG_PAINT_COLOR: i8 = 1;
pub const NSVG_PAINT_LINEAR_GRADIENT: i8 = 2;
pub const NSVG_PAINT_RADIAL_GRADIENT: i8 = 3;

pub const NSVG_SPREAD_PAD: i8 = 0;
pub const NSVG_SPREAD_REFLECT: i8 = 1;
pub const NSVG_SPREAD_REPEAT: i8 = 2;

pub const NSVG_JOIN_MITER: i8 = 0;
pub const NSVG_JOIN_ROUND: i8 = 1;
pub const NSVG_JOIN_BEVEL: i8 = 2;

pub const NSVG_CAP_BUTT: i8 = 0;
pub const NSVG_CAP_ROUND: i8 = 1;
pub const NSVG_CAP_SQUARE: i8 = 2;

pub const NSVG_FILLRULE_NONZERO: i8 = 0;
pub const NSVG_FILLRULE_EVENODD: i8 = 1;

pub const NSVG_FLAGS_VISIBLE: u8 = 0x01;

pub const NSVG_PAINT_FILL: u8 = 0x00;
pub const NSVG_PAINT_MARKERS: u8 = 0x01;
pub const NSVG_PAINT_STROKE: u8 = 0x02;

#[derive(Clone, Debug, PartialEq)]
pub struct GradientStop {
    pub color: u32,
    pub offset: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub xform: [f32; 6],
    pub spread: i8,
    pub fx: f32,
    pub fy: f32,
    pub stops: Vec<GradientStop>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    /// One of `NSVG_PAINT_*`.
    pub kind: i8,
    /// Color for `NSVG_PAINT_COLOR`.
    pub color: u32,
    /// Gradient for linear/radial paints.
    pub gradient: Option<Box<Gradient>>,
}

impl Paint {
    pub(crate) fn empty() -> Self {
        Paint {
            kind: NSVG_PAINT_UNDEF,
            color: 0,
            gradient: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    /// Cubic bezier points: x0, y0, [cpx1, cpy1, cpx2, cpy2, x1, y1], ...
    pub pts: Vec<f32>,
    pub closed: bool,
    /// Tight bounding box [minx, miny, maxx, maxy].
    pub bounds: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub id: Vec<u8>,
    pub fill: Paint,
    pub stroke: Paint,
    pub opacity: f32,
    pub stroke_width: f32,
    pub stroke_dash_offset: f32,
    pub stroke_dash_array: [f32; 8],
    pub stroke_dash_count: i8,
    pub stroke_line_join: i8,
    pub stroke_line_cap: i8,
    pub miter_limit: f32,
    pub fill_rule: i8,
    pub paint_order: u8,
    pub flags: u8,
    pub bounds: [f32; 4],
    pub fill_gradient: Vec<u8>,
    pub stroke_gradient: Vec<u8>,
    pub xform: [f32; 6],
    pub paths: Vec<Path>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: f32,
    pub height: f32,
    pub shapes: Vec<Shape>,
}
