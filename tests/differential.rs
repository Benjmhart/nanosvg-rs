#![cfg(feature = "c-oracle")]
#[path = "support/oracle.rs"]
mod oracle;

fn compare_dump(
    name: &str,
    input: &[u8],
    units: &str,
    dpi: f32,
) -> (nanosvg_rs::Image, oracle::OracleImage) {
    let (rust, cimg, cdump) = oracle::parse_both(input, units, dpi);
    let rdump = oracle::encode_image(&rust);
    if rdump != cdump {
        let mut i = 0;
        while i < rdump.len() && i < cdump.len() && rdump[i] == cdump[i] {
            i += 1;
        }
        panic!(
            "{name}: parse dump mismatch at byte {i} (rust len {}, C len {})\nrust tail {:?}\nC tail {:?}",
            rdump.len(),
            cdump.len(),
            &rdump[i.saturating_sub(16)..(i + 32).min(rdump.len())],
            &cdump[i.saturating_sub(16)..(i + 32).min(cdump.len())],
        );
    }
    (rust, cimg)
}

#[allow(clippy::too_many_arguments)]
// Test helper mirroring the C rasterize call; argument count matches the
// oracle signature exactly.
fn compare_raster(
    name: &str,
    rust: &nanosvg_rs::Image,
    cimg: &oracle::OracleImage,
    tx: f32,
    ty: f32,
    scale: f32,
    w: usize,
    h: usize,
) {
    let stride = w * 4;
    let mut rast = nanosvg_rs::Rasterizer::new();
    let mut rdst = vec![0u8; h * stride];
    rast.rasterize(rust, tx, ty, scale, &mut rdst, w, h, stride)
        .expect("Rust rasterization failed");
    let cdst = cimg.rasterize(tx, ty, scale, w, h, stride);
    if rdst != cdst {
        let mut i = 0;
        while i < rdst.len() && rdst[i] == cdst[i] {
            i += 1;
        }
        let px = i / 4;
        panic!(
            "{name}: raster mismatch at byte {i} (pixel {},{} x={} y={} ch={})\nrust {:?}\nC {:?}",
            px % w,
            px / w,
            px % w,
            px / w,
            i % 4,
            &rdst[px.saturating_sub(2) * 4..(px + 3).min(w * h) * 4],
            &cdst[px.saturating_sub(2) * 4..(px + 3).min(w * h) * 4],
        );
    }
}

#[test]
fn examples_parse_and_rasterize() {
    let cases: [(&str, &[u8]); 3] = [
        ("nano.svg", include_bytes!("../upstream/example/nano.svg")),
        ("23.svg", include_bytes!("../upstream/example/23.svg")),
        (
            "drawing.svg",
            include_bytes!("../upstream/example/drawing.svg"),
        ),
    ];
    for (name, input) in cases {
        let (rust, cimg) = compare_dump(name, input, "px", 96.0);
        println!(
            "{name}: {:.1}x{:.1}, {} shapes",
            rust.width,
            rust.height,
            rust.shapes.len()
        );
        for (tx, ty, scale, w, h) in [
            (0.0f32, 0.0f32, 0.25f32, 64usize, 64usize),
            (-20.0, -10.0, 0.5, 96, 80),
            (0.0, 0.0, 1.0, 128, 96),
        ] {
            compare_raster(
                &format!("{name} tx={tx} ty={ty} scale={scale}"),
                &rust,
                &cimg,
                tx,
                ty,
                scale,
                w,
                h,
            );
        }
    }
}

fn parse_case(name: &str, input: &[u8]) {
    let (rust, cimg) = compare_dump(name, input, "px", 96.0);
    let mut rast = nanosvg_rs::Rasterizer::new();
    let w = 32usize;
    let h = 32usize;
    let stride = w * 4;
    let mut rdst = vec![0u8; h * stride];
    rast.rasterize(&rust, -1.0, -0.5, 1.0, &mut rdst, w, h, stride)
        .expect("Rust rasterization failed");
    let cdst = cimg.rasterize(-1.0, -0.5, 1.0, w, h, stride);
    assert_eq!(rdst, cdst, "{name}: raster mismatch");
}

#[test]
fn parser_style_edge_cases() {
    let mut class_chain = String::from("<svg width=\"20\" height=\"20\"><style>");
    for i in 0..100 {
        if i + 1 < 100 {
            class_chain.push_str(&format!(".c{i} {{ class: c{}; }}\n", i + 1));
        } else {
            class_chain.push_str(&format!(".c{i} {{ fill: red; }}\n"));
        }
    }
    class_chain.push_str("</style><path d=\"M1 1L10 10\" class=\"c0\"/></svg>");

    let nested_style = format!(
        "<svg width=\"20\" height=\"20\"><path d=\"M1 1L10 10\" style=\"{}fill:red\"/></svg>",
        "style:".repeat(1000)
    );
    let repeated_class = b"<svg width=\"20\" height=\"20\"><style>.a { transform: translate(1 2); fill: red; }</style><path d=\"M0 0L10 10\" class=\"a a\"/></svg>";
    let order = b"<svg width=\"20\" height=\"20\"><style>.a { fill: red; } .a { fill: blue; } .a { stroke: green; stroke-width: 2; }</style><path d=\"M1 1L9 9\" class=\"a\"/></svg>";
    let nested_class = b"<svg width=\"20\" height=\"20\"><style>.a { class: b; fill: blue; } .b { stroke: red; stroke-width: 3; }</style><path d=\"M1 1L9 9\" class=\"a b\"/></svg>";
    let inline_class = b"<svg width=\"20\" height=\"20\"><style>.a { fill: red; }</style><path d=\"M1 1L9 9\" style=\"class: a; stroke: blue; stroke-width: 2\"/></svg>";
    let style_in_style = b"<svg width=\"20\" height=\"20\"><path d=\"M1 1L9 9\" style=\"style:fill:red;stroke:blue\"/></svg>";
    let style_no_semi =
        b"<svg width=\"20\" height=\"20\"><path d=\"M1 1L9 9\" style=\"fill:red\"/></svg>";

    parse_case("class_chain_100", class_chain.as_bytes());
    parse_case("nested_style_prefix", nested_style.as_bytes());
    parse_case("repeated_class", repeated_class);
    parse_case("class_order", order);
    parse_case("nested_class", nested_class);
    parse_case("inline_class", inline_class);
    parse_case("style_in_style", style_in_style);
    parse_case("style_no_semi", style_no_semi);
}

#[test]
fn gradient_stop_insertion_order_matches_c() {
    let atoms = [
        "0", "0", "-0", "0.2", "0.5", "0.5", "0.7", "1", "0e999", "0e999", "1e999", "-1e999",
        "-0e999",
    ];
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as usize
    };
    for iter in 0..1000 {
        let n = 1 + next() % 14;
        let vals: Vec<&str> = (0..n).map(|_| atoms[next() % atoms.len()]).collect();
        let mut doc =
            String::from("<svg width=\"10\" height=\"10\"><defs><linearGradient id=\"g\">");
        for (i, v) in vals.iter().enumerate() {
            doc.push_str(&format!(
                "<stop offset=\"{v}\" stop-color=\"#{:02x}0000\"/>",
                i + 1
            ));
        }
        doc.push_str("</linearGradient></defs><path d=\"M0 0L10 10\" fill=\"url(#g)\"/></svg>");
        compare_dump(
            &format!("stop_order iter={iter} vals={vals:?} seed=0x9e3779b97f4a7c15"),
            doc.as_bytes(),
            "px",
            96.0,
        );
    }
}
