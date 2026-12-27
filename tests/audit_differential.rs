#![cfg(feature = "c-oracle")]
//! Fixed-seed differential fuzz test covering `parse`, `parse_file`,
//! `duplicate_path`, and `Rasterizer::rasterize` against the C oracle over
//! 50,000 structured, mutated, extreme, and odd-encoding inputs.

#[path = "support/oracle.rs"]
mod oracle;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use nanosvg_rs::{duplicate_path, parse, parse_file, Rasterizer};

const SEED: u64 = 0x6175_6469_745f_7136;
const CASES: usize = 50_000;
const MIN_RASTER_COMPARED: usize = 30_000;
const MAX_RUST_TIME: Duration = Duration::from_secs(1);

#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_add(0x9e37_79b9_7f4a_7c15))
    }

    fn next_u64(&mut self) -> u64 {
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
            (self.next_u64() % n as u64) as usize
        }
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next_u64() % 100 < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn fail_context(case: usize, bytes: &[u8], units: &str, dpi: f32, detail: &str) -> String {
    let shown = &bytes[..bytes.len().min(4096)];
    let suffix = if bytes.len() > shown.len() {
        format!("... ({} bytes total)", bytes.len())
    } else {
        String::new()
    };
    format!(
        "audit_differential seed=0x{SEED:016x} case={case} units={units:?} dpi={dpi}: {detail}\ninput hex: {}{}",
        hex(shown),
        suffix
    )
}

fn num(rng: &mut Rng, lo: f32, hi: f32) -> String {
    let v = lo + (rng.below(10_000) as f32 / 10_000.0) * (hi - lo);
    match rng.below(12) {
        0 => format!("{}", v as i32),
        1 => format!("{v:.2}"),
        2 => {
            let s = format!("{:.2}", v.abs());
            if let Some(rest) = s.strip_prefix("0.") {
                format!("{}{}", if v < 0.0 { "-" } else { "" }, rest)
            } else {
                s
            }
        }
        3 => format!("{v:+.2}"),
        4 => format!("{v:.2e}"),
        5 => format!("{v:E}"),
        6 => format!("{:.1}e+1", v / 10.0),
        7 => format!("000{v:.2}"),
        8 => format!("{v:.0}."),
        9 => format!("{v:.3}"),
        10 => format!("{v:.1}"),
        _ => format!("{v:.4}"),
    }
}

fn weird_num(rng: &mut Rng) -> String {
    const W: [&str; 37] = [
        "0",
        "-0",
        "+0",
        ".5",
        "-.5",
        "+.5",
        "5.",
        "-5.",
        "1e2",
        "1E+2",
        "2.5e-1",
        "-1.5E-2",
        "007.25",
        "+0003.5",
        "1e0",
        "-0.0",
        "1.0000",
        "9e-1",
        "100e-1",
        "0.0001",
        "-.0e1",
        "12.34e+1",
        "3.0E0",
        "2",
        "1e-5",
        ".0",
        "1e-38",
        "1e-45",
        "1.2345678901234567890123456789",
        "9999999999999999999999999999",
        "0.00000000000000000001e20",
        "1e-999999999999999999999",
        "18446744073709551616",
        "9223372036854775807",
        "9223372036854775808",
        "0.9999999999999999999",
        "1.5e-320",
    ];
    (*rng.pick(&W)).to_string()
}

fn unit_suffix(rng: &mut Rng) -> &'static str {
    rng.pick(&[
        "", "", "", "px", "pt", "pc", "mm", "cm", "in", "%", "em", "ex",
    ])
}

fn coord(rng: &mut Rng, lo: f32, hi: f32, allow_unit: bool) -> String {
    let base = if rng.chance(15) {
        weird_num(rng)
    } else {
        num(rng, lo, hi)
    };
    if allow_unit && rng.chance(25) {
        format!("{base}{}", unit_suffix(rng))
    } else {
        base
    }
}

fn color(rng: &mut Rng) -> String {
    const C: [&str; 42] = [
        "#f00",
        "#0f0",
        "#00f",
        "#00ff00",
        "#abc",
        "#A1b2C3",
        "#12",
        "# 1 2 3",
        "#0x10x20x3",
        "#-1-2-3",
        "# +f0 +0f +a",
        "#000000ff",
        "red",
        "green",
        "blue",
        "yellow",
        "cyan",
        "magenta",
        "black",
        "white",
        "grey",
        "gray",
        "orange",
        "purple",
        "rgb(1,2,3)",
        "rgb( 10 , 20 , 30 )",
        "rgb(100%,50%,0%)",
        "rgb( 50 % , 25 % , 10 % )",
        "rgb(300,-5,128)",
        "rgb(+12, 34, 56)",
        "rgb(0,0,0)",
        "rgb(255,255,255)",
        "rgb(.5%,1.5%,99.9%)",
        "rgb(1,2,3,4)",
        "rgb(128,128)",
        "rgb(33.%,0%,0%)",
        "rgb( 10%, 20%, 30% )",
        "rgb(1, 2, 3)",
        "rgb(-10%,50%,100%)",
        "rgb(100.5%,0%,0%)",
        "hsl(0,0%,0%)",
        " rgb(5,6,7)",
    ];
    (*rng.pick(&C)).to_string()
}

fn dash_array(rng: &mut Rng) -> String {
    const D: [&str; 16] = [
        "none",
        "5,5",
        "5 2",
        "5 2 1",
        "10% 5px",
        "-3,4",
        "0,0",
        "1e0,2e0",
        "1 2 3 4 5 6 7 8 9 10",
        "1, 2, 3",
        " 4 4 ",
        "2.5,1.25,0.5",
        "0.1 0.2",
        "8 2 2 2",
        "-1 -2",
        "20",
    ];
    (*rng.pick(&D)).to_string()
}

fn safe_transform(rng: &mut Rng) -> String {
    let sx_sign = if rng.chance(25) { -1.0f32 } else { 1.0 };
    let sy_sign = if rng.chance(25) { -1.0f32 } else { 1.0 };
    let a = sx_sign * (0.4 + (rng.below(1800) as f32 / 1000.0));
    let b = -0.3 + (rng.below(600) as f32 / 1000.0);
    let c = -0.3 + (rng.below(600) as f32 / 1000.0);
    let d = sy_sign * (0.4 + (rng.below(1800) as f32 / 1000.0));
    // Ensure non-degenerate determinant.
    let (a, d) = if (a * d - b * c).abs() < 0.05 {
        (1.0, sy_sign)
    } else {
        (a, d)
    };
    let e = num(rng, -15.0, 15.0);
    let f = num(rng, -15.0, 15.0);
    let ang = num(rng, -720.0, 720.0);
    let skew = num(rng, -60.0, 60.0);
    let mut out = match rng.below(14) {
        0 => format!("matrix({a:.3} {b:.3} {c:.3} {d:.3} {e} {f})"),
        1 => format!("translate({e})"),
        2 => format!("translate({e},{f})"),
        3 => format!("scale({a:.3})"),
        4 => format!("scale({a:.3} {d:.3})"),
        5 => format!("rotate({ang})"),
        6 => format!("rotate({ang} {e} {f})"),
        7 => format!("skewX({skew})"),
        8 => format!("skewY({skew})"),
        9 => format!(" translate({e} {f}) scale({a:.3}) "),
        10 => format!("rotate({ang}) translate({e} {f}) scale({a:.3} {d:.3})"),
        11 => format!("matrix({a:.3},{b:.3},{c:.3},{d:.3},{e},{f}) scale({a:.3})"),
        12 => format!("skewX({skew}) rotate({ang})"),
        _ => format!("matrix({a:.3} {b:.3} {c:.3} {d:.3} {e} {f}) trailing"),
    };
    if rng.chance(15) {
        out.push_str(" translate(1 2)");
    }
    out
}

fn path_data(rng: &mut Rng) -> String {
    const CMDS: [char; 20] = [
        'L', 'l', 'H', 'h', 'V', 'v', 'C', 'c', 'S', 's', 'Q', 'q', 'T', 't', 'A', 'a', 'M', 'm',
        'Z', 'z',
    ];
    let mut s = String::new();
    if rng.chance(50) {
        s.push_str(&format!(
            "M {} {}",
            num(rng, 0.0, 24.0),
            num(rng, 0.0, 24.0)
        ));
    } else {
        s.push_str(&format!(
            "M{:.1}-{:.1}",
            rng.below(20) as f32,
            rng.below(20) as f32
        ));
    }
    let cmds = 1 + rng.below(8);
    for _ in 0..cmds {
        let cmd = *rng.pick(&CMDS);
        s.push(' ');
        match cmd {
            'M' | 'm' | 'L' | 'l' | 'T' | 't' => {
                s.push(cmd);
                s.push(' ');
                s.push_str(&coord(rng, -5.0, 30.0, false));
                s.push(if rng.chance(25) { ',' } else { ' ' });
                s.push_str(&coord(rng, -5.0, 30.0, false));
                if rng.chance(20) {
                    s.push(' ');
                    s.push_str(&coord(rng, -5.0, 30.0, false));
                    s.push(' ');
                    s.push_str(&coord(rng, -5.0, 30.0, false));
                }
            }
            'H' | 'h' | 'V' | 'v' => {
                s.push(cmd);
                s.push(' ');
                s.push_str(&coord(rng, -5.0, 30.0, false));
                if rng.chance(25) {
                    s.push(' ');
                    s.push_str(&coord(rng, -5.0, 30.0, false));
                }
            }
            'C' | 'c' => {
                s.push(cmd);
                for k in 0..6 {
                    s.push(if k > 0 && rng.chance(30) { ',' } else { ' ' });
                    s.push_str(&coord(rng, -5.0, 30.0, false));
                }
            }
            'S' | 's' | 'Q' | 'q' => {
                s.push(cmd);
                for k in 0..4 {
                    s.push(if k > 0 && rng.chance(30) { ',' } else { ' ' });
                    s.push_str(&coord(rng, -5.0, 30.0, false));
                }
            }
            'A' | 'a' => {
                s.push(cmd);
                s.push(' ');
                let rx = 0.5 + rng.below(1500) as f32 / 100.0;
                let ry = 0.5 + rng.below(1500) as f32 / 100.0;
                s.push_str(&format!("{rx:.2} {ry:.2} {} ", num(rng, -90.0, 90.0)));
                if rng.chance(25) {
                    s.push(if rng.chance(50) { '0' } else { '1' });
                    s.push(if rng.chance(50) { '0' } else { '1' });
                } else {
                    s.push(if rng.chance(50) { '0' } else { '1' });
                    s.push(' ');
                    s.push(if rng.chance(50) { '0' } else { '1' });
                }
                s.push(' ');
                s.push_str(&coord(rng, -5.0, 30.0, false));
                s.push(' ');
                s.push_str(&coord(rng, -5.0, 30.0, false));
            }
            'Z' | 'z' => s.push(cmd),
            _ => {}
        }
    }
    if rng.chance(10) {
        s.push_str(" M 1 1 Z M 4 4 L 8 12");
    }
    s
}

fn points_data(rng: &mut Rng) -> String {
    let count = 1 + rng.below(6);
    let mut s = String::new();
    for i in 0..count {
        if i > 0 {
            s.push(if rng.chance(40) { ',' } else { ' ' });
        }
        s.push_str(&coord(rng, -5.0, 30.0, false));
        s.push(' ');
        s.push_str(&coord(rng, -5.0, 30.0, false));
    }
    s
}

fn paint_order_val(rng: &mut Rng) -> &'static str {
    rng.pick(&[
        "normal",
        "fill stroke markers",
        "fill markers stroke",
        "markers fill stroke",
        "markers stroke fill",
        "stroke fill markers",
        "stroke markers fill",
        "weird",
    ])
}

fn style_attr(rng: &mut Rng, allow_transforms: bool, allow_class: bool) -> String {
    let mut parts = Vec::new();
    let count = 1 + rng.below(5);
    for _ in 0..count {
        let p = match rng.below(25) {
            0 => format!("fill:{}", color(rng)),
            1 => format!("fill:url(#g{})", rng.below(4)),
            2 => "fill:none".to_string(),
            3 => format!("stroke:{}", color(rng)),
            4 => format!("stroke:url(#g{})", rng.below(4)),
            5 => "stroke:none".to_string(),
            6 => format!("stroke-width:{}", coord(rng, 0.0, 5.0, true)),
            7 => format!("stroke-dasharray:{}", dash_array(rng)),
            8 => format!("stroke-dashoffset:{}", coord(rng, -5.0, 10.0, true)),
            9 => format!(
                "stroke-linecap:{}",
                rng.pick(&["butt", "round", "square", "bad"])
            ),
            10 => format!(
                "stroke-linejoin:{}",
                rng.pick(&["miter", "round", "bevel", "bad"])
            ),
            11 => format!("stroke-miterlimit:{}", coord(rng, 0.0, 10.0, false)),
            12 => format!("opacity:{}", coord(rng, -0.5, 1.5, false)),
            13 => format!("fill-opacity:{}", coord(rng, 0.0, 1.0, false)),
            14 => format!("stroke-opacity:{}", coord(rng, 0.0, 1.0, false)),
            15 => format!("fill-rule:{}", rng.pick(&["nonzero", "evenodd", "bad"])),
            16 => format!("display:{}", rng.pick(&["inline", "none", "block"])),
            17 if allow_transforms => format!("transform:{}", safe_transform(rng)),
            18 => format!("font-size:{}", coord(rng, 4.0, 24.0, true)),
            19 => format!("paint-order:{}", paint_order_val(rng)),
            20 => format!("stop-color:{}", color(rng)),
            21 => format!("stop-opacity:{}", coord(rng, 0.0, 1.0, false)),
            22 => format!("offset:{}", coord(rng, -0.2, 1.2, false)),
            23 if allow_class => format!("class:{}", rng.pick(&["c1", "c2", "c1 c2"])),
            _ => format!("unknown-prop:{}", num(rng, -5.0, 5.0)),
        };
        parts.push(p);
    }
    parts.join(if rng.chance(30) { "; " } else { ";" })
}

fn push_attr(s: &mut String, k: &str, v: &str, rng: &mut Rng) {
    let q = if rng.chance(25) { '\'' } else { '"' };
    s.push(' ');
    s.push_str(k);
    s.push('=');
    s.push(q);
    s.push_str(v);
    s.push(q);
}

fn shape_attrs(rng: &mut Rng, tag: &str, allow_transforms: bool) -> String {
    let mut s = String::new();
    if rng.chance(15) {
        let id = if rng.chance(20) {
            "x".repeat(60 + rng.below(25))
        } else {
            format!("s{}", rng.below(1000))
        };
        push_attr(&mut s, "id", &id, rng);
    }
    if rng.chance(15) {
        let v = *rng.pick(&["c0", "c1", "c0 c1", "c2"]);
        push_attr(&mut s, "class", v, rng);
    }
    if rng.chance(55) {
        let v = if rng.chance(30) {
            format!("url(#g{})", rng.below(4))
        } else if rng.chance(15) {
            "none".to_string()
        } else {
            color(rng)
        };
        push_attr(&mut s, "fill", &v, rng);
    }
    if rng.chance(45) {
        let v = if rng.chance(25) {
            format!("url(#g{})", rng.below(4))
        } else if rng.chance(15) {
            "none".to_string()
        } else {
            color(rng)
        };
        push_attr(&mut s, "stroke", &v, rng);
    }
    if rng.chance(25) {
        let v = coord(rng, 0.1, 4.0, true);
        push_attr(&mut s, "stroke-width", &v, rng);
    }
    if rng.chance(15) {
        let v = dash_array(rng);
        push_attr(&mut s, "stroke-dasharray", &v, rng);
    }
    if rng.chance(8) {
        let v = coord(rng, -3.0, 5.0, true);
        push_attr(&mut s, "stroke-dashoffset", &v, rng);
    }
    if rng.chance(10) {
        let v = *rng.pick(&["butt", "round", "square", "bad"]);
        push_attr(&mut s, "stroke-linecap", v, rng);
    }
    if rng.chance(10) {
        let v = *rng.pick(&["miter", "round", "bevel", "bad"]);
        push_attr(&mut s, "stroke-linejoin", v, rng);
    }
    if rng.chance(8) {
        let v = coord(rng, 0.0, 10.0, false);
        push_attr(&mut s, "stroke-miterlimit", &v, rng);
    }
    if rng.chance(10) {
        let v = coord(rng, 0.0, 1.0, false);
        push_attr(&mut s, "opacity", &v, rng);
    }
    if rng.chance(8) {
        let v = *rng.pick(&["nonzero", "evenodd", "bad"]);
        push_attr(&mut s, "fill-rule", v, rng);
    }
    if rng.chance(10) {
        let v = paint_order_val(rng);
        push_attr(&mut s, "paint-order", v, rng);
    }
    if allow_transforms && rng.chance(20) {
        let v = safe_transform(rng);
        push_attr(&mut s, "transform", &v, rng);
    }
    if rng.chance(18) {
        let v = style_attr(rng, allow_transforms, true);
        push_attr(&mut s, "style", &v, rng);
    }
    match tag {
        "rect" => {
            let v = coord(rng, -3.0, 20.0, true);
            push_attr(&mut s, "x", &v, rng);
            let v = coord(rng, -3.0, 20.0, true);
            push_attr(&mut s, "y", &v, rng);
            let v = coord(rng, 0.0, 18.0, true);
            push_attr(&mut s, "width", &v, rng);
            let v = coord(rng, 0.0, 18.0, true);
            push_attr(&mut s, "height", &v, rng);
            if rng.chance(35) {
                let v = coord(rng, 0.0, 6.0, true);
                push_attr(&mut s, "rx", &v, rng);
            }
            if rng.chance(35) {
                let v = coord(rng, 0.0, 6.0, true);
                push_attr(&mut s, "ry", &v, rng);
            }
        }
        "circle" => {
            let v = coord(rng, 0.0, 24.0, true);
            push_attr(&mut s, "cx", &v, rng);
            let v = coord(rng, 0.0, 24.0, true);
            push_attr(&mut s, "cy", &v, rng);
            let v = coord(rng, 0.0, 12.0, true);
            push_attr(&mut s, "r", &v, rng);
        }
        "ellipse" => {
            let v = coord(rng, 0.0, 24.0, true);
            push_attr(&mut s, "cx", &v, rng);
            let v = coord(rng, 0.0, 24.0, true);
            push_attr(&mut s, "cy", &v, rng);
            let v = coord(rng, 0.0, 12.0, true);
            push_attr(&mut s, "rx", &v, rng);
            let v = coord(rng, 0.0, 12.0, true);
            push_attr(&mut s, "ry", &v, rng);
        }
        "line" => {
            let v = coord(rng, 0.0, 24.0, true);
            push_attr(&mut s, "x1", &v, rng);
            let v = coord(rng, 0.0, 24.0, true);
            push_attr(&mut s, "y1", &v, rng);
            let v = coord(rng, 0.0, 24.0, true);
            push_attr(&mut s, "x2", &v, rng);
            let v = coord(rng, 0.0, 24.0, true);
            push_attr(&mut s, "y2", &v, rng);
        }
        "polyline" | "polygon" => {
            let v = points_data(rng);
            push_attr(&mut s, "points", &v, rng);
        }
        "path" => {
            let v = path_data(rng);
            push_attr(&mut s, "d", &v, rng);
        }
        _ => {}
    }
    s
}

fn stops(rng: &mut Rng, count: usize) -> String {
    let mut s = String::new();
    for i in 0..count {
        let off = if i == 0 && rng.chance(15) {
            weird_num(rng)
        } else if rng.chance(20) {
            format!("{:.3}", -0.3 + rng.below(1700) as f32 / 1000.0)
        } else {
            format!("{:.3}", rng.below(1000) as f32 / 1000.0)
        };
        let col = color(rng);
        if rng.chance(30) {
            s.push_str(&format!(
                "<stop offset=\"{off}\" style=\"stop-color:{col};stop-opacity:{};\"/>",
                num(rng, 0.0, 1.0)
            ));
        } else {
            let op = if rng.chance(40) {
                format!(" stop-opacity=\"{}\"", num(rng, 0.0, 1.0))
            } else {
                String::new()
            };
            s.push_str(&format!(
                "<stop offset=\"{off}\" stop-color=\"{col}\"{op}/>"
            ));
        }
    }
    s
}

fn gradients(rng: &mut Rng, allow_transforms: bool) -> String {
    let mut s = String::new();
    let ngrad = 1 + rng.below(3);
    for g in 0..ngrad {
        let is_linear = rng.chance(60);
        let tag = if is_linear {
            "linearGradient"
        } else {
            "radialGradient"
        };
        s.push_str(&format!("<{tag} id=\"g{g}\""));
        if rng.chance(50) {
            if is_linear {
                s.push_str(&format!(
                    " x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"",
                    coord(rng, -1.0, 20.0, true),
                    coord(rng, -1.0, 20.0, true),
                    coord(rng, -1.0, 20.0, true),
                    coord(rng, -1.0, 20.0, true)
                ));
            } else {
                s.push_str(&format!(
                    " cx=\"{}\" cy=\"{}\" r=\"{}\"",
                    coord(rng, 0.0, 24.0, true),
                    coord(rng, 0.0, 24.0, true),
                    coord(rng, 1.0, 16.0, true)
                ));
                if rng.chance(50) {
                    s.push_str(&format!(
                        " fx=\"{}\" fy=\"{}\"",
                        coord(rng, 0.0, 24.0, true),
                        coord(rng, 0.0, 24.0, true)
                    ));
                }
            }
        }
        if rng.chance(50) {
            let v = *rng.pick(&["objectBoundingBox", "userSpaceOnUse", "bogus"]);
            push_attr(&mut s, "gradientUnits", v, rng);
        }
        if rng.chance(35) {
            let v = *rng.pick(&["pad", "reflect", "repeat", "bad"]);
            push_attr(&mut s, "spreadMethod", v, rng);
        }
        if allow_transforms && rng.chance(40) {
            let v = safe_transform(rng);
            push_attr(&mut s, "gradientTransform", &v, rng);
        }
        if rng.chance(40) {
            let href = match rng.below(5) {
                0 => format!("#g{}", rng.below(ngrad)),
                1 => "#missing".to_string(),
                2 => "#".to_string(),
                3 => format!("#g{g}"),
                _ => "#x".to_string(),
            };
            push_attr(&mut s, "xlink:href", &href, rng);
        }
        if rng.chance(15) {
            let v = style_attr(rng, allow_transforms, false);
            push_attr(&mut s, "style", &v, rng);
        }
        s.push('>');
        if rng.chance(80) {
            let n = if rng.chance(10) {
                16 + rng.below(20)
            } else {
                1 + rng.below(5)
            };
            s.push_str(&stops(rng, n));
        }
        s.push_str(&format!("</{tag}>"));
    }
    s
}

fn css_block(rng: &mut Rng, allow_transforms: bool) -> String {
    let mut s = String::from("<style type=\"text/css\"><![CDATA[");
    // Acyclic class chain: c0 -> c1 -> c2.
    s.push_str(&format!(
        ".c0 {{ {}; class: c1; }} .c1 {{ {}; class: c2; }} .c2 {{ {}; }}",
        style_attr(rng, allow_transforms, false),
        style_attr(rng, allow_transforms, false),
        style_attr(rng, allow_transforms, false)
    ));
    s.push_str("]]></style>");
    s
}

fn element(rng: &mut Rng, allow_transforms: bool) -> String {
    let tag = *rng.pick(&[
        "path", "rect", "circle", "ellipse", "line", "polyline", "polygon",
    ]);
    if rng.chance(60) {
        format!("<{tag}{}/>", shape_attrs(rng, tag, allow_transforms))
    } else {
        format!("<{tag}{}></{tag}>", shape_attrs(rng, tag, allow_transforms))
    }
}

fn group(rng: &mut Rng, depth: usize, allow_transforms: bool) -> String {
    let mut s = String::from("<g");
    if allow_transforms && rng.chance(45) {
        let v = safe_transform(rng);
        push_attr(&mut s, "transform", &v, rng);
    }
    if rng.chance(50) {
        let v = style_attr(rng, allow_transforms, true);
        push_attr(&mut s, "style", &v, rng);
    }
    if rng.chance(20) {
        let v = color(rng);
        push_attr(&mut s, "fill", &v, rng);
    }
    if rng.chance(10) {
        s.push_str(" display=\"none\"");
    }
    s.push('>');
    for _ in 0..1 + rng.below(2) {
        if depth < 3 && rng.chance(25) {
            s.push_str(&group(rng, depth + 1, allow_transforms));
        } else {
            s.push_str(&element(rng, allow_transforms));
        }
    }
    if rng.chance(85) {
        s.push_str("</g>");
    }
    s
}

fn preserve_aspect_ratio(rng: &mut Rng) -> String {
    const ALIGNS: [&str; 9] = [
        "xMinYMin", "xMidYMin", "xMaxYMin", "xMinYMid", "xMidYMid", "xMaxYMid", "xMinYMax",
        "xMidYMax", "xMaxYMax",
    ];
    match rng.below(5) {
        0 => "none".to_string(),
        1 => "bad".to_string(),
        2 => format!("{} meet", rng.pick(&ALIGNS)),
        3 => format!("{} slice", rng.pick(&ALIGNS)),
        _ => (*rng.pick(&ALIGNS)).to_string(),
    }
}

fn root_attrs(rng: &mut Rng) -> String {
    let mut s = String::new();
    if rng.chance(85) {
        let w = match rng.below(10) {
            0 => "0".to_string(),
            1 => format!("{}px", 12 + rng.below(24)),
            2 => format!("{}pt", 12 + rng.below(24)),
            3 => format!("{}pc", 1 + rng.below(4)),
            4 => format!("{}mm", 4 + rng.below(12)),
            5 => format!("{}cm", 1 + rng.below(3)),
            6 => format!("{}in", 1 + rng.below(2)),
            7 => format!("{}%", 50 + rng.below(60)),
            8 => format!("{}em", 1 + rng.below(4)),
            _ => format!("{}ex", 1 + rng.below(6)),
        };
        push_attr(&mut s, "width", &w, rng);
    }
    if rng.chance(85) {
        let h = match rng.below(10) {
            0 => "0".to_string(),
            1 => format!("{}px", 12 + rng.below(24)),
            2 => format!("{}pt", 12 + rng.below(24)),
            3 => format!("{}pc", 1 + rng.below(4)),
            4 => format!("{}mm", 4 + rng.below(12)),
            5 => format!("{}cm", 1 + rng.below(3)),
            6 => format!("{}in", 1 + rng.below(2)),
            7 => format!("{}%", 50 + rng.below(60)),
            8 => format!("{}em", 1 + rng.below(4)),
            _ => format!("{}ex", 1 + rng.below(6)),
        };
        push_attr(&mut s, "height", &h, rng);
    }
    if rng.chance(70) {
        let vb = *rng.pick(&[
            "0 0 24 24",
            "0 0 32 32",
            "-2 -3 36 30",
            "2,2,20,20",
            " 0 0 16 12 ",
            "0 0 24 24 extra",
            "0 0 0 0",
            "",
            "-1.5 -.5 25 25",
        ]);
        push_attr(&mut s, "viewBox", vb, rng);
    }
    if rng.chance(40) {
        let v = preserve_aspect_ratio(rng);
        push_attr(&mut s, "preserveAspectRatio", &v, rng);
    }
    s
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum SkipReason {
    RawOddEncoding,
    HugeDimensions,
    MutatedTransformKeyword,
    NonFiniteGeometry,
    LargeGeometry,
}

#[derive(Default)]
struct SkipCounts {
    raw_odd_encoding: usize,
    huge_dimensions: usize,
    mutated_transform_keyword: usize,
    non_finite_geometry: usize,
    large_geometry: usize,
}

impl SkipCounts {
    fn record(&mut self, reason: SkipReason) {
        match reason {
            SkipReason::RawOddEncoding => self.raw_odd_encoding += 1,
            SkipReason::HugeDimensions => self.huge_dimensions += 1,
            SkipReason::MutatedTransformKeyword => self.mutated_transform_keyword += 1,
            SkipReason::NonFiniteGeometry => self.non_finite_geometry += 1,
            SkipReason::LargeGeometry => self.large_geometry += 1,
        }
    }

    fn total(&self) -> usize {
        self.raw_odd_encoding
            + self.huge_dimensions
            + self.mutated_transform_keyword
            + self.non_finite_geometry
            + self.large_geometry
    }
}

fn has_transform_keyword(bytes: &[u8]) -> bool {
    const KEYWORDS: [&[u8]; 5] = [b"matrix", b"scale(", b"rotat", b"trans", b"skew"];
    KEYWORDS
        .iter()
        .any(|kw| bytes.windows(kw.len()).any(|w| w == *kw))
}

fn generate_case(index: usize) -> (Vec<u8>, Option<SkipReason>) {
    let mut rng = Rng::new(SEED ^ ((index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)));
    let mode = index % 10;

    // Raw odd-encoding bytes.
    if mode == 9 && rng.chance(40) {
        let mut bytes = Vec::new();
        if rng.chance(50) {
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        let len = rng.below(160);
        for _ in 0..len {
            let b = match rng.below(6) {
                0 => *rng.pick(&[
                    b'<', b'>', b'/', b'=', b'"', b'\'', b' ', b'\t', b'\x0b', b'\x0c', b'\r',
                    b'\n', 0,
                ]),
                1 => (0x80 + rng.below(0x80)) as u8,
                _ => {
                    let c = rng.below(128) as u8;
                    if c.is_ascii_alphabetic() {
                        b'a' + (c % 6)
                    } else {
                        c
                    }
                }
            };
            bytes.push(b);
        }
        return (bytes, Some(SkipReason::RawOddEncoding));
    }

    // Extreme sizes / deep nesting / many attributes.
    if mode == 8 {
        return match rng.below(4) {
            0 => {
                // Zero-size document & zero-size shapes.
                let doc = b"<svg width=\"0\" height=\"0\" viewBox=\"0 0 0 0\"><rect x=\"0\" y=\"0\" width=\"0\" height=\"0\" fill=\"red\"/><circle cx=\"0\" cy=\"0\" r=\"0\" stroke=\"blue\"/></svg>";
                (doc.to_vec(), None)
            }
            1 => {
                // Huge dimensions & coordinates.
                let big = *rng.pick(&["1e20", "1e38", "-1e38", "1e15"]);
                let doc = format!(
                    "<svg width=\"{big}\" height=\"{big}\"><path d=\"M0 0L{big} {big}\" fill=\"red\" stroke=\"blue\" stroke-width=\"2\"/></svg>"
                );
                (doc.into_bytes(), Some(SkipReason::HugeDimensions))
            }
            2 => {
                // Deep nesting beyond fixed attribute stack cap (128).
                let depth = 130 + rng.below(90);
                let mut s = String::from("<svg width=\"20\" height=\"20\">");
                for _ in 0..depth {
                    s.push_str("<g fill=\"red\">");
                }
                s.push_str("<rect x=\"1\" y=\"1\" width=\"8\" height=\"8\"/>");
                for _ in 0..depth {
                    s.push_str("</g>");
                }
                s.push_str("</svg>");
                (s.into_bytes(), None)
            }
            _ => {
                // Many attributes approaching/exceeding NSVG_XML_MAX_ATTRIBS (256).
                let nattrs = 130 + rng.below(60);
                let mut s = String::from("<svg width=\"20\" height=\"20\"><rect x=\"1\" y=\"1\" width=\"8\" height=\"8\"");
                for k in 0..nattrs {
                    s.push_str(&format!(" data-a{k}=\"v{k}\""));
                }
                s.push_str(" fill=\"green\"/></svg>");
                (s.into_bytes(), None)
            }
        };
    }

    let mutate = mode == 6 || mode == 7;
    let allow_transforms = !mutate;

    let mut s = String::new();
    if rng.chance(15) {
        s.push('\u{feff}');
    }
    if rng.chance(10) {
        s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    }
    if rng.chance(10) {
        s.push_str("<!-- audit comment <tag> & stuff -->\n");
    }
    s.push_str("<svg");
    s.push_str(&root_attrs(&mut rng));
    s.push('>');

    if mode == 5 {
        match rng.below(7) {
            0 => s.push_str("<![CDATA[ <rect x=\"0\" y=\"0\" width=\"5\" height=\"5\"/> ]]><path d=\"M1 1L9 9\" stroke=\"red\"/>"),
            1 => s.push_str("<!-- unterminated comment <path d=\"M0 0L10 10\"/>"),
            2 => s.push_str("<notatag attr=\"unterminated"),
            3 => s.push_str("<path d=\"M0 0 L 10 10\" fill=\"red\" / ><rect x=\"1\" y=\"2\" width=\"4\" height=\"4\"/>"),
            4 => s.push_str("<?pi <path d=\"M1 1L5 5\"/> ?><path d=\"M2 2L10 4\" fill=\"green\"/>"),
            5 => s.push_str("<g><path d=\"M1 1L9 9\" fill=\"blue\"></g>"),
            _ => s.push_str("<![CDATA[unterminated"),
        }
    } else {
        if rng.chance(40) {
            s.push_str("<defs>");
            s.push_str(&gradients(&mut rng, allow_transforms));
            s.push_str("</defs>");
        }
        if rng.chance(30) {
            s.push_str(&css_block(&mut rng, allow_transforms));
        }
        if rng.chance(45) {
            s.push_str(&group(&mut rng, 0, allow_transforms));
        }
        let n_el = 1 + rng.below(3);
        for _ in 0..n_el {
            s.push_str(&element(&mut rng, allow_transforms));
        }
    }

    if rng.chance(85) {
        s.push_str("</svg>");
    }

    let mut bytes = s.into_bytes();
    if mutate && !bytes.is_empty() {
        match rng.below(6) {
            0 => {
                let cut = rng.below(bytes.len());
                bytes.truncate(cut);
            }
            1 => {
                let flips = 1 + rng.below(3);
                for _ in 0..flips {
                    let pos = rng.below(bytes.len());
                    bytes[pos] ^= 1u8 << rng.below(8);
                }
            }
            2 => {
                let pos = rng.below(bytes.len());
                bytes.insert(pos, 0);
            }
            3 => {
                let pos = rng.below(bytes.len());
                bytes.insert(
                    pos,
                    *rng.pick(&[0x0b, 0x0c, b'\r', b'\n', 0xc3, 0xa9, 0xff]),
                );
            }
            4 => {
                let target = if rng.chance(50) { b'"' } else { b'<' };
                if let Some(pos) = bytes.iter().position(|&b| b == target) {
                    bytes[pos] = b' ';
                }
            }
            _ => {
                let pos = rng.below(bytes.len());
                bytes.remove(pos);
            }
        }
        if has_transform_keyword(&bytes) {
            return (bytes, Some(SkipReason::MutatedTransformKeyword));
        }
    }
    (bytes, None)
}

#[test]
fn audit_differential_50k() {
    println!("audit_differential seed=0x{SEED:016x} cases={CASES}");
    let tmp_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&tmp_dir).expect("create target tmpdir");
    let sample_path = tmp_dir.join("audit_diff_sample.svg");
    let missing_path = tmp_dir.join("audit_diff_missing_q63.svg");
    assert!(parse_file(&missing_path, "px", 96.0).is_err());
    assert!(oracle::OracleImage::parse_file(&missing_path, "px", 96.0).is_none());

    let units_table = [
        "px", "pt", "pc", "mm", "cm", "in", "%", "em", "ex", "", "bad",
    ];
    let dpi_table = [96.0f32, 72.0, 300.0, 25.4];
    let scales = [0.5f32, 1.0, 2.0, 0.25, 0.0, -0.5, -1.0];
    let pads = [0usize, 3, 4, 7, 13, 16];

    let mut r_rast = Rasterizer::new();
    let mut c_rast = oracle::OracleRasterizer::new();
    let mut dup_checks = 0usize;
    let mut file_checks = 0usize;
    let mut rast_checks = 0usize;
    let mut skips = SkipCounts::default();
    let mut scale_swaps = 0usize;

    let suite_start = Instant::now();
    for case in 0..CASES {
        let (bytes, gen_skip) = generate_case(case);
        let units = units_table[case % units_table.len()];
        let dpi = dpi_table[case % dpi_table.len()];
        let w = 8 + (case % 17);
        let h = 8 + (case % 13);
        let pad = pads[case % pads.len()];
        let stride = w * 4 + pad;
        let tx = -2.5 + (case % 7) as f32 * 0.75;
        let ty = -1.75 + (case % 5) as f32 * 0.5;
        let scale = scales[case % scales.len()];

        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let t0 = Instant::now();
            let rust = parse(&bytes, units, dpi);
            let rust_parse_elapsed = t0.elapsed();
            if rust_parse_elapsed > MAX_RUST_TIME {
                return Err(format!(
                    "Rust parse exceeded 1s ({:.3}s)",
                    rust_parse_elapsed.as_secs_f64()
                ));
            }
            let cimg = oracle::OracleImage::parse(&bytes, units, dpi);
            let rdump = oracle::encode_image(&rust);
            let cdump = cimg.dump();
            if rdump != cdump {
                return Err(format!(
                    "parse dump mismatch (rust {} bytes, C {} bytes)\n{}",
                    rdump.len(),
                    cdump.len(),
                    oracle::diff_dumps(&rdump, &cdump)
                ));
            }

            if case % 250 == 0 {
                std::fs::write(&sample_path, &bytes).expect("write sample svg");
                let rf = parse_file(&sample_path, units, dpi).expect("Rust parse_file failed");
                let cf = oracle::OracleImage::parse_file(&sample_path, units, dpi)
                    .expect("C parse_file returned NULL");
                let rfd = oracle::encode_image(&rf);
                let cfd = cf.dump();
                if rfd != cfd {
                    return Err(format!(
                        "parse_file dump mismatch\n{}",
                        oracle::diff_dumps(&rfd, &cfd)
                    ));
                }
                file_checks += 1;
            }

            for (si, shape) in rust.shapes.iter().enumerate() {
                if !shape.paths.is_empty() && (si == 0 || case % 7 == 0) {
                    let dup = duplicate_path(&shape.paths[0]);
                    let rpd = oracle::encode_path(&dup);
                    let cpd = cimg.duplicate_path_dump(si, 0);
                    if rpd != cpd {
                        return Err(format!("duplicate_path mismatch at shape {si} path 0"));
                    }
                    dup_checks += 1;
                }
            }

            // Inputs outside the domain the C oracle handles deterministically are
            // parsed by both sides but not rasterized; they are counted and bounded below.
            let skip_reason = gen_skip.or_else(|| {
                let mut has_non_finite = false;
                let mut has_large = false;
                for s in &rust.shapes {
                    for &v in s
                        .bounds
                        .iter()
                        .chain(s.paths.iter().flat_map(|p| p.pts.iter()))
                    {
                        if !v.is_finite() {
                            has_non_finite = true;
                        } else if v.abs() >= 1e4 {
                            has_large = true;
                        }
                    }
                }
                if has_non_finite {
                    Some(SkipReason::NonFiniteGeometry)
                } else if has_large {
                    Some(SkipReason::LargeGeometry)
                } else {
                    None
                }
            });

            if let Some(reason) = skip_reason {
                skips.record(reason);
            } else {
                let eff_scale = if scale < 0.0
                    && rust
                        .shapes
                        .iter()
                        .any(|s| s.stroke_width < 0.0 && s.stroke_dash_count > 0)
                {
                    scale_swaps += 1;
                    scale.abs()
                } else {
                    scale
                };
                let mut rdst = vec![0xA5u8; h * stride];
                let mut cdst = vec![0xA5u8; h * stride];
                let rt0 = Instant::now();
                let res = r_rast.rasterize(&rust, tx, ty, eff_scale, &mut rdst, w, h, stride);
                let rust_rast_elapsed = rt0.elapsed();
                if rust_rast_elapsed > MAX_RUST_TIME {
                    return Err(format!(
                        "Rust rasterize exceeded 1s ({:.3}s)",
                        rust_rast_elapsed.as_secs_f64()
                    ));
                }
                res.map_err(|e| {
                    format!(
                        "Rust rasterize returned {e:?} at w={w} h={h} pad={pad} tx={tx} ty={ty} scale={eff_scale}"
                    )
                })?;
                c_rast.rasterize_into(&cimg, tx, ty, eff_scale, &mut cdst, w, h, stride);
                if rdst != cdst {
                    let at = rdst
                        .iter()
                        .zip(&cdst)
                        .position(|(a, b)| a != b)
                        .unwrap_or(0);
                    return Err(format!(
                        "raster mismatch at w={w} h={h} pad={pad} tx={tx} ty={ty} scale={eff_scale} byte {at} (rust=0x{:02x}, C=0x{:02x})",
                        rdst[at], cdst[at]
                    ));
                }
                for row in 0..h {
                    let pstart = row * stride + w * 4;
                    if rdst[pstart..pstart + pad].iter().any(|&b| b != 0xA5) {
                        return Err(format!(
                            "padding modified in row {row} (w={w} h={h} pad={pad})"
                        ));
                    }
                }
                rast_checks += 1;
            }
            if case > 0 && case % 10_000 == 0 {
                println!(
                    "  progress: {case}/{CASES} elapsed={:.2}s",
                    suite_start.elapsed().as_secs_f64()
                );
            }
            Ok(())
        }));

        match outcome {
            Ok(Ok(())) => {}
            Ok(Err(detail)) => panic!("{}", fail_context(case, &bytes, units, dpi, &detail)),
            Err(_) => panic!(
                "{}",
                fail_context(case, &bytes, units, dpi, "Rust panicked")
            ),
        }
    }
    let _ = std::fs::remove_file(&sample_path);
    let total_skipped = skips.total();
    println!(
        "audit_differential: cases={CASES} raster={rast_checks} skipped={total_skipped} \
         (raw_odd_encoding={} huge_dimensions={} mutated_transform_keyword={} \
         non_finite_geometry={} large_geometry={}) scale_swaps={scale_swaps} \
         duplicate_path={dup_checks} parse_file={file_checks} elapsed={:.2}s",
        skips.raw_odd_encoding,
        skips.huge_dimensions,
        skips.mutated_transform_keyword,
        skips.non_finite_geometry,
        skips.large_geometry,
        suite_start.elapsed().as_secs_f64()
    );
    assert_eq!(
        rast_checks + total_skipped,
        CASES,
        "rasterized + skipped must equal total cases"
    );
    assert!(
        rast_checks >= MIN_RASTER_COMPARED,
        "rasterize compared on {rast_checks} cases, below required floor of {MIN_RASTER_COMPARED}"
    );
    assert!(
        scale_swaps * 100 < CASES,
        "negative-scale adjustment occurred on {scale_swaps}/{CASES} cases (>= 1%)"
    );
}
