//! `mapgen build`: builds the 1750 map from Natural Earth coastlines/lakes/rivers
//! (public domain) plus hand-authored 1750 borders and province seeds.
//!
//! Outputs (in `data/map/build/`):
//! - `province_ids.png`  RGB8, province id = R | G << 8 (0 = water / no data)
//! - `fields.png`        RGBA8 distance fields for shading (see `write_fields`)
//! - `borders.bin`       smoothed vector border and river segments ("BRD2": per segment
//!   4 x f32 endpoints, u32 kind, 2 x u16 province ids on either side; 0 = water)
//! - `provinces.csv`, `countries.csv`, `adjacency.csv`, `map.toml`
//! - `errors.png`        only when validation fails

use mapgen::assign::{assign, components, merge_fragments, Seed, Warp};
use mapgen::edt::edt;
use mapgen::lines::{chaikin, extract_chains, simplify, smooth_chain};
use mapgen::{adjacency, encode_rgb, BBox, IdRaster, Projection};
use shapefile::dbase::{FieldValue, Record};
use shapefile::{Reader, Shape};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Central Europe slice.
const DEFAULT_BBOX: BBox = BBox {
    lon_min: 4.0,
    lat_min: 44.0,
    lon_max: 28.0,
    lat_max: 58.0,
};
const DEFAULT_PPD: f64 = 120.0;
const NE_DIR: &str = "data/map/src/natural_earth";
const BORDERS: &str = "data/map/src/1750/borders.geojson";
const SEEDS: &str = "data/map/src/1750/province_seeds.csv";
const COUNTRIES: &str = "data/history/1750/countries.csv";

/// Segment kinds in `borders.bin` (low byte); rivers carry a weight in bits 8..16.
pub const KIND_COUNTRY: u32 = 0;
pub const KIND_PROVINCE: u32 = 1;
pub const KIND_COAST: u32 = 2;
pub const KIND_RIVER: u32 = 3;

struct Args {
    ne: PathBuf,
    out: PathBuf,
    bbox: BBox,
    ppd: f64,
    allow_errors: bool,
}

fn usage() -> String {
    "usage: mapgen build [--ne DIR] [--out DIR] [--bbox lon_min,lat_min,lon_max,lat_max] [--ppd N] [--allow-errors]"
        .into()
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    if it.next().as_deref() != Some("build") {
        return Err(usage());
    }
    let mut a = Args {
        ne: NE_DIR.into(),
        out: "data/map/build".into(),
        bbox: DEFAULT_BBOX,
        ppd: DEFAULT_PPD,
        allow_errors: false,
    };
    while let Some(flag) = it.next() {
        if flag == "--allow-errors" {
            a.allow_errors = true;
            continue;
        }
        let val = it
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--ne" => a.ne = val.into(),
            "--out" => a.out = val.into(),
            "--ppd" => a.ppd = val.parse().map_err(|e| format!("--ppd: {e}"))?,
            "--bbox" => {
                let v: Vec<f64> = val
                    .split(',')
                    .map(|s| s.trim().parse())
                    .collect::<Result<_, _>>()
                    .map_err(|e| format!("--bbox: {e}"))?;
                let [lon_min, lat_min, lon_max, lat_max] = v[..] else {
                    return Err("--bbox needs 4 numbers".into());
                };
                a.bbox = BBox {
                    lon_min,
                    lat_min,
                    lon_max,
                    lat_max,
                };
            }
            _ => return Err(format!("unknown flag {flag}\n{}", usage())),
        }
    }
    Ok(a)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

type Res<T> = Result<T, Box<dyn std::error::Error>>;
/// Shapes as lon/lat rings (polygons) or parts (polylines), with their attribute record.
type Shapes = Vec<(Vec<Vec<(f64, f64)>>, Record)>;

// ---------- input helpers ----------

fn text(rec: &Record, field: &str) -> String {
    match rec.get(field) {
        Some(FieldValue::Character(Some(s))) => s.trim().to_string(),
        _ => String::new(),
    }
}

fn number(rec: &Record, field: &str) -> f64 {
    match rec.get(field) {
        Some(FieldValue::Numeric(Some(v))) => *v,
        Some(FieldValue::Float(Some(v))) => *v as f64,
        Some(FieldValue::Double(v)) => *v,
        Some(FieldValue::Integer(v)) => *v as f64,
        _ => 0.0,
    }
}

fn shp(ne: &Path, name: &str) -> PathBuf {
    ne.join(name).join(format!("{name}.shp"))
}

fn ring_bbox(rings: &[Vec<(f64, f64)>]) -> BBox {
    let mut b = BBox {
        lon_min: f64::MAX,
        lat_min: f64::MAX,
        lon_max: f64::MIN,
        lat_max: f64::MIN,
    };
    for r in rings {
        for &(x, y) in r {
            b.lon_min = b.lon_min.min(x);
            b.lon_max = b.lon_max.max(x);
            b.lat_min = b.lat_min.min(y);
            b.lat_max = b.lat_max.max(y);
        }
    }
    b
}

/// Reads polygon shapes (lon/lat rings) with their records.
fn read_polygons(path: &Path) -> Res<Shapes> {
    let mut reader = Reader::from_path(path).map_err(|e| {
        format!(
            "{}: {e} (run scripts/fetch_natural_earth.sh)",
            path.display()
        )
    })?;
    let mut out = Vec::new();
    for item in reader.iter_shapes_and_records() {
        let (shape, rec) = item?;
        let rings: Vec<Vec<(f64, f64)>> = match shape {
            Shape::Polygon(p) => p
                .rings()
                .iter()
                .map(|r| r.points().iter().map(|p| (p.x, p.y)).collect())
                .collect(),
            Shape::PolygonZ(p) => p
                .rings()
                .iter()
                .map(|r| r.points().iter().map(|p| (p.x, p.y)).collect())
                .collect(),
            Shape::PolygonM(p) => p
                .rings()
                .iter()
                .map(|r| r.points().iter().map(|p| (p.x, p.y)).collect())
                .collect(),
            _ => continue,
        };
        out.push((rings, rec));
    }
    Ok(out)
}

fn read_polylines(path: &Path) -> Res<Shapes> {
    let mut reader = Reader::from_path(path).map_err(|e| {
        format!(
            "{}: {e} (run scripts/fetch_natural_earth.sh)",
            path.display()
        )
    })?;
    let mut out = Vec::new();
    for item in reader.iter_shapes_and_records() {
        let (shape, rec) = item?;
        let parts: Vec<Vec<(f64, f64)>> = match shape {
            Shape::Polyline(p) => p
                .parts()
                .iter()
                .map(|r| r.iter().map(|p| (p.x, p.y)).collect())
                .collect(),
            Shape::PolylineZ(p) => p
                .parts()
                .iter()
                .map(|r| r.iter().map(|p| (p.x, p.y)).collect())
                .collect(),
            Shape::PolylineM(p) => p
                .parts()
                .iter()
                .map(|r| r.iter().map(|p| (p.x, p.y)).collect())
                .collect(),
            _ => continue,
        };
        out.push((parts, rec));
    }
    Ok(out)
}

/// Minimal CSV reader (double-quoted fields supported) returning header-keyed rows.
fn read_csv(path: &str) -> Res<Vec<BTreeMap<String, String>>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = split_csv(lines.next().ok_or_else(|| format!("{path}: empty"))?);
    let mut rows = Vec::new();
    for (i, line) in lines.enumerate() {
        let f = split_csv(line);
        if f.len() != header.len() {
            return Err(format!(
                "{path}:{}: expected {} fields, got {}",
                i + 2,
                header.len(),
                f.len()
            )
            .into());
        }
        rows.push(header.iter().cloned().zip(f).collect());
    }
    Ok(rows)
}

fn split_csv(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',', false) => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

struct Country {
    tag: String,
    name: String,
    color: String,
    slice: String,
    confidence: String,
}

// ---------- main pipeline ----------

fn run(args: &Args) -> Res<bool> {
    let t0 = std::time::Instant::now();
    let proj = Projection::new(args.bbox, args.ppd);
    let (w, h) = (proj.width as usize, proj.height as usize);
    let project_rings = |rings: &[Vec<(f64, f64)>]| -> Vec<Vec<(f64, f64)>> {
        rings
            .iter()
            .map(|r| r.iter().map(|&(x, y)| proj.project(x, y)).collect())
            .collect()
    };
    let mut errors: Vec<String> = Vec::new();

    // Land mask: union of admin-1 polygons, minus natural lakes.
    let mut land = IdRaster::new(proj.width, proj.height);
    for (rings, _) in read_polygons(&shp(&args.ne, "ne_10m_admin_1_states_provinces"))? {
        if ring_bbox(&rings).intersects(&args.bbox) {
            land.fill_polygon(&project_rings(&rings), 1);
        }
    }
    let mut lakes_used = 0;
    for (rings, rec) in read_polygons(&shp(&args.ne, "ne_10m_lakes"))? {
        let class = text(&rec, "featurecla");
        let year = number(&rec, "year");
        // Reservoirs and lakes created after 1750 did not exist.
        if class.contains("Reservoir") || year > 1750.0 || !ring_bbox(&rings).intersects(&args.bbox)
        {
            continue;
        }
        land.fill_polygon(&project_rings(&rings), 0);
        lakes_used += 1;
    }

    // Countries and owner raster (paint order = file order).
    let countries: Vec<Country> = read_csv(COUNTRIES)?
        .into_iter()
        .map(|r| Country {
            tag: r["tag"].clone(),
            name: r["name"].clone(),
            color: r["color"].clone(),
            slice: r["slice"].clone(),
            confidence: r["confidence"].clone(),
        })
        .collect();
    let tag_idx: BTreeMap<&str, u16> = countries
        .iter()
        .enumerate()
        .map(|(i, c)| (c.tag.as_str(), (i + 1) as u16))
        .collect();

    let geo: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(BORDERS)?)?;
    let mut owner_r = IdRaster::new(proj.width, proj.height);
    let features = geo["features"].as_array().ok_or("borders: no features")?;
    for (i, f) in features.iter().enumerate() {
        let tag = f["properties"]["tag"].as_str().unwrap_or("");
        let Some(&idx) = tag_idx.get(tag) else {
            errors.push(format!("{BORDERS}: feature {i} has unknown tag {tag:?}"));
            continue;
        };
        let rings: Vec<Vec<(f64, f64)>> = f["geometry"]["coordinates"]
            .as_array()
            .ok_or("borders: bad geometry")?
            .iter()
            .map(|ring| {
                ring.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?)))
                    .collect()
            })
            .collect();
        owner_r.fill_polygon(&project_rings(&rings), idx);
    }
    let mut owner: Vec<u16> = owner_r
        .ids
        .iter()
        .zip(&land.ids)
        .map(|(&o, &l)| if l == 1 { o } else { 0 })
        .collect();
    let gap_filled = fill_small_gaps(&mut owner, &land.ids, w, h, GAP_FILL_PX);

    // Seeds.
    let mut seeds: Vec<Seed> = Vec::new();
    let mut seed_rows = Vec::new();
    for r in read_csv(SEEDS)? {
        let id: u16 = r["id"]
            .parse()
            .map_err(|_| format!("{SEEDS}: bad id {}", r["id"]))?;
        let Some(&o) = tag_idx.get(r["owner"].as_str()) else {
            errors.push(format!(
                "{SEEDS}: province {id} has unknown owner {}",
                r["owner"]
            ));
            continue;
        };
        let (lon, lat): (f64, f64) = (r["lon"].parse()?, r["lat"].parse()?);
        let (x, y) = proj.project(lon, lat);
        let (xi, yi) = (x as i64, y as i64);
        if xi < 0 || yi < 0 || xi >= w as i64 || yi >= h as i64 {
            errors.push(format!("province {id} {} lies outside the map", r["name"]));
        } else {
            let at = owner[yi as usize * w + xi as usize];
            if at != o {
                let found = if at == 0 {
                    "water/unowned".to_string()
                } else {
                    countries[at as usize - 1].tag.clone()
                };
                errors.push(format!(
                    "province {id} {} ({}) seed at {lon},{lat} lies in {found}",
                    r["name"], r["owner"]
                ));
            }
        }
        if seeds.iter().any(|s| s.id == id) {
            errors.push(format!("duplicate province id {id}"));
        }
        seeds.push(Seed {
            id,
            owner: o,
            x: x as f32,
            y: y as f32,
        });
        seed_rows.push(r);
    }
    let max_id = seeds.iter().map(|s| s.id).max().unwrap_or(0);
    let mut owner_of_id = vec![0u16; max_id as usize + 1];
    for s in &seeds {
        owner_of_id[s.id as usize] = s.owner;
    }

    // Province assignment.
    let mut prov = assign(
        &owner,
        w,
        h,
        &seeds,
        Warp {
            amplitude: 9.0 * args.ppd as f32 / 120.0,
            wavelength: 45.0,
        },
    );
    let moved = merge_fragments(&mut prov, &|id| owner_of_id[id as usize], w, h);

    // Validation.
    let mut unowned = 0usize;
    let mut unseeded: BTreeMap<u16, usize> = BTreeMap::new();
    let mut err_img = vec![0u8; w * h * 3];
    for i in 0..w * h {
        let shade = if land.ids[i] == 1 { 90 } else { 20 };
        err_img[i * 3..i * 3 + 3].copy_from_slice(&[shade, shade, shade]);
        if land.ids[i] == 1 && owner[i] == 0 {
            unowned += 1;
            err_img[i * 3..i * 3 + 3].copy_from_slice(&[255, 40, 40]);
        } else if owner[i] != 0 && prov[i] == 0 {
            *unseeded.entry(owner[i]).or_default() += 1;
            err_img[i * 3..i * 3 + 3].copy_from_slice(&[255, 200, 0]);
        }
    }
    if unowned > 0 {
        errors.push(format!(
            "{unowned} land pixels have no 1750 owner (red in errors.png)"
        ));
    }
    for (o, n) in &unseeded {
        errors.push(format!(
            "{} owns {n} pixels but has no province seeds",
            countries[*o as usize - 1].tag
        ));
    }
    let stats = mapgen::province_stats(
        &IdRaster {
            width: proj.width,
            height: proj.height,
            ids: prov.clone(),
        },
        max_id,
    );
    for s in &seeds {
        if stats[s.id as usize].pixels == 0 {
            errors.push(format!("province {} received no pixels", s.id));
        }
    }

    std::fs::create_dir_all(&args.out)?;
    if !errors.is_empty() {
        image::save_buffer(
            args.out.join("errors.png"),
            &err_img,
            proj.width,
            proj.height,
            image::ExtendedColorType::Rgb8,
        )?;
    } else {
        let _ = std::fs::remove_file(args.out.join("errors.png"));
    }

    // Distance fields.
    let is_owner_border =
        |i: usize, j: usize| owner[i] != 0 && owner[j] != 0 && owner[i] != owner[j];
    let mut country_edge = vec![false; w * h];
    let mut prov_edge = vec![false; w * h];
    let mut label_edge = vec![false; w * h];
    let land_mask: Vec<bool> = land.ids.iter().map(|&v| v == 1).collect();
    let sea_mask: Vec<bool> = land_mask.iter().map(|&l| !l).collect();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let nb = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                (y > 0).then(|| i - w),
                (y + 1 < h).then(|| i + w),
            ];
            for j in nb.into_iter().flatten() {
                if is_owner_border(i, j) {
                    country_edge[i] = true;
                }
                if prov[i] != prov[j] {
                    prov_edge[i] = true;
                }
                if owner[i] != owner[j] {
                    label_edge[i] = true;
                }
            }
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                label_edge[i] = true;
                prov_edge[i] = true;
            }
        }
    }
    let d_country = edt(&country_edge, w, h);
    let d_sea_to_land = edt(&land_mask, w, h);
    let d_land_to_sea = edt(&sea_mask, w, h);
    let d_prov = edt(&prov_edge, w, h);
    let d_label = edt(&label_edge, w, h);
    let q = |d: f32, scale: f32| (d * scale).round().clamp(0.0, 255.0) as u8;
    let mut fields = vec![0u8; w * h * 4];
    for i in 0..w * h {
        let is_land = land_mask[i];
        fields[i * 4] = if owner[i] != 0 {
            q(d_country[i], 8.0)
        } else {
            255
        };
        fields[i * 4 + 1] = if is_land { 0 } else { q(d_sea_to_land[i], 2.0) };
        fields[i * 4 + 2] = if is_land { q(d_land_to_sea[i], 8.0) } else { 0 };
        fields[i * 4 + 3] = q(d_prov[i], 8.0);
    }
    image::save_buffer(
        args.out.join("fields.png"),
        &fields,
        proj.width,
        proj.height,
        image::ExtendedColorType::Rgba8,
    )?;

    // Vector borders.
    let chains = extract_chains(&prov, w, h);
    // (endpoints, kind, province pair) — the pair lets the client reclassify borders
    // when ownership changes.
    let mut segs: Vec<([f32; 4], u32, [u16; 2])> = Vec::new();
    for c in &chains {
        let kind = if c.a == 0 || c.b == 0 {
            KIND_COAST
        } else if owner_of_id[c.a as usize] != owner_of_id[c.b as usize] {
            KIND_COUNTRY
        } else {
            KIND_PROVINCE
        };
        let pts = smooth_chain(c, 0.25, 3);
        push_polyline(&mut segs, &pts, c.closed, kind, [c.a, c.b]);
    }
    let mut rivers = 0;
    for (parts, rec) in read_polylines(&shp(&args.ne, "ne_10m_rivers_lake_centerlines"))? {
        if !text(&rec, "featurecla").starts_with("River") {
            continue;
        }
        let rank = number(&rec, "scalerank");
        let weight = (11.0 - rank).clamp(1.0, 9.0) as u32;
        for part in parts {
            let pts: Vec<[f32; 2]> = part
                .iter()
                .map(|&(x, y)| proj.project(x, y))
                .map(|(x, y)| [x as f32, y as f32])
                .collect();
            if !pts
                .iter()
                .any(|p| p[0] >= 0.0 && p[1] >= 0.0 && p[0] < w as f32 && p[1] < h as f32)
            {
                continue;
            }
            let pts = chaikin(&simplify(&pts, 0.4), false, 1);
            push_polyline(&mut segs, &pts, false, KIND_RIVER | (weight << 8), [0, 0]);
            rivers += 1;
        }
    }
    // Draw order: rivers, provinces, coasts, countries.
    let order = |k: u32| match k & 0xff {
        KIND_RIVER => 0,
        KIND_PROVINCE => 1,
        KIND_COAST => 2,
        _ => 3,
    };
    segs.sort_by_key(|s| order(s.1));
    let mut bin = Vec::with_capacity(8 + segs.len() * 24);
    bin.extend_from_slice(b"BRD2");
    bin.extend_from_slice(&(segs.len() as u32).to_le_bytes());
    for (p, k, pair) in &segs {
        for v in p {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        bin.extend_from_slice(&k.to_le_bytes());
        bin.extend_from_slice(&pair[0].to_le_bytes());
        bin.extend_from_slice(&pair[1].to_le_bytes());
    }
    std::fs::write(args.out.join("borders.bin"), bin)?;

    // Labels: pole of inaccessibility of each country's largest piece, oriented by PCA.
    let (comp, sizes, values) = components(&owner, w, h);
    let mut biggest = vec![0u32; countries.len() + 1];
    for c in 1..sizes.len() {
        let v = values[c] as usize;
        if biggest[v] == 0 || sizes[c] > sizes[biggest[v] as usize] {
            biggest[v] = c as u32;
        }
    }
    struct Acc {
        n: f64,
        sx: f64,
        sy: f64,
        sxx: f64,
        syy: f64,
        sxy: f64,
        pole: (usize, f32),
    }
    let mut acc: Vec<Acc> = (0..=countries.len())
        .map(|_| Acc {
            n: 0.0,
            sx: 0.0,
            sy: 0.0,
            sxx: 0.0,
            syy: 0.0,
            sxy: 0.0,
            pole: (0, -1.0),
        })
        .collect();
    for i in 0..w * h {
        let o = owner[i] as usize;
        if o == 0 || comp[i] != biggest[o] {
            continue;
        }
        let (x, y) = ((i % w) as f64, (i / w) as f64);
        let a = &mut acc[o];
        a.n += 1.0;
        a.sx += x;
        a.sy += y;
        a.sxx += x * x;
        a.syy += y * y;
        a.sxy += x * y;
        if d_label[i] > a.pole.1 {
            a.pole = (i, d_label[i]);
        }
    }
    let mut extents: Vec<Vec<f32>> = vec![Vec::new(); countries.len() + 1];
    let angles: Vec<f64> = acc
        .iter()
        .map(|a| {
            if a.n < 2.0 {
                return 0.0;
            }
            let (mx, my) = (a.sx / a.n, a.sy / a.n);
            let cxx = a.sxx / a.n - mx * mx;
            let cyy = a.syy / a.n - my * my;
            let cxy = a.sxy / a.n - mx * my;
            (0.5 * (2.0 * cxy).atan2(cxx - cyy)).clamp(-0.6, 0.6)
        })
        .collect();
    for i in 0..w * h {
        let o = owner[i] as usize;
        if o == 0 || comp[i] != biggest[o] {
            continue;
        }
        let p = acc[o].pole.0;
        let (px, py) = ((p % w) as f64, (p / w) as f64);
        let (x, y) = ((i % w) as f64, (i / w) as f64);
        let (c, s) = (angles[o].cos(), angles[o].sin());
        extents[o].push(((x - px) * c + (y - py) * s) as f32);
    }

    // Province label points: pole of each province's largest piece.
    let (pcomp, psizes, pvalues) = components(&prov, w, h);
    let mut pbig = vec![0u32; max_id as usize + 1];
    for c in 1..psizes.len() {
        let v = pvalues[c] as usize;
        if pbig[v] == 0 || psizes[c] > psizes[pbig[v] as usize] {
            pbig[v] = c as u32;
        }
    }
    let mut ppole = vec![(0usize, -1.0f32); max_id as usize + 1];
    for i in 0..w * h {
        let v = prov[i] as usize;
        if v != 0 && pcomp[i] == pbig[v] && d_prov[i] > ppole[v].1 {
            ppole[v] = (i, d_prov[i]);
        }
    }

    // Outputs.
    let raster = IdRaster {
        width: proj.width,
        height: proj.height,
        ids: prov,
    };
    image::save_buffer(
        args.out.join("province_ids.png"),
        &encode_rgb(&raster),
        proj.width,
        proj.height,
        image::ExtendedColorType::Rgb8,
    )?;
    let adj = adjacency(&raster, 2);
    let mut adj_csv = String::from("a,b,shared_px\n");
    for ((a, b), n) in &adj {
        writeln!(adj_csv, "{a},{b},{n}")?;
    }
    std::fs::write(args.out.join("adjacency.csv"), adj_csv)?;

    let mut pcsv =
        String::from("id,name,owner,pixels,cx,cy,label_x,label_y,label_r,components,confidence\n");
    for (s, r) in seeds.iter().zip(&seed_rows) {
        let st = &stats[s.id as usize];
        let (pi, pr) = ppole[s.id as usize];
        writeln!(
            pcsv,
            "{},{},{},{},{:.1},{:.1},{},{},{:.1},{},{}",
            s.id,
            csv_field(&r["name"]),
            r["owner"],
            st.pixels,
            st.cx,
            st.cy,
            pi % w,
            pi / w,
            pr,
            st.components,
            r["confidence"]
        )?;
    }
    std::fs::write(args.out.join("provinces.csv"), pcsv)?;

    let mut ccsv = String::from(
        "tag,name,color,slice,confidence,provinces,label_x,label_y,label_angle,label_len,label_r\n",
    );
    for (i, c) in countries.iter().enumerate() {
        let o = i + 1;
        let nprov = seeds.iter().filter(|s| s.owner as usize == o).count();
        let mut e = std::mem::take(&mut extents[o]);
        e.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let len = if e.len() > 20 {
            let lo = e[e.len() / 20];
            let hi = e[e.len() * 19 / 20];
            2.0 * lo.abs().min(hi.abs())
        } else {
            0.0
        };
        let (p, r) = acc[o].pole;
        writeln!(
            ccsv,
            "{},{},{},{},{},{},{},{},{:.3},{:.1},{:.1}",
            c.tag,
            csv_field(&c.name),
            c.color,
            c.slice,
            c.confidence,
            nprov,
            p % w,
            p / w,
            angles[o],
            len,
            r.max(0.0)
        )?;
    }
    std::fs::write(args.out.join("countries.csv"), ccsv)?;

    let b = args.bbox;
    std::fs::write(
        args.out.join("map.toml"),
        format!(
            "# Generated by mapgen. Do not edit.\nprojection = \"miller\"\nwidth = {}\nheight = {}\nppd = {}\nbbox = [{}, {}, {}, {}]\nprovinces = {}\ncountries = {}\n",
            proj.width, proj.height, args.ppd, b.lon_min, b.lat_min, b.lon_max, b.lat_max, seeds.len(), countries.len()
        ),
    )?;

    let exclaves = seeds
        .iter()
        .filter(|s| stats[s.id as usize].components > 1)
        .count();
    println!("raster       {w}x{h} px ({} px/deg)", args.ppd);
    println!("countries    {}", countries.len());
    println!("provinces    {}", seeds.len());
    println!("adjacencies  {}", adj.len());
    println!("lakes        {lakes_used}");
    println!("river parts  {rivers}");
    println!("segments     {}", segs.len());
    println!("fragments merged: {moved} px; multi-part provinces (islands/exclaves): {exclaves}");
    println!("sliver gap-fill: {gap_filled} px (max {GAP_FILL_PX} px from owned land)");
    println!(
        "took {:.1}s; wrote {}",
        t0.elapsed().as_secs_f32(),
        args.out.display()
    );
    if errors.is_empty() {
        println!("validation   OK");
        Ok(true)
    } else {
        println!("validation   {} error(s):", errors.len());
        for e in &errors {
            println!("  - {e}");
        }
        Ok(args.allow_errors)
    }
}

/// Hand-drawn polygons leave hairline slivers where neighbors almost meet. Unowned
/// land pixels within `max_px` of owned land take the owner of an adjacent pixel
/// (grown one ring per pass, deterministically). Larger gaps stay errors.
const GAP_FILL_PX: usize = 12;

fn fill_small_gaps(owner: &mut [u16], land: &[u16], w: usize, h: usize, max_px: usize) -> usize {
    let mut filled = 0;
    for _ in 0..max_px {
        let prev = owner.to_vec();
        let mut changed = 0;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if land[i] != 1 || prev[i] != 0 {
                    continue;
                }
                let nb = [
                    (x > 0).then(|| i - 1),
                    (x + 1 < w).then(|| i + 1),
                    (y > 0).then(|| i - w),
                    (y + 1 < h).then(|| i + w),
                ];
                if let Some(o) = nb
                    .into_iter()
                    .flatten()
                    .map(|j| prev[j])
                    .filter(|&o| o != 0)
                    .min()
                {
                    owner[i] = o;
                    changed += 1;
                }
            }
        }
        filled += changed;
        if changed == 0 {
            break;
        }
    }
    filled
}

fn push_polyline(
    segs: &mut Vec<([f32; 4], u32, [u16; 2])>,
    pts: &[[f32; 2]],
    closed: bool,
    kind: u32,
    pair: [u16; 2],
) {
    for p in pts.windows(2) {
        segs.push(([p[0][0], p[0][1], p[1][0], p[1][1]], kind, pair));
    }
    if closed && pts.len() > 2 {
        let (a, b) = (pts[pts.len() - 1], pts[0]);
        segs.push(([a[0], a[1], b[0], b[1]], kind, pair));
    }
}
