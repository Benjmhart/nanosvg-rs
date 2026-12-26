# nanosvg-rs

Safe Rust port of [nanosvg](https://github.com/memononen/nanosvg), Mikko
Mononen's single-header SVG parser and scanline rasterizer, used by many game
engines and GUI toolkits to load icons.

The port parses SVG documents into cubic-bezier shapes with their paints,
gradients and stroke settings, and rasterizes them to anti-aliased RGBA output
at any scale or offset. The library has `#![forbid(unsafe_code)]`, never panics
on any input, has no dependencies, and never reaches crates.io or the network.

It is a line-for-line transliteration of the unmodified upstream C sources
(`nanosvg.h`, `nanosvgrast.h`, kept unmodified in `upstream/`), so every
behaviour can be checked differentially against the C implementation. Upstream
credit: Mikko Mononen and contributors; see `LICENSE` and `UPSTREAM.md`.

## Features

- `c-oracle` (default): `build.rs` compiles the upstream C sources with the
  system C compiler (`gcc`, or `$CC`) and system headers only — no vendored
  headers, no shims — into a static library used only by the integration
  tests as the differential-test oracle. The safe Rust library itself never
  links to C.
- Users who do not want gcc at build time use `default-features = false`;
  then the library builds with the stable Rust toolchain alone and the
  differential-test files are cfg-gated out and left out — they are not built
  or run without the `c-oracle` feature (the crate has no other features).

## API

```rust
use nanosvg_rs::{parse, parse_file, duplicate_path, Rasterizer, RasterError};

let svg = b"<svg width=\"20\" height=\"20\"><rect x=\"0\" y=\"0\" width=\"10\" height=\"10\" fill=\"red\"/></svg>";
let image = parse(svg, "px", 96.0);   // never panics; stops at the first NUL byte

// Thin wrapper around std::fs::read + parse, like the C nsvgParseFromFile.
let image = parse_file("icon.svg", "px", 96.0)?;

let path2 = duplicate_path(&image.shapes[0].paths[0]);

let mut rasterizer = Rasterizer::new();
let mut dst = vec![0u8; w * h * 4];
rasterizer.rasterize(&image, 0.0, 0.0, 1.0, &mut dst, w, h, w * 4)
    .map_err(|e| match e { RasterError::InvalidTarget => ..., ... })?;
```

`parse` returns an [`Image`] mirroring the C `NSVGimage` (shapes, paths with
cubic-bezier points, paints, gradients, stroke settings, bounds, ids).
`duplicate_path` corresponds to the C `nsvgDuplicatePath`. `nsvgParseFromFile`
may be a thin wrapper; `parse_file` is exactly that.

## Scope

In scope: `nsvgParse` (all elements, attributes, style, units, transforms,
gradients, paths, the C's dpi and unit handling) giving the same `NSVGimage`
as C; `nsvgRasterize` (anti-aliased RGBA output at any scale/offset);
`nsvgDuplicatePath`. Out of scope: anything C does not do — no text, no
filters, no CSS beyond what nanosvg itself parses.

## Testing

The crate is tested differentially against the unmodified upstream C oracle:

- `tests/differential.rs` — all upstream `example/*.svg` documents: parse
  field-by-field and raster byte-identical at 3 scales; plus style and
  gradient-stop edge cases.
- `tests/corpus.rs` — a fixed-seed generator of at least 20,000 SVG-ish
  documents (every element and attribute nanosvg parses, upper/lower path
  commands with implicit repeats and arcs, signed numbers with exponents and
  missing leading zeros, units, transform lists, style attributes, gradient
  `href` chains, invalid XML, NUL, CRLF, unterminated tags/comments/CDATA)
  and truncated/bit-flipped variants; each parsed and rasterized against C.
  Seed is printed on failure.
- `tests/robustness.rs` — random bytes and malformed public `Image` values:
  no panics in debug or release.
- `tests/bounded_work.rs` — near-linear time on adversarial inputs (many
  shapes, very long paths, deeply nested groups, many gradient stops, many
  path commands; a large image with few shapes): `t(8n) <= 32 t(n)`, ratios
  printed.
- `tests/limits.rs` — huge dimensions, coordinates and scales are capped or
  rejected (`RasterError::TooLarge` / `InvalidTransform`); no panics.
- `tests/speed.rs` — prints an honest release-mode Rust-vs-C speed table
  (parse and rasterize, 3 sizes); no target, no assertion.

If gcc or the oracle is unavailable, the differential tests fail — there are
no silent skips. Unfixable divergences are minimized, committed as ignored
regression tests, and written up in `FINDINGS.md` with input hex and Rust vs
C output.

See `PORTING.md` for the C-to-Rust mapping, resource limits and the speed
table. See `FINDINGS.md` for recorded divergences. See `UPSTREAM.md` for the
upstream source location, commit and licence.

## How this port was made

AI coding agents wrote this port: free hosted models did the port and its fixes, and Claude reviewed it over two
rounds: no `unsafe` in the library, the parsed image and the rasterized RGBA bytes compared byte for byte against the
unmodified C original (vendored in `upstream/`) at 3 scales on the upstream examples and 20,000 fixed-seed generated,
truncated and bit-flipped documents, deliberate parser and rasterizer mutations caught, bounded work on adversarial
inputs, clippy clean. Issues and corrections are welcome.

## Licence

zlib for the port (see `LICENSE`). This port credits Mikko Mononen and the
upstream contributors. The unmodified C sources in `upstream/` keep their
original zlib notice (Copyright (c) 2013-14 Mikko Mononen).
