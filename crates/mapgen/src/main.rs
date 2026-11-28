//! `mapgen build` — rasterize Natural Earth admin-1 polygons inside a bounding box.
//!
//! M0 spike: provinces are raw admin-1 units. M1 replaces this with the authored
//! `province_def.csv` (merges/splits) described in the plan.

use mapgen::{adjacency, encode_rgb, province_stats, BBox, IdRaster, Projection};
use shapefile::dbase::{FieldValue, Record};
use shapefile::{Polygon, Reader};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

const DEFAULT_SRC: &str =
    "data/map/src/natural_earth/ne_10m_admin_1_states_provinces/ne_10m_admin_1_states_provinces.shp";
const DEFAULT_OUT: &str = "data/map/build";
/// Central Europe slice.
const DEFAULT_BBOX: BBox = BBox {
    lon_min: 4.0,
    lat_min: 44.0,
    lon_max: 28.0,
    lat_max: 58.0,
};
const TINY_PROVINCE_PX: u32 = 40;

struct Args {
    src: PathBuf,
    out: PathBuf,
    bbox: BBox,
    ppd: f64,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    match it.next().as_deref() {
        Some("build") => {}
        _ => return Err(usage()),
    }
    let mut a = Args {
        src: DEFAULT_SRC.into(),
        out: DEFAULT_OUT.into(),
        bbox: DEFAULT_BBOX,
        ppd: 100.0,
    };
    while let Some(flag) = it.next() {
        let val = it
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--src" => a.src = val.into(),
            "--out" => a.out = val.into(),
            "--ppd" => a.ppd = val.parse().map_err(|e| format!("--ppd: {e}"))?,
            "--bbox" => {
                let v: Vec<f64> = val
                    .split(',')
                    .map(|s| s.trim().parse::<f64>())
                    .collect::<Result<_, _>>()
                    .map_err(|e| format!("--bbox: {e}"))?;
                if v.len() != 4 {
                    return Err("--bbox needs lon_min,lat_min,lon_max,lat_max".into());
                }
                a.bbox = BBox {
                    lon_min: v[0],
                    lat_min: v[1],
                    lon_max: v[2],
                    lat_max: v[3],
                };
            }
            _ => return Err(format!("unknown flag {flag}\n{}", usage())),
        }
    }
    Ok(a)
}

fn usage() -> String {
    "usage: mapgen build [--src FILE.shp] [--out DIR] [--bbox lon_min,lat_min,lon_max,lat_max] [--ppd PIXELS_PER_DEGREE]"
        .into()
}

fn text(rec: &Record, field: &str) -> String {
    match rec.get(field) {
        Some(FieldValue::Character(Some(s))) => s.trim().to_string(),
        _ => String::new(),
    }
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

struct Source {
    code: String,
    name: String,
    country: String,
    iso_a2: String,
    rings: Vec<Vec<(f64, f64)>>,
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
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> Result<(), Box<dyn std::error::Error>> {
    let proj = Projection::new(args.bbox, args.ppd);
    let mut reader = Reader::from_path(&args.src).map_err(|e| {
        format!(
            "{}: {e} (run scripts/fetch_natural_earth.sh first)",
            args.src.display()
        )
    })?;

    let mut sources: Vec<Source> = Vec::new();
    for item in reader.iter_shapes_and_records_as::<Polygon, Record>() {
        let (shape, rec) = item?;
        let mut bb = BBox {
            lon_min: f64::MAX,
            lat_min: f64::MAX,
            lon_max: f64::MIN,
            lat_max: f64::MIN,
        };
        for ring in shape.rings() {
            for p in ring.points() {
                bb.lon_min = bb.lon_min.min(p.x);
                bb.lon_max = bb.lon_max.max(p.x);
                bb.lat_min = bb.lat_min.min(p.y);
                bb.lat_max = bb.lat_max.max(p.y);
            }
        }
        if !bb.intersects(&args.bbox) {
            continue;
        }
        let rings = shape
            .rings()
            .iter()
            .map(|r| r.points().iter().map(|p| proj.project(p.x, p.y)).collect())
            .collect();
        sources.push(Source {
            code: text(&rec, "adm1_code"),
            name: text(&rec, "name"),
            country: text(&rec, "admin"),
            iso_a2: text(&rec, "iso_a2"),
            rings,
        });
    }
    // Stable, data-derived ID order for the spike.
    sources.sort_by(|a, b| a.code.cmp(&b.code));
    if sources.len() >= u16::MAX as usize {
        return Err("too many provinces for u16 IDs".into());
    }

    let mut raster = IdRaster::new(proj.width, proj.height);
    for (i, s) in sources.iter().enumerate() {
        raster.fill_polygon(&s.rings, (i + 1) as u16);
    }
    let max_id = sources.len() as u16;
    let stats = province_stats(&raster, max_id);
    let adj = adjacency(&raster, 2);

    // Drop provinces that ended up with no pixels inside the bbox.
    let present: Vec<usize> = (1..=sources.len())
        .filter(|&i| stats[i].pixels > 0)
        .collect();

    std::fs::create_dir_all(&args.out)?;
    let png = args.out.join("province_ids.png");
    image::save_buffer(
        &png,
        &encode_rgb(&raster),
        proj.width,
        proj.height,
        image::ExtendedColorType::Rgb8,
    )?;

    let mut csv = String::from("id,adm1_code,name,country,iso_a2,pixels,cx,cy,components\n");
    for &i in &present {
        let s = &sources[i - 1];
        let st = &stats[i];
        writeln!(
            csv,
            "{i},{},{},{},{},{},{:.1},{:.1},{}",
            csv_field(&s.code),
            csv_field(&s.name),
            csv_field(&s.country),
            csv_field(&s.iso_a2),
            st.pixels,
            st.cx,
            st.cy,
            st.components
        )?;
    }
    std::fs::write(args.out.join("provinces.csv"), csv)?;

    let mut adj_csv = String::from("a,b,shared_px\n");
    for ((a, b), n) in &adj {
        writeln!(adj_csv, "{a},{b},{n}")?;
    }
    std::fs::write(args.out.join("adjacency.csv"), adj_csv)?;

    let b = args.bbox;
    std::fs::write(
        args.out.join("map.toml"),
        format!(
            "# Generated by mapgen. Do not edit.\nprojection = \"miller\"\nwidth = {}\nheight = {}\nppd = {}\nbbox = [{}, {}, {}, {}]\nprovinces = {}\n",
            proj.width, proj.height, args.ppd, b.lon_min, b.lat_min, b.lon_max, b.lat_max, present.len()
        ),
    )?;

    // Checks (warnings only in M0; `mapgen check` will fail CI from M1).
    let mut neighbors = vec![0u32; sources.len() + 1];
    for (a, b) in adj.keys() {
        neighbors[*a as usize] += 1;
        neighbors[*b as usize] += 1;
    }
    let tiny: Vec<_> = present
        .iter()
        .filter(|&&i| stats[i].pixels < TINY_PROVINCE_PX)
        .collect();
    let exclaves: Vec<_> = present
        .iter()
        .filter(|&&i| stats[i].components > 1)
        .collect();
    let isolated: Vec<_> = present.iter().filter(|&&i| neighbors[i] == 0).collect();

    println!(
        "raster      {}x{} px ({} px/deg)",
        proj.width, proj.height, args.ppd
    );
    println!("provinces   {}", present.len());
    println!("adjacencies {}", adj.len());
    println!("warnings:");
    let name = |i: usize| format!("{} ({})", sources[i - 1].name, sources[i - 1].code);
    println!("  tiny (<{TINY_PROVINCE_PX} px): {}", tiny.len());
    for &&i in tiny.iter().take(10) {
        println!("    {} {} px", name(i), stats[i].pixels);
    }
    println!("  non-contiguous: {}", exclaves.len());
    println!("  no neighbors:   {}", isolated.len());
    for &&i in isolated.iter().take(10) {
        println!("    {}", name(i));
    }
    println!("wrote {}", args.out.display());
    Ok(())
}
