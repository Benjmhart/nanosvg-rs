# Upstream source

This crate is a safe Rust port of nanosvg, Mikko Mononen's single-header SVG
parser and scanline rasterizer, used by game engines and GUI toolkits to load
icons.

- Upstream project: https://github.com/memononen/nanosvg
- Upstream commit: 239e102ec2c691f2902e20ace2ed36ee4a35cfe6 (2026-07-10)

The unmodified upstream files are kept in `upstream/`:

- `upstream/src/nanosvg.h` — the SVG parser (defines `NSVGimage`,
  `NSVGshape`, `NSVGpath`, `NSVGpaint`, `NSVGgradient` and `nsvgParse`).
- `upstream/src/nanosvgrast.h` — the scanline rasterizer (`nsvgRasterize`).
- `upstream/example/nano.svg`, `upstream/example/drawing.svg`,
  `upstream/example/23.svg` — the upstream example documents.
- `upstream/LICENSE.txt` — the upstream zlib licence notice.

Upstream licence: zlib. Copyright (c) 2013-14 Mikko Mononen
<memon@inside.org>. The SVG parser is based on the Anti-Grain Geometry 2.4 SVG
example (Copyright (C) 2002-2004 Maxim Shemanarev) and the arc calculation
code is based on canvg; see the headers in `upstream/src/nanosvg.h` for the
full upstream credit. This port credits Mikko Mononen and the upstream
contributors in `README.md` and `LICENSE`.

This Rust port (`src/`, `tests/`) is zlib-licensed; see `LICENSE`. The C
sources in `upstream/` remain under their original zlib notice. They are only
compiled by `build.rs` (gcc or `$CC`, system headers only, no shims) into the
static test oracle used by the differential tests when the `c-oracle`
feature is enabled; the safe Rust library never links against them.
