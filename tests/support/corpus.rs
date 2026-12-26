//! Fixed-seed deterministic SVG corpus generator for differential testing.
//! No network or external files are used.

pub const SEED: u64 = 0x6e61_6e6f_7376_6731;
pub const GENERATED_DOCS: usize = 20_000;

#[derive(Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng {
            state: seed.wrapping_add(0x9e37_79b9_7f4a_7c15),
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut z = self.state;
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }

    pub fn chance(&mut self, percent: u64) -> bool {
        self.next_u64() % 100 < percent
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn num(rng: &mut Rng, lo: f32, hi: f32) -> String {
    let v = lo + (rng.below(10_000) as f32 / 10_000.0) * (hi - lo);
    match rng.below(12) {
        0 => format!("{}", v as i32),
        1 => format!("{:.2}", v),
        2 => {
            let s = format!("{:.2}", v.abs());
            if let Some(rest) = s.strip_prefix("0.") {
                format!("{}{}", if v < 0.0 { "-" } else { "" }, rest)
            } else {
                s
            }
        }
        3 => format!("{:.2}", v),
        4 => format!("{:+.2}", v),
        5 => format!("{:.2e}", v),
        6 => format!("{:e}", v),
        7 => format!("{:.1}E+1", v / 10.0),
        8 => format!("000{:.2}", v),
        9 => format!("{:.0}.", v),
        10 => format!("{:.3}", v),
        _ => format!("{:.4}", v),
    }
}

fn weird_number(rng: &mut Rng) -> String {
    const WEIRD: [&str; 24] = [
        "0", "-0", "+0", ".5", "-.5", "+.5", "5.", "-5.", "1e2", "1E+2", "2.5e-1", "-1.5E-2",
        "007.25", "+0003.5", "1e0", "-0.0", "1.0000", "9e-1", "100e-1", "0.0001", "-.0e1",
        "12.34e+1", "3.0E0", "2",
    ];
    rng.pick(&WEIRD).to_string()
}

fn color(rng: &mut Rng) -> String {
    const COLORS: [&str; 30] = [
        "#f00",
        "#0f0",
        "#00ff00",
        "#abc",
        "#A1b2C3",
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
        "hsl(0,0%,0%)",
        "#12",
    ];
    rng.pick(&COLORS).to_string()
}

fn dash_array(rng: &mut Rng) -> String {
    const DASHES: [&str; 20] = [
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
        "10 3 2",
        "none ",
        "8 2 2 2",
        "1 1 1 1 1 1 1 1 1",
        "-1 -2",
        "3.5,2.5,1.5,0.5",
        "20",
    ];
    rng.pick(&DASHES).to_string()
}

fn transform(rng: &mut Rng) -> String {
    // Non-zero, well-conditioned linear parts keep every generated transform
    // invertible.
    let a = format!("{:.2}", 0.5 + (rng.below(1500) as f32 / 1000.0));
    let b = format!("{:.2}", -0.25 + (rng.below(500) as f32 / 1000.0));
    let c = format!("{:.2}", -0.25 + (rng.below(500) as f32 / 1000.0));
    let d = format!("{:.2}", 0.5 + (rng.below(1500) as f32 / 1000.0));
    let e = num(rng, -20.0, 20.0);
    let f = num(rng, -20.0, 20.0);
    let ang = num(rng, -180.0, 180.0);
    let mut out = match rng.below(14) {
        0 => format!("matrix({a} {b} {c} {d} {e} {f})"),
        1 => format!("translate({e})"),
        2 => format!("translate({e},{f})"),
        3 => format!("scale({a})"),
        4 => format!("scale({a} {d})"),
        5 => format!("rotate({ang})"),
        6 => format!("rotate({ang} {e} {f})"),
        7 => format!("skewX({ang})"),
        8 => format!("skewY({ang})"),
        9 => format!(" translate({e} {f}) scale({a}) "),
        10 => format!("rotate({ang}) translate({e} {f}) scale({a} {d})"),
        11 => format!("matrix({a},{b},{c},{d},{e},{f}) scale({a})"),
        12 => format!("skewX({ang}) rotate({ang})"),
        _ => format!("translate({} {})", n(rng, -10.0, 10.0), n(rng, -10.0, 10.0)),
    };
    if rng.chance(10) {
        out.push_str(" translate(1 2)");
    }
    out
}

fn n(rng: &mut Rng, lo: f32, hi: f32) -> String {
    format!("{:.1}", lo + (rng.below(1000) as f32 / 1000.0) * (hi - lo))
}

fn coord_num(rng: &mut Rng, lo: f32, hi: f32) -> String {
    if rng.chance(15) {
        weird_number(rng)
    } else {
        num(rng, lo, hi)
    }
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
            num(rng, 0.0, 30.0),
            num(rng, 0.0, 30.0)
        ));
    } else {
        s.push_str(&format!("M{}-{}", n(rng, 0.0, 20.0), n(rng, 0.0, 20.0)));
    }
    let cmds = 1 + rng.below(8);
    for _ in 0..cmds {
        let cmd = *rng.pick(&CMDS);
        s.push(' ');
        match cmd {
            'M' | 'm' | 'L' | 'l' | 'T' | 't' => {
                s.push(cmd);
                s.push(' ');
                s.push_str(&coord_num(rng, -5.0, 35.0));
                if rng.chance(20) {
                    s.push(',');
                } else {
                    s.push(' ');
                }
                s.push_str(&coord_num(rng, -5.0, 35.0));
                if rng.chance(15) {
                    s.push(' ');
                    s.push_str(&coord_num(rng, -5.0, 35.0));
                    s.push(' ');
                    s.push_str(&coord_num(rng, -5.0, 35.0));
                }
            }
            'H' | 'h' | 'V' | 'v' => {
                s.push(cmd);
                s.push(' ');
                s.push_str(&coord_num(rng, -5.0, 35.0));
                if rng.chance(20) {
                    s.push(' ');
                    s.push_str(&coord_num(rng, -5.0, 35.0));
                }
            }
            'C' | 'c' => {
                s.push(cmd);
                for k in 0..6 {
                    if k > 0 && rng.chance(30) {
                        s.push(',');
                    } else {
                        s.push(' ');
                    }
                    s.push_str(&coord_num(rng, -5.0, 35.0));
                }
            }
            'S' | 's' | 'Q' | 'q' => {
                s.push(cmd);
                for k in 0..4 {
                    if k > 0 && rng.chance(30) {
                        s.push(',');
                    } else {
                        s.push(' ');
                    }
                    s.push_str(&coord_num(rng, -5.0, 35.0));
                }
            }
            'A' | 'a' => {
                s.push(cmd);
                s.push(' ');
                let rx = 0.5 + (rng.below(1950) as f32 / 100.0);
                let ry = 0.5 + (rng.below(1950) as f32 / 100.0);
                s.push_str(&format!("{rx:.2}"));
                s.push(' ');
                s.push_str(&format!("{ry:.2}"));
                s.push(' ');
                s.push_str(&num(rng, -90.0, 90.0));
                if rng.chance(10) {
                    s.push_str(" 01 ");
                } else {
                    s.push(' ');
                    s.push(if rng.chance(50) { '0' } else { '1' });
                    s.push(' ');
                    s.push(if rng.chance(50) { '0' } else { '1' });
                    s.push(' ');
                }
                s.push_str(&coord_num(rng, -5.0, 35.0));
                s.push(' ');
                s.push_str(&coord_num(rng, -5.0, 35.0));
            }
            'Z' | 'z' => s.push(cmd),
            _ => {}
        }
    }
    if rng.chance(8) {
        s.push_str(" M 2 2 Z M 8 8 L 10 20");
    }
    if rng.chance(5) {
        s.push_str(" garbage 1 2");
    }
    s
}

fn points_data(rng: &mut Rng) -> String {
    let count = 1 + rng.below(6);
    let mut s = String::new();
    for i in 0..count {
        if i > 0 {
            s.push_str(if rng.chance(40) { "," } else { " " });
        }
        s.push_str(&coord_num(rng, -5.0, 35.0));
        s.push(' ');
        s.push_str(&coord_num(rng, -5.0, 35.0));
    }
    s
}

fn style_attr(rng: &mut Rng) -> String {
    let mut parts: Vec<String> = Vec::new();
    let count = 1 + rng.below(6);
    for _ in 0..count {
        let p = match rng.below(25) {
            0 => format!("fill:{}", color(rng)),
            1 => format!("fill:url(#g{})", rng.below(4)),
            2 => "fill:none".to_string(),
            3 => format!("stroke:{}", color(rng)),
            4 => format!("stroke:url(#g{})", rng.below(4)),
            5 => "stroke:none".to_string(),
            6 => format!("stroke-width:{}", coord_num(rng, 0.0, 6.0)),
            7 => format!("stroke-dasharray:{}", dash_array(rng)),
            8 => format!("stroke-dashoffset:{}", coord_num(rng, -5.0, 10.0)),
            9 => format!(
                "stroke-linecap:{}",
                rng.pick(&["butt", "round", "square", "weird"])
            ),
            10 => format!(
                "stroke-linejoin:{}",
                rng.pick(&["miter", "round", "bevel", "weird"])
            ),
            11 => format!("stroke-miterlimit:{}", coord_num(rng, 0.0, 10.0)),
            12 => format!("opacity:{}", coord_num(rng, -0.5, 1.5)),
            13 => format!("fill-opacity:{}", coord_num(rng, 0.0, 1.0)),
            14 => format!("stroke-opacity:{}", coord_num(rng, 0.0, 1.0)),
            15 => format!("fill-rule:{}", rng.pick(&["nonzero", "evenodd", "invalid"])),
            16 => format!("display:{}", rng.pick(&["inline", "none", "block"])),
            17 => format!("transform:{}", transform(rng)),
            18 => format!("font-size:{}", coord_num(rng, 4.0, 30.0)),
            19 => format!(
                "paint-order:{}",
                rng.pick(&[
                    "normal",
                    "fill stroke markers",
                    "stroke fill markers",
                    "markers stroke fill",
                    "stroke markers fill",
                    "weird",
                ])
            ),
            20 => format!("stop-color:{}", color(rng)),
            21 => format!("stop-opacity:{}", coord_num(rng, 0.0, 1.0)),
            22 => format!("offset:{}", coord_num(rng, -0.2, 1.2)),
            23 => format!("class:{}", rng.pick(&["c0", "c0 c1", "c1 c2", "c3"])),
            _ => format!("unknown-prop:{}", num(rng, -5.0, 5.0)),
        };
        parts.push(p);
    }
    parts.join(if rng.chance(30) { "; " } else { ";" })
}

fn shape_attrs(rng: &mut Rng, tag: &str) -> String {
    let mut s = String::new();
    if rng.chance(15) {
        s.push_str(&format!(" id=\"s{}\"", rng.below(1000)));
    }
    if rng.chance(15) {
        s.push_str(&format!(
            " class=\"{}\"",
            rng.pick(&["c0", "c1", "c0 c1", "c2 c3"])
        ));
    }
    if rng.chance(55) {
        s.push_str(&format!(
            " fill=\"{}\"",
            if rng.chance(30) {
                format!("url(#g{})", rng.below(4))
            } else if rng.chance(10) {
                "none".to_string()
            } else {
                color(rng)
            }
        ));
    }
    if rng.chance(45) {
        s.push_str(&format!(
            " stroke=\"{}\"",
            if rng.chance(25) {
                format!("url(#g{})", rng.below(4))
            } else if rng.chance(10) {
                "none".to_string()
            } else {
                color(rng)
            }
        ));
    }
    if rng.chance(25) {
        s.push_str(&format!(" stroke-width=\"{}\"", coord_num(rng, 0.1, 5.0)));
    }
    if rng.chance(15) {
        s.push_str(&format!(" stroke-dasharray=\"{}\"", dash_array(rng)));
    }
    if rng.chance(8) {
        s.push_str(&format!(
            " stroke-dashoffset=\"{}\"",
            coord_num(rng, -3.0, 5.0)
        ));
    }
    if rng.chance(10) {
        s.push_str(&format!(
            " stroke-linecap=\"{}\"",
            rng.pick(&["butt", "round", "square", "bad"])
        ));
    }
    if rng.chance(10) {
        s.push_str(&format!(
            " stroke-linejoin=\"{}\"",
            rng.pick(&["miter", "round", "bevel", "bad"])
        ));
    }
    if rng.chance(8) {
        s.push_str(&format!(
            " stroke-miterlimit=\"{}\"",
            coord_num(rng, 0.0, 10.0)
        ));
    }
    if rng.chance(10) {
        s.push_str(&format!(" opacity=\"{}\"", coord_num(rng, 0.0, 1.0)));
    }
    if rng.chance(8) {
        s.push_str(&format!(
            " fill-rule=\"{}\"",
            rng.pick(&["nonzero", "evenodd", "bad"])
        ));
    }
    if rng.chance(12) {
        s.push_str(&format!(" transform=\"{}\"", transform(rng)));
    }
    if rng.chance(15) {
        s.push_str(&format!(" style=\"{}\"", style_attr(rng)));
    }
    match tag {
        "rect" => {
            s.push_str(&format!(
                " x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
                coord_num(rng, -3.0, 20.0),
                coord_num(rng, -3.0, 20.0),
                coord_num(rng, 0.0, 20.0),
                coord_num(rng, 0.0, 20.0)
            ));
            if rng.chance(35) {
                s.push_str(&format!(" rx=\"{}\"", coord_num(rng, 0.0, 8.0)));
            }
            if rng.chance(35) {
                s.push_str(&format!(" ry=\"{}\"", coord_num(rng, 0.0, 8.0)));
            }
        }
        "circle" => {
            s.push_str(&format!(
                " cx=\"{}\" cy=\"{}\" r=\"{}\"",
                coord_num(rng, 0.0, 30.0),
                coord_num(rng, 0.0, 30.0),
                coord_num(rng, 0.0, 15.0)
            ));
        }
        "ellipse" => {
            s.push_str(&format!(
                " cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"",
                coord_num(rng, 0.0, 30.0),
                coord_num(rng, 0.0, 30.0),
                coord_num(rng, 0.0, 15.0),
                coord_num(rng, 0.0, 15.0)
            ));
        }
        "line" => {
            s.push_str(&format!(
                " x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"",
                coord_num(rng, 0.0, 30.0),
                coord_num(rng, 0.0, 30.0),
                coord_num(rng, 0.0, 30.0),
                coord_num(rng, 0.0, 30.0)
            ));
        }
        "polyline" | "polygon" => {
            s.push_str(&format!(" points=\"{}\"", points_data(rng)));
        }
        "path" => {
            s.push_str(&format!(" d=\"{}\"", path_data(rng)));
        }
        _ => {}
    }
    s
}

fn stops(rng: &mut Rng, count: usize, raw_offset: bool) -> String {
    let mut s = String::new();
    for i in 0..count {
        let off = if raw_offset && i == 0 {
            weird_number(rng)
        } else if rng.chance(20) {
            format!("{:.3}", -0.3 + (rng.below(1700) as f32 / 1000.0))
        } else {
            format!("{:.3}", rng.below(1000) as f32 / 1000.0)
        };
        // Deliberately sometimes unsorted.
        let off = if rng.chance(20) {
            format!("{:.3}", rng.below(1000) as f32 / 1000.0)
        } else {
            off
        };
        let col = color(rng);
        let op = if rng.chance(40) {
            format!(" stop-opacity=\"{}\"", num(rng, 0.0, 1.0))
        } else {
            String::new()
        };
        if rng.chance(30) {
            s.push_str(&format!(
                "<stop offset=\"{}\" style=\"stop-color:{};stop-opacity:{};\"{}/>",
                off,
                col,
                num(rng, 0.0, 1.0),
                if rng.chance(5) {
                    " stop-color=\"#123\""
                } else {
                    ""
                }
            ));
        } else {
            s.push_str(&format!(
                "<stop offset=\"{}\" stop-color=\"{}\"{}/>",
                off, col, op
            ));
        }
    }
    s
}

fn gradients(rng: &mut Rng) -> String {
    let mut s = String::new();
    let ngrad = 1 + rng.below(4);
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
                    coord_num(rng, -1.0, 25.0),
                    coord_num(rng, -1.0, 25.0),
                    coord_num(rng, -1.0, 25.0),
                    coord_num(rng, -1.0, 25.0)
                ));
            } else {
                s.push_str(&format!(
                    " cx=\"{}\" cy=\"{}\" r=\"{}\"",
                    coord_num(rng, 0.0, 30.0),
                    coord_num(rng, 0.0, 30.0),
                    coord_num(rng, 1.0, 20.0)
                ));
                if rng.chance(50) {
                    s.push_str(&format!(
                        " fx=\"{}\" fy=\"{}\"",
                        coord_num(rng, 0.0, 30.0),
                        coord_num(rng, 0.0, 30.0)
                    ));
                }
            }
        }
        if rng.chance(50) {
            s.push_str(&format!(
                " gradientUnits=\"{}\"",
                rng.pick(&["objectBoundingBox", "userSpaceOnUse", "bogus"])
            ));
        }
        if rng.chance(30) {
            s.push_str(&format!(
                " spreadMethod=\"{}\"",
                rng.pick(&["pad", "reflect", "repeat", "bad"])
            ));
        }
        if rng.chance(40) {
            s.push_str(&format!(" gradientTransform=\"{}\"", transform(rng)));
        }
        if rng.chance(45) {
            match rng.below(6) {
                0 => s.push_str(&format!(" xlink:href=\"#g{}\"", rng.below(ngrad))),
                1 => s.push_str(&format!(" href=\"#g{}\"", rng.below(ngrad))),
                2 => s.push_str(" xlink:href=\"#missing\""),
                3 => s.push_str(
                    &format!(" xlink:href=\"#{}\"", rng.pick(&["", "g0", "x"])).replace("##", "#"),
                ),
                4 => s.push_str(&format!(" xlink:href=\"#g{}\"", g)),
                _ => s.push_str(" xlink:href=\"#\""),
            }
        }
        if rng.chance(10) {
            s.push_str(&format!(" style=\"{}\"", style_attr(rng)));
        }
        s.push('>');
        let has_stops = rng.chance(80);
        if has_stops {
            let count = if rng.chance(8) {
                20 + rng.below(25)
            } else {
                1 + rng.below(5)
            };
            let raw_offset = rng.chance(10);
            s.push_str(&stops(rng, count, raw_offset));
        }
        s.push_str(&format!("</{tag}>"));
    }
    // Add a duplicate id and a stop outside a gradient to exercise parser paths.
    if rng.chance(25) {
        s.push_str(&format!(
            "<linearGradient id=\"g{}\"><stop offset=\".2\" stop-color=\"red\"/></linearGradient>",
            rng.below(ngrad)
        ));
    }
    if rng.chance(10) {
        s.push_str("<stop offset=\"0.5\" stop-color=\"blue\"/>");
    }
    s
}

fn strip_class_properties(style: &str) -> String {
    let parts: Vec<&str> = style
        .split(';')
        .filter(|part| {
            let t = part.trim_start();
            !t.is_empty() && !t.starts_with("class:")
        })
        .collect();
    parts.join(";")
}

fn css_block(rng: &mut Rng, classes: usize) -> String {
    let mut s = String::from("<style type=\"text/css\"><![CDATA[");
    for c in 0..classes {
        let props = style_attr(rng);
        s.push_str(&format!(".c{c} {{ {} }} ", strip_class_properties(&props)));
    }
    s.push_str("svg { fill: red; } .unused { stroke: blue; }");
    s.push_str("]]></style>");
    s
}

fn element(rng: &mut Rng, depth: usize) -> String {
    let tag = *rng.pick(&[
        "path", "rect", "circle", "ellipse", "line", "polyline", "polygon", "path",
    ]);
    let slash = if rng.chance(60) { "/" } else { "" };
    let mut s = format!("<{tag}{}{}", shape_attrs(rng, tag), slash);
    if !slash.is_empty() {
        s.push('>');
        if rng.chance(50) {
            s.push_str(&format!("</{tag}>"));
        }
        s
    } else {
        s.push('>');
        if depth < 2 && rng.chance(25) {
            for _ in 0..1 + rng.below(2) {
                s.push_str(&element(rng, depth + 1));
            }
        }
        if rng.chance(70) {
            s.push_str(&format!("</{tag}>"));
        }
        s
    }
}

fn group(rng: &mut Rng, depth: usize) -> String {
    let mut s = String::from("<g");
    if rng.chance(50) {
        s.push_str(&format!(" transform=\"{}\"", transform(rng)));
    }
    if rng.chance(60) {
        s.push_str(&format!(" style=\"{}\"", style_attr(rng)));
    }
    if rng.chance(20) {
        s.push_str(&format!(" fill=\"{}\"", color(rng)));
    }
    if rng.chance(10) {
        s.push_str(" display=\"none\"");
    }
    s.push('>');
    for _ in 0..1 + rng.below(3) {
        if depth < 3 && rng.chance(25) {
            s.push_str(&group(rng, depth + 1));
        } else {
            s.push_str(&element(rng, depth));
        }
    }
    if rng.chance(85) {
        s.push_str("</g>");
    }
    s
}

fn root_attrs(rng: &mut Rng, index: usize) -> String {
    let w = match rng.below(8) {
        0 => format!("{}.0", 20 + rng.below(20)),
        1 => format!("{}px", 20 + rng.below(20)),
        2 => format!("{}pt", 15 + rng.below(15)),
        3 => format!("{}mm", 5 + rng.below(10)),
        4 => format!("{}", 50 + rng.below(100)),
        5 => format!("{}%", 50 + rng.below(50)),
        6 => num(rng, 10.0, 40.0),
        _ => format!("{}", 24 + (index % 9)),
    };
    let h = match rng.below(8) {
        0 => format!("{}.0", 20 + rng.below(20)),
        1 => format!("{}px", 20 + rng.below(20)),
        2 => format!("{}pt", 15 + rng.below(15)),
        3 => format!("{}cm", 1 + rng.below(4)),
        4 => format!("{}", 50 + rng.below(100)),
        5 => format!("{}%", 50 + rng.below(50)),
        6 => num(rng, 10.0, 40.0),
        _ => format!("{}", 24 + (index % 7)),
    };
    let mut s = String::new();
    if rng.chance(85) {
        s.push_str(&format!(" width=\"{w}\""));
    }
    if rng.chance(85) {
        s.push_str(&format!(" height=\"{h}\""));
    }
    if rng.chance(70) {
        s.push_str(&format!(
            " viewBox=\"{}\"",
            rng.pick(&[
                "0 0 24 24",
                "0 0 32 32",
                "-2 -3 36 30",
                "2,2,20,20",
                " 0 0 16 12 ",
                "0 0 24 24 extra",
                "0 0 0 0",
                "",
                "0,0,40,40",
                "-1.5 -.5 25 25",
            ])
        ));
    }
    if rng.chance(35) {
        s.push_str(&format!(
            " preserveAspectRatio=\"{}\"",
            rng.pick(&[
                "xMidYMid meet",
                "none",
                "xMinYMin slice",
                "xMaxYMax meet",
                "xMidYMax slice",
                "bad"
            ])
        ));
    }
    if rng.chance(5) {
        s.push_str(" xml:space=\"preserve\"");
    }
    s
}

/// Remove transform attributes and `transform:` style declarations from a
/// generated document before malformed structural mutations are applied, so
/// truncated and bit-flipped variants exercise the XML, style and path
/// grammar deterministically. Well-formed transform coverage remains in the
/// unmutated generated documents.
fn strip_transforms(s: &mut String) {
    for attr in [" transform=\"", " gradientTransform=\""] {
        while let Some(start) = s.find(attr) {
            let value_start = start + attr.len();
            if let Some(rel_end) = s[value_start..].find('"') {
                let end = value_start + rel_end + 1;
                s.replace_range(start..end, "");
            } else {
                break;
            }
        }
    }
    while let Some(start) = s.find("transform:") {
        let rest = &s[start..];
        let end_rel = rest.find([';', '"', '}']).unwrap_or(rest.len());
        let mut end = start + end_rel;
        if s[end..].starts_with(';') {
            end += 1;
        }
        s.replace_range(start..end, "");
    }
}

pub fn generate_doc(index: usize) -> Vec<u8> {
    let mut rng = Rng::new(SEED ^ ((index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)));
    let mut s = String::new();
    let category = index % 12;
    if index % 23 == 0 {
        s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    }
    if index % 31 == 0 {
        s.push_str("<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n");
    }
    if index % 17 == 0 {
        s.push_str("<!-- generator: corpus; <tag> & stuff -->\n");
    }
    s.push_str(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"",
    );
    s.push_str(&root_attrs(&mut rng, index));
    s.push('>');

    if category == 7 {
        // Malformed XML/constructs, still targeting parser edge cases.
        match rng.below(8) {
            0 => s.push_str("<![CDATA[ <path d=\"M0 0L20 20\"/> not a tag? ]]><path d=\"M2 2L18 18\" stroke=\"red\"/>"),
            1 => s.push_str("<!-- unterminated comment <path d=\"M0 0L10 10\"/>"),
            2 => s.push_str("<notatag attr=\"unterminated"),
            3 => s.push_str("<path d=\"M0 0 L 10 10\" fill=\"red\" / ><rect x=\"1\" y=\"2\" width=\"4\" height=\"4\"/>"),
            4 => s.push_str("<?processing <path d=\"M1 1L5 5\"/> ?><path d=\"M2 2L10 4\" fill=\"green\"/>"),
            5 => s.push_str("<g transform=\"translate(1,2)\"><path d=\"M1 1L9 9\" fill=\"blue\"></g></svg>"),
            6 => s.push_str("<defs><linearGradient id=\"g0\"><stop offset=\"0\" stop-color=\"red\"></linearGradient><path d=\"M0 0L12 12\" fill=\"url(#g0)\"/></defs>"),
            _ => s.push_str("<![CDATA[unterminated"), 
        }
    } else if category == 6 {
        s.push_str(&group(&mut rng, 0));
        if rng.chance(50) {
            s.push_str(&group(&mut rng, 1));
        }
        if rng.chance(20) {
            // Test fixed attribute stack saturation with many nested groups.
            let depth = 120 + rng.below(20);
            for _ in 0..depth {
                s.push_str("<g>");
            }
            s.push_str(&element(&mut rng, 1));
            for _ in 0..depth {
                s.push_str("</g>");
            }
        }
    } else if category == 3 || category == 4 {
        s.push_str("<defs>");
        if category == 4 {
            s.push_str(&format!(
                "<radialGradient id=\"g0\" cx=\"50%\" cy=\"50%\" r=\"50%\" fx=\"20%\" fy=\"30%\" gradientUnits=\"userSpaceOnUse\">{}</radialGradient>",
                { let count = 30 + rng.below(10); stops(&mut rng, count, true) }
            ));
        }
        s.push_str(&gradients(&mut rng));
        s.push_str("</defs>");
        for _ in 0..1 + rng.below(3) {
            s.push_str(&element(&mut rng, 0));
        }
    } else if category == 5 {
        let nclasses = 3 + rng.below(4);
        s.push_str(&css_block(&mut rng, nclasses));
        for _ in 0..1 + rng.below(3) {
            s.push_str(&element(&mut rng, 0));
        }
    } else {
        if rng.chance(35) {
            s.push_str("<defs>");
            s.push_str(&gradients(&mut rng));
            s.push_str("</defs>");
        }
        if rng.chance(25) {
            let nclasses = 1 + rng.below(3);
            s.push_str(&css_block(&mut rng, nclasses));
        }
        match category {
            0 => {
                for _ in 0..1 + rng.below(3) {
                    let path = path_data(&mut rng);
                    s.push_str(&format!(
                        "<path d=\"{path}\" style=\"{}\"/>",
                        style_attr(&mut rng)
                    ));
                }
            }
            1 => {
                for _ in 0..1 + rng.below(5) {
                    s.push_str(&element(&mut rng, 0));
                }
            }
            2 => {
                for _ in 0..1 + rng.below(3) {
                    let tag = rng.pick(&["polyline", "polygon"]);
                    s.push_str(&format!(
                        "<{tag} points=\"{}\" style=\"{}\"/>",
                        points_data(&mut rng),
                        style_attr(&mut rng)
                    ));
                }
            }
            8 => {
                for _ in 0..1 + rng.below(3) {
                    let tag = *rng.pick(&["rect", "path"]);
                    let mut attrs = shape_attrs(&mut rng, tag);
                    if rng.chance(50) {
                        attrs.replace_range(
                            0..0,
                            &format!(
                                " width=\"{}\" height=\"{}\"",
                                coord_num(&mut rng, 0.0, 20.0),
                                coord_num(&mut rng, 0.0, 20.0)
                            ),
                        );
                    }
                    s.push_str(&format!("<rect{} d=\"M .5 -.5 L 10. 20.5\"/>", attrs));
                }
            }
            10 => {
                for _ in 0..1 + rng.below(3) {
                    s.push_str(&format!(
                        "<path d=\"M2 2L20 5 15 20Z\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-dasharray=\"{}\" stroke-dashoffset=\"{}\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\" style=\"{}\"/>",
                        color(&mut rng),
                        color(&mut rng),
                        coord_num(&mut rng, 0.2, 4.0),
                        dash_array(&mut rng),
                        coord_num(&mut rng, -4.0, 4.0),
                        rng.pick(&["butt", "round", "square"]),
                        rng.pick(&["miter", "round", "bevel"]),
                        style_attr(&mut rng)
                    ));
                }
            }
            9 => {
                for _ in 0..1 + rng.below(2) {
                    s.push_str(&element(&mut rng, 0));
                }
                s.push_str(&group(&mut rng, 0));
            }
            _ => {
                if rng.chance(60) {
                    s.push_str(&group(&mut rng, 0));
                } else {
                    s.push_str(&element(&mut rng, 0));
                }
                for _ in 0..rng.below(3) {
                    s.push_str(&element(&mut rng, 0));
                }
            }
        }
    }
    if rng.chance(80) {
        s.push_str("</svg>");
    }
    if rng.chance(30) {
        s.push_str("\n<!-- trailing comment -->");
    }

    let mut bytes = if index % 4 == 0 {
        strip_transforms(&mut s);
        s.into_bytes()
    } else {
        s.into_bytes()
    };
    // Mutations: truncation, bit flips, NUL, CRLF conversion, dropped quotes.
    if index % 4 == 0 && !bytes.is_empty() {
        match rng.below(5) {
            0 => {
                let cut = rng.below(bytes.len());
                bytes.truncate(cut);
            }
            1 => {
                let flips = 1 + rng.below(3);
                for _ in 0..flips {
                    let pos = rng.below(bytes.len());
                    bytes[pos] ^= 1u8 << (rng.below(8));
                }
            }
            2 => {
                let pos = rng.below(bytes.len());
                bytes.insert(pos, 0);
            }
            3 => {
                let mut converted = Vec::with_capacity(bytes.len() + 32);
                for (i, &b) in bytes.iter().enumerate() {
                    if b == b'\n' && i % 2 == 0 {
                        converted.push(b'\r');
                    }
                    converted.push(b);
                }
                bytes = converted;
            }
            _ => {
                let target = if rng.chance(50) { b'"' } else { b'<' };
                if let Some(pos) = bytes.iter().position(|&b| b == target) {
                    bytes[pos] = b' ';
                }
            }
        }
    }
    bytes
}

pub fn units_for(index: usize) -> &'static str {
    ["px", "px", "px", "pt", "mm", "cm", "in", "%", "em", "ex"][index % 10]
}

pub fn dpi_for(index: usize) -> f32 {
    [96.0, 96.0, 72.0, 300.0, 25.4][index % 5]
}
