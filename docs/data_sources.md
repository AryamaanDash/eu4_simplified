# Data sources and licenses

Every third-party source the project uses is listed here with its license, how it is
used, and the date the license was last checked against the source's own page.
Only public-domain, CC0 or CC BY data is bundled with the game.

| Source | Used for | License (as stated by the source) | Bundled? | Checked |
|---|---|---|---|---|
| [Natural Earth](https://www.naturalearthdata.com/about/terms-of-use/) 10m admin-1 (v5.1.1), lakes, rivers + lake centerlines | Land mask, coastlines, lakes, rivers | Public domain: "All versions of Natural Earth raster + vector map data … are in the public domain." | Derived rasters, yes | 2026-11-27 |
| [aourednik/historical-basemaps](https://github.com/aourednik/historical-basemaps) | Visual reference only while authoring 1750 ownership (years 1715/1783/1800 exist; 1750 does not) | GPL-3.0 | **No.** Never imported, snapped to or traced | 2026-11-27 |
| [Maddison Project Database 2023](https://www.rug.nl/ggdc/historicaldevelopment/maddison/releases/maddison-project-database-2023) | Calibrating relative wealth (planned) | CC BY 4.0 (attribution required) | Derived values only | 2026-11-27 |
| [Wikidata](https://www.wikidata.org/wiki/Wikidata:Licensing) | Names, capitals, coordinates (planned) | Structured data CC0 | Yes | 2026-11-27 |
| [CShapes 2.0](https://icr.ethz.ch/data/cshapes/) | Not used (starts 1886) | CC BY-NC-SA 4.0 (non-commercial) | No | 2026-11-27 |
| HYDE 3.3 | Not used until the license is confirmed | **Unconfirmed** (not stated on the datasets page; repository record not readable by automated fetch) | No | 2026-11-27 |

| Hand-authored 1750 outlines and province seeds (`data/map/src/1750/`) | Country borders and provinces | Original work of this project | Yes | n/a |

## Rules
- Ownership facts ("Silesia was Prussian in 1750") are not copyrightable and are authored by hand.
- Geometry comes only from public-domain coastlines plus border lines we draw ourselves
  (see `docs/map_data.md`).
- Downloaded source data lives in `data/map/src/natural_earth/` (git-ignored) and is fetched by
  `scripts/fetch_natural_earth.sh`, which verifies a SHA-256 checksum.
- This is not legal advice. Re-check licenses before each release.
