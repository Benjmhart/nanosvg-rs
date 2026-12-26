//! Fixed-seed no-panic tests for arbitrary bytes and malformed public
//! `Image` values handed to the rasterizer.

use std::panic::{catch_unwind, AssertUnwindSafe};

use nanosvg_rs::{
    parse, Gradient, GradientStop, Image, Paint, Path, Rasterizer, Shape, NSVG_PAINT_COLOR,
    NSVG_PAINT_LINEAR_GRADIENT, NSVG_PAINT_RADIAL_GRADIENT,
};

const SEED: u64 = 0x6e61_6e6f_7376_6732;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_add(0x9e37_79b9_7f4a_7c15))
    }

    fn next(&mut self) -> u64 {
        let mut z = self.0;
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }

    fn pick(&mut self, items: &[f32]) -> f32 {
        items[self.below(items.len())]
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

const TOKENS: [&[u8]; 40] = [
    b"<svg ",
    b"width=\"10\" ",
    b"height=\"10\" ",
    b"viewBox=\"0 0 10 10\">",
    b"<path d=\"",
    b"M0 0L5 5Z",
    b"M0 0A1 1 0 0 1 5 5",
    b"M0 0C1 2,3 4,5 6",
    b"M0 0Q1 2 3 4T5 6",
    b"M0 0v1h2",
    b"M0 0c1e999 2 -3 4 5 6",
    b"\" fill=\"red\" stroke=\"",
    b"stroke-dasharray=\"1 2\" ",
    b"stroke-width=\"1e38\" ",
    b"transform=\"translate(1 2) scale(2) rotate(45)\" ",
    b"style=\"fill:url(#g);stroke:blue\" ",
    b"class=\"a b\" ",
    b"opacity=\"0.5\" ",
    b"<defs><linearGradient id=\"g\">",
    b"<stop offset=\"0\" stop-color=\"red\"/>",
    b"<stop offset=\"1e999\" stop-color=\"blue\" stop-opacity=\"0e999\"/>",
    b"</linearGradient></defs>",
    b"<radialGradient id=\"r\" xlink:href=\"\" fx=\"10%\" fy=\"20%\"/>",
    b"<style>.a{fill:green;class:b}.b{stroke:black}</style>",
    b"<g transform=\"matrix(1 0 0 1 2 3)\">",
    b"</g>",
    b"</svg>",
    b"<!-- comment -->",
    b"<![CDATA[ raw <x> ]]>",
    b"<?xml version=\"1.0\"?>",
    b"<rect x=\"1\" y=\"2\" width=\"3\" height=\"4\" rx=\"1\"/>",
    b"<circle cx=\"5\" cy=\"5\" r=\"3\"/>",
    b"<ellipse cx=\"5\" cy=\"5\" rx=\"3\" ry=\"2\"/>",
    b"<line x1=\"0\" y1=\"0\" x2=\"5\" y2=\"5\"/>",
    b"<polyline points=\"0,0 2,2 4,0\"/>",
    b"<polygon points=\"0,0 2,2 4,0\"/>",
    b"\" />",
    b"\r\n\t",
    b"\0",
    b"\"",
];

fn random_input(rng: &mut Rng, mode: usize) -> Vec<u8> {
    match mode {
        0 => {
            let len = rng.below(400);
            rng.bytes(len)
        }
        1 => {
            let mut out = Vec::new();
            let chunks = 1 + rng.below(16);
            for _ in 0..chunks {
                out.extend_from_slice(TOKENS[rng.below(TOKENS.len())]);
            }
            if rng.below(3) == 0 {
                let at = rng.below(out.len() + 1);
                out.insert(at, rng.next() as u8);
            }
            out
        }
        2 => {
            const CHARS: &[u8] =
                b"<>/=\"' abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.,;:#%()[]-+_\r\n\t\0";
            let len = rng.below(500);
            (0..len).map(|_| CHARS[rng.below(CHARS.len())]).collect()
        }
        _ => {
            let mut out =
                b"<svg width=\"10\" height=\"10\"><path d=\"M0 0L5 5\" fill=\"red\"/></svg>"
                    .to_vec();
            let flips = 1 + rng.below(5);
            for _ in 0..flips {
                if !out.is_empty() && rng.below(3) != 0 {
                    let at = rng.below(out.len());
                    out[at] = rng.next() as u8;
                } else {
                    let at = rng.below(out.len() + 1);
                    out.insert(at, rng.next() as u8);
                }
            }
            if rng.below(4) == 0 {
                let cut = rng.below(out.len() + 1);
                out.truncate(cut);
            }
            out
        }
    }
}

#[test]
fn random_bytes_parse_and_raster_never_panic() {
    let mut rng = Rng::new(SEED);
    let units = [
        "px", "pt", "pc", "mm", "cm", "in", "%", "em", "ex", "", "foo",
    ];
    let dpis = [96.0, 0.0, 72.0, -1.0, 1e-30, 1e30, f32::NAN, f32::INFINITY];
    let scales = [
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.5,
        1e-38,
        1e38,
        f32::NAN,
        f32::INFINITY,
        f32::MIN_POSITIVE,
    ];
    let txs = [0.0, -1.5, 100.0, -1e30, 1e30, f32::NAN];
    let cases = 4000usize;
    for i in 0..cases {
        let input = random_input(&mut rng, i % 4);
        let unit = units[rng.below(units.len())];
        let dpi = dpis[rng.below(dpis.len())];
        let w = 1 + rng.below(12);
        let h = 1 + rng.below(10);
        let pad = rng.below(8);
        let stride = w * 4 + pad;
        let tx = txs[rng.below(txs.len())];
        let ty = txs[rng.below(txs.len())];
        let scale = scales[rng.below(scales.len())];
        let render = i % 2 == 0;
        let result = catch_unwind(AssertUnwindSafe(|| {
            let image = parse(&input, unit, dpi);
            if render {
                let mut dst = vec![0xa5u8; h * stride];
                let mut r = Rasterizer::new();
                let _ = r.rasterize(&image, tx, ty, scale, &mut dst, w, h, stride);
            }
        }));
        if result.is_err() {
            panic!(
                "panic on random case {i} seed=0x{SEED:016x} units={unit} dpi={dpi} w={w} h={h} stride={stride} tx={tx} ty={ty} scale={scale} render={render}\ninput hex: {}\ninput lossy: {:?}",
                hex(&input),
                String::from_utf8_lossy(&input)
            );
        }
    }
}

fn pick_paint(rng: &mut Rng) -> Paint {
    let kind = match rng.below(5) {
        0 => 0,
        1 => NSVG_PAINT_COLOR,
        2 => NSVG_PAINT_LINEAR_GRADIENT,
        3 => NSVG_PAINT_RADIAL_GRADIENT,
        _ => -1,
    };
    let gradient = if rng.below(2) == 0 {
        let ns = rng.below(5);
        let stops = (0..ns)
            .map(|_| GradientStop {
                color: rng.next() as u32,
                offset: rng.pick(&[
                    0.0,
                    -0.0,
                    0.25,
                    0.5,
                    1.0,
                    -1.0,
                    2.0,
                    f32::NAN,
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                ]),
            })
            .collect();
        Some(Box::new(Gradient {
            xform: rng.float_array6(),
            spread: (rng.next() % 3) as i8,
            fx: rng.pick(&[0.0, 0.5, f32::NAN, f32::INFINITY]),
            fy: rng.pick(&[0.0, 0.5, f32::NAN, f32::INFINITY]),
            stops,
        }))
    } else {
        None
    };
    Paint {
        kind,
        color: rng.next() as u32,
        gradient,
    }
}

trait RngFloats {
    fn float(&mut self) -> f32;
    fn float_array6(&mut self) -> [f32; 6];
    fn coord(&mut self) -> f32;
}

impl RngFloats for Rng {
    fn float(&mut self) -> f32 {
        let choices = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            0.5,
            1e-30,
            1e30,
            f32::MIN_POSITIVE,
            f32::MAX,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ];
        if self.below(2) == 0 {
            choices[self.below(choices.len())]
        } else {
            (self.next() as i32 as f32) / 1_000_000.0
        }
    }

    fn float_array6(&mut self) -> [f32; 6] {
        [
            self.float(),
            self.float(),
            self.float(),
            self.float(),
            self.float(),
            self.float(),
        ]
    }

    fn coord(&mut self) -> f32 {
        let choices = [
            0.0,
            1.0,
            -1.0,
            10.0,
            1e-30,
            1e30,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ];
        if self.below(3) == 0 {
            choices[self.below(choices.len())]
        } else {
            (self.next() % 2000) as f32 / 100.0 - 10.0
        }
    }
}

fn random_image(rng: &mut Rng) -> Image {
    let nshapes = rng.below(3);
    let mut shapes = Vec::new();
    for _ in 0..nshapes {
        let npaths = rng.below(3);
        let mut paths = Vec::new();
        for _ in 0..npaths {
            let nfloats = rng.below(18);
            let pts = (0..nfloats).map(|_| rng.coord()).collect();
            paths.push(Path {
                pts,
                closed: rng.below(2) == 0,
                bounds: rng.float_array6()[0..4].try_into().unwrap(),
            });
        }
        let mut dash = [0.0f32; 8];
        for v in &mut dash {
            *v = rng.pick(&[
                0.0,
                -0.0,
                1.0,
                2.0,
                -1.0,
                1e-30,
                1e30,
                f32::NAN,
                f32::INFINITY,
                f32::NEG_INFINITY,
            ]);
        }
        let id_len = rng.below(10);
        let fill_gradient_len = rng.below(8);
        let stroke_gradient_len = rng.below(8);
        shapes.push(Shape {
            id: rng.bytes(id_len),
            fill: pick_paint(rng),
            stroke: pick_paint(rng),
            opacity: rng.pick(&[0.0, 0.5, 1.0, f32::NAN, f32::INFINITY, -1.0]),
            stroke_width: rng.pick(&[-2.0, 0.0, 1.0, 5.0, 1e30, f32::NAN]),
            stroke_dash_offset: rng.coord(),
            stroke_dash_array: dash,
            stroke_dash_count: (rng.below(14) as i8) - 3,
            stroke_line_join: rng.below(4) as i8,
            stroke_line_cap: rng.below(4) as i8,
            miter_limit: rng.pick(&[0.0, 4.0, 1e30, f32::NAN]),
            fill_rule: rng.below(3) as i8,
            paint_order: (rng.next() & 0xff) as u8,
            flags: (rng.next() & 0xff) as u8,
            bounds: rng.float_array6()[0..4].try_into().unwrap(),
            fill_gradient: rng.bytes(fill_gradient_len),
            stroke_gradient: rng.bytes(stroke_gradient_len),
            xform: rng.float_array6(),
            paths,
        });
    }
    Image {
        width: rng.coord(),
        height: rng.coord(),
        shapes,
    }
}

#[test]
fn random_malformed_images_rasterize_never_panic() {
    let mut rng = Rng::new(SEED ^ 0x5a5a_5a5a);
    for i in 0..600usize {
        let image = random_image(&mut rng);
        let w = 1 + rng.below(12);
        let h = 1 + rng.below(10);
        let stride = w * 4 + rng.below(4);
        let tx = rng.pick(&[0.0, -1.0, 3.5, f32::NAN]);
        let ty = rng.pick(&[0.0, -1.0, 3.5, f32::NAN]);
        let scale = rng.pick(&[0.0, 0.5, 1.0, -1.0, 1e30, f32::NAN]);
        let mut dst = vec![0x5au8; h * stride];
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut r = Rasterizer::new();
            let _ = r.rasterize(&image, tx, ty, scale, &mut dst, w, h, stride);
        }));
        if result.is_err() {
            panic!(
                "panic on malformed image case {i} seed=0x{:016x} w={w} h={h} stride={stride} tx={tx} ty={ty} scale={scale}\nimage: {image:?}",
                SEED ^ 0x5a5a_5a5a
            );
        }
    }
}

#[test]
fn malformed_dash_arrays_terminate() {
    let shapes_dash: [[f32; 8]; 4] = [
        [0.0; 8],
        [-1.0, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        [f32::NAN; 8],
        [0.0, f32::NAN, 0.0, f32::INFINITY, 0.0, 0.0, 0.0, 0.0],
    ];
    for (k, array) in shapes_dash.iter().enumerate() {
        for &scale in &[1.0f32, -1.0f32, 0.01f32, 1000.0f32] {
            let image = Image {
                width: 10.0,
                height: 10.0,
                shapes: vec![Shape {
                    id: Vec::new(),
                    fill: Paint {
                        kind: 0,
                        color: 0,
                        gradient: None,
                    },
                    stroke: Paint {
                        kind: NSVG_PAINT_COLOR,
                        color: 0xffff_ffff,
                        gradient: None,
                    },
                    opacity: 1.0,
                    stroke_width: -2.0,
                    stroke_dash_offset: 5.0,
                    stroke_dash_array: *array,
                    stroke_dash_count: 8,
                    stroke_line_join: 0,
                    stroke_line_cap: 0,
                    miter_limit: 4.0,
                    fill_rule: 0,
                    paint_order: 0x02,
                    flags: 1,
                    bounds: [0.0, 0.0, 10.0, 10.0],
                    fill_gradient: Vec::new(),
                    stroke_gradient: Vec::new(),
                    xform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                    paths: vec![Path {
                        pts: vec![
                            0.0, 0.0, 0.0, 0.0, 10.0, 0.0, 10.0, 0.0, 10.0, 10.0, 10.0, 10.0, 0.0,
                            10.0, 0.0, 10.0, 0.0, 0.0, 0.0, 0.0,
                        ],
                        closed: true,
                        bounds: [0.0, 0.0, 10.0, 10.0],
                    }],
                }],
            };
            let mut dst = vec![0u8; 8 * 32];
            let mut r = Rasterizer::new();
            let _ = r.rasterize(&image, 0.0, 0.0, scale, &mut dst, 8, 8, 32);
            assert!(dst.len() == 8 * 32, "case {k}");
        }
    }
}
