//! Safety limits, malformed-style termination and no-panic checks.

use nanosvg_rs::{parse, parse_file, RasterError, Rasterizer};

#[test]
fn rasterizer_rejects_invalid_targets_and_transforms() {
    let image = parse(
        br#"<svg width="20" height="20"><rect x="0" y="0" width="10" height="10" fill="red"/></svg>"#,
        "px",
        96.0,
    );
    let mut r = Rasterizer::new();
    let mut tiny = vec![0u8; 16];
    let mut ok_dst = vec![0u8; 4 * 4 * 4];

    assert_eq!(
        r.rasterize(&image, 0.0, 0.0, 1.0, &mut tiny, 0, 4, 16),
        Err(RasterError::InvalidTarget)
    );
    assert_eq!(
        r.rasterize(&image, 0.0, 0.0, 1.0, &mut tiny, 4, 0, 16),
        Err(RasterError::InvalidTarget)
    );
    assert_eq!(
        r.rasterize(&image, 0.0, 0.0, 1.0, &mut ok_dst, 4, 4, 12),
        Err(RasterError::InvalidTarget)
    );
    assert_eq!(
        r.rasterize(&image, 0.0, 0.0, 1.0, &mut tiny, 4, 4, 16),
        Err(RasterError::InvalidTarget)
    );
    assert_eq!(
        r.rasterize(
            &image,
            0.0,
            0.0,
            1.0,
            &mut tiny,
            usize::MAX / 2,
            1,
            usize::MAX
        ),
        Err(RasterError::InvalidTarget)
    );
    assert_eq!(
        r.rasterize(&image, 0.0, 0.0, 1.0, &mut ok_dst, 32_769, 1, 131_076),
        Err(RasterError::InvalidTarget)
    );
    assert_eq!(
        r.rasterize(&image, 0.0, 0.0, 1.0, &mut ok_dst, 1, 32_769, 4),
        Err(RasterError::InvalidTarget)
    );

    for (tx, ty, scale) in [
        (f32::NAN, 0.0, 1.0),
        (0.0, f32::NAN, 1.0),
        (0.0, 0.0, f32::NAN),
        (f32::INFINITY, 0.0, 1.0),
        (0.0, f32::NEG_INFINITY, 1.0),
        (0.0, 0.0, f32::INFINITY),
        (0.0, 0.0, f32::NEG_INFINITY),
    ] {
        assert_eq!(
            r.rasterize(&image, tx, ty, scale, &mut ok_dst, 4, 4, 16),
            Err(RasterError::InvalidTransform),
            "tx={tx} ty={ty} scale={scale}"
        );
    }
}

#[test]
fn huge_dimensions_coordinates_and_scale_do_not_panic() {
    let dims = parse(
        br#"<svg width="1e38" height="1e38"><path d="M0 0L10 10" fill="red"/></svg>"#,
        "px",
        96.0,
    );
    assert!(dims.width.is_finite() && dims.height.is_finite());

    let huge_geom = parse(
        br#"<svg width="100" height="100">
<path d="M0 0L1e38 1e38" fill="red" stroke="blue" stroke-width="1e38"/>
<path d="M0 0A1e38 1e38 0 0 1 1e38 1e38" stroke="green" stroke-width="2"/>
</svg>"#,
        "px",
        96.0,
    );
    let mut r = Rasterizer::new();
    let mut dst = vec![0u8; 64 * 256];
    let a = r.rasterize(&dims, 0.0, 0.0, 1.0, &mut dst, 64, 64, 256);
    assert!(matches!(
        a,
        Ok(()) | Err(RasterError::TooLarge | RasterError::InvalidTransform)
    ));
    let b = r.rasterize(&huge_geom, 0.0, 0.0, 1.0, &mut dst, 64, 64, 256);
    assert!(matches!(
        b,
        Ok(()) | Err(RasterError::TooLarge | RasterError::InvalidTransform)
    ));
    let c = r.rasterize(&dims, 0.0, 0.0, 1.0e38, &mut dst, 64, 64, 256);
    assert!(matches!(
        c,
        Ok(()) | Err(RasterError::TooLarge | RasterError::InvalidTransform)
    ));
    let d = r.rasterize(&dims, 0.0, 0.0, 1.0e-38, &mut dst, 64, 64, 256);
    assert!(matches!(
        d,
        Ok(()) | Err(RasterError::TooLarge | RasterError::InvalidTransform)
    ));

    let weird = parse(
        br#"<svg width="+1e999" height="-.5e-999" viewBox="0 0 1e38 -1e38">
<path d="M.5e999 0L-1.5E-999 3A1e38 .1 0 1 1 1e38 1"/>
<rect x="1e38" y="-1e38" width="1e38" height="1e38" rx="1e38"/>
<circle cx="1e38" cy="1e38" r="1e38" stroke-width="1e38"/>
</svg>"#,
        "px",
        96.0,
    );
    let e = r.rasterize(&weird, 0.0, 0.0, 1.0, &mut dst, 64, 64, 256);
    assert!(matches!(
        e,
        Ok(()) | Err(RasterError::TooLarge | RasterError::InvalidTransform)
    ));
}

#[test]
fn recursive_and_deep_class_styles_terminate() {
    let cyclic = parse(
        br#"<svg width="10" height="10"><style>.a { fill: red; class: a; }</style><path d="M0 0L5 5" class="a"/></svg>"#,
        "px",
        96.0,
    );
    let red = parse(
        br#"<svg width="10" height="10"><path d="M0 0L5 5" fill="red"/></svg>"#,
        "px",
        96.0,
    );
    assert_eq!(cyclic.shapes.len(), 1);
    assert_eq!(cyclic.shapes[0].fill.color, red.shapes[0].fill.color);

    let depth = 5_000usize;
    let mut s = String::from("<svg width=\"10\" height=\"10\"><style>");
    for i in 0..depth {
        if i + 1 < depth {
            s.push_str(&format!(".c{i} {{ class: c{}; }}\n", i + 1));
        } else {
            s.push_str(&format!(".c{i} {{ fill: red; }}\n"));
        }
    }
    s.push_str("</style><path d=\"M0 0L5 5\" class=\"c0\"/></svg>");
    let deep = parse(s.as_bytes(), "px", 96.0);
    assert_eq!(deep.shapes.len(), 1);
    assert_eq!(deep.shapes[0].fill.color, red.shapes[0].fill.color);

    let prefix = format!(
        "<svg width=\"10\" height=\"10\"><path d=\"M0 0L5 5\" style=\"{}fill:red\"/></svg>",
        "style:".repeat(20_000)
    );
    let nested = parse(prefix.as_bytes(), "px", 96.0);
    assert_eq!(nested.shapes.len(), 1);
}

#[test]
fn parse_file_is_a_thin_wrapper() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).expect("create target tmpdir");
    let path = dir.join(format!("nanosvg-rs-test-{}.svg", std::process::id()));
    std::fs::write(
        &path,
        br#"<svg width="7" height="9"><path d="M0 0L1 1" fill="red"/></svg>"#,
    )
    .expect("write temporary svg");
    let from_file = parse_file(&path, "px", 96.0).expect("parse temporary svg");
    let _ = std::fs::remove_file(&path);
    let direct = parse(
        br#"<svg width="7" height="9"><path d="M0 0L1 1" fill="red"/></svg>"#,
        "px",
        96.0,
    );
    assert_eq!(from_file, direct);

    let missing = parse_file(dir.join("nanosvg-rs-definitely-missing.svg"), "px", 96.0);
    assert!(missing.is_err());
}
