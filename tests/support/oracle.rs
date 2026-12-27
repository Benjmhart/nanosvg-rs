//! Unsafe FFI glue to the differential-test C oracle. Unsafe is confined to
//! this test-support module; the library itself forbids unsafe code.
#![allow(unsafe_code)]
#![allow(dead_code)]

use std::ffi::{c_char, c_void, CString};
use std::ptr;

extern "C" {
    fn oracle_parse(data: *const u8, len: usize, units: *const c_char, dpi: f32) -> *mut c_void;
    fn oracle_parse_file(filename: *const c_char, units: *const c_char, dpi: f32) -> *mut c_void;
    fn oracle_duplicate_path_dump(
        image: *const c_void,
        shape_idx: usize,
        path_idx: usize,
        out_len: *mut usize,
    ) -> *mut u8;
    fn oracle_free_image(image: *mut c_void);
    fn oracle_dump_image(image: *const c_void, out_len: *mut usize) -> *mut u8;
    fn oracle_free_buf(buf: *mut u8);
    fn oracle_create_rasterizer() -> *mut c_void;
    fn oracle_delete_rasterizer(rast: *mut c_void);
    fn oracle_rasterize_with(
        rast: *mut c_void,
        image: *const c_void,
        tx: f32,
        ty: f32,
        scale: f32,
        dst: *mut u8,
        w: i32,
        h: i32,
        stride: i32,
    );
    fn oracle_rasterize(
        image: *const c_void,
        tx: f32,
        ty: f32,
        scale: f32,
        dst: *mut u8,
        w: i32,
        h: i32,
        stride: i32,
    ) -> i32;
}

pub struct OracleImage {
    raw: *mut c_void,
}

impl OracleImage {
    pub fn parse(input: &[u8], units: &str, dpi: f32) -> Self {
        let cu = CString::new(units).expect("units must not contain NUL");
        let raw = unsafe {
            oracle_parse(
                input.as_ptr(),
                input.len(),
                cu.as_ptr() as *const c_char,
                dpi,
            )
        };
        assert!(!raw.is_null(), "C oracle nsvgParse returned NULL");
        OracleImage { raw }
    }

    pub fn parse_file(path: &std::path::Path, units: &str, dpi: f32) -> Option<Self> {
        use std::os::unix::ffi::OsStrExt;
        let cp = CString::new(path.as_os_str().as_bytes()).expect("path must not contain NUL");
        let cu = CString::new(units).expect("units must not contain NUL");
        let raw = unsafe {
            oracle_parse_file(
                cp.as_ptr() as *const c_char,
                cu.as_ptr() as *const c_char,
                dpi,
            )
        };
        if raw.is_null() {
            None
        } else {
            Some(OracleImage { raw })
        }
    }

    pub fn duplicate_path_dump(&self, shape_idx: usize, path_idx: usize) -> Vec<u8> {
        let mut len = 0usize;
        let p = unsafe { oracle_duplicate_path_dump(self.raw, shape_idx, path_idx, &mut len) };
        assert!(
            !p.is_null() && len > 0,
            "C oracle nsvgDuplicatePath failed for shape {shape_idx} path {path_idx}"
        );
        let out = unsafe { std::slice::from_raw_parts(p, len).to_vec() };
        unsafe { oracle_free_buf(p) };
        out
    }

    pub fn dump(&self) -> Vec<u8> {
        let mut len = 0usize;
        let p = unsafe { oracle_dump_image(self.raw, &mut len) };
        assert!(!p.is_null() || len == 0);
        let out = if len == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(p, len).to_vec() }
        };
        if !p.is_null() {
            unsafe { oracle_free_buf(p) };
        }
        out
    }

    pub fn rasterize(
        &self,
        tx: f32,
        ty: f32,
        scale: f32,
        w: usize,
        h: usize,
        stride: usize,
    ) -> Vec<u8> {
        let mut dst = vec![0u8; h * stride];
        self.rasterize_into(tx, ty, scale, &mut dst, w, h, stride);
        dst
    }

    #[allow(clippy::too_many_arguments)]
    // Mirrors the C `nsvgRasterize` signature; argument count matches the
    // upstream C oracle exactly.
    pub fn rasterize_into(
        &self,
        tx: f32,
        ty: f32,
        scale: f32,
        dst: &mut [u8],
        w: usize,
        h: usize,
        stride: usize,
    ) {
        assert!(dst.len() >= h * stride);
        let ok = unsafe {
            oracle_rasterize(
                self.raw,
                tx,
                ty,
                scale,
                dst.as_mut_ptr(),
                w as i32,
                h as i32,
                stride as i32,
            )
        };
        assert_eq!(ok, 1, "C oracle nsvgCreateRasterizer failed");
    }
}

impl Drop for OracleImage {
    fn drop(&mut self) {
        unsafe { oracle_free_image(self.raw) };
    }
}

pub struct OracleRasterizer {
    raw: *mut c_void,
}

impl OracleRasterizer {
    pub fn new() -> Self {
        let raw = unsafe { oracle_create_rasterizer() };
        assert!(!raw.is_null(), "C oracle nsvgCreateRasterizer failed");
        OracleRasterizer { raw }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rasterize_into(
        &mut self,
        image: &OracleImage,
        tx: f32,
        ty: f32,
        scale: f32,
        dst: &mut [u8],
        w: usize,
        h: usize,
        stride: usize,
    ) {
        assert!(dst.len() >= h * stride);
        unsafe {
            oracle_rasterize_with(
                self.raw,
                image.raw,
                tx,
                ty,
                scale,
                dst.as_mut_ptr(),
                w as i32,
                h as i32,
                stride as i32,
            );
        }
    }
}

impl Drop for OracleRasterizer {
    fn drop(&mut self) {
        unsafe { oracle_delete_rasterizer(self.raw) };
    }
}

// ---------------------------------------------------------------------------
// Canonical serializer shared with oracle.c's oracle_dump_image.

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_ne_bytes());
}

fn push_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_ne_bytes());
}

fn push_f32(out: &mut Vec<u8>, v: f32) {
    push_u32(out, v.to_bits());
}

fn push_str(out: &mut Vec<u8>, s: &[u8]) {
    assert!(
        !s.contains(&0),
        "Rust string field contains embedded NUL byte: {s:?}"
    );
    assert!(
        s.len() < 64,
        "Rust string field exceeds C char[64] NUL-terminated limit (len={}): {s:?}",
        s.len()
    );
    push_u32(out, s.len() as u32);
    out.extend_from_slice(s);
}

fn push_gradient(out: &mut Vec<u8>, g: &nanosvg_rs::Gradient, kind: i8) {
    push_i32(out, g.spread as i32);
    for &v in &g.xform {
        push_f32(out, v);
    }
    if kind == nanosvg_rs::NSVG_PAINT_RADIAL_GRADIENT {
        push_f32(out, g.fx);
        push_f32(out, g.fy);
    }
    push_u32(out, g.stops.len() as u32);
    for s in &g.stops {
        push_u32(out, s.color);
        push_f32(out, s.offset);
    }
}

fn push_paint(out: &mut Vec<u8>, p: &nanosvg_rs::Paint) {
    push_i32(out, p.kind as i32);
    if p.kind == nanosvg_rs::NSVG_PAINT_COLOR {
        assert!(
            p.gradient.is_none(),
            "color paint must not carry a gradient"
        );
        push_u32(out, p.color);
    } else if p.kind == nanosvg_rs::NSVG_PAINT_LINEAR_GRADIENT
        || p.kind == nanosvg_rs::NSVG_PAINT_RADIAL_GRADIENT
    {
        if let Some(g) = p.gradient.as_deref() {
            out.push(1);
            push_gradient(out, g, p.kind);
        } else {
            out.push(0);
        }
    } else {
        assert!(
            p.gradient.is_none(),
            "non-gradient paint kind {} must not carry a gradient",
            p.kind
        );
        out.push(0);
    }
}

/// Byte-for-byte equivalent to `oracle_duplicate_path_dump`.
pub fn encode_path(path: &nanosvg_rs::Path) -> Vec<u8> {
    assert_eq!(
        path.pts.len() % 2,
        0,
        "path.pts length {} is not even",
        path.pts.len()
    );
    let mut out = Vec::new();
    out.extend_from_slice(b"NSP1");
    push_u32(&mut out, (path.pts.len() / 2) as u32);
    for &v in &path.pts {
        push_f32(&mut out, v);
    }
    out.push(u8::from(path.closed));
    for &v in &path.bounds {
        push_f32(&mut out, v);
    }
    out
}

/// Byte-for-byte equivalent to `oracle_dump_image`.
pub fn encode_image(img: &nanosvg_rs::Image) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"NSV1");
    push_f32(&mut out, img.width);
    push_f32(&mut out, img.height);
    push_u32(&mut out, img.shapes.len() as u32);
    for shape in &img.shapes {
        push_str(&mut out, &shape.id);
        push_paint(&mut out, &shape.fill);
        push_paint(&mut out, &shape.stroke);
        push_f32(&mut out, shape.opacity);
        push_f32(&mut out, shape.stroke_width);
        push_f32(&mut out, shape.stroke_dash_offset);
        for &v in &shape.stroke_dash_array {
            push_f32(&mut out, v);
        }
        push_i32(&mut out, shape.stroke_dash_count as i32);
        push_i32(&mut out, shape.stroke_line_join as i32);
        push_i32(&mut out, shape.stroke_line_cap as i32);
        push_f32(&mut out, shape.miter_limit);
        push_i32(&mut out, shape.fill_rule as i32);
        out.push(shape.paint_order);
        out.push(shape.flags);
        for &v in &shape.bounds {
            push_f32(&mut out, v);
        }
        push_str(&mut out, &shape.fill_gradient);
        push_str(&mut out, &shape.stroke_gradient);
        for &v in &shape.xform {
            push_f32(&mut out, v);
        }
        push_u32(&mut out, shape.paths.len() as u32);
        for path in &shape.paths {
            assert_eq!(
                path.pts.len() % 2,
                0,
                "path.pts length {} is not even",
                path.pts.len()
            );
            push_u32(&mut out, (path.pts.len() / 2) as u32);
            for &v in &path.pts {
                push_f32(&mut out, v);
            }
            out.push(u8::from(path.closed));
            for &v in &path.bounds {
                push_f32(&mut out, v);
            }
        }
    }
    out
}

#[allow(dead_code)]
pub fn parse_both(
    input: &[u8],
    units: &str,
    dpi: f32,
) -> (nanosvg_rs::Image, OracleImage, Vec<u8>) {
    let rust = nanosvg_rs::parse(input, units, dpi);
    let oracle = OracleImage::parse(input, units, dpi);
    let oracle_dump = oracle.dump();
    (rust, oracle, oracle_dump)
}

#[allow(dead_code)]
pub fn null_ptr() -> *const c_void {
    ptr::null()
}

/// Decode the canonical binary dump into `(field, value)` lines for readable
/// differential diagnostics. Returns an error string if the stream is short.
pub fn describe_dump(bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    struct Cur<'a> {
        b: &'a [u8],
        p: usize,
    }
    impl<'a> Cur<'a> {
        fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
            if self.p.checked_add(n).map_or(true, |e| e > self.b.len()) {
                return Err(format!("short dump at {}", self.p));
            }
            let s = &self.b[self.p..self.p + n];
            self.p += n;
            Ok(s)
        }
        fn u32(&mut self) -> Result<u32, String> {
            let b = self.take(4)?;
            Ok(u32::from_ne_bytes([b[0], b[1], b[2], b[3]]))
        }
        fn i32(&mut self) -> Result<i32, String> {
            Ok(self.u32()? as i32)
        }
        fn u8(&mut self) -> Result<u8, String> {
            Ok(self.take(1)?[0])
        }
        fn f32(&mut self) -> Result<f32, String> {
            Ok(f32::from_bits(self.u32()?))
        }
        fn string(&mut self) -> Result<String, String> {
            let n = self.u32()? as usize;
            let b = self.take(n)?;
            Ok(format!("{:?}", String::from_utf8_lossy(b)))
        }
    }
    let mut c = Cur { b: bytes, p: 0 };
    let mut out: Vec<(String, String)> = Vec::new();
    let magic = c.take(4)?;
    if magic != b"NSV1" {
        return Err(format!("bad magic {magic:?}"));
    }
    macro_rules! fx {
        ($out:expr, $cur:expr, $name:expr) => {{
            let v = $cur.f32()?;
            $out.push(($name, format!("{:?} (bits 0x{:08x})", v, v.to_bits())));
        }};
    }
    fx!(out, c, "image.width".to_string());
    fx!(out, c, "image.height".to_string());
    let nshapes = c.u32()?;
    out.push(("image.shapes.len".into(), nshapes.to_string()));
    for si in 0..nshapes as usize {
        let pre = format!("shape[{si}]");
        out.push((format!("{pre}.id"), c.string()?));
        for paint in ["fill", "stroke"] {
            let pp = format!("{pre}.{paint}");
            let typ = c.i32()?;
            out.push((format!("{pp}.kind"), typ.to_string()));
            if typ == 1 {
                let col = c.u32()?;
                out.push((format!("{pp}.color"), format!("0x{col:08x}")));
            } else if typ == 2 || typ == 3 {
                let has = c.u8()?;
                out.push((format!("{pp}.has_gradient"), has.to_string()));
                if has != 0 {
                    out.push((format!("{pp}.grad.spread"), c.i32()?.to_string()));
                    for k in 0..6 {
                        let v = c.f32()?;
                        out.push((
                            format!("{pp}.grad.xform[{k}]"),
                            format!("{:?} (bits 0x{:08x})", v, v.to_bits()),
                        ));
                    }
                    if typ == 3 {
                        fx!(out, c, format!("{pp}.grad.fx"));
                        fx!(out, c, format!("{pp}.grad.fy"));
                    }
                    let ns = c.u32()?;
                    out.push((format!("{pp}.grad.nstops"), ns.to_string()));
                    for k in 0..ns as usize {
                        let col = c.u32()?;
                        let off = c.f32()?;
                        out.push((
                            format!("{pp}.grad.stop[{k}]"),
                            format!(
                                "color 0x{col:08x} offset {:?} (0x{:08x})",
                                off,
                                off.to_bits()
                            ),
                        ));
                    }
                }
            } else {
                let has = c.u8()?;
                out.push((format!("{pp}.has_gradient"), has.to_string()));
            }
        }
        fx!(out, c, format!("{pre}.opacity"));
        fx!(out, c, format!("{pre}.stroke_width"));
        fx!(out, c, format!("{pre}.stroke_dash_offset"));
        for k in 0..8 {
            fx!(out, c, format!("{pre}.stroke_dash_array[{k}]"));
        }
        for f in ["stroke_dash_count", "stroke_line_join", "stroke_line_cap"] {
            out.push((format!("{pre}.{f}"), c.i32()?.to_string()));
        }
        fx!(out, c, format!("{pre}.miter_limit"));
        out.push((format!("{pre}.fill_rule"), c.i32()?.to_string()));
        out.push((format!("{pre}.paint_order"), c.u8()?.to_string()));
        out.push((format!("{pre}.flags"), c.u8()?.to_string()));
        for k in 0..4 {
            fx!(out, c, format!("{pre}.bounds[{k}]"));
        }
        out.push((format!("{pre}.fill_gradient"), c.string()?));
        out.push((format!("{pre}.stroke_gradient"), c.string()?));
        for k in 0..6 {
            fx!(out, c, format!("{pre}.xform[{k}]"));
        }
        let npaths = c.u32()?;
        out.push((format!("{pre}.paths.len"), npaths.to_string()));
        for pi in 0..npaths as usize {
            let p2 = format!("{pre}.path[{pi}]");
            let npts = c.u32()?;
            out.push((format!("{p2}.npts"), npts.to_string()));
            for k in 0..(npts as usize) * 2 {
                fx!(out, c, format!("{p2}.pts[{k}]"));
            }
            out.push((format!("{p2}.closed"), c.u8()?.to_string()));
            for k in 0..4 {
                fx!(out, c, format!("{p2}.bounds[{k}]"));
            }
        }
    }
    Ok(out)
}

/// Compare two canonical dumps and describe the first differing field.
pub fn diff_dumps(rust: &[u8], c: &[u8]) -> String {
    match (describe_dump(rust), describe_dump(c)) {
        (Ok(a), Ok(b)) => {
            let n = a.len().max(b.len());
            for i in 0..n {
                let av = a.get(i).map(|x| &x.1);
                let bv = b.get(i).map(|x| &x.1);
                if av != bv {
                    let name = a
                        .get(i)
                        .or_else(|| b.get(i))
                        .map(|x| x.0.as_str())
                        .unwrap_or("?");
                    return format!(
                        "first differing field #{i} `{name}`:\n  Rust: {}\n  C:    {}",
                        av.map(String::as_str).unwrap_or("<none>"),
                        bv.map(String::as_str).unwrap_or("<none>"),
                    );
                }
            }
            format!(
                "dumps decode to identical fields but raw bytes differ (len {} vs {})",
                rust.len(),
                c.len()
            )
        }
        (Err(e), _) | (_, Err(e)) => format!("could not decode dump: {e}"),
    }
}
