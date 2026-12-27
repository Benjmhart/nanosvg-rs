# Porting notes: nanosvg from C to safe Rust

## Why this port

nanosvg parses untrusted SVG documents in C. This crate is a safe-Rust port of
the same parser and rasterizer, intended to produce the same output as the
unmodified upstream C sources (`upstream/src/nanosvg.h` and
`upstream/src/nanosvgrast.h`). The library carries `#![forbid(unsafe_code)]`
and every behaviour is checked differentially against the C oracle, so a
parser or rasterizer mistake shows up as a test failure rather than a silent
misrender.

CVE history (NVD, checked 2026-12-26): CVE-2019-1010258 (buffer overflow),
CVE-2026-88366 (`nsvg__pathArcTo`), CVE-2026-88367 (`nsvg__curveDivs`) and
CVE-2026-88368 (`nsvg__addActive`); the three 2026 entries name commit
239e102ec, the upstream this port follows.

## Related Rust crates

- `nsvg`: Rust bindings to the upstream C nanosvg library — still C, still
  unsafe; not a port.
- `resvg` / `usvg`: a separate pure-Rust SVG renderer; not nanosvg-compatible
  (different feature set, different output), and not what this crate is.

crates.io (checked 2026-12-26) lists no other nanosvg port; the rest are resvg forks.

## C-to-Rust mapping

| C (upstream/) | Rust | Notes |
|---|---|---|
| `nanosvg.h` / `nsvgParse` | `src/parse.rs` + `src/types.rs` | XML/style/unit/transform/gradient/path parsing, `parse()` |
| `nanosvgrast.h` / `nsvgRasterize` | `src/raster.rs` | Anti-aliased scanline rasterizer, `Rasterizer::rasterize()` |
| `nsvg__atof` / `nsvg__parseNumber` | `src/atof.rs` | Locale-independent number parsing, ported from C |
| `NSVGimage`, `NSVGshape`, … | `src/types.rs` | `Image`, `Shape`, `Path`, `Paint`, `Gradient` (pub) |
| `nsvgParseFromFile` | `parse_file` | Thin wrapper around `std::fs::read` + `parse` |
| `nsvgDuplicatePath` | `duplicate_path` | `path.clone()` |
| Tests only: `oracle.c` | `tests/support/oracle.rs` | Unsafe FFI glue confined to test support |

The parser walks the input as a `&[u8]` slice with explicit NUL termination,
exactly like the C code; parsing stops at the first NUL byte. The rasterizer
mirrors the C edge table, active-edge list, subsampling (5x) and
unpremultiply pass op for op.

## Resource limits (no panic, no runaway allocation)

Never a panic on any input, debug or release. Arithmetic that could overflow
uses wrapping/saturating operations (`scan_i64` accumulates in `u128` and
saturates at `i64::MIN/MAX`); release builds would wrap anyway, and debug
builds use the same wrapping code, so there is no overflow panic in either.

Caps, mirroring or tightening the C's effective limits:

- image width/height: non-finite or absurd values are made finite before use
  (parse returns finite `width`/`height`);
- rasterizer: `MAX_DIM = 32768` (width/height), `MAX_POINTS = MAX_EDGES =
  2_000_000`, `MAX_DIVISIONS = 200_000`, `MAX_FLATTEN_DEPTH = 10`; exceeding
  them fails the tessellation (`failed` flag) and rasterization returns
  `RasterError::TooLarge` rather than allocating without bound;
- `rasterize` rejects `w == 0` or `h == 0`, insufficient stride, and
  non-finite `tx`/`ty`/`scale` or geometry too large to represent
  (`RasterError::InvalidTarget` / `InvalidTransform`);
- parser fixed stacks: `NSVG_MAX_ATTR = 128`, `NSVG_MAX_DASHES = 8`,
  `NSVG_MAX_CLASSES = 32`, `NSVG_XML_MAX_ATTRIBS = 256`, style-job cap
  `MAX_STYLE_JOBS = 1_000_000`; cyclic class chains resolve iteratively, so
  deeply nested styles and deep group nesting terminate.

Huge width/height/scale are therefore capped or return an error instead of
allocating `w * h` bytes blindly: a `1e38 x 1e38` image parses to finite
dimensions, and rasterizing it at scale `1e38` returns `TooLarge` or
`InvalidTransform` rather than panicking or allocating hugely.

## Floating point

Where the Rust code computes the same expression as the C code in `f32` (the
whole rasterizer, transforms, paint math), results are bit-identical, and the
differential tests require byte-identical raster output.

Numbers follow the same algorithm on both sides. The C `nsvg__atof` does not
use `strtod`; it rolls a locale-independent parser that scans the integer and
fractional digit sequences with `strtoll`, scans an optional exponent with
`strtol`, scales the fraction and exponent in `double` via `pow(10.0, ...)`,
and returns `res * sign` (cast to `float` by callers). The Rust `atof` mirrors
that structure directly (`scan_i64` in `u128`/`i64` with saturation, `f64`
arithmetic using `10.0_f64.powf(...)`, cast to `f32` by callers), so results
match bit for bit except where platform `long` width or `libm` `pow` rounding
could differ on edge inputs. This port makes no epsilon allowance: any observed
difference is a finding. On the shipped corpus (20,000 generated documents plus
the upstream examples, at 3 scales each) parse dumps and raster bytes are
bit-identical to C; if a 1-ulp case ever appears it will be minimized,
recorded in `FINDINGS.md`, and committed as `#[ignore = "finding N"]`.

## Speed

No target: `tests/speed.rs` prints an honest release-mode Rust-vs-C parse and
rasterize comparison at 3 sizes (`cargo test --release --test speed --
--nocapture`); nothing in the tree asserts on it. Representative numbers from
one run on this machine (best of 3, ms; ratios vary run to run):

| side | shapes | rust_parse | c_parse | ratio | rust_rast | c_rast | ratio |
|---|---|---:|---:|---:|---:|---:|---:|
| 96 | 400 | 0.842 | 1.015 | 0.83 | 5.418 | 4.815 | 1.13 |
| 192 | 1600 | 3.766 | 4.110 | 0.92 | 27.699 | 20.864 | 1.33 |
| 384 | 6400 | 9.731 | 11.057 | 0.88 | 111.652 | 75.793 | 1.47 |

The Rust port is broadly on par with C here. Numbers are machine- and
build-flag-dependent; the test that prints them is the source of truth.

## Lints

`cargo clippy --all-targets -- -D warnings` must pass. The library has no
`#![allow(clippy::all)]` or `#![allow(clippy::pedantic)]`, and `Cargo.toml`
has no crate-wide clippy allows. Where translated C control flow would
otherwise trigger a pedantic lint, the code is written to be warning-free, or
the lint is allowed on that single item (mostly `too_many_arguments` on
functions that keep the C signature).
