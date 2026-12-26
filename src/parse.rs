//! Safe transliteration of `nanosvg.h`.

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::atof::{atof, is_digit, is_space, parse_number};
use crate::types::*;

#[allow(clippy::approx_constant)]
// Matches the C nanosvg pi constant exactly; kept as a literal so the port
// mirrors the upstream C source bit for bit.
pub(crate) const NSVG_PI: f32 = 3.14159265358979323846264338327;
#[allow(clippy::excessive_precision)]
// Matches the C nanosvg kappa90 constant exactly; kept as a literal so the
// port mirrors the upstream C source bit for bit.
const NSVG_KAPPA90: f32 = 0.5522847493;
const NSVG_EPSILON: f64 = 1e-12;

const NSVG_ALIGN_MIN: i32 = 0;
const NSVG_ALIGN_MID: i32 = 1;
const NSVG_ALIGN_MAX: i32 = 2;
const NSVG_ALIGN_NONE: i32 = 0;
const NSVG_ALIGN_MEET: i32 = 1;
const NSVG_ALIGN_SLICE: i32 = 2;

const NSVG_MAX_ATTR: usize = 128;
const NSVG_MAX_DASHES: usize = 8;
const NSVG_MAX_CLASSES: usize = 32;
const NSVG_XML_MAX_ATTRIBS: usize = 256;
const MAX_STYLE_JOBS: usize = 1_000_000;

const UNITS_USER: i32 = 0;
const UNITS_PX: i32 = 1;
const UNITS_PT: i32 = 2;
const UNITS_PC: i32 = 3;
const UNITS_MM: i32 = 4;
const UNITS_CM: i32 = 5;
const UNITS_IN: i32 = 6;
const UNITS_PERCENT: i32 = 7;
const UNITS_EM: i32 = 8;
const UNITS_EX: i32 = 9;

const NSVG_USER_SPACE: i8 = 0;
const NSVG_OBJECT_SPACE: i8 = 1;

#[derive(Clone, Copy, Debug, Default)]
struct Coordinate {
    value: f32,
    units: i32,
}

fn coord(v: f32, units: i32) -> Coordinate {
    Coordinate { value: v, units }
}

#[derive(Clone, Debug)]
struct GradientData {
    id: Vec<u8>,
    ref_: Vec<u8>,
    kind: i8,
    coords: [Coordinate; 5],
    spread: i8,
    units: i8,
    xform: [f32; 6],
    stops: Vec<GradientStop>,
}

#[derive(Clone, Debug)]
struct Attrib {
    id: Vec<u8>,
    xform: [f32; 6],
    fill_color: u32,
    stroke_color: u32,
    opacity: f32,
    fill_opacity: f32,
    stroke_opacity: f32,
    fill_gradient: Vec<u8>,
    stroke_gradient: Vec<u8>,
    stroke_width: f32,
    stroke_dash_offset: f32,
    stroke_dash_array: [f32; NSVG_MAX_DASHES],
    stroke_dash_count: i32,
    stroke_line_join: i8,
    stroke_line_cap: i8,
    miter_limit: f32,
    fill_rule: i8,
    font_size: f32,
    stop_color: u32,
    stop_opacity: f32,
    stop_offset: f32,
    has_fill: i8,
    has_stroke: i8,
    visible: i8,
    paint_order: u8,
}

impl Default for Attrib {
    fn default() -> Self {
        Attrib {
            id: Vec::new(),
            xform: [0.0; 6],
            fill_color: 0,
            stroke_color: 0,
            opacity: 0.0,
            fill_opacity: 0.0,
            stroke_opacity: 0.0,
            fill_gradient: Vec::new(),
            stroke_gradient: Vec::new(),
            stroke_width: 0.0,
            stroke_dash_offset: 0.0,
            stroke_dash_array: [0.0; NSVG_MAX_DASHES],
            stroke_dash_count: 0,
            stroke_line_join: 0,
            stroke_line_cap: 0,
            miter_limit: 0.0,
            fill_rule: 0,
            font_size: 0.0,
            stop_color: 0,
            stop_opacity: 0.0,
            stop_offset: 0.0,
            has_fill: 0,
            has_stroke: 0,
            visible: 0,
            paint_order: 0,
        }
    }
}

#[derive(Clone, Debug)]
struct StyleDecl {
    class_name: Vec<u8>,
    properties: Vec<u8>,
}

enum StyleJob {
    Props {
        data: Rc<[u8]>,
        base: usize,
        pos: usize,
        end: usize,
    },
    ClassValue {
        data: Rc<[u8]>,
        pos: usize,
        end: usize,
    },
    EndClass,
}

pub(crate) struct Parser {
    attr: Vec<Attrib>,
    attr_head: usize,
    pts: Vec<f32>,
    plist: Vec<Path>,
    pub(crate) image: Image,
    styles: Vec<StyleDecl>,
    gradients: Vec<GradientData>,
    view_minx: f32,
    view_miny: f32,
    view_width: f32,
    view_height: f32,
    align_x: i32,
    align_y: i32,
    align_type: i32,
    dpi: f32,
    path_flag: bool,
    defs_flag: bool,
    style_flag: bool,
}

pub(crate) fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

fn encode_paint_order(a: u8, b: u8, c: u8) -> u8 {
    (a & 0x03) | ((b & 0x03) << 2) | ((c & 0x03) << 4)
}

fn cstr(s: &[u8]) -> &[u8] {
    match s.iter().position(|&b| b == 0) {
        Some(i) => &s[..i],
        None => s,
    }
}

fn slice_until_nul(buf: &[u8], start: usize) -> &[u8] {
    let mut e = start;
    while e < buf.len() && buf[e] != 0 {
        e += 1;
    }
    &buf[start..e]
}

impl Parser {
    pub(crate) fn new(dpi: f32) -> Self {
        let mut attr = vec![Attrib::default(); NSVG_MAX_ATTR];
        xform_identity(&mut attr[0].xform);
        attr[0].fill_color = rgb(0, 0, 0);
        attr[0].stroke_color = rgb(0, 0, 0);
        attr[0].opacity = 1.0;
        attr[0].fill_opacity = 1.0;
        attr[0].stroke_opacity = 1.0;
        attr[0].stop_opacity = 1.0;
        attr[0].stroke_width = 1.0;
        attr[0].stroke_line_join = NSVG_JOIN_MITER;
        attr[0].stroke_line_cap = NSVG_CAP_BUTT;
        attr[0].miter_limit = 4.0;
        attr[0].fill_rule = NSVG_FILLRULE_NONZERO;
        attr[0].has_fill = 1;
        attr[0].visible = 1;
        attr[0].paint_order =
            encode_paint_order(NSVG_PAINT_FILL, NSVG_PAINT_STROKE, NSVG_PAINT_MARKERS);
        Parser {
            attr,
            attr_head: 0,
            pts: Vec::new(),
            plist: Vec::new(),
            image: Image {
                width: 0.0,
                height: 0.0,
                shapes: Vec::new(),
            },
            styles: Vec::new(),
            gradients: Vec::new(),
            view_minx: 0.0,
            view_miny: 0.0,
            view_width: 0.0,
            view_height: 0.0,
            align_x: 0,
            align_y: 0,
            align_type: 0,
            dpi,
            path_flag: false,
            defs_flag: false,
            style_flag: false,
        }
    }

    fn get_attr(&self) -> &Attrib {
        &self.attr[self.attr_head]
    }

    fn get_attr_mut(&mut self) -> &mut Attrib {
        let h = self.attr_head;
        &mut self.attr[h]
    }

    fn push_attr(&mut self) {
        if self.attr_head < NSVG_MAX_ATTR - 1 {
            self.attr_head += 1;
            let prev = self.attr[self.attr_head - 1].clone();
            self.attr[self.attr_head] = prev;
        }
    }

    fn pop_attr(&mut self) {
        if self.attr_head > 0 {
            self.attr_head -= 1;
        }
    }

    pub(crate) fn parse_xml(&mut self, input: &[u8]) {
        let end = input.iter().position(|&b| b == 0).unwrap_or(input.len());
        let mut buf = input[..end].to_vec();
        buf.push(0);
        let mut s = 0usize;
        let mut mark = 0usize;
        let mut state = 2i32; // NSVG_XML_CONTENT
        while buf[s] != 0 {
            if buf[s] == b'<' && state == 2 {
                buf[s] = 0;
                s += 1;
                self.parse_content(&buf, mark);
                mark = s;
                state = 1;
            } else if buf[s] == b'>' && state == 1 {
                buf[s] = 0;
                s += 1;
                self.parse_element(&mut buf, mark);
                mark = s;
                state = 2;
            } else {
                s += 1;
            }
        }
    }

    fn parse_content(&mut self, buf: &[u8], start: usize) {
        let mut s = start;
        while s < buf.len() && buf[s] != 0 && is_space(buf[s]) {
            s += 1;
        }
        if s >= buf.len() || buf[s] == 0 {
            return;
        }
        let content = slice_until_nul(buf, s);
        self.content(content);
    }

    fn parse_element(&mut self, buf: &mut [u8], start: usize) {
        let mut s = start;
        let mut is_start = false;
        let mut is_end = false;
        while s < buf.len() && buf[s] != 0 && is_space(buf[s]) {
            s += 1;
        }
        if s < buf.len() && buf[s] == b'/' {
            s += 1;
            is_end = true;
        } else {
            is_start = true;
        }
        if s >= buf.len() || buf[s] == 0 || buf[s] == b'?' || buf[s] == b'!' {
            return;
        }
        let name_start = s;
        while s < buf.len() && buf[s] != 0 && !is_space(buf[s]) {
            s += 1;
        }
        if s < buf.len() && buf[s] != 0 {
            buf[s] = 0;
            s += 1;
        }
        let mut attr_pos: Vec<(usize, usize)> = Vec::new();
        let mut nattr = 0usize;
        while !is_end && s < buf.len() && buf[s] != 0 && nattr < NSVG_XML_MAX_ATTRIBS - 3 {
            while s < buf.len() && buf[s] != 0 && is_space(buf[s]) {
                s += 1;
            }
            if s >= buf.len() || buf[s] == 0 {
                break;
            }
            if buf[s] == b'/' {
                is_end = true;
                break;
            }
            let aname = s;
            while s < buf.len() && buf[s] != 0 && !is_space(buf[s]) && buf[s] != b'=' {
                s += 1;
            }
            if s < buf.len() && buf[s] != 0 {
                buf[s] = 0;
                s += 1;
            }
            while s < buf.len() && buf[s] != 0 && buf[s] != b'"' && buf[s] != b'\'' {
                s += 1;
            }
            if s >= buf.len() || buf[s] == 0 {
                break;
            }
            let quote = buf[s];
            s += 1;
            let avalue = s;
            while s < buf.len() && buf[s] != 0 && buf[s] != quote {
                s += 1;
            }
            if s < buf.len() && buf[s] != 0 {
                buf[s] = 0;
                s += 1;
            }
            attr_pos.push((aname, avalue));
            nattr += 2;
        }
        let name = slice_until_nul(buf, name_start);
        let mut attrs: Vec<(&[u8], &[u8])> = Vec::with_capacity(attr_pos.len());
        for &(n, v) in &attr_pos {
            attrs.push((slice_until_nul(buf, n), slice_until_nul(buf, v)));
        }
        if is_start {
            self.start_element(name, &attrs);
        }
        if is_end {
            self.end_element(name);
        }
    }

    fn content(&mut self, s: &[u8]) {
        if !self.style_flag {
            return;
        }
        let len = s.len();
        let mut p = 0usize;
        while p < len {
            let mut staged: Vec<StyleDecl> = Vec::new();
            while p < len && s[p] != b'{' {
                while p < len && (is_space(s[p]) || s[p] == b',') {
                    p += 1;
                }
                if p >= len || s[p] == b'{' {
                    break;
                }
                let sel_start = p;
                while p < len && !is_space(s[p]) && s[p] != b',' && s[p] != b'{' {
                    p += 1;
                }
                let sel_end = p;
                if s[sel_start] != b'.' || staged.len() >= NSVG_MAX_CLASSES {
                    continue;
                }
                let class_name = s[sel_start + 1..sel_end].to_vec();
                staged.push(StyleDecl {
                    class_name,
                    properties: Vec::new(),
                });
            }
            if p >= len {
                break;
            }
            p += 1;
            let props_start = p;
            while p < len && s[p] != b'}' {
                p += 1;
            }
            let props_end = p;
            let props = &s[props_start..props_end];
            for mut st in staged {
                st.properties = props.to_vec();
                self.styles.push(st);
            }
            if p < len {
                p += 1;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Affine transforms

fn xform_identity(t: &mut [f32; 6]) {
    t[0] = 1.0;
    t[1] = 0.0;
    t[2] = 0.0;
    t[3] = 1.0;
    t[4] = 0.0;
    t[5] = 0.0;
}

fn xform_set_translation(t: &mut [f32; 6], tx: f32, ty: f32) {
    t[0] = 1.0;
    t[1] = 0.0;
    t[2] = 0.0;
    t[3] = 1.0;
    t[4] = tx;
    t[5] = ty;
}

fn xform_set_scale(t: &mut [f32; 6], sx: f32, sy: f32) {
    t[0] = sx;
    t[1] = 0.0;
    t[2] = 0.0;
    t[3] = sy;
    t[4] = 0.0;
    t[5] = 0.0;
}

fn xform_set_skew_x(t: &mut [f32; 6], a: f32) {
    t[0] = 1.0;
    t[1] = 0.0;
    t[2] = a.tan();
    t[3] = 1.0;
    t[4] = 0.0;
    t[5] = 0.0;
}

fn xform_set_skew_y(t: &mut [f32; 6], a: f32) {
    t[0] = 1.0;
    t[1] = a.tan();
    t[2] = 0.0;
    t[3] = 1.0;
    t[4] = 0.0;
    t[5] = 0.0;
}

fn xform_set_rotation(t: &mut [f32; 6], a: f32) {
    let cs = a.cos();
    let sn = a.sin();
    t[0] = cs;
    t[1] = sn;
    t[2] = -sn;
    t[3] = cs;
    t[4] = 0.0;
    t[5] = 0.0;
}

fn xform_multiply(t: &mut [f32; 6], s: &[f32; 6]) {
    let t0 = t[0] * s[0] + t[1] * s[2];
    let t2 = t[2] * s[0] + t[3] * s[2];
    let t4 = t[4] * s[0] + t[5] * s[2] + s[4];
    t[1] = t[0] * s[1] + t[1] * s[3];
    t[3] = t[2] * s[1] + t[3] * s[3];
    t[5] = t[4] * s[1] + t[5] * s[3] + s[5];
    t[0] = t0;
    t[2] = t2;
    t[4] = t4;
}

fn xform_inverse(inv: &mut [f32; 6], t: &mut [f32; 6]) {
    let det = (t[0] as f64) * (t[3] as f64) - (t[2] as f64) * (t[1] as f64);
    if det > -1e-6 && det < 1e-6 {
        xform_identity(t);
        return;
    }
    let invdet = 1.0 / det;
    inv[0] = (t[3] as f64 * invdet) as f32;
    inv[2] = (-(t[2] as f64) * invdet) as f32;
    inv[4] = (((t[2] as f64) * (t[5] as f64) - (t[3] as f64) * (t[4] as f64)) * invdet) as f32;
    inv[1] = (-(t[1] as f64) * invdet) as f32;
    inv[3] = (t[0] as f64 * invdet) as f32;
    inv[5] = (((t[1] as f64) * (t[4] as f64) - (t[0] as f64) * (t[5] as f64)) * invdet) as f32;
}

fn xform_premultiply(t: &mut [f32; 6], s: &[f32; 6]) {
    let mut s2 = *s;
    xform_multiply(&mut s2, t);
    *t = s2;
}

fn xform_point(x: f32, y: f32, t: &[f32; 6]) -> (f32, f32) {
    (x * t[0] + y * t[2] + t[4], x * t[1] + y * t[3] + t[5])
}

fn xform_vec(x: f32, y: f32, t: &[f32; 6]) -> (f32, f32) {
    (x * t[0] + y * t[2], x * t[1] + y * t[3])
}

fn minf(a: f32, b: f32) -> f32 {
    if a < b {
        a
    } else {
        b
    }
}

fn maxf(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}

fn pt_in_bounds(pt: &[f32], bounds: &[f32; 4]) -> bool {
    pt[0] >= bounds[0] && pt[0] <= bounds[2] && pt[1] >= bounds[1] && pt[1] <= bounds[3]
}

fn eval_bezier(t: f64, p0: f64, p1: f64, p2: f64, p3: f64) -> f64 {
    let it = 1.0 - t;
    it * it * it * p0 + 3.0 * it * it * t * p1 + 3.0 * it * t * t * p2 + t * t * t * p3
}

fn curve_bounds(bounds: &mut [f32; 4], curve: &[f32]) {
    let v0 = &curve[0..2];
    let v1 = &curve[2..4];
    let v2 = &curve[4..6];
    let v3 = &curve[6..8];

    bounds[0] = minf(v0[0], v3[0]);
    bounds[1] = minf(v0[1], v3[1]);
    bounds[2] = maxf(v0[0], v3[0]);
    bounds[3] = maxf(v0[1], v3[1]);

    if pt_in_bounds(v1, bounds) && pt_in_bounds(v2, bounds) {
        return;
    }

    for i in 0..2 {
        let a = -3.0 * v0[i] as f64 + 9.0 * v1[i] as f64 - 9.0 * v2[i] as f64 + 3.0 * v3[i] as f64;
        let b = 6.0 * v0[i] as f64 - 12.0 * v1[i] as f64 + 6.0 * v2[i] as f64;
        let c = 3.0 * v1[i] as f64 - 3.0 * v0[i] as f64;
        let mut roots = [0.0f64; 2];
        let mut count = 0usize;
        if a.abs() < NSVG_EPSILON {
            if b.abs() > NSVG_EPSILON {
                let t = -c / b;
                if t > NSVG_EPSILON && t < 1.0 - NSVG_EPSILON {
                    roots[count] = t;
                    count += 1;
                }
            }
        } else {
            let b2ac = b * b - 4.0 * c * a;
            if b2ac > NSVG_EPSILON {
                let t = (-b + b2ac.sqrt()) / (2.0 * a);
                if t > NSVG_EPSILON && t < 1.0 - NSVG_EPSILON {
                    roots[count] = t;
                    count += 1;
                }
                let t = (-b - b2ac.sqrt()) / (2.0 * a);
                if t > NSVG_EPSILON && t < 1.0 - NSVG_EPSILON {
                    roots[count] = t;
                    count += 1;
                }
            }
        }
        for &root in roots.iter().take(count) {
            let v = eval_bezier(root, v0[i] as f64, v1[i] as f64, v2[i] as f64, v3[i] as f64);
            bounds[i] = minf(bounds[i], v as f32);
            bounds[2 + i] = maxf(bounds[2 + i], v as f32);
        }
    }
}

// ---------------------------------------------------------------------------
// Coordinate, transform and color parsing

fn parse_units(units: &[u8]) -> i32 {
    let b0 = units.first().copied().unwrap_or(0);
    let b1 = units.get(1).copied().unwrap_or(0);
    if b0 == b'p' && b1 == b'x' {
        UNITS_PX
    } else if b0 == b'p' && b1 == b't' {
        UNITS_PT
    } else if b0 == b'p' && b1 == b'c' {
        UNITS_PC
    } else if b0 == b'm' && b1 == b'm' {
        UNITS_MM
    } else if b0 == b'c' && b1 == b'm' {
        UNITS_CM
    } else if b0 == b'i' && b1 == b'n' {
        UNITS_IN
    } else if b0 == b'%' {
        UNITS_PERCENT
    } else if b0 == b'e' && b1 == b'm' {
        UNITS_EM
    } else if b0 == b'e' && b1 == b'x' {
        UNITS_EX
    } else {
        UNITS_USER
    }
}

fn is_coordinate(s: &[u8]) -> bool {
    let s = cstr(s);
    let mut p = 0usize;
    if p < s.len() && (s[p] == b'-' || s[p] == b'+') {
        p += 1;
    }
    let c = s.get(p).copied().unwrap_or(0);
    is_digit(c) || c == b'.'
}

fn parse_coordinate_raw(s: &[u8]) -> Coordinate {
    let mut buf = [0u8; 64];
    let end = parse_number(s, 0, &mut buf);
    let units = parse_units(s.get(end..).unwrap_or(&[]));
    let value = atof(&buf) as f32;
    Coordinate { value, units }
}

#[allow(clippy::manual_clamp)]
// Mirrors C: clamp opacity to [0, 1] so out-of-range values behave exactly as
// the upstream C parser does.
fn parse_opacity(s: &[u8]) -> f32 {
    let mut val = atof(s) as f32;
    if val < 0.0 {
        val = 0.0;
    }
    if val > 1.0 {
        val = 1.0;
    }
    val
}

fn parse_miter_limit(s: &[u8]) -> f32 {
    let mut val = atof(s) as f32;
    if val < 0.0 {
        val = 0.0;
    }
    val
}

fn parse_line_cap(s: &[u8]) -> i8 {
    if s == b"butt" {
        NSVG_CAP_BUTT
    } else if s == b"round" {
        NSVG_CAP_ROUND
    } else if s == b"square" {
        NSVG_CAP_SQUARE
    } else {
        NSVG_CAP_BUTT
    }
}

fn parse_line_join(s: &[u8]) -> i8 {
    if s == b"miter" {
        NSVG_JOIN_MITER
    } else if s == b"round" {
        NSVG_JOIN_ROUND
    } else if s == b"bevel" {
        NSVG_JOIN_BEVEL
    } else {
        NSVG_JOIN_MITER
    }
}

fn parse_fill_rule(s: &[u8]) -> i8 {
    if s == b"nonzero" {
        NSVG_FILLRULE_NONZERO
    } else if s == b"evenodd" {
        NSVG_FILLRULE_EVENODD
    } else {
        NSVG_FILLRULE_NONZERO
    }
}

fn parse_paint_order(s: &[u8]) -> u8 {
    if s == b"normal" || s == b"fill stroke markers" {
        encode_paint_order(NSVG_PAINT_FILL, NSVG_PAINT_STROKE, NSVG_PAINT_MARKERS)
    } else if s == b"fill markers stroke" {
        encode_paint_order(NSVG_PAINT_FILL, NSVG_PAINT_MARKERS, NSVG_PAINT_STROKE)
    } else if s == b"markers fill stroke" {
        encode_paint_order(NSVG_PAINT_MARKERS, NSVG_PAINT_FILL, NSVG_PAINT_STROKE)
    } else if s == b"markers stroke fill" {
        encode_paint_order(NSVG_PAINT_MARKERS, NSVG_PAINT_STROKE, NSVG_PAINT_FILL)
    } else if s == b"stroke fill markers" {
        encode_paint_order(NSVG_PAINT_STROKE, NSVG_PAINT_FILL, NSVG_PAINT_MARKERS)
    } else if s == b"stroke markers fill" {
        encode_paint_order(NSVG_PAINT_STROKE, NSVG_PAINT_MARKERS, NSVG_PAINT_FILL)
    } else {
        encode_paint_order(NSVG_PAINT_FILL, NSVG_PAINT_STROKE, NSVG_PAINT_MARKERS)
    }
}

impl Parser {
    fn actual_orig_x(&self) -> f32 {
        self.view_minx
    }
    fn actual_orig_y(&self) -> f32 {
        self.view_miny
    }
    fn actual_width(&self) -> f32 {
        self.view_width
    }
    fn actual_height(&self) -> f32 {
        self.view_height
    }
    fn actual_length(&self) -> f32 {
        let w = self.actual_width();
        let h = self.actual_height();
        (w * w + h * h).sqrt() / 2.0f32.sqrt()
    }

    fn convert_to_pixels(&self, c: Coordinate, orig: f32, length: f32) -> f32 {
        let attr = self.get_attr();
        match c.units {
            UNITS_USER => c.value,
            UNITS_PX => c.value,
            UNITS_PT => c.value / 72.0 * self.dpi,
            UNITS_PC => c.value / 6.0 * self.dpi,
            UNITS_MM => c.value / 25.4 * self.dpi,
            UNITS_CM => c.value / 2.54 * self.dpi,
            UNITS_IN => c.value * self.dpi,
            UNITS_EM => c.value * attr.font_size,
            UNITS_EX => c.value * attr.font_size * 0.52,
            UNITS_PERCENT => orig + c.value / 100.0 * length,
            _ => c.value,
        }
    }

    fn parse_coordinate(&self, s: &[u8], orig: f32, length: f32) -> f32 {
        let c = parse_coordinate_raw(s);
        self.convert_to_pixels(c, orig, length)
    }

    fn parse_transform_args(
        &self,
        s: &[u8],
        args: &mut [f32],
        max_na: usize,
        na: &mut usize,
    ) -> usize {
        *na = 0;
        let len = s.len();
        let mut ptr = 0usize;
        while ptr < len && s[ptr] != b'(' {
            ptr += 1;
        }
        if ptr >= len {
            return 1;
        }
        let mut end = ptr;
        while end < len && s[end] != b')' {
            end += 1;
        }
        if end >= len {
            return 1;
        }
        while ptr < end {
            let b = s[ptr];
            if b == b'-' || b == b'+' || b == b'.' || is_digit(b) {
                if *na >= max_na {
                    return 0;
                }
                let mut it = [0u8; 64];
                ptr = parse_number(s, ptr, &mut it);
                args[*na] = atof(&it) as f32;
                *na += 1;
            } else {
                ptr += 1;
            }
        }
        end
    }

    fn parse_matrix(&self, xform: &mut [f32; 6], s: &[u8]) -> usize {
        let mut t = [0.0f32; 6];
        let mut na = 0usize;
        let len = self.parse_transform_args(s, &mut t, 6, &mut na);
        if na != 6 {
            return len;
        }
        *xform = t;
        len
    }

    fn parse_translate(&self, xform: &mut [f32; 6], s: &[u8]) -> usize {
        let mut args = [0.0f32; 2];
        let mut na = 0usize;
        let len = self.parse_transform_args(s, &mut args, 2, &mut na);
        if na == 1 {
            args[1] = 0.0;
        }
        let mut t = [0.0f32; 6];
        xform_set_translation(&mut t, args[0], args[1]);
        *xform = t;
        len
    }

    fn parse_scale(&self, xform: &mut [f32; 6], s: &[u8]) -> usize {
        let mut args = [0.0f32; 2];
        let mut na = 0usize;
        let len = self.parse_transform_args(s, &mut args, 2, &mut na);
        if na == 1 {
            args[1] = args[0];
        }
        let mut t = [0.0f32; 6];
        xform_set_scale(&mut t, args[0], args[1]);
        *xform = t;
        len
    }

    fn parse_skew_x(&self, xform: &mut [f32; 6], s: &[u8]) -> usize {
        let mut args = [0.0f32; 1];
        let mut na = 0usize;
        let len = self.parse_transform_args(s, &mut args, 1, &mut na);
        let mut t = [0.0f32; 6];
        xform_set_skew_x(&mut t, args[0] / 180.0 * NSVG_PI);
        *xform = t;
        len
    }

    fn parse_skew_y(&self, xform: &mut [f32; 6], s: &[u8]) -> usize {
        let mut args = [0.0f32; 1];
        let mut na = 0usize;
        let len = self.parse_transform_args(s, &mut args, 1, &mut na);
        let mut t = [0.0f32; 6];
        xform_set_skew_y(&mut t, args[0] / 180.0 * NSVG_PI);
        *xform = t;
        len
    }

    fn parse_rotate(&self, xform: &mut [f32; 6], s: &[u8]) -> usize {
        let mut args = [0.0f32; 3];
        let mut na = 0usize;
        let len = self.parse_transform_args(s, &mut args, 3, &mut na);
        if na == 1 {
            args[1] = 0.0;
            args[2] = 0.0;
        }
        let mut m = [0.0f32; 6];
        xform_identity(&mut m);
        let mut t = [0.0f32; 6];
        if na > 1 {
            xform_set_translation(&mut t, -args[1], -args[2]);
            xform_multiply(&mut m, &t);
        }
        xform_set_rotation(&mut t, args[0] / 180.0 * NSVG_PI);
        xform_multiply(&mut m, &t);
        if na > 1 {
            xform_set_translation(&mut t, args[1], args[2]);
            xform_multiply(&mut m, &t);
        }
        *xform = m;
        len
    }

    fn parse_transform(&self, xform: &mut [f32; 6], s: &[u8]) {
        let mut t = [0.0f32; 6];
        xform_identity(xform);
        let mut str_pos = 0usize;
        while str_pos < s.len() {
            let rest = &s[str_pos..];
            let len = if rest.starts_with(b"matrix") {
                self.parse_matrix(&mut t, rest)
            } else if rest.starts_with(b"translate") {
                self.parse_translate(&mut t, rest)
            } else if rest.starts_with(b"scale") {
                self.parse_scale(&mut t, rest)
            } else if rest.starts_with(b"rotate") {
                self.parse_rotate(&mut t, rest)
            } else if rest.starts_with(b"skewX") {
                self.parse_skew_x(&mut t, rest)
            } else if rest.starts_with(b"skewY") {
                self.parse_skew_y(&mut t, rest)
            } else {
                str_pos += 1;
                continue;
            };
            if len != 0 {
                str_pos += len;
            } else {
                str_pos += 1;
                continue;
            }
            xform_premultiply(xform, &t);
        }
    }

    fn parse_url(value: &[u8]) -> Vec<u8> {
        let mut id = Vec::new();
        if value.len() < 4 {
            return id;
        }
        let mut i = 4usize;
        if i < value.len() && value[i] == b'#' {
            i += 1;
        }
        while id.len() < 63 && i < value.len() && value[i] != b')' {
            id.push(value[i]);
            i += 1;
        }
        id
    }
}

// ---------------------------------------------------------------------------
// Color parsing

fn skip_scanf_space(s: &[u8], pos: &mut usize) {
    while *pos < s.len() && is_space(s[*pos]) && s[*pos] != 0 {
        *pos += 1;
    }
}

fn scan_hex(s: &[u8], pos: &mut usize, width: usize) -> Option<u32> {
    skip_scanf_space(s, pos);
    let start = *pos;
    let mut p = *pos;
    let mut used = 0usize;
    let mut neg = false;
    if p < s.len() && used < width && (s[p] == b'+' || s[p] == b'-') {
        neg = s[p] == b'-';
        p += 1;
        used += 1;
    }
    if p + 1 < s.len()
        && used + 2 <= width
        && s[p] == b'0'
        && (s[p + 1] == b'x' || s[p + 1] == b'X')
    {
        let h = s.get(p + 2).copied().unwrap_or(0);
        if h.is_ascii_hexdigit() {
            p += 2;
            used += 2;
        }
    }
    let dig_start = p;
    let mut val: u32 = 0;
    while p < s.len() && used < width && s[p].is_ascii_hexdigit() {
        let c = s[p];
        let d = if c.is_ascii_digit() {
            (c - b'0') as u32
        } else if c.is_ascii_lowercase() {
            (c - b'a' + 10) as u32
        } else {
            (c - b'A' + 10) as u32
        };
        val = val.wrapping_mul(16).wrapping_add(d);
        p += 1;
        used += 1;
    }
    if p == dig_start {
        *pos = start;
        return None;
    }
    if neg {
        val = 0u32.wrapping_sub(val);
    }
    *pos = p;
    Some(val)
}

fn parse_color_hex(s: &[u8]) -> u32 {
    let mut pos = 0usize;
    if s.first() != Some(&b'#') {
        return rgb(128, 128, 128);
    }
    pos += 1;
    let mut ok = true;
    let mut vals = [0u32; 3];
    for v in &mut vals {
        match scan_hex(s, &mut pos, 2) {
            Some(x) => *v = x,
            None => {
                ok = false;
                break;
            }
        }
    }
    if ok {
        return rgb(vals[0], vals[1], vals[2]);
    }
    let mut pos = 1usize;
    let mut vals = [0u32; 3];
    for v in &mut vals {
        match scan_hex(s, &mut pos, 1) {
            Some(x) => *v = x,
            None => return rgb(128, 128, 128),
        }
    }
    rgb(vals[0] * 17, vals[1] * 17, vals[2] * 17)
}

fn scan_uint(s: &[u8], pos: &mut usize) -> Option<u32> {
    skip_scanf_space(s, pos);
    let start = *pos;
    let mut p = *pos;
    let mut neg = false;
    if p < s.len() && (s[p] == b'+' || s[p] == b'-') {
        neg = s[p] == b'-';
        p += 1;
    }
    let dstart = p;
    let mut val: u64 = 0;
    let mut overflow = false;
    while p < s.len() && is_digit(s[p]) {
        let d = (s[p] - b'0') as u64;
        if !overflow {
            if val > (u32::MAX as u64 - d) / 10 {
                overflow = true;
            } else {
                val = val * 10 + d;
            }
        }
        p += 1;
    }
    if p == dstart {
        *pos = start;
        return None;
    }
    let mut out = if overflow { u32::MAX } else { val as u32 };
    if neg {
        out = 0u32.wrapping_sub(out);
    }
    *pos = p;
    Some(out)
}

fn parse_rgb_int(s: &[u8]) -> Option<[u32; 3]> {
    if !s.starts_with(b"rgb(") {
        return None;
    }
    let mut pos = 4usize;
    let mut out = [0u32; 3];
    for (i, v) in out.iter_mut().enumerate() {
        *v = scan_uint(s, &mut pos)?;
        if i < 2 {
            if s.get(pos).copied() != Some(b',') {
                return None;
            }
            pos += 1;
        }
    }
    Some(out)
}

fn round_f32(x: f32) -> f32 {
    x.round()
}

fn parse_color_rgb(s: &[u8]) -> u32 {
    let mut rgbi = [0u32; 3];
    if let Some(v) = parse_rgb_int(s) {
        rgbi = v;
    } else {
        let mut rgbf = [0.0f32; 3];
        let mut idx = 4usize;
        let delimiters = *b",,)";
        let mut ok = true;
        for i in 0..3 {
            while idx < s.len() && is_space(s[idx]) && s[idx] != 0 {
                idx += 1;
            }
            if idx < s.len() && s[idx] == b'+' {
                idx += 1;
            }
            if idx >= s.len() {
                ok = false;
                break;
            }
            rgbf[i] = atof(&s[idx..]) as f32;
            while idx < s.len() && is_digit(s[idx]) {
                idx += 1;
            }
            if idx < s.len() && s[idx] == b'.' {
                idx += 1;
                if idx >= s.len() || !is_digit(s[idx]) {
                    ok = false;
                    break;
                }
                while idx < s.len() && is_digit(s[idx]) {
                    idx += 1;
                }
            }
            if idx < s.len() && s[idx] == b'%' {
                idx += 1;
            } else {
                ok = false;
                break;
            }
            while idx < s.len() && is_space(s[idx]) && s[idx] != 0 {
                idx += 1;
            }
            if idx < s.len() && s[idx] == delimiters[i] {
                idx += 1;
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            for i in 0..3 {
                rgbi[i] = round_f32(rgbf[i] * 2.55) as u32;
            }
        } else {
            rgbi = [128, 128, 128];
        }
    }
    for v in &mut rgbi {
        if *v > 255 {
            *v = 255;
        }
    }
    rgb(rgbi[0], rgbi[1], rgbi[2])
}

const COLORS: [(&[u8], u32); 10] = [
    (b"red", 0x0000ff),
    (b"green", 0x008000),
    (b"blue", 0xff0000),
    (b"yellow", 0x00ffff),
    (b"cyan", 0xffff00),
    (b"magenta", 0xff00ff),
    (b"black", 0x000000),
    (b"grey", 0x808080),
    (b"gray", 0x808080),
    (b"white", 0xffffff),
];

fn parse_color_name(s: &[u8]) -> u32 {
    for &(name, color) in &COLORS {
        if name == s {
            return color;
        }
    }
    rgb(128, 128, 128)
}

fn parse_color(s: &[u8]) -> u32 {
    let s = cstr(s);
    let mut start = 0usize;
    while start < s.len() && s[start] == b' ' {
        start += 1;
    }
    let s = &s[start..];
    let len = s.len();
    if len >= 1 && s[0] == b'#' {
        parse_color_hex(s)
    } else if len >= 4 && s.starts_with(b"rgb(") {
        parse_color_rgb(s)
    } else {
        parse_color_name(s)
    }
}

// ---------------------------------------------------------------------------
// Stroke dash array and attribute parsing

fn get_next_dash_item(s: &[u8], idx: &mut usize, out: &mut [u8; 64]) -> usize {
    let mut n = 0usize;
    out[0] = 0;
    while *idx < s.len() && (is_space(s[*idx]) || s[*idx] == b',') {
        *idx += 1;
    }
    while *idx < s.len() && !is_space(s[*idx]) && s[*idx] != b',' {
        if n < 63 {
            out[n] = s[*idx];
            n += 1;
        }
        *idx += 1;
    }
    out[n] = 0;
    *idx
}

impl Parser {
    fn parse_stroke_dash_array(&self, s: &[u8], out: &mut [f32; NSVG_MAX_DASHES]) -> i32 {
        if s.first().copied() == Some(b'n') {
            return 0;
        }
        let mut count = 0usize;
        let mut idx = 0usize;
        let len = self.actual_length();
        while idx < s.len() {
            let mut item = [0u8; 64];
            idx = get_next_dash_item(s, &mut idx, &mut item);
            if item[0] == 0 {
                break;
            }
            if count < NSVG_MAX_DASHES {
                let v = self.parse_coordinate(&item, 0.0, len);
                out[count] = v.abs();
                count += 1;
            }
        }
        let mut sum = 0.0f32;
        for &v in out.iter().take(count) {
            sum += v;
        }
        if sum <= 1e-6f32 {
            count = 0;
        }
        count as i32
    }

    fn split_name_value_ranges(
        s: &[u8],
        start: usize,
        end: usize,
    ) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let len = s.len();
        let at = |i: usize| -> u8 {
            if i < len {
                s[i]
            } else {
                0
            }
        };
        let mut strp = start;
        while strp < end && at(strp) != b':' {
            strp += 1;
        }
        let val = strp;
        while strp > start && (at(strp) == b':' || is_space(at(strp))) {
            strp -= 1;
        }
        strp += 1;
        let n_name = strp.saturating_sub(start).min(511);
        let name_start = start.min(len);
        let name_stop = start.saturating_add(n_name).min(len);
        let mut name_end = name_start;
        while name_end < name_stop && s[name_end] != 0 {
            name_end += 1;
        }
        let mut val = val;
        while val < end && (at(val) == b':' || is_space(at(val))) {
            val += 1;
        }
        let n_val = end.saturating_sub(val).min(511);
        let val_start = val.min(len);
        let val_stop = val.saturating_add(n_val).min(len);
        let mut val_end = val_start;
        while val_end < val_stop && s[val_end] != 0 {
            val_end += 1;
        }
        (name_start..name_end, val_start..val_end)
    }

    fn run_style_jobs(&mut self, mut stack: Vec<StyleJob>) {
        let mut active_classes: Vec<Vec<u8>> = Vec::new();
        let mut jobs = 0usize;
        while let Some(job) = stack.pop() {
            jobs += 1;
            if jobs > MAX_STYLE_JOBS {
                break;
            }
            match job {
                StyleJob::EndClass => {
                    active_classes.pop();
                }
                StyleJob::ClassValue { data, pos, end } => {
                    let mut pos = pos;
                    while pos < end && is_space(data[pos]) {
                        pos += 1;
                    }
                    if pos >= end {
                        continue;
                    }
                    let start = pos;
                    while pos < end && !is_space(data[pos]) {
                        pos += 1;
                    }
                    let class = &data[start..pos];
                    if pos < end {
                        stack.push(StyleJob::ClassValue {
                            data: data.clone(),
                            pos,
                            end,
                        });
                    }
                    if active_classes
                        .iter()
                        .any(|active| active.as_slice() == class)
                    {
                        continue;
                    }
                    let matches: Vec<Vec<u8>> = self
                        .styles
                        .iter()
                        .rev()
                        .filter(|st| st.class_name.as_slice() == class)
                        .map(|st| st.properties.clone())
                        .collect();
                    if matches.is_empty() {
                        continue;
                    }
                    active_classes.push(class.to_vec());
                    stack.push(StyleJob::EndClass);
                    for props in matches.into_iter().rev() {
                        let data: Rc<[u8]> = Rc::from(props.as_slice());
                        let end = data.len();
                        stack.push(StyleJob::Props {
                            data,
                            base: 0,
                            pos: 0,
                            end,
                        });
                    }
                }
                StyleJob::Props {
                    data,
                    base,
                    pos,
                    end,
                } => {
                    let mut pos = pos;
                    loop {
                        while pos < end && is_space(data[pos]) {
                            pos += 1;
                        }
                        if pos >= end {
                            break;
                        }
                        let s = &data[base..end];
                        let len = s.len();
                        let start = pos - base;
                        let mut p = start;
                        while p < len && s[p] != b';' {
                            p += 1;
                        }
                        let mut decl_end = p;
                        while decl_end > start {
                            let c = if decl_end < len { s[decl_end] } else { 0 };
                            if c == b';' || is_space(c) {
                                decl_end -= 1;
                            } else {
                                break;
                            }
                        }
                        decl_end += 1;
                        let (name_range, value_range) =
                            Self::split_name_value_ranges(s, start, decl_end);
                        let next_pos = if p < len { base + p + 1 } else { end };
                        let is_class = &s[name_range.clone()] == b"class";
                        let is_style = &s[name_range.clone()] == b"style";
                        if is_class || is_style {
                            let value_start = base + value_range.start;
                            let value_end = base + value_range.end;
                            if next_pos < end {
                                stack.push(StyleJob::Props {
                                    data: data.clone(),
                                    base,
                                    pos: next_pos,
                                    end,
                                });
                            }
                            if is_class {
                                stack.push(StyleJob::ClassValue {
                                    data: data.clone(),
                                    pos: value_start,
                                    end: value_end,
                                });
                            } else {
                                stack.push(StyleJob::Props {
                                    data: data.clone(),
                                    base: value_start,
                                    pos: value_start,
                                    end: value_end,
                                });
                            }
                            break;
                        }
                        let name = &s[name_range];
                        let value = &s[value_range];
                        self.parse_attr(name, value);
                        pos = next_pos;
                    }
                }
            }
        }
    }

    fn parse_style(&mut self, s: &[u8]) {
        let data: Rc<[u8]> = Rc::from(s);
        let end = data.len();
        self.run_style_jobs(vec![StyleJob::Props {
            data,
            base: 0,
            pos: 0,
            end,
        }]);
    }

    fn apply_class_styles(&mut self, value: &[u8]) {
        let data: Rc<[u8]> = Rc::from(value);
        let end = data.len();
        self.run_style_jobs(vec![StyleJob::ClassValue { data, pos: 0, end }]);
    }

    fn parse_attr(&mut self, name: &[u8], value: &[u8]) -> bool {
        let name = cstr(name);
        let value = cstr(value);
        if name == b"style" {
            self.parse_style(value);
        } else if name == b"display" {
            if value == b"none" {
                self.get_attr_mut().visible = 0;
            }
        } else if name == b"fill" {
            if value == b"none" {
                self.get_attr_mut().has_fill = 0;
            } else if value.starts_with(b"url(") {
                let id = Self::parse_url(value);
                let a = self.get_attr_mut();
                a.has_fill = 2;
                a.fill_gradient = id;
            } else {
                let color = parse_color(value);
                let a = self.get_attr_mut();
                a.has_fill = 1;
                a.fill_color = color;
            }
        } else if name == b"opacity" {
            let v = parse_opacity(value);
            self.get_attr_mut().opacity = v;
        } else if name == b"fill-opacity" {
            let v = parse_opacity(value);
            self.get_attr_mut().fill_opacity = v;
        } else if name == b"stroke" {
            if value == b"none" {
                self.get_attr_mut().has_stroke = 0;
            } else if value.starts_with(b"url(") {
                let id = Self::parse_url(value);
                let a = self.get_attr_mut();
                a.has_stroke = 2;
                a.stroke_gradient = id;
            } else {
                let color = parse_color(value);
                let a = self.get_attr_mut();
                a.has_stroke = 1;
                a.stroke_color = color;
            }
        } else if name == b"stroke-width" {
            let len = self.actual_length();
            let v = self.parse_coordinate(value, 0.0, len);
            self.get_attr_mut().stroke_width = v;
        } else if name == b"stroke-dasharray" {
            let mut arr = [0.0f32; NSVG_MAX_DASHES];
            let cnt = self.parse_stroke_dash_array(value, &mut arr);
            let a = self.get_attr_mut();
            a.stroke_dash_count = cnt;
            a.stroke_dash_array = arr;
        } else if name == b"stroke-dashoffset" {
            let len = self.actual_length();
            let v = self.parse_coordinate(value, 0.0, len);
            self.get_attr_mut().stroke_dash_offset = v;
        } else if name == b"stroke-opacity" {
            let v = parse_opacity(value);
            self.get_attr_mut().stroke_opacity = v;
        } else if name == b"stroke-linecap" {
            let v = parse_line_cap(value);
            self.get_attr_mut().stroke_line_cap = v;
        } else if name == b"stroke-linejoin" {
            let v = parse_line_join(value);
            self.get_attr_mut().stroke_line_join = v;
        } else if name == b"stroke-miterlimit" {
            let v = parse_miter_limit(value);
            self.get_attr_mut().miter_limit = v;
        } else if name == b"fill-rule" {
            let v = parse_fill_rule(value);
            self.get_attr_mut().fill_rule = v;
        } else if name == b"font-size" {
            let len = self.actual_length();
            let v = self.parse_coordinate(value, 0.0, len);
            self.get_attr_mut().font_size = v;
        } else if name == b"transform" {
            let mut xf = [0.0f32; 6];
            self.parse_transform(&mut xf, value);
            xform_premultiply(&mut self.get_attr_mut().xform, &xf);
        } else if name == b"stop-color" {
            let v = parse_color(value);
            self.get_attr_mut().stop_color = v;
        } else if name == b"stop-opacity" {
            let v = parse_opacity(value);
            self.get_attr_mut().stop_opacity = v;
        } else if name == b"offset" {
            let v = self.parse_coordinate(value, 0.0, 1.0);
            self.get_attr_mut().stop_offset = v;
        } else if name == b"paint-order" {
            let v = parse_paint_order(value);
            self.get_attr_mut().paint_order = v;
        } else if name == b"id" {
            let id = value[..value.len().min(63)].to_vec();
            self.get_attr_mut().id = id;
        } else if name == b"class" {
            self.apply_class_styles(value);
        } else {
            return false;
        }
        true
    }

    fn parse_attribs(&mut self, attrs: &[(&[u8], &[u8])]) {
        for &(n, v) in attrs {
            if n == b"style" {
                self.parse_style(v);
            } else {
                self.parse_attr(n, v);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Path building and geometry elements

fn sqr(x: f32) -> f32 {
    x * x
}

fn vmag(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

fn vecrat(ux: f32, uy: f32, vx: f32, vy: f32) -> f32 {
    (ux * vx + uy * vy) / (vmag(ux, uy) * vmag(vx, vy))
}

#[allow(clippy::manual_clamp)]
// Mirrors C: clamp vecrat to [-1, 1] before acos so NaN/in-range behaviour
// matches the upstream C exactly.
fn vecang(ux: f32, uy: f32, vx: f32, vy: f32) -> f32 {
    let mut r = vecrat(ux, uy, vx, vy);
    if r < -1.0 {
        r = -1.0;
    }
    if r > 1.0 {
        r = 1.0;
    }
    let sign = if ux * vy < uy * vx { -1.0 } else { 1.0 };
    sign * r.acos()
}

fn c_f32_to_i32(x: f32) -> i32 {
    if x.is_nan() || x >= 2147483648.0f32 || x < -2147483648.0f32 {
        i32::MIN
    } else {
        x as i32
    }
}

fn args_per_element(cmd: u8) -> i32 {
    match cmd {
        b'v' | b'V' | b'h' | b'H' => 1,
        b'm' | b'M' | b'l' | b'L' | b't' | b'T' => 2,
        b'q' | b'Q' | b's' | b'S' => 4,
        b'c' | b'C' => 6,
        b'a' | b'A' => 7,
        b'z' | b'Z' => 0,
        _ => -1,
    }
}

fn get_next_path_item(s: &[u8], idx: &mut usize, out: &mut [u8; 64]) -> usize {
    out[0] = 0;
    while *idx < s.len() && (is_space(s[*idx]) || s[*idx] == b',') {
        *idx += 1;
    }
    if *idx >= s.len() {
        return *idx;
    }
    let b = s[*idx];
    if b == b'-' || b == b'+' || b == b'.' || is_digit(b) {
        *idx = parse_number(s, *idx, out);
    } else {
        out[0] = b;
        out[1] = 0;
        *idx += 1;
    }
    *idx
}

fn get_next_path_item_arc_flag(s: &[u8], idx: &mut usize, out: &mut [u8; 64]) -> usize {
    out[0] = 0;
    while *idx < s.len() && (is_space(s[*idx]) || s[*idx] == b',') {
        *idx += 1;
    }
    if *idx >= s.len() {
        return *idx;
    }
    if s[*idx] == b'0' || s[*idx] == b'1' {
        out[0] = s[*idx];
        out[1] = 0;
        *idx += 1;
    }
    *idx
}

impl Parser {
    fn reset_path(&mut self) {
        self.pts.clear();
    }

    fn npts(&self) -> usize {
        self.pts.len() / 2
    }

    fn add_point(&mut self, x: f32, y: f32) {
        self.pts.push(x);
        self.pts.push(y);
    }

    fn move_to(&mut self, x: f32, y: f32) {
        if self.pts.len() >= 2 {
            let n = self.pts.len();
            self.pts[n - 2] = x;
            self.pts[n - 1] = y;
        } else {
            self.add_point(x, y);
        }
    }

    fn line_to(&mut self, x: f32, y: f32) {
        if self.pts.len() >= 2 {
            let n = self.pts.len();
            let px = self.pts[n - 2];
            let py = self.pts[n - 1];
            let dx = x - px;
            let dy = y - py;
            self.add_point(px + dx / 3.0, py + dy / 3.0);
            self.add_point(x - dx / 3.0, y - dy / 3.0);
            self.add_point(x, y);
        }
    }

    fn cubic_bez_to(&mut self, cpx1: f32, cpy1: f32, cpx2: f32, cpy2: f32, x: f32, y: f32) {
        if self.pts.len() >= 2 {
            self.add_point(cpx1, cpy1);
            self.add_point(cpx2, cpy2);
            self.add_point(x, y);
        }
    }

    fn add_path(&mut self, closed: bool) {
        if self.npts() < 4 {
            return;
        }
        if closed {
            let x0 = self.pts[0];
            let y0 = self.pts[1];
            self.line_to(x0, y0);
        }
        if self.npts() % 3 != 1 {
            return;
        }
        let npts = self.npts();
        let xf = self.get_attr().xform;
        let mut path = Path {
            pts: Vec::with_capacity(npts * 2),
            closed,
            bounds: [0.0; 4],
        };
        for i in 0..npts {
            let (x, y) = xform_point(self.pts[i * 2], self.pts[i * 2 + 1], &xf);
            path.pts.push(x);
            path.pts.push(y);
        }
        let mut i = 0usize;
        while i < npts - 1 {
            let mut bounds = [0.0f32; 4];
            curve_bounds(&mut bounds, &path.pts[i * 2..i * 2 + 8]);
            if i == 0 {
                path.bounds = bounds;
            } else {
                path.bounds[0] = minf(path.bounds[0], bounds[0]);
                path.bounds[1] = minf(path.bounds[1], bounds[1]);
                path.bounds[2] = maxf(path.bounds[2], bounds[2]);
                path.bounds[3] = maxf(path.bounds[3], bounds[3]);
            }
            i += 3;
        }
        self.plist.push(path);
    }

    fn path_arc_to(&mut self, cpx: &mut f32, cpy: &mut f32, args: &[f32], rel: bool) {
        let rx = args[0].abs();
        let ry = args[1].abs();
        let rotx = args[2] / 180.0 * NSVG_PI;
        let fa = if args[3].abs() > 1e-6f32 { 1 } else { 0 };
        let fs = if args[4].abs() > 1e-6f32 { 1 } else { 0 };
        let x1 = *cpx;
        let y1 = *cpy;
        let (x2, y2) = if rel {
            (*cpx + args[5], *cpy + args[6])
        } else {
            (args[5], args[6])
        };

        let dx = x1 - x2;
        let dy = y1 - y2;
        let mut d = (dx * dx + dy * dy).sqrt();
        if d < 1e-6f32 || rx < 1e-6f32 || ry < 1e-6f32 {
            self.line_to(x2, y2);
            *cpx = x2;
            *cpy = y2;
            return;
        }

        let sinrx = rotx.sin();
        let cosrx = rotx.cos();
        let x1p = cosrx * dx / 2.0 + sinrx * dy / 2.0;
        let y1p = -sinrx * dx / 2.0 + cosrx * dy / 2.0;
        d = sqr(x1p) / sqr(rx) + sqr(y1p) / sqr(ry);
        let (mut rx, mut ry) = (rx, ry);
        if d > 1.0 {
            d = d.sqrt();
            rx *= d;
            ry *= d;
        }
        let mut s = 0.0f32;
        let mut sa = sqr(rx) * sqr(ry) - sqr(rx) * sqr(y1p) - sqr(ry) * sqr(x1p);
        let sb = sqr(rx) * sqr(y1p) + sqr(ry) * sqr(x1p);
        if sa < 0.0 {
            sa = 0.0;
        }
        if sb > 0.0 {
            s = (sa / sb).sqrt();
        }
        if fa == fs {
            s = -s;
        }
        let cxp = s * rx * y1p / ry;
        let cyp = s * -ry * x1p / rx;

        let cx = (x1 + x2) / 2.0 + cosrx * cxp - sinrx * cyp;
        let cy = (y1 + y2) / 2.0 + sinrx * cxp + cosrx * cyp;
        let ux = (x1p - cxp) / rx;
        let uy = (y1p - cyp) / ry;
        let vx = (-x1p - cxp) / rx;
        let vy = (-y1p - cyp) / ry;
        let a1 = vecang(1.0, 0.0, ux, uy);
        let mut da = vecang(ux, uy, vx, vy);

        if fs == 0 && da > 0.0 {
            da -= 2.0 * NSVG_PI;
        } else if fs == 1 && da < 0.0 {
            da += 2.0 * NSVG_PI;
        }

        let t = [cosrx, sinrx, -sinrx, cosrx, cx, cy];
        let ndivs = c_f32_to_i32(da.abs() / (NSVG_PI * 0.5) + 1.0);
        let mut hda = (da / (ndivs as f32)) / 2.0;
        if hda < 1e-3 && hda > -1e-3 {
            hda *= 0.5;
        } else {
            hda = (1.0 - hda.cos()) / hda.sin();
        }
        let mut kappa = (4.0 / 3.0 * hda).abs();
        if da < 0.0 {
            kappa = -kappa;
        }

        let mut px = 0.0f32;
        let mut py = 0.0f32;
        let mut ptanx = 0.0f32;
        let mut ptany = 0.0f32;
        let mut i = 0i32;
        while i <= ndivs {
            let a = a1 + da * ((i as f32) / (ndivs as f32));
            let dx = a.cos();
            let dy = a.sin();
            let (x, y) = xform_point(dx * rx, dy * ry, &t);
            let (tanx, tany) = xform_vec(-dy * rx * kappa, dx * ry * kappa, &t);
            if i > 0 {
                self.cubic_bez_to(px + ptanx, py + ptany, x - tanx, y - tany, x, y);
            }
            px = x;
            py = y;
            ptanx = tanx;
            ptany = tany;
            i += 1;
        }
        *cpx = x2;
        *cpy = y2;
    }

    fn parse_path(&mut self, attrs: &[(&[u8], &[u8])]) {
        let mut d: Option<&[u8]> = None;
        for &(n, v) in attrs {
            if n == b"d" {
                d = Some(v);
            } else {
                self.parse_attribs(&[(n, v)]);
            }
        }
        if let Some(s) = d {
            self.reset_path();
            let mut cpx = 0.0f32;
            let mut cpy = 0.0f32;
            let mut cpx2 = 0.0f32;
            let mut cpy2 = 0.0f32;
            let mut init_point = false;
            let mut closed_flag = false;
            let mut cmd = 0u8;
            let mut rargs = 0i32;
            let mut args = [0.0f32; 10];
            let mut nargs = 0usize;
            let mut idx = 0usize;
            while idx < s.len() {
                let mut item = [0u8; 64];
                item[0] = 0;
                if (cmd == b'A' || cmd == b'a') && (nargs == 3 || nargs == 4) {
                    idx = get_next_path_item_arc_flag(s, &mut idx, &mut item);
                }
                if item[0] == 0 {
                    idx = get_next_path_item(s, &mut idx, &mut item);
                }
                if item[0] == 0 {
                    break;
                }
                if cmd != 0 && is_coordinate(&item) {
                    if nargs < 10 {
                        args[nargs] = atof(&item) as f32;
                        nargs += 1;
                    }
                    if nargs as i32 >= rargs {
                        match cmd {
                            b'm' | b'M' => {
                                let rel = cmd == b'm';
                                if rel {
                                    cpx += args[0];
                                    cpy += args[1];
                                } else {
                                    cpx = args[0];
                                    cpy = args[1];
                                }
                                self.move_to(cpx, cpy);
                                cmd = if cmd == b'm' { b'l' } else { b'L' };
                                rargs = args_per_element(cmd);
                                cpx2 = cpx;
                                cpy2 = cpy;
                                init_point = true;
                            }
                            b'l' | b'L' => {
                                let rel = cmd == b'l';
                                if rel {
                                    cpx += args[0];
                                    cpy += args[1];
                                } else {
                                    cpx = args[0];
                                    cpy = args[1];
                                }
                                self.line_to(cpx, cpy);
                                cpx2 = cpx;
                                cpy2 = cpy;
                            }
                            b'H' | b'h' => {
                                if cmd == b'h' {
                                    cpx += args[0];
                                } else {
                                    cpx = args[0];
                                }
                                self.line_to(cpx, cpy);
                                cpx2 = cpx;
                                cpy2 = cpy;
                            }
                            b'V' | b'v' => {
                                if cmd == b'v' {
                                    cpy += args[0];
                                } else {
                                    cpy = args[0];
                                }
                                self.line_to(cpx, cpy);
                                cpx2 = cpx;
                                cpy2 = cpy;
                            }
                            b'C' | b'c' => {
                                let rel = cmd == b'c';
                                let (cx1, cy1, cx2, cy2, x2, y2);
                                if rel {
                                    cx1 = cpx + args[0];
                                    cy1 = cpy + args[1];
                                    cx2 = cpx + args[2];
                                    cy2 = cpy + args[3];
                                    x2 = cpx + args[4];
                                    y2 = cpy + args[5];
                                } else {
                                    cx1 = args[0];
                                    cy1 = args[1];
                                    cx2 = args[2];
                                    cy2 = args[3];
                                    x2 = args[4];
                                    y2 = args[5];
                                }
                                self.cubic_bez_to(cx1, cy1, cx2, cy2, x2, y2);
                                cpx2 = cx2;
                                cpy2 = cy2;
                                cpx = x2;
                                cpy = y2;
                            }
                            b'S' | b's' => {
                                let x1 = cpx;
                                let y1 = cpy;
                                let (cx2, cy2, x2, y2);
                                if cmd == b's' {
                                    cx2 = cpx + args[0];
                                    cy2 = cpy + args[1];
                                    x2 = cpx + args[2];
                                    y2 = cpy + args[3];
                                } else {
                                    cx2 = args[0];
                                    cy2 = args[1];
                                    x2 = args[2];
                                    y2 = args[3];
                                }
                                let cx1 = 2.0 * x1 - cpx2;
                                let cy1 = 2.0 * y1 - cpy2;
                                self.cubic_bez_to(cx1, cy1, cx2, cy2, x2, y2);
                                cpx2 = cx2;
                                cpy2 = cy2;
                                cpx = x2;
                                cpy = y2;
                            }
                            b'Q' | b'q' => {
                                let x1 = cpx;
                                let y1 = cpy;
                                let (cx, cy, x2, y2);
                                if cmd == b'q' {
                                    cx = cpx + args[0];
                                    cy = cpy + args[1];
                                    x2 = cpx + args[2];
                                    y2 = cpy + args[3];
                                } else {
                                    cx = args[0];
                                    cy = args[1];
                                    x2 = args[2];
                                    y2 = args[3];
                                }
                                let cx1 = x1 + 2.0 / 3.0 * (cx - x1);
                                let cy1 = y1 + 2.0 / 3.0 * (cy - y1);
                                let cx2 = x2 + 2.0 / 3.0 * (cx - x2);
                                let cy2 = y2 + 2.0 / 3.0 * (cy - y2);
                                self.cubic_bez_to(cx1, cy1, cx2, cy2, x2, y2);
                                cpx2 = cx;
                                cpy2 = cy;
                                cpx = x2;
                                cpy = y2;
                            }
                            b'T' | b't' => {
                                let x1 = cpx;
                                let y1 = cpy;
                                let (x2, y2);
                                if cmd == b't' {
                                    x2 = cpx + args[0];
                                    y2 = cpy + args[1];
                                } else {
                                    x2 = args[0];
                                    y2 = args[1];
                                }
                                let cx = 2.0 * x1 - cpx2;
                                let cy = 2.0 * y1 - cpy2;
                                let cx1 = x1 + 2.0 / 3.0 * (cx - x1);
                                let cy1 = y1 + 2.0 / 3.0 * (cy - y1);
                                let cx2 = x2 + 2.0 / 3.0 * (cx - x2);
                                let cy2 = y2 + 2.0 / 3.0 * (cy - y2);
                                self.cubic_bez_to(cx1, cy1, cx2, cy2, x2, y2);
                                cpx2 = cx;
                                cpy2 = cy;
                                cpx = x2;
                                cpy = y2;
                            }
                            b'A' | b'a' => {
                                let rel = cmd == b'a';
                                self.path_arc_to(&mut cpx, &mut cpy, &args, rel);
                                cpx2 = cpx;
                                cpy2 = cpy;
                            }
                            _ => {
                                if nargs >= 2 {
                                    cpx = args[nargs - 2];
                                    cpy = args[nargs - 1];
                                    cpx2 = cpx;
                                    cpy2 = cpy;
                                }
                            }
                        }
                        nargs = 0;
                    }
                } else {
                    cmd = item[0];
                    if cmd == b'M' || cmd == b'm' {
                        if self.npts() > 0 {
                            self.add_path(closed_flag);
                        }
                        self.reset_path();
                        closed_flag = false;
                        nargs = 0;
                    } else if !init_point {
                        cmd = 0;
                    }
                    if cmd == b'Z' || cmd == b'z' {
                        closed_flag = true;
                        if self.npts() > 0 {
                            cpx = self.pts[0];
                            cpy = self.pts[1];
                            cpx2 = cpx;
                            cpy2 = cpy;
                            self.add_path(closed_flag);
                        }
                        self.reset_path();
                        self.move_to(cpx, cpy);
                        closed_flag = false;
                        nargs = 0;
                    }
                    rargs = args_per_element(cmd);
                    if rargs == -1 {
                        cmd = 0;
                        rargs = 0;
                    }
                }
            }
            if self.npts() > 0 {
                self.add_path(closed_flag);
            }
        }
        self.add_shape();
    }
}

// ---------------------------------------------------------------------------
// SVG element handlers

impl Parser {
    fn parse_rect(&mut self, attrs: &[(&[u8], &[u8])]) {
        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let mut w = 0.0f32;
        let mut h = 0.0f32;
        let mut rx = -1.0f32;
        let mut ry = -1.0f32;
        for &(n, v) in attrs {
            if !self.parse_attr(n, v) {
                if n == b"x" {
                    x = self.parse_coordinate(v, self.actual_orig_x(), self.actual_width());
                }
                if n == b"y" {
                    y = self.parse_coordinate(v, self.actual_orig_y(), self.actual_height());
                }
                if n == b"width" {
                    w = self.parse_coordinate(v, 0.0, self.actual_width());
                }
                if n == b"height" {
                    h = self.parse_coordinate(v, 0.0, self.actual_height());
                }
                if n == b"rx" {
                    rx = self.parse_coordinate(v, 0.0, self.actual_width()).abs();
                }
                if n == b"ry" {
                    ry = self.parse_coordinate(v, 0.0, self.actual_height()).abs();
                }
            }
        }
        if rx < 0.0 && ry > 0.0 {
            rx = ry;
        }
        if ry < 0.0 && rx > 0.0 {
            ry = rx;
        }
        if rx < 0.0 {
            rx = 0.0;
        }
        if ry < 0.0 {
            ry = 0.0;
        }
        if rx > w / 2.0 {
            rx = w / 2.0;
        }
        if ry > h / 2.0 {
            ry = h / 2.0;
        }
        if w != 0.0 && h != 0.0 {
            self.reset_path();
            if rx < 0.00001f32 || ry < 0.0001f32 {
                self.move_to(x, y);
                self.line_to(x + w, y);
                self.line_to(x + w, y + h);
                self.line_to(x, y + h);
            } else {
                self.move_to(x + rx, y);
                self.line_to(x + w - rx, y);
                self.cubic_bez_to(
                    x + w - rx * (1.0 - NSVG_KAPPA90),
                    y,
                    x + w,
                    y + ry * (1.0 - NSVG_KAPPA90),
                    x + w,
                    y + ry,
                );
                self.line_to(x + w, y + h - ry);
                self.cubic_bez_to(
                    x + w,
                    y + h - ry * (1.0 - NSVG_KAPPA90),
                    x + w - rx * (1.0 - NSVG_KAPPA90),
                    y + h,
                    x + w - rx,
                    y + h,
                );
                self.line_to(x + rx, y + h);
                self.cubic_bez_to(
                    x + rx * (1.0 - NSVG_KAPPA90),
                    y + h,
                    x,
                    y + h - ry * (1.0 - NSVG_KAPPA90),
                    x,
                    y + h - ry,
                );
                self.line_to(x, y + ry);
                self.cubic_bez_to(
                    x,
                    y + ry * (1.0 - NSVG_KAPPA90),
                    x + rx * (1.0 - NSVG_KAPPA90),
                    y,
                    x + rx,
                    y,
                );
            }
            self.add_path(true);
            self.add_shape();
        }
    }

    fn parse_circle(&mut self, attrs: &[(&[u8], &[u8])]) {
        let mut cx = 0.0f32;
        let mut cy = 0.0f32;
        let mut r = 0.0f32;
        for &(n, v) in attrs {
            if !self.parse_attr(n, v) {
                if n == b"cx" {
                    cx = self.parse_coordinate(v, self.actual_orig_x(), self.actual_width());
                }
                if n == b"cy" {
                    cy = self.parse_coordinate(v, self.actual_orig_y(), self.actual_height());
                }
                if n == b"r" {
                    r = self.parse_coordinate(v, 0.0, self.actual_length()).abs();
                }
            }
        }
        if r > 0.0 {
            self.reset_path();
            self.move_to(cx + r, cy);
            self.cubic_bez_to(
                cx + r,
                cy + r * NSVG_KAPPA90,
                cx + r * NSVG_KAPPA90,
                cy + r,
                cx,
                cy + r,
            );
            self.cubic_bez_to(
                cx - r * NSVG_KAPPA90,
                cy + r,
                cx - r,
                cy + r * NSVG_KAPPA90,
                cx - r,
                cy,
            );
            self.cubic_bez_to(
                cx - r,
                cy - r * NSVG_KAPPA90,
                cx - r * NSVG_KAPPA90,
                cy - r,
                cx,
                cy - r,
            );
            self.cubic_bez_to(
                cx + r * NSVG_KAPPA90,
                cy - r,
                cx + r,
                cy - r * NSVG_KAPPA90,
                cx + r,
                cy,
            );
            self.add_path(true);
            self.add_shape();
        }
    }

    fn parse_ellipse(&mut self, attrs: &[(&[u8], &[u8])]) {
        let mut cx = 0.0f32;
        let mut cy = 0.0f32;
        let mut rx = 0.0f32;
        let mut ry = 0.0f32;
        for &(n, v) in attrs {
            if !self.parse_attr(n, v) {
                if n == b"cx" {
                    cx = self.parse_coordinate(v, self.actual_orig_x(), self.actual_width());
                }
                if n == b"cy" {
                    cy = self.parse_coordinate(v, self.actual_orig_y(), self.actual_height());
                }
                if n == b"rx" {
                    rx = self.parse_coordinate(v, 0.0, self.actual_width()).abs();
                }
                if n == b"ry" {
                    ry = self.parse_coordinate(v, 0.0, self.actual_height()).abs();
                }
            }
        }
        if rx > 0.0 && ry > 0.0 {
            self.reset_path();
            self.move_to(cx + rx, cy);
            self.cubic_bez_to(
                cx + rx,
                cy + ry * NSVG_KAPPA90,
                cx + rx * NSVG_KAPPA90,
                cy + ry,
                cx,
                cy + ry,
            );
            self.cubic_bez_to(
                cx - rx * NSVG_KAPPA90,
                cy + ry,
                cx - rx,
                cy + ry * NSVG_KAPPA90,
                cx - rx,
                cy,
            );
            self.cubic_bez_to(
                cx - rx,
                cy - ry * NSVG_KAPPA90,
                cx - rx * NSVG_KAPPA90,
                cy - ry,
                cx,
                cy - ry,
            );
            self.cubic_bez_to(
                cx + rx * NSVG_KAPPA90,
                cy - ry,
                cx + rx,
                cy - ry * NSVG_KAPPA90,
                cx + rx,
                cy,
            );
            self.add_path(true);
            self.add_shape();
        }
    }

    fn parse_line(&mut self, attrs: &[(&[u8], &[u8])]) {
        let mut x1 = 0.0f32;
        let mut y1 = 0.0f32;
        let mut x2 = 0.0f32;
        let mut y2 = 0.0f32;
        for &(n, v) in attrs {
            if !self.parse_attr(n, v) {
                if n == b"x1" {
                    x1 = self.parse_coordinate(v, self.actual_orig_x(), self.actual_width());
                }
                if n == b"y1" {
                    y1 = self.parse_coordinate(v, self.actual_orig_y(), self.actual_height());
                }
                if n == b"x2" {
                    x2 = self.parse_coordinate(v, self.actual_orig_x(), self.actual_width());
                }
                if n == b"y2" {
                    y2 = self.parse_coordinate(v, self.actual_orig_y(), self.actual_height());
                }
            }
        }
        self.reset_path();
        self.move_to(x1, y1);
        self.line_to(x2, y2);
        self.add_path(false);
        self.add_shape();
    }

    fn parse_poly(&mut self, attrs: &[(&[u8], &[u8])], close_flag: bool) {
        self.reset_path();
        let mut points: Option<&[u8]> = None;
        for &(n, v) in attrs {
            if !self.parse_attr(n, v) && n == b"points" {
                points = Some(v);
            }
        }
        if let Some(s) = points {
            let mut args = [0.0f32; 2];
            let mut nargs = 0usize;
            let mut npts = 0usize;
            let mut idx = 0usize;
            while idx < s.len() {
                let mut item = [0u8; 64];
                idx = get_next_path_item(s, &mut idx, &mut item);
                args[nargs] = atof(&item) as f32;
                nargs += 1;
                if nargs >= 2 {
                    if npts == 0 {
                        self.move_to(args[0], args[1]);
                    } else {
                        self.line_to(args[0], args[1]);
                    }
                    nargs = 0;
                    npts += 1;
                }
            }
        }
        self.add_path(close_flag);
        self.add_shape();
    }

    fn parse_svg(&mut self, attrs: &[(&[u8], &[u8])]) {
        for &(n, v) in attrs {
            if !self.parse_attr(n, v) {
                if n == b"width" {
                    let val = self.parse_coordinate(v, 0.0, 0.0);
                    self.image.width = val;
                } else if n == b"height" {
                    let val = self.parse_coordinate(v, 0.0, 0.0);
                    self.image.height = val;
                } else if n == b"viewBox" {
                    let s = v;
                    let mut buf = [0u8; 64];
                    let mut idx = 0usize;
                    let tmp = parse_number(s, idx, &mut buf);
                    idx = tmp;
                    self.view_minx = atof(&buf) as f32;
                    while idx < s.len() && (is_space(s[idx]) || s[idx] == b'%' || s[idx] == b',') {
                        idx += 1;
                    }
                    if idx >= s.len() {
                        return;
                    }
                    idx = parse_number(s, idx, &mut buf);
                    self.view_miny = atof(&buf) as f32;
                    while idx < s.len() && (is_space(s[idx]) || s[idx] == b'%' || s[idx] == b',') {
                        idx += 1;
                    }
                    if idx >= s.len() {
                        return;
                    }
                    idx = parse_number(s, idx, &mut buf);
                    self.view_width = atof(&buf) as f32;
                    while idx < s.len() && (is_space(s[idx]) || s[idx] == b'%' || s[idx] == b',') {
                        idx += 1;
                    }
                    if idx >= s.len() {
                        return;
                    }
                    let _ = parse_number(s, idx, &mut buf);
                    self.view_height = atof(&buf) as f32;
                } else if n == b"preserveAspectRatio" {
                    if find_subslice(v, b"none").is_some() {
                        self.align_type = NSVG_ALIGN_NONE;
                    } else {
                        if find_subslice(v, b"xMin").is_some() {
                            self.align_x = NSVG_ALIGN_MIN;
                        } else if find_subslice(v, b"xMid").is_some() {
                            self.align_x = NSVG_ALIGN_MID;
                        } else if find_subslice(v, b"xMax").is_some() {
                            self.align_x = NSVG_ALIGN_MAX;
                        }
                        if find_subslice(v, b"yMin").is_some() {
                            self.align_y = NSVG_ALIGN_MIN;
                        } else if find_subslice(v, b"yMid").is_some() {
                            self.align_y = NSVG_ALIGN_MID;
                        } else if find_subslice(v, b"yMax").is_some() {
                            self.align_y = NSVG_ALIGN_MAX;
                        }
                        self.align_type = NSVG_ALIGN_MEET;
                        if find_subslice(v, b"slice").is_some() {
                            self.align_type = NSVG_ALIGN_SLICE;
                        }
                    }
                }
            }
        }
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[derive(Clone, Copy, Debug)]
struct StopKey(f32);

impl PartialEq for StopKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.total_cmp(&other.0) == std::cmp::Ordering::Equal
    }
}

impl Eq for StopKey {}

impl Ord for StopKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl PartialOrd for StopKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn stop_key(value: f32) -> StopKey {
    if value == 0.0 {
        StopKey(0.0)
    } else {
        StopKey(value)
    }
}

/// Match the C parser's online insertion order for stops, including NaN
/// offsets, in O(n log n) time. NaN stops are appended at the end at insertion
/// time; later finite stops go before the first strictly greater finite value,
/// inheriting that successor's segment between appended NaNs (or the last
/// segment when there is no successor).
fn sort_stops_with_nan(stops: &mut Vec<GradientStop>) {
    let mut buckets: BTreeMap<StopKey, Vec<(GradientStop, usize)>> = BTreeMap::new();
    let mut nans: Vec<GradientStop> = Vec::new();
    for stop in stops.drain(..) {
        if stop.offset.is_nan() {
            nans.push(stop);
            continue;
        }
        let key = stop_key(stop.offset);
        let successor_segment = buckets
            .range((std::ops::Bound::Excluded(key), std::ops::Bound::Unbounded))
            .next()
            .and_then(|(_, entries)| entries.first())
            .map(|(_, segment)| *segment);
        let segment = successor_segment.unwrap_or(nans.len());
        buckets.entry(key).or_default().push((stop, segment));
    }
    let nans_len = nans.len();
    let mut segments: Vec<Vec<GradientStop>> = (0..=nans_len).map(|_| Vec::new()).collect();
    for entries in buckets.into_values() {
        for (stop, segment) in entries {
            segments[segment].push(stop);
        }
    }
    let mut out = Vec::with_capacity(stops.capacity());
    let mut nan_iter = nans.into_iter();
    for (i, segment) in segments.into_iter().enumerate() {
        out.extend(segment);
        if i < nans_len {
            if let Some(nan) = nan_iter.next() {
                out.push(nan);
            }
        }
    }
    *stops = out;
}

// ---------------------------------------------------------------------------
// Gradients

impl Parser {
    fn parse_gradient(&mut self, attrs: &[(&[u8], &[u8])], kind: i8) {
        let mut grad = GradientData {
            id: Vec::new(),
            ref_: Vec::new(),
            kind,
            coords: [Coordinate::default(); 5],
            spread: 0,
            units: NSVG_OBJECT_SPACE,
            xform: [0.0; 6],
            stops: Vec::new(),
        };
        if kind == NSVG_PAINT_LINEAR_GRADIENT {
            grad.coords[0] = coord(0.0, UNITS_PERCENT);
            grad.coords[1] = coord(0.0, UNITS_PERCENT);
            grad.coords[2] = coord(100.0, UNITS_PERCENT);
            grad.coords[3] = coord(0.0, UNITS_PERCENT);
        } else if kind == NSVG_PAINT_RADIAL_GRADIENT {
            grad.coords[0] = coord(50.0, UNITS_PERCENT);
            grad.coords[1] = coord(50.0, UNITS_PERCENT);
            grad.coords[2] = coord(50.0, UNITS_PERCENT);
        }
        xform_identity(&mut grad.xform);
        for &(n, v) in attrs {
            if n == b"id" {
                grad.id = v[..v.len().min(63)].to_vec();
            } else if !self.parse_attr(n, v) {
                if n == b"gradientUnits" {
                    if v == b"objectBoundingBox" {
                        grad.units = NSVG_OBJECT_SPACE;
                    } else {
                        grad.units = NSVG_USER_SPACE;
                    }
                } else if n == b"gradientTransform" {
                    self.parse_transform(&mut grad.xform, v);
                } else if n == b"cx" {
                    grad.coords[0] = parse_coordinate_raw(v);
                } else if n == b"cy" {
                    grad.coords[1] = parse_coordinate_raw(v);
                } else if n == b"r" {
                    grad.coords[2] = parse_coordinate_raw(v);
                } else if n == b"fx" {
                    grad.coords[3] = parse_coordinate_raw(v);
                } else if n == b"fy" {
                    grad.coords[4] = parse_coordinate_raw(v);
                } else if n == b"x1" {
                    grad.coords[0] = parse_coordinate_raw(v);
                } else if n == b"y1" {
                    grad.coords[1] = parse_coordinate_raw(v);
                } else if n == b"x2" {
                    grad.coords[2] = parse_coordinate_raw(v);
                } else if n == b"y2" {
                    grad.coords[3] = parse_coordinate_raw(v);
                } else if n == b"spreadMethod" {
                    if v == b"pad" {
                        grad.spread = NSVG_SPREAD_PAD;
                    } else if v == b"reflect" {
                        grad.spread = NSVG_SPREAD_REFLECT;
                    } else if v == b"repeat" {
                        grad.spread = NSVG_SPREAD_REPEAT;
                    }
                } else if n == b"xlink:href" {
                    if v.len() > 1 {
                        let src = &v[1..];
                        grad.ref_ = src[..src.len().min(62)].to_vec();
                    } else {
                        grad.ref_.clear();
                    }
                }
            }
        }
        self.gradients.push(grad);
    }

    fn parse_gradient_stop(&mut self, attrs: &[(&[u8], &[u8])]) {
        {
            let a = self.get_attr_mut();
            a.stop_offset = 0.0;
            a.stop_color = 0;
            a.stop_opacity = 1.0;
        }
        for &(n, v) in attrs {
            self.parse_attr(n, v);
        }
        let (stop_color, stop_opacity, stop_offset) = {
            let a = self.get_attr();
            (a.stop_color, a.stop_opacity, a.stop_offset)
        };
        if let Some(grad) = self.gradients.last_mut() {
            let color = stop_color | (((stop_opacity * 255.0) as u32) << 24);
            grad.stops.push(GradientStop {
                color,
                offset: stop_offset,
            });
        }
    }

    fn finalize_gradient_stops(&mut self) {
        for grad in &mut self.gradients {
            let has_nan = grad.stops.iter().any(|s| s.offset.is_nan());
            if !has_nan {
                grad.stops.sort_by(|a, b| {
                    a.offset
                        .partial_cmp(&b.offset)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            } else {
                sort_stops_with_nan(&mut grad.stops);
            }
        }
    }

    fn find_gradient_index(&self, id: &[u8]) -> Option<usize> {
        if id.is_empty() {
            return None;
        }
        (0..self.gradients.len())
            .rev()
            .find(|&i| self.gradients[i].id == id)
    }

    fn create_gradient(
        &self,
        id: &[u8],
        local_bounds: &[f32; 4],
        xform: &[f32; 6],
        paint_type: &mut i8,
    ) -> Option<Gradient> {
        let data_idx = self.find_gradient_index(id)?;
        let mut ref_idx = Some(data_idx);
        let mut stops: Option<Vec<GradientStop>> = None;
        let mut ref_iter = 0i32;
        while let Some(ri) = ref_idx {
            let r = &self.gradients[ri];
            if !r.stops.is_empty() {
                stops = Some(r.stops.clone());
                break;
            }
            let next_idx = self.find_gradient_index(&r.ref_);
            if next_idx == Some(ri) {
                break;
            }
            ref_idx = next_idx;
            ref_iter += 1;
            if ref_iter > 32 {
                break;
            }
        }
        let stops = stops?;
        let data = &self.gradients[data_idx];
        let (ox, oy, sw, sh);
        if data.units == NSVG_OBJECT_SPACE {
            ox = local_bounds[0];
            oy = local_bounds[1];
            sw = local_bounds[2] - local_bounds[0];
            sh = local_bounds[3] - local_bounds[1];
        } else {
            ox = self.actual_orig_x();
            oy = self.actual_orig_y();
            sw = self.actual_width();
            sh = self.actual_height();
        }
        let sl = (sw * sw + sh * sh).sqrt() / 2.0f32.sqrt();
        let mut grad = Gradient {
            xform: [0.0; 6],
            spread: data.spread,
            fx: 0.0,
            fy: 0.0,
            stops,
        };
        if data.kind == NSVG_PAINT_LINEAR_GRADIENT {
            let x1 = self.convert_to_pixels(data.coords[0], ox, sw);
            let y1 = self.convert_to_pixels(data.coords[1], oy, sh);
            let x2 = self.convert_to_pixels(data.coords[2], ox, sw);
            let y2 = self.convert_to_pixels(data.coords[3], oy, sh);
            let dx = x2 - x1;
            let dy = y2 - y1;
            grad.xform[0] = dy;
            grad.xform[1] = -dx;
            grad.xform[2] = dx;
            grad.xform[3] = dy;
            grad.xform[4] = x1;
            grad.xform[5] = y1;
        } else {
            let cx = self.convert_to_pixels(data.coords[0], ox, sw);
            let cy = self.convert_to_pixels(data.coords[1], oy, sh);
            let fx = self.convert_to_pixels(data.coords[3], ox, sw);
            let fy = self.convert_to_pixels(data.coords[4], oy, sh);
            let r = self.convert_to_pixels(data.coords[2], 0.0, sl);
            grad.xform[0] = r;
            grad.xform[1] = 0.0;
            grad.xform[2] = 0.0;
            grad.xform[3] = r;
            grad.xform[4] = cx;
            grad.xform[5] = cy;
            grad.fx = fx / r;
            grad.fy = fy / r;
        }
        xform_multiply(&mut grad.xform, &data.xform);
        xform_multiply(&mut grad.xform, xform);
        *paint_type = data.kind;
        Some(grad)
    }

    fn get_local_bounds(&self, shape: &Shape, xform: &[f32; 6]) -> [f32; 4] {
        let mut bounds = [0.0f32; 4];
        let mut curve = [0.0f32; 8];
        let mut first = true;
        for path in &shape.paths {
            if path.pts.len() < 2 {
                continue;
            }
            let (x, y) = xform_point(path.pts[0], path.pts[1], xform);
            curve[0] = x;
            curve[1] = y;
            let npts = path.pts.len() / 2;
            let mut i = 0usize;
            while i < npts - 1 {
                let (a, b) = xform_point(path.pts[(i + 1) * 2], path.pts[(i + 1) * 2 + 1], xform);
                curve[2] = a;
                curve[3] = b;
                let (a, b) = xform_point(path.pts[(i + 2) * 2], path.pts[(i + 2) * 2 + 1], xform);
                curve[4] = a;
                curve[5] = b;
                let (a, b) = xform_point(path.pts[(i + 3) * 2], path.pts[(i + 3) * 2 + 1], xform);
                curve[6] = a;
                curve[7] = b;
                let mut cb = [0.0f32; 4];
                curve_bounds(&mut cb, &curve);
                if first {
                    bounds = cb;
                    first = false;
                } else {
                    bounds[0] = minf(bounds[0], cb[0]);
                    bounds[1] = minf(bounds[1], cb[1]);
                    bounds[2] = maxf(bounds[2], cb[2]);
                    bounds[3] = maxf(bounds[3], cb[3]);
                }
                curve[0] = curve[6];
                curve[1] = curve[7];
                i += 3;
            }
        }
        bounds
    }

    fn image_bounds(&self) -> [f32; 4] {
        let mut bounds = [0.0f32; 4];
        if self.image.shapes.is_empty() {
            return bounds;
        }
        let sh = &self.image.shapes[0];
        bounds = sh.bounds;
        for sh in self.image.shapes.iter().skip(1) {
            bounds[0] = minf(bounds[0], sh.bounds[0]);
            bounds[1] = minf(bounds[1], sh.bounds[1]);
            bounds[2] = maxf(bounds[2], sh.bounds[2]);
            bounds[3] = maxf(bounds[3], sh.bounds[3]);
        }
        bounds
    }

    fn view_align(content: f32, container: f32, align_type: i32) -> f32 {
        if align_type == NSVG_ALIGN_MIN {
            0.0
        } else if align_type == NSVG_ALIGN_MAX {
            container - content
        } else {
            (container - content) * 0.5
        }
    }

    fn create_gradients(&mut self) {
        let mut shapes = std::mem::take(&mut self.image.shapes);
        for shape in &mut shapes {
            if shape.fill.kind == NSVG_PAINT_UNDEF {
                if !shape.fill_gradient.is_empty() {
                    let mut inv = [0.0f32; 6];
                    xform_inverse(&mut inv, &mut shape.xform);
                    let local_bounds = self.get_local_bounds(shape, &inv);
                    let mut pt = shape.fill.kind;
                    let grad = self.create_gradient(
                        &shape.fill_gradient,
                        &local_bounds,
                        &shape.xform,
                        &mut pt,
                    );
                    if let Some(g) = grad {
                        shape.fill.gradient = Some(Box::new(g));
                        shape.fill.kind = pt;
                    }
                }
                if shape.fill.kind == NSVG_PAINT_UNDEF {
                    shape.fill.kind = NSVG_PAINT_NONE;
                }
            }
            if shape.stroke.kind == NSVG_PAINT_UNDEF {
                if !shape.stroke_gradient.is_empty() {
                    let mut inv = [0.0f32; 6];
                    xform_inverse(&mut inv, &mut shape.xform);
                    let local_bounds = self.get_local_bounds(shape, &inv);
                    let mut pt = shape.stroke.kind;
                    let grad = self.create_gradient(
                        &shape.stroke_gradient,
                        &local_bounds,
                        &shape.xform,
                        &mut pt,
                    );
                    if let Some(g) = grad {
                        shape.stroke.gradient = Some(Box::new(g));
                        shape.stroke.kind = pt;
                    }
                }
                if shape.stroke.kind == NSVG_PAINT_UNDEF {
                    shape.stroke.kind = NSVG_PAINT_NONE;
                }
            }
        }
        self.image.shapes = shapes;
    }

    fn scale_gradient(grad: &mut Gradient, tx: f32, ty: f32, sx: f32, sy: f32) {
        let mut t = [0.0f32; 6];
        xform_set_translation(&mut t, tx, ty);
        xform_multiply(&mut grad.xform, &t);
        xform_set_scale(&mut t, sx, sy);
        xform_multiply(&mut grad.xform, &t);
    }

    fn scale_to_viewbox(&mut self, units: &str) {
        let bounds = self.image_bounds();
        if self.view_width == 0.0 {
            if self.image.width > 0.0 {
                self.view_width = self.image.width;
            } else {
                self.view_minx = bounds[0];
                self.view_width = bounds[2] - bounds[0];
            }
        }
        if self.view_height == 0.0 {
            if self.image.height > 0.0 {
                self.view_height = self.image.height;
            } else {
                self.view_miny = bounds[1];
                self.view_height = bounds[3] - bounds[1];
            }
        }
        if self.image.width == 0.0 {
            self.image.width = self.view_width;
        }
        if self.image.height == 0.0 {
            self.image.height = self.view_height;
        }

        let mut tx = -self.view_minx;
        let mut ty = -self.view_miny;
        let mut sx = if self.view_width > 0.0 {
            self.image.width / self.view_width
        } else {
            0.0
        };
        let mut sy = if self.view_height > 0.0 {
            self.image.height / self.view_height
        } else {
            0.0
        };
        let us = 1.0 / self.convert_to_pixels(coord(1.0, parse_units(units.as_bytes())), 0.0, 1.0);
        if self.align_type == NSVG_ALIGN_MEET {
            let m = minf(sx, sy);
            sx = m;
            sy = m;
            tx += Self::view_align(self.view_width * sx, self.image.width, self.align_x) / sx;
            ty += Self::view_align(self.view_height * sy, self.image.height, self.align_y) / sy;
        } else if self.align_type == NSVG_ALIGN_SLICE {
            let m = maxf(sx, sy);
            sx = m;
            sy = m;
            tx += Self::view_align(self.view_width * sx, self.image.width, self.align_x) / sx;
            ty += Self::view_align(self.view_height * sy, self.image.height, self.align_y) / sy;
        }
        sx *= us;
        sy *= us;
        let avgs = (sx + sy) / 2.0;

        let mut shapes = std::mem::take(&mut self.image.shapes);
        for shape in &mut shapes {
            shape.bounds[0] = (shape.bounds[0] + tx) * sx;
            shape.bounds[1] = (shape.bounds[1] + ty) * sy;
            shape.bounds[2] = (shape.bounds[2] + tx) * sx;
            shape.bounds[3] = (shape.bounds[3] + ty) * sy;
            for path in &mut shape.paths {
                path.bounds[0] = (path.bounds[0] + tx) * sx;
                path.bounds[1] = (path.bounds[1] + ty) * sy;
                path.bounds[2] = (path.bounds[2] + tx) * sx;
                path.bounds[3] = (path.bounds[3] + ty) * sy;
                let npts = path.pts.len() / 2;
                for i in 0..npts {
                    let idx = i * 2;
                    path.pts[idx] = (path.pts[idx] + tx) * sx;
                    path.pts[idx + 1] = (path.pts[idx + 1] + ty) * sy;
                }
            }
            if shape.fill.kind == NSVG_PAINT_LINEAR_GRADIENT
                || shape.fill.kind == NSVG_PAINT_RADIAL_GRADIENT
            {
                if let Some(grad) = shape.fill.gradient.as_mut() {
                    Self::scale_gradient(grad, tx, ty, sx, sy);
                    let mut t = grad.xform;
                    xform_inverse(&mut grad.xform, &mut t);
                }
            }
            if shape.stroke.kind == NSVG_PAINT_LINEAR_GRADIENT
                || shape.stroke.kind == NSVG_PAINT_RADIAL_GRADIENT
            {
                if let Some(grad) = shape.stroke.gradient.as_mut() {
                    Self::scale_gradient(grad, tx, ty, sx, sy);
                    let mut t = grad.xform;
                    xform_inverse(&mut grad.xform, &mut t);
                }
            }
            shape.stroke_width *= avgs;
            shape.stroke_dash_offset *= avgs;
            let cnt = shape.stroke_dash_count;
            if cnt > 0 {
                for v in shape
                    .stroke_dash_array
                    .iter_mut()
                    .take((cnt as usize).min(NSVG_MAX_DASHES))
                {
                    *v *= avgs;
                }
            }
        }
        self.image.shapes = shapes;
    }

    fn add_shape(&mut self) {
        if self.plist.is_empty() {
            return;
        }
        let attr = self.get_attr().clone();
        let mut shape = Shape {
            id: attr.id.clone(),
            fill: Paint::empty(),
            stroke: Paint::empty(),
            opacity: attr.opacity,
            stroke_width: 0.0,
            stroke_dash_offset: 0.0,
            stroke_dash_array: [0.0; 8],
            stroke_dash_count: 0,
            stroke_line_join: 0,
            stroke_line_cap: 0,
            miter_limit: attr.miter_limit,
            fill_rule: attr.fill_rule,
            paint_order: attr.paint_order,
            flags: if attr.visible != 0 {
                NSVG_FLAGS_VISIBLE
            } else {
                0
            },
            bounds: [0.0; 4],
            fill_gradient: attr.fill_gradient.clone(),
            stroke_gradient: attr.stroke_gradient.clone(),
            xform: attr.xform,
            paths: Vec::new(),
        };
        let scale = {
            let t = &attr.xform;
            let sx = (t[0] * t[0] + t[2] * t[2]).sqrt();
            let sy = (t[1] * t[1] + t[3] * t[3]).sqrt();
            (sx + sy) * 0.5
        };
        shape.stroke_width = attr.stroke_width * scale;
        shape.stroke_dash_offset = attr.stroke_dash_offset * scale;
        shape.stroke_dash_count = attr.stroke_dash_count as i8;
        for i in 0..attr.stroke_dash_count {
            if i >= 0 && (i as usize) < NSVG_MAX_DASHES {
                shape.stroke_dash_array[i as usize] = attr.stroke_dash_array[i as usize] * scale;
            }
        }
        shape.stroke_line_join = attr.stroke_line_join;
        shape.stroke_line_cap = attr.stroke_line_cap;
        shape.opacity = attr.opacity;
        shape.paint_order = attr.paint_order;

        let mut paths = std::mem::take(&mut self.plist);
        paths.reverse();
        if let Some(first) = paths.first() {
            shape.bounds = first.bounds;
            for path in paths.iter().skip(1) {
                shape.bounds[0] = minf(shape.bounds[0], path.bounds[0]);
                shape.bounds[1] = minf(shape.bounds[1], path.bounds[1]);
                shape.bounds[2] = maxf(shape.bounds[2], path.bounds[2]);
                shape.bounds[3] = maxf(shape.bounds[3], path.bounds[3]);
            }
        }
        shape.paths = paths;

        if attr.has_fill == 0 {
            shape.fill.kind = NSVG_PAINT_NONE;
        } else if attr.has_fill == 1 {
            shape.fill.kind = NSVG_PAINT_COLOR;
            shape.fill.color = attr.fill_color | (((attr.fill_opacity * 255.0) as u32) << 24);
        } else if attr.has_fill == 2 {
            shape.fill.kind = NSVG_PAINT_UNDEF;
        }
        if attr.has_stroke == 0 {
            shape.stroke.kind = NSVG_PAINT_NONE;
        } else if attr.has_stroke == 1 {
            shape.stroke.kind = NSVG_PAINT_COLOR;
            shape.stroke.color = attr.stroke_color | (((attr.stroke_opacity * 255.0) as u32) << 24);
        } else if attr.has_stroke == 2 {
            shape.stroke.kind = NSVG_PAINT_UNDEF;
        }
        self.image.shapes.push(shape);
    }

    fn start_element(&mut self, el: &[u8], attrs: &[(&[u8], &[u8])]) {
        if self.defs_flag {
            if el == b"linearGradient" {
                self.parse_gradient(attrs, NSVG_PAINT_LINEAR_GRADIENT);
            } else if el == b"radialGradient" {
                self.parse_gradient(attrs, NSVG_PAINT_RADIAL_GRADIENT);
            } else if el == b"stop" {
                self.parse_gradient_stop(attrs);
            } else if el == b"style" {
                self.style_flag = true;
            }
            return;
        }
        if el == b"g" {
            self.push_attr();
            self.parse_attribs(attrs);
        } else if el == b"path" {
            if self.path_flag {
                return;
            }
            self.push_attr();
            self.parse_path(attrs);
            self.pop_attr();
        } else if el == b"rect" {
            self.push_attr();
            self.parse_rect(attrs);
            self.pop_attr();
        } else if el == b"circle" {
            self.push_attr();
            self.parse_circle(attrs);
            self.pop_attr();
        } else if el == b"ellipse" {
            self.push_attr();
            self.parse_ellipse(attrs);
            self.pop_attr();
        } else if el == b"line" {
            self.push_attr();
            self.parse_line(attrs);
            self.pop_attr();
        } else if el == b"polyline" {
            self.push_attr();
            self.parse_poly(attrs, false);
            self.pop_attr();
        } else if el == b"polygon" {
            self.push_attr();
            self.parse_poly(attrs, true);
            self.pop_attr();
        } else if el == b"linearGradient" {
            self.parse_gradient(attrs, NSVG_PAINT_LINEAR_GRADIENT);
        } else if el == b"radialGradient" {
            self.parse_gradient(attrs, NSVG_PAINT_RADIAL_GRADIENT);
        } else if el == b"stop" {
            self.parse_gradient_stop(attrs);
        } else if el == b"defs" {
            self.defs_flag = true;
        } else if el == b"svg" {
            self.parse_svg(attrs);
        } else if el == b"style" {
            self.style_flag = true;
        }
    }

    fn end_element(&mut self, el: &[u8]) {
        if el == b"g" {
            self.pop_attr();
        } else if el == b"path" {
            self.path_flag = false;
        } else if el == b"defs" {
            self.defs_flag = false;
        } else if el == b"style" {
            self.style_flag = false;
        }
    }

    pub(crate) fn finish(&mut self, units: &str) {
        self.finalize_gradient_stops();
        self.create_gradients();
        self.scale_to_viewbox(units);
    }
}
