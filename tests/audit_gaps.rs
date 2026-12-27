#![cfg(feature = "c-oracle")]
//! Differential tests closing coverage gaps in `duplicate_path`, `parse_file`,
//! rasterizer reuse, padded strides, pre-filled buffers, units, attributes,
//! transforms, and gradient-stop rasterization.

#[path = "support/oracle.rs"]
mod oracle;

use std::path::PathBuf;

use nanosvg_rs::{duplicate_path, parse, parse_file, Rasterizer};

fn compare_dump(
    name: &str,
    input: &[u8],
    units: &str,
    dpi: f32,
) -> (nanosvg_rs::Image, oracle::OracleImage) {
    let (rust, cimg, cdump) = oracle::parse_both(input, units, dpi);
    let rdump = oracle::encode_image(&rust);
    if rdump != cdump {
        panic!(
            "{name}: parse dump mismatch (rust {} bytes, C {} bytes)\n{}",
            rdump.len(),
            cdump.len(),
            oracle::diff_dumps(&rdump, &cdump)
        );
    }
    (rust, cimg)
}

#[test]
fn parse_file_matches_c() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let examples = [
        manifest.join("upstream/example/nano.svg"),
        manifest.join("upstream/example/drawing.svg"),
        manifest.join("upstream/example/23.svg"),
    ];
    for path in &examples {
        for (units, dpi) in [
            ("px", 96.0f32),
            ("pt", 72.0),
            ("pc", 96.0),
            ("mm", 25.4),
            ("cm", 300.0),
            ("in", 96.0),
            ("", 96.0),
            ("unknown", 96.0),
        ] {
            let rust = parse_file(path, units, dpi).expect("Rust parse_file failed");
            let cimg = oracle::OracleImage::parse_file(path, units, dpi)
                .expect("C parse_file returned NULL");
            let rdump = oracle::encode_image(&rust);
            let cdump = cimg.dump();
            if rdump != cdump {
                panic!(
                    "parse_file {} units={units:?} dpi={dpi}: dump mismatch\n{}",
                    path.display(),
                    oracle::diff_dumps(&rdump, &cdump)
                );
            }
        }
    }

    let tmp_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&tmp_dir).expect("create target tmpdir");

    let nul_path = tmp_dir.join("audit_nul.svg");
    let nul_bytes = b"<svg width=\"10\" height=\"10\"><rect x=\"0\" y=\"0\" width=\"5\" height=\"5\" fill=\"red\"/></svg>\0<rect x=\"1\" y=\"1\" width=\"2\" height=\"2\" fill=\"blue\"/>";
    std::fs::write(&nul_path, nul_bytes).expect("write nul svg");
    let rust = parse_file(&nul_path, "px", 96.0).expect("Rust parse_file nul failed");
    let cimg =
        oracle::OracleImage::parse_file(&nul_path, "px", 96.0).expect("C parse_file nul failed");
    let rdump = oracle::encode_image(&rust);
    let cdump = cimg.dump();
    assert_eq!(
        rdump,
        cdump,
        "parse_file embedded NUL mismatch:\n{}",
        oracle::diff_dumps(&rdump, &cdump)
    );

    let empty_path = tmp_dir.join("audit_empty.svg");
    std::fs::write(&empty_path, b"").expect("write empty svg");
    let rust = parse_file(&empty_path, "px", 96.0).expect("Rust parse_file empty failed");
    let cimg = oracle::OracleImage::parse_file(&empty_path, "px", 96.0)
        .expect("C parse_file empty failed");
    assert_eq!(
        oracle::encode_image(&rust),
        cimg.dump(),
        "parse_file empty mismatch"
    );

    let _ = std::fs::remove_file(&nul_path);
    let _ = std::fs::remove_file(&empty_path);

    let missing = tmp_dir.join("audit_definitely_missing_q63.svg");
    assert!(parse_file(&missing, "px", 96.0).is_err());
    assert!(oracle::OracleImage::parse_file(&missing, "px", 96.0).is_none());
}

#[test]
fn duplicate_path_matches_c() {
    let cases: [(&str, &[u8]); 4] = [
        ("nano.svg", include_bytes!("../upstream/example/nano.svg")),
        (
            "drawing.svg",
            include_bytes!("../upstream/example/drawing.svg"),
        ),
        ("23.svg", include_bytes!("../upstream/example/23.svg")),
        (
            "synthetic",
            br#"<svg width="20" height="20">
<path d="M0 0L10 0L10 10ZM2 2C3 4 5 6 7 8" fill="red" stroke="blue"/>
<rect x="1" y="2" width="8" height="6" rx="1" ry="2" fill="green"/>
<circle cx="10" cy="10" r="4" fill="yellow"/>
</svg>"#,
        ),
    ];

    let mut compared = 0usize;
    for (name, input) in cases {
        let (rust, cimg) = compare_dump(name, input, "px", 96.0);
        for (si, shape) in rust.shapes.iter().enumerate() {
            for (pi, path) in shape.paths.iter().enumerate() {
                let mut dup = duplicate_path(path);
                let rdump = oracle::encode_path(&dup);
                let cdump = cimg.duplicate_path_dump(si, pi);
                assert_eq!(
                    rdump, cdump,
                    "{name}: duplicate_path mismatch at shape {si} path {pi}"
                );
                // Mutating duplicate must not mutate original.
                if let Some(first) = dup.pts.first_mut() {
                    *first += 1.0;
                }
                dup.closed = !dup.closed;
                assert_ne!(dup.closed, path.closed);
                compared += 1;
            }
        }
    }
    assert!(compared > 0, "no paths compared");
}

#[test]
fn reusable_rasterizer_padded_stride_and_prefilled_dst_match_c() {
    let cases: [(&str, &[u8]); 4] = [
        ("nano.svg", include_bytes!("../upstream/example/nano.svg")),
        (
            "drawing.svg",
            include_bytes!("../upstream/example/drawing.svg"),
        ),
        ("23.svg", include_bytes!("../upstream/example/23.svg")),
        ("empty", b"<svg width=\"10\" height=\"10\"></svg>"),
    ];
    let configs: [(f32, f32, f32, usize, usize, usize); 9] = [
        (0.0, 0.0, 0.5, 16, 16, 0),
        (-3.25, -1.5, 0.75, 48, 32, 4),
        (2.0, -5.0, 1.0, 96, 64, 13),
        (0.0, 0.0, 0.25, 24, 40, 64),
        (-10.0, -10.0, 1.5, 128, 96, 7),
        (0.5, 0.5, 0.0, 12, 12, 8),
        (5.0, 5.0, -0.5, 20, 16, 4),
        (0.0, 0.0, 0.01, 32, 32, 16),
        (-1.0, -1.0, 4.0, 10, 10, 3),
    ];

    let mut r_rast = Rasterizer::new();
    let mut c_rast = oracle::OracleRasterizer::new();

    for (name, input) in cases {
        let (rust, cimg) = compare_dump(name, input, "px", 96.0);
        for &(tx, ty, scale, w, h, pad) in &configs {
            let stride = w * 4 + pad;
            let mut rdst = vec![0xA5u8; h * stride];
            let mut cdst = vec![0xA5u8; h * stride];
            r_rast
                .rasterize(&rust, tx, ty, scale, &mut rdst, w, h, stride)
                .expect("Rust rasterize failed");
            c_rast.rasterize_into(&cimg, tx, ty, scale, &mut cdst, w, h, stride);
            if rdst != cdst {
                let at = rdst
                    .iter()
                    .zip(&cdst)
                    .position(|(a, b)| a != b)
                    .unwrap_or(0);
                panic!(
                    "{name} w={w} h={h} pad={pad} tx={tx} ty={ty} scale={scale}: mismatch at byte {at} (rust=0x{:02x}, C=0x{:02x})",
                    rdst[at], cdst[at]
                );
            }
            // Verify padding bytes stayed intact.
            for row in 0..h {
                let pstart = row * stride + w * 4;
                assert!(
                    rdst[pstart..pstart + pad].iter().all(|&b| b == 0xA5),
                    "{name} w={w} h={h} pad={pad}: padding modified in row {row}"
                );
            }
        }
    }
}

#[test]
fn units_attributes_and_transforms_edge_cases_match_c() {
    // All output units including pc, empty, and unknown.
    let unit_doc = br#"<svg width="2in" height="3pc" viewBox="0 0 100 150">
<rect x="1cm" y="5mm" width="12pt" height="1pc" rx="2px" ry="1em" fill="red" stroke="blue" stroke-width="0.5ex"/>
<circle cx="50%" cy="50%" r="10%" fill="green"/>
</svg>"#;
    for units in [
        "px", "pt", "pc", "mm", "cm", "in", "%", "em", "ex", "", "bogus",
    ] {
        for dpi in [72.0f32, 96.0, 300.0, 25.4] {
            compare_dump(&format!("units={units:?} dpi={dpi}"), unit_doc, units, dpi);
        }
    }

    // All 6 paint-order values.
    for order in [
        "normal",
        "fill stroke markers",
        "fill markers stroke",
        "markers fill stroke",
        "markers stroke fill",
        "stroke fill markers",
        "stroke markers fill",
        "invalid",
    ] {
        let doc = format!(
            "<svg width=\"20\" height=\"20\"><rect x=\"2\" y=\"2\" width=\"12\" height=\"12\" fill=\"red\" stroke=\"blue\" stroke-width=\"3\" paint-order=\"{order}\"/></svg>"
        );
        let (rust, cimg) =
            compare_dump(&format!("paint-order={order}"), doc.as_bytes(), "px", 96.0);
        let mut rast = Rasterizer::new();
        let mut rdst = vec![0u8; 20 * 20 * 4];
        rast.rasterize(&rust, 0.0, 0.0, 1.0, &mut rdst, 20, 20, 80)
            .expect("rasterize failed");
        let cdst = cimg.rasterize(0.0, 0.0, 1.0, 20, 20, 80);
        assert_eq!(rdst, cdst, "paint-order={order} raster mismatch");
    }

    // All preserveAspectRatio combinations.
    let aligns = [
        "xMinYMin", "xMidYMin", "xMaxYMin", "xMinYMid", "xMidYMid", "xMaxYMid", "xMinYMax",
        "xMidYMax", "xMaxYMax",
    ];
    for align in aligns {
        for mode in ["meet", "slice"] {
            let par = format!("{align} {mode}");
            let doc = format!(
                "<svg width=\"40\" height=\"20\" viewBox=\"0 0 10 20\" preserveAspectRatio=\"{par}\"><rect x=\"1\" y=\"1\" width=\"8\" height=\"18\" fill=\"red\"/></svg>"
            );
            compare_dump(&format!("par={par}"), doc.as_bytes(), "px", 96.0);
        }
    }
    compare_dump(
        "par=none",
        br#"<svg width="40" height="20" viewBox="0 0 10 20" preserveAspectRatio="none"><rect x="1" y="1" width="8" height="18" fill="red"/></svg>"#,
        "px",
        96.0,
    );

    // Single-quoted attributes and CSS class property chains.
    let single_quote = br#"<svg width='24' height='24'><style>.a { fill: #f00; class: b; } .b { stroke: rgb(0, 255, 0); stroke-width: 2; }</style><rect x='2' y='2' width='10' height='10' class='a'/></svg>"#;
    let (rust, cimg) = compare_dump("single_quote_and_class", single_quote, "px", 96.0);
    let mut rast = Rasterizer::new();
    let mut rdst = vec![0u8; 24 * 24 * 4];
    rast.rasterize(&rust, 0.0, 0.0, 1.0, &mut rdst, 24, 24, 96)
        .expect("rasterize failed");
    assert_eq!(rdst, cimg.rasterize(0.0, 0.0, 1.0, 24, 24, 96));

    // Negative scales, extreme angles, skews, trailing/unrecognized transforms.
    let transforms = [
        "scale(-1, 1)",
        "scale(1, -1)",
        "scale(-2, -3)",
        "rotate(90)",
        "rotate(-90 10 10)",
        "rotate(180 5 5)",
        "rotate(270)",
        "rotate(7200)",
        "skewX(45)",
        "skewY(-45)",
        "skewX(89.9)",
        "bogus(1 2)",
        "matrix(1 0 0 1 2 3) trailing",
    ];
    for t in transforms {
        let doc = format!(
            "<svg width=\"32\" height=\"32\"><defs><linearGradient id=\"g\" gradientTransform=\"{t}\"><stop offset=\"0\" stop-color=\"red\"/><stop offset=\"1\" stop-color=\"blue\"/></linearGradient></defs><rect x=\"2\" y=\"2\" width=\"12\" height=\"12\" transform=\"{t}\" fill=\"url(#g)\" stroke=\"green\" stroke-width=\"1\"/></svg>"
        );
        let (rust, cimg) = compare_dump(&format!("transform={t:?}"), doc.as_bytes(), "px", 96.0);
        let mut rast = Rasterizer::new();
        let mut rdst = vec![0u8; 32 * 32 * 4];
        rast.rasterize(&rust, 0.0, 0.0, 1.0, &mut rdst, 32, 32, 128)
            .expect("rasterize failed");
        let cdst = cimg.rasterize(0.0, 0.0, 1.0, 32, 32, 128);
        assert_eq!(rdst, cdst, "transform={t:?} raster mismatch");
    }

    // Long id / gradient id boundary (63, 64, 80 bytes).
    for len in [62usize, 63, 64, 80] {
        let id = "a".repeat(len);
        let doc = format!(
            "<svg width=\"20\" height=\"20\"><defs><linearGradient id=\"{id}\"><stop offset=\"0\" stop-color=\"red\"/><stop offset=\"1\" stop-color=\"blue\"/></linearGradient></defs><rect id=\"{id}\" x=\"0\" y=\"0\" width=\"10\" height=\"10\" fill=\"url(#{id})\"/></svg>"
        );
        let (rust, cimg) = compare_dump(&format!("long_id={len}"), doc.as_bytes(), "px", 96.0);
        let mut rast = Rasterizer::new();
        let mut rdst = vec![0u8; 20 * 20 * 4];
        rast.rasterize(&rust, 0.0, 0.0, 1.0, &mut rdst, 20, 20, 80)
            .expect("rasterize failed");
        assert_eq!(rdst, cimg.rasterize(0.0, 0.0, 1.0, 20, 20, 80));
    }

    // Non-NUL-padded short buffers & direct parse consistency.
    let _ = parse(b"<svg></svg>", "px", 96.0);
}

#[test]
fn gradient_stop_edge_cases_rasterize_matches_c() {
    let cases = [
        vec!["0", "1"],
        vec!["1", "0"],
        vec!["0.5", "0.5", "0.5"],
        vec!["0", "-0", "0.2", "0.2", "0.7", "1"],
        vec!["-0.5", "0.0", "0.5", "1.0", "1.5"],
        vec!["0", "0.5", "1e999", "-1e999"],
        vec!["0.8", "0.2", "0.2", "0.0", "1.0", "0.5"],
    ];
    let mut rast = Rasterizer::new();
    let mut crast = oracle::OracleRasterizer::new();
    for (ci, vals) in cases.iter().enumerate() {
        for tag in ["linearGradient", "radialGradient"] {
            let mut doc = format!("<svg width=\"24\" height=\"24\"><defs><{tag} id=\"g\">");
            for (i, v) in vals.iter().enumerate() {
                doc.push_str(&format!(
                    "<stop offset=\"{v}\" stop-color=\"#{:02x}{:02x}80\" stop-opacity=\"{}\"/>",
                    (i * 40) % 256,
                    (255 - i * 30) % 256,
                    0.2 + 0.15 * (i % 5) as f32
                ));
            }
            doc.push_str(&format!(
                "</{tag}></defs><rect x=\"1\" y=\"1\" width=\"20\" height=\"20\" fill=\"url(#g)\"/></svg>"
            ));
            let (rust, cimg) = compare_dump(
                &format!("grad_stops case={ci} tag={tag} vals={vals:?}"),
                doc.as_bytes(),
                "px",
                96.0,
            );
            let mut rdst = vec![0u8; 24 * 24 * 4];
            let mut cdst = vec![0u8; 24 * 24 * 4];
            rast.rasterize(&rust, 0.0, 0.0, 1.0, &mut rdst, 24, 24, 96)
                .expect("Rust rasterize failed");
            crast.rasterize_into(&cimg, 0.0, 0.0, 1.0, &mut cdst, 24, 24, 96);
            assert_eq!(
                rdst, cdst,
                "grad_stops raster mismatch case={ci} tag={tag} vals={vals:?}"
            );
        }
    }
}
