# 1750 map data

The map is built by `cargo run -p mapgen --release -- build` from three kinds of input:

| Input | File | Edited by |
|---|---|---|
| Coastlines, lakes, rivers | Natural Earth 10m (public domain), fetched by `scripts/fetch_natural_earth.sh` | never (third-party) |
| 1750 country outlines | `data/map/src/1750/borders.geojson` | hand (text editor or QGIS) |
| Province seeds | `data/map/src/1750/province_seeds.csv` | hand |
| Countries (name, color, confidence) | `data/history/1750/countries.csv` | hand |

## How it works
1. **Land** = union of Natural Earth admin-1 polygons, minus natural lakes. Reservoirs and
   lakes with a `year` after 1750 are skipped because they did not exist yet.
2. **Owners**: features in `borders.geojson` are painted **in file order; later features
   overwrite earlier ones**. Big "background" polygons (Poland, the Ottoman Balkans, Hanover)
   come first; smaller, more precise ones come after and are authoritative along the borders
   they share. Polygons may extend into the sea; the coastline comes from Natural Earth.
3. **Gap fill**: unowned land within 12 px (~0.1°) of owned land takes an adjacent owner.
   This only closes hairline slivers between hand-drawn polygons; the count is printed.
   Anything larger is a validation error.
4. **Provinces**: each owned pixel goes to the nearest seed *of the same owner* (a Voronoi
   diagram clipped to the country), with a small noise warp so borders look organic. Stray
   fragments merge into the neighbor they share the longest border with; islands and
   exclaves are kept.
5. **Borders**: pixel-edge boundaries are chained between junctions, smoothed with a moving
   average (removes the pixel staircase), lightly simplified, and written to `borders.bin`
   as segments tagged country / province / coast / river.
6. **Fields**: distance fields (to country borders, coasts, province borders) drive the
   shader's shading and highlight effects.

## Validation (fails the build)
- land with no 1750 owner after gap fill (red in `data/map/build/errors.png`)
- a seed outside the map, in water, or inside another country
- a country that owns land but has no seeds, or a province that receives no pixels
- unknown country tags, duplicate province ids

## Confidence
Every country and province carries `A` (well documented), `B` (owner right, border line
approximate) or `C` (simplified: small territories merged into an aggregate such as
"Swabian Estates", or placed roughly). The game shows B/C with "≈".
Known simplifications are listed in the `note` column of `countries.csv`.

## Editing tips
- Add a province: add a row to `province_seeds.csv` with a new id (ids are stable, never
  renumber) and a lon/lat inside its owner, then rebuild.
- Move a border: edit the polygon of the later (authoritative) feature. One feature per line
  keeps diffs readable. QGIS can open the file directly; keep the feature order.
- GPL-licensed historical maps may be used **only as a visual reference** while editing;
  never import, snap to or trace them (see `docs/data_sources.md`).
