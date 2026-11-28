# Age of Powers (working title)

A single-player grand strategy game covering 1750–1912, focused on military, economy and
diplomacy, with clean 2D graphics. Written in Rust; macOS (Apple Silicon) first.

Design and roadmap: [docs/plan.md](docs/plan.md). Data licenses: [docs/data_sources.md](docs/data_sources.md).

![1750 map overview](docs/screenshots/map_1750_overview.png)

## Status: M1 (Central Europe 1750 vertical slice)
Playable: nine 1750 states with a daily clock, economy, armies, battles, sieges, alliances,
claims, wars and peace deals, AI for every other country, and save/load. See
[docs/m1_report.md](docs/m1_report.md) for what is in it, acceptance results and known gaps.

- `crates/sim`: deterministic simulation (no IO or rendering): economy, military, diplomacy,
  war and peace, AI with explainable decisions, versioned saves.
- `crates/data`: loads and validates the CSV/TOML data into the 1750 start state.
- `crates/sim-cli`: headless campaigns, batch health checks, AI explanations, benchmarks.
- `crates/mapgen`: builds the 1750 map ([docs/map_data.md](docs/map_data.md)).
- `crates/client`: the game (eframe/egui + wgpu map renderer).

## Running
```bash
./scripts/fetch_natural_earth.sh            # ~19 MB, public domain, checksum-verified
cargo run -p mapgen --release -- build      # writes data/map/build/
cargo run -p client --release                 # choose a country on the start screen
cargo run -p client --release -- --play PRU   # or jump straight in
```

Controls: left-click selects a province or army; right-click marches the selected army;
Space pauses; 1–5 set the speed; drag / WASD / wheel / pinch move the map; F1–F4 switch
map modes; F9 opens the AI inspector.

Headless:
```bash
cargo run -p sim-cli --release -- validate
cargo run -p sim-cli --release -- run --seed 1 --years 50 --events 1
cargo run -p sim-cli --release -- batch --seeds 1..100 --years 50 --out runs/latest
cargo run -p sim-cli --release -- explain --country AUS --until 1760-01-01 --layer war
```

Automated screenshot (used for visual checks):
```bash
cargo run -p client --release -- --play PRU --run-days 365 --screenshot out.png [--view X,Y,ZOOM] [--tab wars]
cargo run -p client --release -- --observe --unpause --speed 5 --bench 5   # frame times (window must be visible)
```

## Tests
```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```
The WGSL shader is parsed and validated by naga in `cargo test`, so shader errors fail
tests rather than crashing at startup.
