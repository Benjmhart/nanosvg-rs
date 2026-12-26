#![cfg(feature = "c-oracle")]
#[path = "support/corpus.rs"]
mod corpus;
#[path = "support/oracle.rs"]
mod oracle;

use std::panic::{catch_unwind, AssertUnwindSafe};

fn hex(bytes: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn context(index: usize, bytes: &[u8], units: &str, dpi: f32, detail: &str) -> String {
    let mut input = bytes;
    let mut suffix = String::new();
    if input.len() > 4096 {
        input = &input[..4096];
        suffix = format!("... ({} bytes total)", bytes.len());
    }
    format!(
        "corpus seed=0x{:016x} doc={index} units={units} dpi={dpi}: {detail}\ninput hex: {}{}",
        corpus::SEED,
        hex(input),
        suffix
    )
}

fn check_doc(index: usize) {
    let bytes = corpus::generate_doc(index);
    let units = corpus::units_for(index);
    let dpi = corpus::dpi_for(index);

    let result = catch_unwind(AssertUnwindSafe(|| {
        let rust = nanosvg_rs::parse(&bytes, units, dpi);
        let cimg = oracle::OracleImage::parse(&bytes, units, dpi);
        let rdump = oracle::encode_image(&rust);
        let cdump = cimg.dump();
        if rdump != cdump {
            let mut at = 0usize;
            while at < rdump.len() && at < cdump.len() && rdump[at] == cdump[at] {
                at += 1;
            }
            return Err(format!(
                "parse dump mismatch at byte {at} (rust {} bytes, C {} bytes)\n{}",
                rdump.len(),
                cdump.len(),
                oracle::diff_dumps(&rdump, &cdump),
            ));
        }

        let w = 24usize;
        let h = 20usize;
        let stride = w * 4;
        let base_tx = -3.5 - (index % 5) as f32;
        let base_ty = -2.25 - (index % 3) as f32;
        let scales = [0.5f32, 1.0f32, 2.0f32];
        for (k, &scale) in scales.iter().enumerate() {
            let tx = base_tx + k as f32 * 0.25;
            let ty = base_ty - k as f32 * 0.125;
            let mut rast = nanosvg_rs::Rasterizer::new();
            let mut rdst = vec![0u8; h * stride];
            if let Err(e) = rast.rasterize(&rust, tx, ty, scale, &mut rdst, w, h, stride) {
                let mut diag = String::new();
                for (si, sh) in rust.shapes.iter().enumerate() {
                    let one = nanosvg_rs::Image {
                        width: rust.width,
                        height: rust.height,
                        shapes: vec![sh.clone()],
                    };
                    let mut rr = nanosvg_rs::Rasterizer::new();
                    let mut dd = vec![0u8; h * stride];
                    if let Err(se) = rr.rasterize(&one, tx, ty, scale, &mut dd, w, h, stride) {
                        diag.push_str(&format!(" shape {si}: {se:?} bounds={:?} stroke_width={} dash_count={} fill={} stroke={} paths=[", sh.bounds, sh.stroke_width, sh.stroke_dash_count, sh.fill.kind, sh.stroke.kind));
                        for p in &sh.paths {
                            diag.push_str(&format!("{}pts closed={} ", p.pts.len() / 2, p.closed));
                        }
                        diag.push(']');
                        break;
                    }
                }
                return Err(format!(
                    "Rust rasterize returned {e:?} at scale {scale} tx {tx} ty {ty}{diag}"
                ));
            }
            let cdst = cimg.rasterize(tx, ty, scale, w, h, stride);
            if rdst != cdst {
                let mut at = 0usize;
                while at < rdst.len() && rdst[at] == cdst[at] {
                    at += 1;
                }
                let px = at / 4;
                return Err(format!(
                    "raster mismatch at scale {scale} tx {tx} ty {ty} byte {at} (pixel {},{} channel {})\nrust: {:?}\nC: {:?}",
                    px % w,
                    px / w,
                    at % 4,
                    &rdst[px * 4..(px + 1).min(w * h) * 4],
                    &cdst[px * 4..(px + 1).min(w * h) * 4],
                ));
            }
        }
        Ok(())
    }));

    match result {
        Ok(Ok(())) => {}
        Ok(Err(detail)) => panic!("{}", context(index, &bytes, units, dpi, &detail)),
        Err(_) => panic!(
            "{}",
            context(
                index,
                &bytes,
                units,
                dpi,
                "Rust panicked while parsing/rasterizing"
            )
        ),
    }
}

#[test]
fn generated_corpus_differential() {
    println!("corpus seed=0x{:016x}", corpus::SEED);
    let start: usize = std::env::var("CORPUS_START")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let end: usize = std::env::var("CORPUS_END")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(corpus::GENERATED_DOCS);
    assert!(start <= end && end <= corpus::GENERATED_DOCS);
    for index in start..end {
        check_doc(index);
    }
}
