# Age of Powers (working title)

A single-player grand strategy game covering 1750–1912, focused on military, economy and
diplomacy, with clean 2D graphics. Written in Rust; macOS (Apple Silicon) first.

Design and roadmap: [docs/plan.md](docs/plan.md). Data licenses: [docs/data_sources.md](docs/data_sources.md).

![1750 map overview](docs/screenshots/map_1750_overview.png)

## Status: M0 (skeleton and map spike) + 1750 map
- `crates/sim`: deterministic core (IDs, 365-day calendar, stream-split ChaCha8 RNG).
- `crates/mapgen`: builds the 1750 Central Europe map: hand-authored borders and province
  seeds on Natural Earth coastlines, lakes and rivers → province raster, distance fields,
  smoothed vector borders, adjacency, label placement, with validation. See
  [docs/map_data.md](docs/map_data.md).
- `crates/client`: eframe/egui app with a wgpu map renderer (raster fill + instanced
  anti-aliased vector borders), ocean shading, rivers, graticule, rotated country labels,
  province labels, dark UI theme, pan/zoom, hover and selection.
- `crates/data`, `crates/sim-cli`: stubs for M1.

## Running
```bash
./scripts/fetch_natural_earth.sh            # ~19 MB, public domain, checksum-verified
cargo run -p mapgen --release -- build      # writes data/map/build/
cargo run -p client --release
```

Controls: drag or WASD/arrows to pan; mouse wheel or pinch to zoom; two-finger trackpad
scroll pans; click to select; right-click to deselect; `1`/`2` switch map modes.

Automated screenshot (used for visual checks):
```bash
cargo run -p client --release -- --screenshot out.png --frames 60 [--view X,Y,ZOOM] [--select ID]
cargo run -p client --release -- --bench 5      # prints frame-time stats (window must be visible)
```

## Tests
```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```
The WGSL shader is parsed and validated by naga in `cargo test`, so shader errors fail
tests rather than crashing at startup.
