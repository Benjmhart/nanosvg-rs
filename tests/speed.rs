#![cfg(feature = "c-oracle")]
//! Prints an honest release-mode speed comparison against the C oracle.
//! There is no timing target or assertion; run with:
//! `cargo test --release --test speed -- --nocapture`.

#[path = "support/oracle.rs"]
mod oracle;

use std::hint::black_box;
use std::time::{Duration, Instant};

fn build_case(side: usize, shapes: usize) -> Vec<u8> {
    let cols = (shapes as f64).sqrt().ceil() as usize;
    let cell = side as f32 / cols as f32;
    let mut s = String::with_capacity(shapes * 110 + 512);
    s.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{side}\" height=\"{side}\" viewBox=\"0 0 {side} {side}\"><defs><linearGradient id=\"g\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\"><stop offset=\"0\" stop-color=\"#ff0000\"/><stop offset=\"1\" stop-color=\"#0000ff\"/></linearGradient></defs>"
    ));
    for i in 0..shapes {
        let gx = (i % cols) as f32 * cell;
        let gy = (i / cols) as f32 * cell;
        let x = gx + cell * 0.1;
        let y = gy + cell * 0.1;
        let w = cell * 0.75;
        let h = cell * 0.65;
        let color = match i % 6 {
            0 => "#e04040",
            1 => "#40c040",
            2 => "#4040e0",
            3 => "#d0a020",
            4 => "#20c0c0",
            _ => "#c020c0",
        };
        match i % 4 {
            0 => {
                s.push_str(&format!(
                    "<rect x=\"{x:.3}\" y=\"{y:.3}\" width=\"{w:.3}\" height=\"{h:.3}\" fill=\"{color}\" stroke=\"#101010\" stroke-width=\"0.6\"/>"
                ));
            }
            1 => {
                s.push_str(&format!(
                    "<circle cx=\"{:.3}\" cy=\"{:.3}\" r=\"{:.3}\" fill=\"{color}\" fill-opacity=\"0.8\"/>",
                    gx + cell * 0.5,
                    gy + cell * 0.5,
                    cell * 0.32
                ));
            }
            2 => {
                let x2 = x + w;
                let y2 = y + h;
                s.push_str(&format!(
                    "<path d=\"M{x:.3} {y:.3} C {:.3} {:.3}, {:.3} {:.3}, {x2:.3} {y2:.3} Z\" fill=\"url(#g)\" stroke=\"{color}\" stroke-width=\"0.5\"/>",
                    x + w * 0.2,
                    y - h * 0.2,
                    x + w * 0.8,
                    y2 + h * 0.2
                ));
            }
            _ => {
                let x2 = x + w;
                let y2 = y + h;
                s.push_str(&format!(
                    "<polygon points=\"{x:.3},{y:.3} {x2:.3},{:.3} {:.3},{y2:.3}\" fill=\"{color}\" stroke=\"#202020\" stroke-width=\"0.4\" stroke-dasharray=\"1 0.5\"/>",
                    y + h * 0.2,
                    x + w * 0.2
                ));
            }
        }
    }
    s.push_str("</svg>");
    s.into_bytes()
}

fn best_ms(repeats: usize, mut f: impl FnMut()) -> f64 {
    let mut best = Duration::MAX;
    for _ in 0..repeats {
        let start = Instant::now();
        f();
        let elapsed = start.elapsed();
        if elapsed < best {
            best = elapsed;
        }
    }
    best.as_secs_f64() * 1e3
}

#[test]
fn speed_table() {
    let cases = [(96usize, 400usize), (192, 1600), (384, 6400)];
    let repeats = 3;
    println!("speed table (best of {repeats}; parse and rasterize, ms)");
    println!(
        "{:>6} {:>7} | {:>9} {:>9} {:>7} | {:>9} {:>9} {:>7}",
        "side", "shapes", "rust_parse", "c_parse", "ratio", "rust_rast", "c_rast", "ratio"
    );
    for (side, shapes) in cases {
        let input = build_case(side, shapes);

        let rust_parse = best_ms(repeats, || {
            let image = nanosvg_rs::parse(&input, "px", 96.0);
            black_box(image);
        });
        let c_parse = best_ms(repeats, || {
            let image = oracle::OracleImage::parse(&input, "px", 96.0);
            black_box(image);
        });

        let rust_img = nanosvg_rs::parse(&input, "px", 96.0);
        let c_img = oracle::OracleImage::parse(&input, "px", 96.0);
        let stride = side * 4;
        let mut rdst = vec![0u8; side * stride];
        let mut cdst = vec![0u8; side * stride];
        let rust_rast = best_ms(repeats, || {
            rdst.fill(0);
            let mut r = nanosvg_rs::Rasterizer::new();
            r.rasterize(&rust_img, 0.0, 0.0, 1.0, &mut rdst, side, side, stride)
                .expect("speed rasterize failed");
            black_box(&rdst);
        });
        let c_rast = best_ms(repeats, || {
            cdst.fill(0);
            c_img.rasterize_into(0.0, 0.0, 1.0, &mut cdst, side, side, stride);
            black_box(&cdst);
        });
        assert_eq!(rdst, cdst, "speed workload mismatch at side {side}");
        println!(
            "{side:>6} {shapes:>7} | {rust_parse:>9.3} {c_parse:>9.3} {:>7.2} | {rust_rast:>9.3} {c_rast:>9.3} {:>7.2}",
            rust_parse / c_parse,
            rust_rast / c_rast
        );
    }
}
