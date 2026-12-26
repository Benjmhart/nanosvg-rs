//! Safe transliteration of `nanosvgrast.h`.

use crate::types::*;
use crate::RasterError;

const SUBSAMPLES: i32 = 5;
const FIXSHIFT: i32 = 10;
const FIX: i32 = 1 << FIXSHIFT;
const FIXMASK: i32 = FIX - 1;

#[allow(clippy::approx_constant)]
// Matches the C nanosvgrast pi constant exactly; kept as a literal so the
// port mirrors the upstream C source bit for bit.
const PI: f32 = 3.14159265358979323846264338327;

const PT_CORNER: u8 = 0x01;
const PT_BEVEL: u8 = 0x02;
const PT_LEFT: u8 = 0x04;

pub(crate) const MAX_DIM: usize = 32768;
const MAX_POINTS: usize = 2_000_000;
const MAX_EDGES: usize = 2_000_000;
const MAX_DIVISIONS: i32 = 200_000;
const MAX_FLATTEN_DEPTH: i32 = 10;

#[derive(Clone, Copy, Debug, Default)]
struct Point {
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
    len: f32,
    dmx: f32,
    dmy: f32,
    flags: u8,
}

#[derive(Clone, Copy, Debug, Default)]
struct Edge {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    dir: i32,
}

#[derive(Clone, Copy, Debug, Default)]
struct ActiveEdge {
    x: i32,
    dx: i32,
    ey: f32,
    dir: i32,
    next: Option<usize>,
}

pub(crate) struct RasterizerState {
    tess_tol: f32,
    dist_tol: f32,
    edges: Vec<Edge>,
    points: Vec<Point>,
    points2: Vec<Point>,
    failed: bool,
}

fn c_f32_to_i32(x: f32) -> i32 {
    if x.is_nan() || x >= 2147483648.0f32 || x < -2147483648.0f32 {
        i32::MIN
    } else {
        x as i32
    }
}

fn clampf(a: f32, mn: f32, mx: f32) -> f32 {
    if a.is_nan() {
        return mn;
    }
    if a < mn {
        mn
    } else if a > mx {
        mx
    } else {
        a
    }
}

fn absf(x: f32) -> f32 {
    if x < 0.0 {
        -x
    } else {
        x
    }
}

fn roundf_c(x: f32) -> f32 {
    if x >= 0.0 {
        (x + 0.5).floor()
    } else {
        (x - 0.5).ceil()
    }
}

fn pt_equals(x1: f32, y1: f32, x2: f32, y2: f32, tol: f32) -> bool {
    let dx = x2 - x1;
    let dy = y2 - y1;
    dx * dx + dy * dy < tol * tol
}

fn normalize(x: &mut f32, y: &mut f32) -> f32 {
    let d = ((*x) * (*x) + (*y) * (*y)).sqrt();
    if d > 1e-6 {
        let id = 1.0f32 / d;
        *x *= id;
        *y *= id;
    }
    d
}

fn rgb_a(r: u32, g: u32, b: u32, a: u32) -> u32 {
    (r & 0xff) | ((g & 0xff) << 8) | ((b & 0xff) << 16) | ((a & 0xff) << 24)
}

fn div255(x: i32) -> i32 {
    ((x + 1).wrapping_mul(257)) >> 16
}

fn apply_opacity(c: u32, u: f32) -> u32 {
    let iu = c_f32_to_i32(clampf(u, 0.0, 1.0) * 256.0);
    let r = c & 0xff;
    let g = (c >> 8) & 0xff;
    let b = (c >> 16) & 0xff;
    let a = ((((c >> 24) & 0xff) as i32).wrapping_mul(iu) >> 8) as u32;
    rgb_a(r, g, b, a)
}

fn lerp_rgba(c0: u32, c1: u32, u: f32) -> u32 {
    let iu = c_f32_to_i32(clampf(u, 0.0, 1.0) * 256.0);
    let miu = 256 - iu;
    let r = (((c0 & 0xff) as i32).wrapping_mul(miu) + ((c1 & 0xff) as i32).wrapping_mul(iu)) >> 8;
    let g = ((((c0 >> 8) & 0xff) as i32).wrapping_mul(miu)
        + (((c1 >> 8) & 0xff) as i32).wrapping_mul(iu))
        >> 8;
    let b = ((((c0 >> 16) & 0xff) as i32).wrapping_mul(miu)
        + (((c1 >> 16) & 0xff) as i32).wrapping_mul(iu))
        >> 8;
    let a = ((((c0 >> 24) & 0xff) as i32).wrapping_mul(miu)
        + (((c1 >> 24) & 0xff) as i32).wrapping_mul(iu))
        >> 8;
    rgb_a(r as u32, g as u32, b as u32, a as u32)
}

impl RasterizerState {
    pub(crate) fn new() -> Self {
        RasterizerState {
            tess_tol: 0.25,
            dist_tol: 0.01,
            edges: Vec::new(),
            points: Vec::new(),
            points2: Vec::new(),
            failed: false,
        }
    }

    fn add_path_point(&mut self, x: f32, y: f32, flags: u8) {
        if self.failed {
            return;
        }
        if let Some(pt) = self.points.last_mut() {
            if pt_equals(pt.x, pt.y, x, y, self.dist_tol) {
                pt.flags |= flags;
                return;
            }
        }
        if self.points.len() >= MAX_POINTS {
            self.failed = true;
            return;
        }
        self.points.push(Point {
            x,
            y,
            flags,
            ..Point::default()
        });
    }

    fn append_path_point(&mut self, pt: Point) {
        if self.failed {
            return;
        }
        if self.points.len() >= MAX_POINTS {
            self.failed = true;
            return;
        }
        self.points.push(pt);
    }

    fn add_edge(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        if self.failed {
            return;
        }
        if y0 == y1 {
            return;
        }
        if self.edges.len() >= MAX_EDGES {
            self.failed = true;
            return;
        }
        let e = if y0 < y1 {
            Edge {
                x0,
                y0,
                x1,
                y1,
                dir: 1,
            }
        } else {
            Edge {
                x0: x1,
                y0: y1,
                x1: x0,
                y1: y0,
                dir: -1,
            }
        };
        self.edges.push(e);
    }

    #[allow(clippy::too_many_arguments)]
    // Mirrors the C `nsvg__flattenCubicBez` signature; argument count matches
    // the upstream C exactly.
    fn flatten_cubic_bez(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        x3: f32,
        y3: f32,
        x4: f32,
        y4: f32,
        level: i32,
        ty: u8,
    ) {
        if self.failed || level > MAX_FLATTEN_DEPTH {
            return;
        }
        let x12 = (x1 + x2) * 0.5;
        let y12 = (y1 + y2) * 0.5;
        let x23 = (x2 + x3) * 0.5;
        let y23 = (y2 + y3) * 0.5;
        let x34 = (x3 + x4) * 0.5;
        let y34 = (y3 + y4) * 0.5;
        let x123 = (x12 + x23) * 0.5;
        let y123 = (y12 + y23) * 0.5;

        let dx = x4 - x1;
        let dy = y4 - y1;
        let d2 = absf((x2 - x4) * dy - (y2 - y4) * dx);
        let d3 = absf((x3 - x4) * dy - (y3 - y4) * dx);

        if (d2 + d3) * (d2 + d3) < self.tess_tol * (dx * dx + dy * dy) {
            self.add_path_point(x4, y4, ty);
            return;
        }

        let x234 = (x23 + x34) * 0.5;
        let y234 = (y23 + y34) * 0.5;
        let x1234 = (x123 + x234) * 0.5;
        let y1234 = (y123 + y234) * 0.5;

        self.flatten_cubic_bez(x1, y1, x12, y12, x123, y123, x1234, y1234, level + 1, 0);
        self.flatten_cubic_bez(x1234, y1234, x234, y234, x34, y34, x4, y4, level + 1, ty);
    }

    fn flatten_shape(&mut self, shape: &Shape, scale: f32) {
        for path in &shape.paths {
            self.points.clear();
            if self.failed || path.pts.len() < 8 || path.pts.len() % 2 != 0 {
                continue;
            }
            self.add_path_point(path.pts[0] * scale, path.pts[1] * scale, 0);
            let npts = path.pts.len() / 2;
            let mut i = 0usize;
            while i + 3 < npts {
                let p = &path.pts[i * 2..i * 2 + 8];
                self.flatten_cubic_bez(
                    p[0] * scale,
                    p[1] * scale,
                    p[2] * scale,
                    p[3] * scale,
                    p[4] * scale,
                    p[5] * scale,
                    p[6] * scale,
                    p[7] * scale,
                    0,
                    0,
                );
                i += 3;
            }
            self.add_path_point(path.pts[0] * scale, path.pts[1] * scale, 0);
            let n = self.points.len();
            if n == 0 {
                continue;
            }
            let mut j = n - 1;
            let mut i = 0usize;
            while i < n {
                if self.failed {
                    return;
                }
                let (x0, y0) = (self.points[j].x, self.points[j].y);
                let (x1, y1) = (self.points[i].x, self.points[i].y);
                self.add_edge(x0, y0, x1, y1);
                j = i;
                i += 1;
            }
        }
    }
}

fn init_closed(left: &mut Point, right: &mut Point, p0: &Point, p1: &Point, line_width: f32) {
    let w = line_width * 0.5;
    let mut dx = p1.x - p0.x;
    let mut dy = p1.y - p0.y;
    let len = normalize(&mut dx, &mut dy);
    let px = p0.x + dx * len * 0.5;
    let py = p0.y + dy * len * 0.5;
    let dlx = dy;
    let dly = -dx;
    let lx = px - dlx * w;
    let ly = py - dly * w;
    let rx = px + dlx * w;
    let ry = py + dly * w;
    left.x = lx;
    left.y = ly;
    right.x = rx;
    right.y = ry;
}

impl RasterizerState {
    #[allow(clippy::too_many_arguments)]
    // Mirrors the C cap function signature; argument count matches upstream C.
    fn butt_cap(
        &mut self,
        left: &mut Point,
        right: &mut Point,
        p: &Point,
        dx: f32,
        dy: f32,
        line_width: f32,
        connect: bool,
    ) {
        let w = line_width * 0.5;
        let px = p.x;
        let py = p.y;
        let dlx = dy;
        let dly = -dx;
        let lx = px - dlx * w;
        let ly = py - dly * w;
        let rx = px + dlx * w;
        let ry = py + dly * w;
        self.add_edge(lx, ly, rx, ry);
        if connect {
            self.add_edge(left.x, left.y, lx, ly);
            self.add_edge(rx, ry, right.x, right.y);
        }
        left.x = lx;
        left.y = ly;
        right.x = rx;
        right.y = ry;
    }

    #[allow(clippy::too_many_arguments)]
    // Mirrors the C cap function signature; argument count matches upstream C.
    fn square_cap(
        &mut self,
        left: &mut Point,
        right: &mut Point,
        p: &Point,
        dx: f32,
        dy: f32,
        line_width: f32,
        connect: bool,
    ) {
        let w = line_width * 0.5;
        let px = p.x - dx * w;
        let py = p.y - dy * w;
        let dlx = dy;
        let dly = -dx;
        let lx = px - dlx * w;
        let ly = py - dly * w;
        let rx = px + dlx * w;
        let ry = py + dly * w;
        self.add_edge(lx, ly, rx, ry);
        if connect {
            self.add_edge(left.x, left.y, lx, ly);
            self.add_edge(rx, ry, right.x, right.y);
        }
        left.x = lx;
        left.y = ly;
        right.x = rx;
        right.y = ry;
    }

    #[allow(clippy::too_many_arguments)]
    fn round_cap(
        &mut self,
        left: &mut Point,
        right: &mut Point,
        p: &Point,
        dx: f32,
        dy: f32,
        line_width: f32,
        ncap: i32,
        connect: bool,
    ) {
        let w = line_width * 0.5;
        let px = p.x;
        let py = p.y;
        let dlx = dy;
        let dly = -dx;
        let mut lx = 0.0f32;
        let mut ly = 0.0f32;
        let mut rx = 0.0f32;
        let mut ry = 0.0f32;
        let mut prevx = 0.0f32;
        let mut prevy = 0.0f32;
        for i in 0..ncap {
            if self.failed {
                return;
            }
            let a = (i as f32) / ((ncap - 1) as f32) * PI;
            let ax = a.cos() * w;
            let ay = a.sin() * w;
            let x = px - dlx * ax - dx * ay;
            let y = py - dly * ax - dy * ay;
            if i > 0 {
                self.add_edge(prevx, prevy, x, y);
            }
            prevx = x;
            prevy = y;
            if i == 0 {
                lx = x;
                ly = y;
            } else if i == ncap - 1 {
                rx = x;
                ry = y;
            }
        }
        if connect {
            self.add_edge(left.x, left.y, lx, ly);
            self.add_edge(rx, ry, right.x, right.y);
        }
        left.x = lx;
        left.y = ly;
        right.x = rx;
        right.y = ry;
    }

    fn bevel_join(
        &mut self,
        left: &mut Point,
        right: &mut Point,
        p0: &Point,
        p1: &Point,
        line_width: f32,
    ) {
        let w = line_width * 0.5;
        let dlx0 = p0.dy;
        let dly0 = -p0.dx;
        let dlx1 = p1.dy;
        let dly1 = -p1.dx;
        let lx0 = p1.x - (dlx0 * w);
        let ly0 = p1.y - (dly0 * w);
        let rx0 = p1.x + (dlx0 * w);
        let ry0 = p1.y + (dly0 * w);
        let lx1 = p1.x - (dlx1 * w);
        let ly1 = p1.y - (dly1 * w);
        let rx1 = p1.x + (dlx1 * w);
        let ry1 = p1.y + (dly1 * w);
        self.add_edge(lx0, ly0, left.x, left.y);
        self.add_edge(lx1, ly1, lx0, ly0);
        self.add_edge(right.x, right.y, rx0, ry0);
        self.add_edge(rx0, ry0, rx1, ry1);
        left.x = lx1;
        left.y = ly1;
        right.x = rx1;
        right.y = ry1;
    }

    fn miter_join(
        &mut self,
        left: &mut Point,
        right: &mut Point,
        p0: &Point,
        p1: &Point,
        line_width: f32,
    ) {
        let w = line_width * 0.5;
        let dlx0 = p0.dy;
        let dly0 = -p0.dx;
        let dlx1 = p1.dy;
        let dly1 = -p1.dx;
        let lx0;
        let ly0;
        let lx1;
        let ly1;
        let rx0;
        let ry0;
        let rx1;
        let ry1;
        if (p1.flags & PT_LEFT) != 0 {
            lx0 = p1.x - p1.dmx * w;
            lx1 = lx0;
            ly0 = p1.y - p1.dmy * w;
            ly1 = ly0;
            self.add_edge(lx1, ly1, left.x, left.y);
            rx0 = p1.x + (dlx0 * w);
            ry0 = p1.y + (dly0 * w);
            rx1 = p1.x + (dlx1 * w);
            ry1 = p1.y + (dly1 * w);
            self.add_edge(right.x, right.y, rx0, ry0);
            self.add_edge(rx0, ry0, rx1, ry1);
        } else {
            lx0 = p1.x - (dlx0 * w);
            ly0 = p1.y - (dly0 * w);
            lx1 = p1.x - (dlx1 * w);
            ly1 = p1.y - (dly1 * w);
            self.add_edge(lx0, ly0, left.x, left.y);
            self.add_edge(lx1, ly1, lx0, ly0);
            rx0 = p1.x + p1.dmx * w;
            rx1 = rx0;
            ry0 = p1.y + p1.dmy * w;
            ry1 = ry0;
            self.add_edge(right.x, right.y, rx1, ry1);
        }
        left.x = lx1;
        left.y = ly1;
        right.x = rx1;
        right.y = ry1;
    }

    #[allow(clippy::too_many_arguments)]
    fn round_join(
        &mut self,
        left: &mut Point,
        right: &mut Point,
        p0: &Point,
        p1: &Point,
        line_width: f32,
        ncap: i32,
    ) {
        let w = line_width * 0.5;
        let dlx0 = p0.dy;
        let dly0 = -p0.dx;
        let dlx1 = p1.dy;
        let dly1 = -p1.dx;
        let a0 = dly0.atan2(dlx0);
        let a1 = dly1.atan2(dlx1);
        let mut da = a1 - a0;
        if da < PI {
            da += PI * 2.0;
        }
        if da > PI {
            da -= PI * 2.0;
        }
        let mut n = c_f32_to_i32(((absf(da) / PI) * (ncap as f32)).ceil());
        if n < 2 {
            n = 2;
        }
        if n > ncap {
            n = ncap;
        }
        let mut lx = left.x;
        let mut ly = left.y;
        let mut rx = right.x;
        let mut ry = right.y;
        for i in 0..n {
            if self.failed {
                return;
            }
            let u = (i as f32) / ((n - 1) as f32);
            let a = a0 + u * da;
            let ax = a.cos() * w;
            let ay = a.sin() * w;
            let lx1 = p1.x - ax;
            let ly1 = p1.y - ay;
            let rx1 = p1.x + ax;
            let ry1 = p1.y + ay;
            self.add_edge(lx1, ly1, lx, ly);
            self.add_edge(rx, ry, rx1, ry1);
            lx = lx1;
            ly = ly1;
            rx = rx1;
            ry = ry1;
        }
        left.x = lx;
        left.y = ly;
        right.x = rx;
        right.y = ry;
    }

    fn straight_join(&mut self, left: &mut Point, right: &mut Point, p1: &Point, line_width: f32) {
        let w = line_width * 0.5;
        let lx = p1.x - (p1.dmx * w);
        let ly = p1.y - (p1.dmy * w);
        let rx = p1.x + (p1.dmx * w);
        let ry = p1.y + (p1.dmy * w);
        self.add_edge(lx, ly, left.x, left.y);
        self.add_edge(right.x, right.y, rx, ry);
        left.x = lx;
        left.y = ly;
        right.x = rx;
        right.y = ry;
    }

    fn curve_divs(&mut self, r: f32, arc: f32, tol: f32) -> i32 {
        let da = (r / (r + tol)).acos() * 2.0;
        let divs = c_f32_to_i32((arc / da).ceil());
        let divs = if divs < 2 { 2 } else { divs };
        if divs > MAX_DIVISIONS {
            self.failed = true;
            return MAX_DIVISIONS;
        }
        divs
    }

    #[allow(clippy::too_many_arguments)]
    fn expand_stroke(
        &mut self,
        points: &[Point],
        npoints: usize,
        closed: bool,
        line_join: i8,
        line_cap: i8,
        line_width: f32,
    ) {
        if self.failed || npoints == 0 || points.len() < npoints {
            return;
        }
        let ncap = self.curve_divs(line_width * 0.5, PI, self.tess_tol);
        if self.failed {
            return;
        }
        let mut left = Point::default();
        let mut right = Point::default();
        let mut first_left = Point::default();
        let mut first_right = Point::default();

        let (s, e_product): (i32, i32);
        if closed {
            let p0 = &points[npoints - 1];
            let p1 = &points[0];
            s = 0;
            initial_closed_outer(&mut left, &mut right, p0, p1, npoints, line_width);
            first_left = left;
            first_right = right;
            e_product = npoints as i32;
        } else {
            if npoints < 2 {
                return;
            }
            let p0 = &points[0];
            let p1 = &points[1];
            s = 1;
            let mut dx = p1.x - p0.x;
            let mut dy = p1.y - p0.y;
            normalize(&mut dx, &mut dy);
            if line_cap == NSVG_CAP_BUTT {
                self.butt_cap(&mut left, &mut right, p0, dx, dy, line_width, false);
            } else if line_cap == NSVG_CAP_SQUARE {
                self.square_cap(&mut left, &mut right, p0, dx, dy, line_width, false);
            } else if line_cap == NSVG_CAP_ROUND {
                self.round_cap(&mut left, &mut right, p0, dx, dy, line_width, ncap, false);
            }
            e_product = (npoints as i32) - 1;
        }

        for j in s..e_product {
            if self.failed {
                return;
            }
            let p0_idx = if j == 0 {
                npoints - 1
            } else {
                (j - 1) as usize
            };
            let p1_idx = j as usize;
            if p1_idx >= npoints {
                break;
            }
            let p0 = points[p0_idx];
            let p1 = points[p1_idx];
            if (p1.flags & PT_CORNER) != 0 {
                if line_join == NSVG_JOIN_ROUND {
                    self.round_join(&mut left, &mut right, &p0, &p1, line_width, ncap);
                } else if line_join == NSVG_JOIN_BEVEL || (p1.flags & PT_BEVEL) != 0 {
                    self.bevel_join(&mut left, &mut right, &p0, &p1, line_width);
                } else {
                    self.miter_join(&mut left, &mut right, &p0, &p1, line_width);
                }
            } else {
                self.straight_join(&mut left, &mut right, &p1, line_width);
            }
        }
        if self.failed {
            return;
        }

        if closed {
            self.add_edge(first_left.x, first_left.y, left.x, left.y);
            self.add_edge(right.x, right.y, first_right.x, first_right.y);
        } else {
            if npoints < 2 {
                return;
            }
            let p0 = &points[npoints - 2];
            let p1 = &points[npoints - 1];
            let mut dx = p1.x - p0.x;
            let mut dy = p1.y - p0.y;
            normalize(&mut dx, &mut dy);
            if line_cap == NSVG_CAP_BUTT {
                self.butt_cap(&mut right, &mut left, p1, -dx, -dy, line_width, true);
            } else if line_cap == NSVG_CAP_SQUARE {
                self.square_cap(&mut right, &mut left, p1, -dx, -dy, line_width, true);
            } else if line_cap == NSVG_CAP_ROUND {
                self.round_cap(&mut right, &mut left, p1, -dx, -dy, line_width, ncap, true);
            }
        }
    }

    fn expand_current(&mut self, closed: bool, line_join: i8, line_cap: i8, line_width: f32) {
        let pts = std::mem::take(&mut self.points);
        let n = pts.len();
        self.expand_stroke(&pts, n, closed, line_join, line_cap, line_width);
        self.points = pts;
    }

    #[allow(clippy::collapsible_if)]
    // Mirrors C: the corner/bevel condition is kept as nested `if`s so the
    // control flow matches the upstream C source exactly.
    fn prepare_stroke(&mut self, miter_limit: f32, line_join: i8) {
        let n = self.points.len();
        if n == 0 {
            return;
        }
        let mut p0i = n - 1;
        let mut p1i = 0usize;
        for _ in 0..n {
            let dx = self.points[p1i].x - self.points[p0i].x;
            let dy = self.points[p1i].y - self.points[p0i].y;
            self.points[p0i].dx = dx;
            self.points[p0i].dy = dy;
            let mut dxx = dx;
            let mut dyy = dy;
            let len = normalize(&mut dxx, &mut dyy);
            // C normalizes in place through pointers into p0->dx/p0->dy.
            self.points[p0i].dx = dxx;
            self.points[p0i].dy = dyy;
            self.points[p0i].len = len;
            p0i = p1i;
            p1i += 1;
            if p1i >= n {
                p1i = 0;
            }
        }
        let mut p0i = n - 1;
        let mut p1i = 0usize;
        for _ in 0..n {
            let mut p1 = self.points[p1i];
            let p0 = self.points[p0i];
            let dlx0 = p0.dy;
            let dly0 = -p0.dx;
            let dlx1 = p1.dy;
            let dly1 = -p1.dx;
            p1.dmx = (dlx0 + dlx1) * 0.5;
            p1.dmy = (dly0 + dly1) * 0.5;
            let dmr2 = p1.dmx * p1.dmx + p1.dmy * p1.dmy;
            if dmr2 > 0.000001 {
                let mut s2 = 1.0f32 / dmr2;
                if s2 > 600.0 {
                    s2 = 600.0;
                }
                p1.dmx *= s2;
                p1.dmy *= s2;
            }
            p1.flags = if (p1.flags & PT_CORNER) != 0 {
                PT_CORNER
            } else {
                0
            };
            let cross = p1.dx * p0.dy - p0.dx * p1.dy;
            if cross > 0.0 {
                p1.flags |= PT_LEFT;
            }
            if (p1.flags & PT_CORNER) != 0 {
                if (dmr2 * miter_limit * miter_limit) < 1.0
                    || line_join == NSVG_JOIN_BEVEL
                    || line_join == NSVG_JOIN_ROUND
                {
                    p1.flags |= PT_BEVEL;
                }
            }
            self.points[p1i] = p1;
            p0i = p1i;
            p1i += 1;
            if p1i >= n {
                p1i = 0;
            }
        }
    }

    fn flatten_shape_stroke(&mut self, shape: &Shape, scale: f32) {
        let miter_limit = shape.miter_limit;
        let line_join = shape.stroke_line_join;
        let line_cap = shape.stroke_line_cap;
        let line_width = shape.stroke_width * scale;

        for path in &shape.paths {
            if self.failed {
                return;
            }
            self.points.clear();
            if path.pts.len() < 8 || path.pts.len() % 2 != 0 {
                continue;
            }
            self.add_path_point(path.pts[0] * scale, path.pts[1] * scale, PT_CORNER);
            let npts = path.pts.len() / 2;
            let mut i = 0usize;
            while i + 3 < npts {
                let p = &path.pts[i * 2..i * 2 + 8];
                self.flatten_cubic_bez(
                    p[0] * scale,
                    p[1] * scale,
                    p[2] * scale,
                    p[3] * scale,
                    p[4] * scale,
                    p[5] * scale,
                    p[6] * scale,
                    p[7] * scale,
                    0,
                    PT_CORNER,
                );
                i += 3;
            }
            if self.failed {
                return;
            }
            if self.points.len() < 2 {
                continue;
            }
            let mut closed = path.closed;
            let n = self.points.len();
            let p0 = self.points[n - 1];
            let p1 = self.points[0];
            if pt_equals(p0.x, p0.y, p1.x, p1.y, self.dist_tol) {
                self.points.pop();
                closed = true;
            }
            if shape.stroke_dash_count > 0 {
                let dash_count = (shape.stroke_dash_count as i32)
                    .min(shape.stroke_dash_array.len() as i32)
                    .max(0) as usize;
                if dash_count == 0 {
                    continue;
                }
                let mut idash = 0i32;
                let mut dash_state = true;
                let mut total_dist = 0.0f32;
                let mut all_dash_len = 0.0f32;
                for &v in shape.stroke_dash_array.iter().take(dash_count) {
                    all_dash_len += v.abs();
                }
                if shape.stroke_dash_count & 1 != 0 {
                    all_dash_len *= 2.0;
                }
                if all_dash_len <= 0.0 {
                    self.prepare_stroke(miter_limit, line_join);
                    self.expand_current(closed, line_join, line_cap, line_width);
                    continue;
                }
                if closed {
                    let first = self.points[0];
                    self.append_path_point(first);
                }
                self.points2 = self.points.clone();
                self.points.clear();
                let mut cur = self.points2[0];
                self.append_path_point(cur);

                let mut dash_offset = shape.stroke_dash_offset % all_dash_len;
                if dash_offset < 0.0 {
                    dash_offset += all_dash_len;
                }
                let mut dash_steps = 0usize;
                while dash_offset > shape.stroke_dash_array[idash as usize].abs()
                    && dash_steps < 4 * dash_count + 4
                {
                    dash_offset -= shape.stroke_dash_array[idash as usize].abs();
                    idash = (idash + 1) % (dash_count as i32);
                    dash_steps += 1;
                }
                let mut dash_len =
                    (shape.stroke_dash_array[idash as usize].abs() - dash_offset) * scale;

                let mut j = 1usize;
                while j < self.points2.len() {
                    if self.failed {
                        return;
                    }
                    let dx = self.points2[j].x - cur.x;
                    let dy = self.points2[j].y - cur.y;
                    let dist = (dx * dx + dy * dy).sqrt();
                    if (total_dist + dist) > dash_len {
                        let d = (dash_len - total_dist) / dist;
                        if d < 0.0 || d.is_nan() {
                            break;
                        }
                        let x = cur.x + dx * d;
                        let y = cur.y + dy * d;
                        self.add_path_point(x, y, PT_CORNER);
                        if self.points.len() > 1 && dash_state {
                            self.prepare_stroke(miter_limit, line_join);
                            self.expand_current(false, line_join, line_cap, line_width);
                        }
                        if self.failed {
                            return;
                        }
                        dash_state = !dash_state;
                        idash = (idash + 1) % (dash_count as i32);
                        dash_len = shape.stroke_dash_array[idash as usize].abs() * scale;
                        cur.x = x;
                        cur.y = y;
                        cur.flags = PT_CORNER;
                        cur.dx = 0.0;
                        cur.dy = 0.0;
                        cur.len = 0.0;
                        cur.dmx = 0.0;
                        cur.dmy = 0.0;
                        total_dist = 0.0;
                        self.points.clear();
                        self.append_path_point(cur);
                    } else {
                        total_dist += dist;
                        cur = self.points2[j];
                        self.append_path_point(cur);
                        j += 1;
                    }
                }
                if self.points.len() > 1 && dash_state {
                    self.prepare_stroke(miter_limit, line_join);
                    self.expand_current(false, line_join, line_cap, line_width);
                }
            } else {
                self.prepare_stroke(miter_limit, line_join);
                self.expand_current(closed, line_join, line_cap, line_width);
            }
        }
    }
}

fn initial_closed_outer(
    left: &mut Point,
    right: &mut Point,
    p0: &Point,
    p1: &Point,
    _npoints: usize,
    line_width: f32,
) {
    init_closed(left, right, p0, p1, line_width);
}

#[derive(Clone, Copy)]
struct CachedPaint {
    kind: i8,
    spread: i8,
    xform: [f32; 6],
    colors: [u32; 256],
}

impl CachedPaint {
    fn new() -> Self {
        CachedPaint {
            kind: NSVG_PAINT_NONE,
            spread: 0,
            xform: [0.0; 6],
            colors: [0; 256],
        }
    }

    #[allow(clippy::needless_range_loop)]
    // Mirrors the C gradient color-cache fill loops, which write self.colors
    // by index over fixed 256-entry spans.
    fn init(&mut self, paint: &Paint, opacity: f32) {
        self.kind = paint.kind;
        self.spread = 0;
        self.xform = [0.0; 6];
        if paint.kind == NSVG_PAINT_COLOR {
            self.colors[0] = apply_opacity(paint.color, opacity);
            return;
        }
        let grad = match paint.gradient.as_deref() {
            Some(g) => g,
            None => {
                self.colors = [0; 256];
                return;
            }
        };
        self.spread = grad.spread;
        self.xform = grad.xform;
        let nstops = grad.stops.len();
        if nstops == 0 {
            self.colors = [0; 256];
        } else if nstops == 1 {
            let color = apply_opacity(grad.stops[0].color, opacity);
            self.colors = [color; 256];
        } else {
            let mut ca = apply_opacity(grad.stops[0].color, opacity);
            let mut cb;
            let ua = clampf(grad.stops[0].offset, 0.0, 1.0);
            let ub = clampf(grad.stops[nstops - 1].offset, ua, 1.0);
            let ia = c_f32_to_i32(ua * 255.0);
            let mut ib = c_f32_to_i32(ub * 255.0);
            if ia > 0 {
                for i in 0..(ia as usize).min(256) {
                    self.colors[i] = ca;
                }
            }
            cb = 0;
            for i in 0..nstops - 1 {
                ca = apply_opacity(grad.stops[i].color, opacity);
                cb = apply_opacity(grad.stops[i + 1].color, opacity);
                let ua = clampf(grad.stops[i].offset, 0.0, 1.0);
                let ub = clampf(grad.stops[i + 1].offset, 0.0, 1.0);
                let ia = c_f32_to_i32(ua * 255.0);
                ib = c_f32_to_i32(ub * 255.0);
                let count = ib - ia;
                if count <= 0 {
                    continue;
                }
                let mut u = 0.0f32;
                let du = 1.0f32 / (count as f32);
                for j in 0..count {
                    let idx = ia + j;
                    if (0..256).contains(&idx) {
                        self.colors[idx as usize] = lerp_rgba(ca, cb, u);
                    }
                    u += du;
                }
            }
            if ib < 0 {
                ib = 0;
            }
            for i in (ib as usize).min(256)..256 {
                self.colors[i] = cb;
            }
        }
    }
}

fn fill_scanline(
    scanline: &mut [u8],
    len: i32,
    x0: i32,
    x1: i32,
    max_weight: i32,
    xmin: &mut i32,
    xmax: &mut i32,
) {
    let mut i = x0 >> FIXSHIFT;
    let mut j = x1 >> FIXSHIFT;
    if i < *xmin {
        *xmin = i;
    }
    if j > *xmax {
        *xmax = j;
    }
    if i < len && j >= 0 {
        if i == j {
            let add = (x1.wrapping_sub(x0).wrapping_mul(max_weight)) >> FIXSHIFT;
            scanline[i as usize] = scanline[i as usize].wrapping_add(add as u8);
        } else {
            if i >= 0 {
                let add = ((FIX - (x0 & FIXMASK)).wrapping_mul(max_weight)) >> FIXSHIFT;
                let idx = i as usize;
                scanline[idx] = scanline[idx].wrapping_add(add as u8);
            } else {
                i = -1;
            }
            if j < len {
                let add = ((x1 & FIXMASK).wrapping_mul(max_weight)) >> FIXSHIFT;
                let idx = j as usize;
                scanline[idx] = scanline[idx].wrapping_add(add as u8);
            } else {
                j = len;
            }
            i += 1;
            while i < j {
                if i >= 0 {
                    let idx = i as usize;
                    scanline[idx] = scanline[idx].wrapping_add(max_weight as u8);
                }
                i += 1;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
// Mirrors the C scanline edge walker signature; argument count matches
// upstream C.
fn fill_active_edges(
    scanline: &mut [u8],
    len: i32,
    nodes: &[ActiveEdge],
    mut head: Option<usize>,
    max_weight: i32,
    xmin: &mut i32,
    xmax: &mut i32,
    fill_rule: i8,
) {
    let mut x0 = 0i32;
    let mut w = 0i32;
    if fill_rule == NSVG_FILLRULE_NONZERO {
        while let Some(idx) = head {
            let e = &nodes[idx];
            if w == 0 {
                x0 = e.x;
                w = w.wrapping_add(e.dir);
            } else {
                let x1 = e.x;
                w = w.wrapping_add(e.dir);
                if w == 0 {
                    fill_scanline(scanline, len, x0, x1, max_weight, xmin, xmax);
                }
            }
            head = e.next;
        }
    } else if fill_rule == NSVG_FILLRULE_EVENODD {
        while let Some(idx) = head {
            let e = &nodes[idx];
            if w == 0 {
                x0 = e.x;
                w = 1;
            } else {
                let x1 = e.x;
                w = 0;
                fill_scanline(scanline, len, x0, x1, max_weight, xmin, xmax);
            }
            head = e.next;
        }
    }
}

#[allow(clippy::too_many_arguments)]
// Mirrors the C solid-span painter signature; argument count matches
// upstream C.
fn scanline_solid(
    dst: &mut [u8],
    dst_off: usize,
    count: i32,
    cover: &[u8],
    cover_off: usize,
    x: i32,
    y: i32,
    tx: f32,
    ty: f32,
    scale: f32,
    cache: &CachedPaint,
) {
    if count <= 0 {
        return;
    }
    let count = count as usize;
    if cache.kind == NSVG_PAINT_COLOR {
        let cr = (cache.colors[0] & 0xff) as i32;
        let cg = ((cache.colors[0] >> 8) & 0xff) as i32;
        let cb = ((cache.colors[0] >> 16) & 0xff) as i32;
        let ca = ((cache.colors[0] >> 24) & 0xff) as i32;
        for i in 0..count {
            let d = dst_off + i * 4;
            let a = div255((cover[cover_off + i] as i32) * ca);
            let ia = 255 - a;
            let mut r = div255(cr * a);
            let mut g = div255(cg * a);
            let mut b = div255(cb * a);
            r += div255(ia * (dst[d] as i32));
            g += div255(ia * (dst[d + 1] as i32));
            b += div255(ia * (dst[d + 2] as i32));
            let a2 = a + div255(ia * (dst[d + 3] as i32));
            dst[d] = r as u8;
            dst[d + 1] = g as u8;
            dst[d + 2] = b as u8;
            dst[d + 3] = a2 as u8;
        }
    } else if cache.kind == NSVG_PAINT_LINEAR_GRADIENT {
        let t = &cache.xform;
        let mut fx = ((x as f32) - tx) / scale;
        let fy = ((y as f32) - ty) / scale;
        let dx = 1.0f32 / scale;
        for i in 0..count {
            let gy = fx * t[1] + fy * t[3] + t[5];
            let ci = c_f32_to_i32(clampf(gy * 255.0, 0.0, 255.0));
            let c = if (0..256).contains(&ci) {
                cache.colors[ci as usize]
            } else {
                0
            };
            let cr = (c & 0xff) as i32;
            let cg = ((c >> 8) & 0xff) as i32;
            let cb = ((c >> 16) & 0xff) as i32;
            let ca = ((c >> 24) & 0xff) as i32;
            let d = dst_off + i * 4;
            let a = div255((cover[cover_off + i] as i32) * ca);
            let ia = 255 - a;
            let mut r = div255(cr * a);
            let mut g = div255(cg * a);
            let mut b = div255(cb * a);
            r += div255(ia * (dst[d] as i32));
            g += div255(ia * (dst[d + 1] as i32));
            b += div255(ia * (dst[d + 2] as i32));
            let a2 = a + div255(ia * (dst[d + 3] as i32));
            dst[d] = r as u8;
            dst[d + 1] = g as u8;
            dst[d + 2] = b as u8;
            dst[d + 3] = a2 as u8;
            fx += dx;
        }
    } else if cache.kind == NSVG_PAINT_RADIAL_GRADIENT {
        let t = &cache.xform;
        let mut fx = ((x as f32) - tx) / scale;
        let fy = ((y as f32) - ty) / scale;
        let dx = 1.0f32 / scale;
        for i in 0..count {
            let gx = fx * t[0] + fy * t[2] + t[4];
            let gy = fx * t[1] + fy * t[3] + t[5];
            let gd = (gx * gx + gy * gy).sqrt();
            let ci = c_f32_to_i32(clampf(gd * 255.0, 0.0, 255.0));
            let c = if (0..256).contains(&ci) {
                cache.colors[ci as usize]
            } else {
                0
            };
            let cr = (c & 0xff) as i32;
            let cg = ((c >> 8) & 0xff) as i32;
            let cb = ((c >> 16) & 0xff) as i32;
            let ca = ((c >> 24) & 0xff) as i32;
            let d = dst_off + i * 4;
            let a = div255((cover[cover_off + i] as i32) * ca);
            let ia = 255 - a;
            let mut r = div255(cr * a);
            let mut g = div255(cg * a);
            let mut b = div255(cb * a);
            r += div255(ia * (dst[d] as i32));
            g += div255(ia * (dst[d + 1] as i32));
            b += div255(ia * (dst[d + 2] as i32));
            let a2 = a + div255(ia * (dst[d + 3] as i32));
            dst[d] = r as u8;
            dst[d + 1] = g as u8;
            dst[d + 2] = b as u8;
            dst[d + 3] = a2 as u8;
            fx += dx;
        }
    }
}

fn cmp_edge(a: &Edge, b: &Edge) -> std::cmp::Ordering {
    if a.y0 < b.y0 {
        std::cmp::Ordering::Less
    } else if a.y0 > b.y0 {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}

fn add_active(
    edge: &Edge,
    start_point: f32,
    nodes: &mut Vec<ActiveEdge>,
    free: &mut Option<usize>,
) -> Result<usize, RasterError> {
    let z = if let Some(idx) = *free {
        *free = nodes[idx].next;
        idx
    } else {
        if nodes.len() >= MAX_EDGES {
            return Err(RasterError::TooLarge);
        }
        nodes.push(ActiveEdge::default());
        nodes.len() - 1
    };
    let dxdy = (edge.x1 - edge.x0) / (edge.y1 - edge.y0);
    let dx = if dxdy < 0.0 {
        c_f32_to_i32(-roundf_c(FIX as f32 * -dxdy))
    } else {
        c_f32_to_i32(roundf_c(FIX as f32 * dxdy))
    };
    let x = c_f32_to_i32(roundf_c(
        FIX as f32 * (edge.x0 + dxdy * (start_point - edge.y0)),
    ));
    let n = &mut nodes[z];
    n.x = x;
    n.dx = dx;
    n.ey = edge.y1;
    n.dir = edge.dir;
    n.next = None;
    Ok(z)
}

fn unpremultiply_alpha(image: &mut [u8], w: usize, h: usize, stride: usize) {
    for y in 0..h {
        let row = y * stride;
        for x in 0..w {
            let p = row + x * 4;
            let r = image[p] as i32;
            let g = image[p + 1] as i32;
            let b = image[p + 2] as i32;
            let a = image[p + 3] as i32;
            if a != 0 {
                image[p] = ((r * 255) / a) as u8;
                image[p + 1] = ((g * 255) / a) as u8;
                image[p + 2] = ((b * 255) / a) as u8;
            }
        }
    }
    for y in 0..h {
        let row = y * stride;
        for x in 0..w {
            let p = row + x * 4;
            let a = image[p + 3] as i32;
            if a == 0 {
                let mut r = 0i32;
                let mut g = 0i32;
                let mut b = 0i32;
                let mut n = 0i32;
                if x >= 2 && image[p - 1] != 0 {
                    r += image[p - 4] as i32;
                    g += image[p - 3] as i32;
                    b += image[p - 2] as i32;
                    n += 1;
                }
                if x + 1 < w && image[p + 7] != 0 {
                    r += image[p + 4] as i32;
                    g += image[p + 5] as i32;
                    b += image[p + 6] as i32;
                    n += 1;
                }
                if y >= 2 && image[p - stride + 3] != 0 {
                    r += image[p - stride] as i32;
                    g += image[p - stride + 1] as i32;
                    b += image[p - stride + 2] as i32;
                    n += 1;
                }
                if y + 1 < h && image[p + stride + 3] != 0 {
                    r += image[p + stride] as i32;
                    g += image[p + stride + 1] as i32;
                    b += image[p + stride + 2] as i32;
                    n += 1;
                }
                if n > 0 {
                    image[p] = (r / n) as u8;
                    image[p + 1] = (g / n) as u8;
                    image[p + 2] = (b / n) as u8;
                }
            }
        }
    }
}

impl RasterizerState {
    #[allow(clippy::too_many_arguments)]
    fn rasterize_sorted_edges(
        &mut self,
        dst: &mut [u8],
        width: usize,
        height: usize,
        stride: usize,
        tx: f32,
        ty: f32,
        scale: f32,
        cache: &CachedPaint,
        fill_rule: i8,
    ) -> Result<(), RasterError> {
        let mut scanline = vec![0u8; width];
        let mut nodes: Vec<ActiveEdge> = Vec::new();
        let mut free: Option<usize> = None;
        let max_weight = 255 / SUBSAMPLES;
        let mut e = 0usize;
        let width_i = width as i32;
        let mut active: Option<usize> = None;

        for y in 0..height {
            scanline.fill(0);
            let mut xmin = width_i;
            let mut xmax = 0i32;
            for s in 0..SUBSAMPLES {
                let scany = ((y * SUBSAMPLES as usize + s as usize) as f32) + 0.5;
                // update all active edges
                let mut prev: Option<usize> = None;
                let mut cur = active;
                while let Some(idx) = cur {
                    let next = nodes[idx].next;
                    if nodes[idx].ey <= scany {
                        if let Some(p) = prev {
                            nodes[p].next = next;
                        } else {
                            active = next;
                        }
                        nodes[idx].next = free;
                        free = Some(idx);
                    } else {
                        nodes[idx].x = nodes[idx].x.wrapping_add(nodes[idx].dx);
                        prev = Some(idx);
                    }
                    cur = next;
                }

                // resort the list if needed
                loop {
                    let mut changed = false;
                    let mut prev: Option<usize> = None;
                    let mut cur = active;
                    while let Some(idx) = cur {
                        let next = nodes[idx].next;
                        if let Some(nx) = next {
                            if nodes[idx].x > nodes[nx].x {
                                // swap t=idx and q=nx
                                let after = nodes[nx].next;
                                nodes[idx].next = after;
                                nodes[nx].next = Some(idx);
                                if let Some(p) = prev {
                                    nodes[p].next = Some(nx);
                                } else {
                                    active = Some(nx);
                                }
                                changed = true;
                                prev = Some(nx);
                                cur = Some(idx);
                                continue;
                            }
                        }
                        prev = Some(idx);
                        cur = next;
                    }
                    if !changed {
                        break;
                    }
                }

                // insert all edges starting before scanline center
                while e < self.edges.len() && self.edges[e].y0 <= scany {
                    if self.edges[e].y1 > scany {
                        let edge = self.edges[e];
                        let z = add_active(&edge, scany, &mut nodes, &mut free)?;
                        match active {
                            None => active = Some(z),
                            Some(h) => {
                                if nodes[z].x < nodes[h].x {
                                    nodes[z].next = Some(h);
                                    active = Some(z);
                                } else {
                                    let mut p = h;
                                    while let Some(nx) = nodes[p].next {
                                        if nodes[nx].x < nodes[z].x {
                                            p = nx;
                                        } else {
                                            break;
                                        }
                                    }
                                    let after = nodes[p].next;
                                    nodes[z].next = after;
                                    nodes[p].next = Some(z);
                                }
                            }
                        }
                    }
                    e += 1;
                }

                if active.is_some() {
                    fill_active_edges(
                        &mut scanline,
                        width_i,
                        &nodes,
                        active,
                        max_weight,
                        &mut xmin,
                        &mut xmax,
                        fill_rule,
                    );
                }
            }
            if xmin < 0 {
                xmin = 0;
            }
            if xmax > width_i - 1 {
                xmax = width_i - 1;
            }
            if xmin <= xmax {
                let count = xmax - xmin + 1;
                let dst_off = y * stride + (xmin as usize) * 4;
                scanline_solid(
                    dst,
                    dst_off,
                    count,
                    &scanline,
                    xmin as usize,
                    xmin,
                    y as i32,
                    tx,
                    ty,
                    scale,
                    cache,
                );
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn rasterize(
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
        if !tx.is_finite() || !ty.is_finite() || !scale.is_finite() {
            return Err(RasterError::InvalidTransform);
        }
        if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM {
            return Err(RasterError::InvalidTarget);
        }
        let row_bytes = w.checked_mul(4).ok_or(RasterError::InvalidTarget)?;
        if stride < row_bytes {
            return Err(RasterError::InvalidTarget);
        }
        let total = h.checked_mul(stride).ok_or(RasterError::InvalidTarget)?;
        if dst.len() < total {
            return Err(RasterError::InvalidTarget);
        }

        for i in 0..h {
            let row = i * stride;
            dst[row..row + row_bytes].fill(0);
        }

        let mut cache = CachedPaint::new();
        for shape in &image.shapes {
            if (shape.flags & NSVG_FLAGS_VISIBLE) == 0 {
                continue;
            }
            for j in 0..3i32 {
                let paint_order = ((shape.paint_order >> (2 * j)) & 0x03) as i8;
                if paint_order == NSVG_PAINT_FILL as i8 && shape.fill.kind != NSVG_PAINT_NONE {
                    self.edges.clear();
                    self.points.clear();
                    self.failed = false;
                    self.flatten_shape(shape, scale);
                    if self.failed {
                        return Err(RasterError::TooLarge);
                    }
                    for e in &mut self.edges {
                        e.x0 += tx;
                        e.y0 = (ty + e.y0) * SUBSAMPLES as f32;
                        e.x1 += tx;
                        e.y1 = (ty + e.y1) * SUBSAMPLES as f32;
                    }
                    if !self.edges.is_empty() {
                        self.edges.sort_by(cmp_edge);
                    }
                    cache.init(&shape.fill, shape.opacity);
                    self.rasterize_sorted_edges(
                        dst,
                        w,
                        h,
                        stride,
                        tx,
                        ty,
                        scale,
                        &cache,
                        shape.fill_rule,
                    )?;
                }
                if paint_order == NSVG_PAINT_STROKE as i8
                    && shape.stroke.kind != NSVG_PAINT_NONE
                    && (shape.stroke_width * scale) > 0.01
                {
                    self.edges.clear();
                    self.points.clear();
                    self.failed = false;
                    self.flatten_shape_stroke(shape, scale);
                    if self.failed {
                        return Err(RasterError::TooLarge);
                    }
                    for e in &mut self.edges {
                        e.x0 += tx;
                        e.y0 = (ty + e.y0) * SUBSAMPLES as f32;
                        e.x1 += tx;
                        e.y1 = (ty + e.y1) * SUBSAMPLES as f32;
                    }
                    if !self.edges.is_empty() {
                        self.edges.sort_by(cmp_edge);
                    }
                    cache.init(&shape.stroke, shape.opacity);
                    self.rasterize_sorted_edges(
                        dst,
                        w,
                        h,
                        stride,
                        tx,
                        ty,
                        scale,
                        &cache,
                        NSVG_FILLRULE_NONZERO,
                    )?;
                }
            }
        }
        unpremultiply_alpha(dst, w, h, stride);
        Ok(())
    }
}
