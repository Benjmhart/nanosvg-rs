//! Near-linear work assertions for the parser and rasterizer.
//!
//! Each shape is timed at n and 8n; n is calibrated so parsing or rasterizing
//! takes at least 5 ms. The asserted bound is t(8n) <= 32 * t(n).
//!
//! Host speed: n grows only up to a cap that keeps 8n inside the size limits.
//! When even the cap is faster than the floor, both n and 8n are timed as a
//! batch of k runs, k doubling until the n batch meets the floor, so a fast
//! host never accepts a sub-floor timing and the ratio keeps its meaning.

use std::hint::black_box;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nanosvg_rs::{Image, Rasterizer};

#[derive(Clone, Copy)]
enum Shape {
    ManyShapes,
    VeryLongPath,
    DeeplyNestedGroups,
    ManyGradientStops,
    ManyPathCommands,
}

impl Shape {
    fn name(self) -> &'static str {
        match self {
            Shape::ManyShapes => "many_shapes",
            Shape::VeryLongPath => "very_long_path",
            Shape::DeeplyNestedGroups => "deeply_nested_groups",
            Shape::ManyGradientStops => "many_gradient_stops",
            Shape::ManyPathCommands => "many_path_commands",
        }
    }

    fn initial_n(self) -> usize {
        match self {
            Shape::ManyShapes => 2_000,
            Shape::VeryLongPath => 2_000,
            Shape::DeeplyNestedGroups => 20_000,
            Shape::ManyGradientStops => 4_000,
            Shape::ManyPathCommands => 2_000,
        }
    }

    fn max_n(self) -> usize {
        match self {
            Shape::ManyShapes => 500_000,
            Shape::VeryLongPath => 1_000_000,
            Shape::DeeplyNestedGroups => 2_000_000,
            Shape::ManyGradientStops => 500_000,
            Shape::ManyPathCommands => 1_000_000,
        }
    }

    fn build(self, n: usize) -> Vec<u8> {
        match self {
            Shape::ManyShapes => many_shapes(n),
            Shape::VeryLongPath => very_long_path(n),
            Shape::DeeplyNestedGroups => deeply_nested_groups(n),
            Shape::ManyGradientStops => many_gradient_stops(n),
            Shape::ManyPathCommands => many_path_commands(n),
        }
    }
}

fn many_shapes(n: usize) -> Vec<u8> {
    let mut s = String::with_capacity(64 + n * 48);
    s.push_str("<svg width=\"100\" height=\"100\">");
    for _ in 0..n {
        s.push_str("<rect x=\"0\" y=\"0\" width=\"1\" height=\"1\"/>");
    }
    s.push_str("</svg>");
    s.into_bytes()
}

fn very_long_path(n: usize) -> Vec<u8> {
    let mut s = String::with_capacity(96 + n * 8);
    s.push_str("<svg width=\"100\" height=\"100\"><path d=\"M0 0");
    for i in 0..n {
        let v = (i % 97) as f32 * 0.5;
        s.push_str(&format!(" L{v:.1} {:.1}", v * 0.5));
    }
    s.push_str("\"/></svg>");
    s.into_bytes()
}

fn deeply_nested_groups(n: usize) -> Vec<u8> {
    let mut s = String::with_capacity(16 + n * 7 + n * 4);
    s.push_str("<svg>");
    for _ in 0..n {
        s.push_str("<g>");
    }
    s.push_str("<path d=\"M0 0L1 1\"/>");
    for _ in 0..n {
        s.push_str("</g>");
    }
    s.push_str("</svg>");
    s.into_bytes()
}

fn many_gradient_stops(n: usize) -> Vec<u8> {
    let mut s = String::with_capacity(256 + n * 48);
    s.push_str("<svg width=\"100\" height=\"100\"><defs>");
    s.push_str("<linearGradient id=\"g\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\">");
    for i in 0..n {
        let offset = if n <= 1 {
            0.0
        } else {
            i as f32 / (n - 1) as f32
        };
        s.push_str(&format!(
            "<stop offset=\"{offset:.6}\" stop-color=\"red\"/>"
        ));
    }
    s.push_str("</linearGradient></defs>");
    s.push_str("<rect x=\"0\" y=\"0\" width=\"10\" height=\"10\" fill=\"url(#g)\"/></svg>");
    s.into_bytes()
}

fn many_path_commands(n: usize) -> Vec<u8> {
    let mut s = String::with_capacity(96 + n * 10);
    s.push_str("<svg width=\"100\" height=\"100\"><path d=\"M0 0");
    for i in 0..n {
        let v = (i % 41) as f32 * 0.25;
        s.push_str(&format!(" L{v:.2} {:.2} M0 0", v * 0.5));
    }
    s.push_str("\"/></svg>");
    s.into_bytes()
}

const FLOOR: Duration = Duration::from_millis(5);
const TARGET: Duration = Duration::from_millis(6);
const MAX_BATCH: usize = 1 << 16;

fn parse_once(input: &[u8], batch: usize) -> Duration {
    let start = Instant::now();
    for _ in 0..batch {
        black_box(nanosvg_rs::parse(black_box(input), "px", 96.0));
    }
    start.elapsed()
}

fn best_parse(input: &[u8], batch: usize, repeats: usize) -> Duration {
    (0..repeats)
        .map(|_| parse_once(input, batch))
        .min()
        .unwrap()
}

/// Best-of-3 time of a batch of `batch` runs, doubling `batch` until it meets
/// FLOOR. Returns the batch used, so 8n is timed with the same batch.
fn time_at_floor(mut batch: usize, mut time: impl FnMut(usize) -> Duration) -> (usize, Duration) {
    loop {
        let t = time(batch);
        if t >= FLOOR {
            return (batch, t);
        }
        assert!(
            batch < MAX_BATCH,
            "batch {batch} still under {FLOOR:?}: timer broken?"
        );
        batch *= 2;
    }
}

fn calibrate(shape: Shape) -> (usize, Vec<u8>) {
    let mut n = shape.initial_n();
    loop {
        let input = shape.build(n);
        let t = best_parse(&input, 1, 2);
        if t >= TARGET || n >= shape.max_n() {
            return (n, input);
        }
        n = (n * 2).min(shape.max_n());
    }
}

fn run_parse_shape(shape: Shape) {
    let (n, input) = calibrate(shape);
    let (batch, t_n) = time_at_floor(1, |k| best_parse(&input, k, 3));
    assert!(
        t_n >= FLOOR,
        "{}: n={n} must require at least 5 ms, got {:.3} ms",
        shape.name(),
        t_n.as_secs_f64() * 1e3
    );
    let input_8n = shape.build(n * 8);
    let t_8n = best_parse(&input_8n, batch, 3);
    let ratio = t_8n.as_secs_f64() / t_n.as_secs_f64();
    println!(
        "bounded-work parse shape={} n={} batch={} t_n_ms={:.3} t_8n_ms={:.3} ratio={:.2}",
        shape.name(),
        n,
        batch,
        t_n.as_secs_f64() * 1e3,
        t_8n.as_secs_f64() * 1e3,
        ratio
    );
    assert!(
        t_8n <= t_n * 32,
        "{} bounded-work violated: t(8n)/t(n)={ratio:.2} > 32 (n={n}, t_n={:.3} ms, t_8n={:.3} ms)",
        shape.name(),
        t_n.as_secs_f64() * 1e3,
        t_8n.as_secs_f64() * 1e3
    );
}

/// The timing tests share one lock: run in parallel they load each other and
/// skew t(8n)/t(n) (seen in libucl-rs, same harness: up to 37.8 parallel vs 18.9 serial).
static TIMING: Mutex<()> = Mutex::new(());

#[test]
fn bounded_work_parse() {
    let _serial = TIMING.lock().unwrap_or_else(|e| e.into_inner());
    for shape in [
        Shape::ManyShapes,
        Shape::VeryLongPath,
        Shape::DeeplyNestedGroups,
        Shape::ManyGradientStops,
        Shape::ManyPathCommands,
    ] {
        run_parse_shape(shape);
    }
}

const RASTER_SVG: &[u8] = br##"<svg width="100" height="100">
<rect x="5" y="5" width="90" height="90" fill="#ff0000"/>
<circle cx="50" cy="50" r="35" fill="#00ff00" fill-opacity="0.5" stroke="#0000ff" stroke-width="2"/>
<path d="M10 50 C 30 10, 70 90, 90 50" fill="none" stroke="#ffffff" stroke-width="3"/>
</svg>"##;

fn raster_once(image: &Image, side: usize, dst: &mut [u8], batch: usize) -> Duration {
    let stride = side * 4;
    let scale = side as f32 / 100.0;
    let start = Instant::now();
    for _ in 0..batch {
        let mut rasterizer = Rasterizer::new();
        rasterizer
            .rasterize(image, 0.0, 0.0, scale, dst, side, side, stride)
            .expect("large-image rasterization must succeed");
        black_box(&dst[..]);
    }
    start.elapsed()
}

fn best_raster(image: &Image, side: usize, batch: usize, repeats: usize) -> Duration {
    let stride = side * 4;
    let mut dst = vec![0u8; side * stride];
    (0..repeats)
        .map(|_| raster_once(image, side, &mut dst, batch))
        .min()
        .unwrap()
}

#[test]
fn bounded_work_raster_large_image_few_shapes() {
    let _serial = TIMING.lock().unwrap_or_else(|e| e.into_inner());
    let image = nanosvg_rs::parse(RASTER_SVG, "px", 96.0);
    assert!(image.shapes.len() <= 4);
    let max_side = 2048usize;
    // Largest n side whose 8n side still fits under max_side (724).
    let side_cap = (max_side as f64 / 8.0_f64.sqrt()).floor() as usize;
    let mut side = 256usize;
    loop {
        let t = best_raster(&image, side, 1, 2);
        if t >= TARGET || side >= side_cap {
            break;
        }
        side = (side * 2).min(side_cap);
    }
    let (batch, t_n) = time_at_floor(1, |k| best_raster(&image, side, k, 3));
    assert!(
        t_n >= FLOOR,
        "raster side={side} must require at least 5 ms, got {:.3} ms",
        t_n.as_secs_f64() * 1e3
    );
    let side_8n = ((side as f64) * 8.0_f64.sqrt()).ceil() as usize;
    assert!(side_8n <= max_side && side_8n * side_8n > side * side * 7);
    let t_8n = best_raster(&image, side_8n, batch, 3);
    let ratio = t_8n.as_secs_f64() / t_n.as_secs_f64();
    println!(
        "bounded-work raster shape=large_image_few_shapes side={} side_8n={} batch={} t_n_ms={:.3} t_8n_ms={:.3} ratio={:.2}",
        side,
        side_8n,
        batch,
        t_n.as_secs_f64() * 1e3,
        t_8n.as_secs_f64() * 1e3,
        ratio
    );
    assert!(
        t_8n <= t_n * 32,
        "raster bounded-work violated: t(8n)/t(n)={ratio:.2} > 32 (side={side}, side_8n={side_8n})"
    );
}
