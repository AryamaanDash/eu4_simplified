//! Loads and validates the data files into sim definitions and the 1750 start state.
//!
//! Errors are collected (not fail-fast) and reported as `file:line: message`.

use serde::Deserialize;
use sim::calendar::Date;
use sim::defs::{
    CountryDef, Defines, Defs, Good, GoodDef, ProvinceDef, Terrain, TerrainDef, UnitDef, UnitKind,
};
use sim::ids::{CountryId, ProvinceId};
use sim::state::{pair, Country, Ledger, Loan, Province, Relations, World};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub struct Scenario {
    pub defs: Defs,
    pub world: World,
}

/// Paths of every input, relative to the data root (the directory holding `data/`).
pub mod files {
    pub const DEFINES: &str = "data/rules/defines.toml";
    pub const TERRAIN: &str = "data/rules/terrain.toml";
    pub const GOODS: &str = "data/rules/goods.toml";
    pub const UNITS: &str = "data/rules/units.toml";
    pub const COUNTRIES: &str = "data/history/1750/countries.csv";
    pub const PROVINCES: &str = "data/history/1750/provinces.csv";
    pub const ARMIES: &str = "data/history/1750/armies.csv";
    pub const DIPLOMACY: &str = "data/history/1750/diplomacy.csv";
    pub const SEEDS: &str = "data/map/src/1750/province_seeds.csv";
    pub const MAP_PROVINCES: &str = "data/map/build/provinces.csv";
    pub const MAP_ADJACENCY: &str = "data/map/build/adjacency.csv";
    pub const MAP_META: &str = "data/map/build/map.toml";
}

/// Walks up from the current directory to find the project root (contains `data/rules`).
pub fn find_root() -> PathBuf {
    let mut dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    loop {
        if dir.join(files::DEFINES).exists() {
            return dir;
        }
        if !dir.pop() {
            return PathBuf::from(".");
        }
    }
}

struct Errors(Vec<String>);

impl Errors {
    fn push(&mut self, file: &str, line: Option<u64>, msg: impl std::fmt::Display) {
        match line {
            Some(l) => self.0.push(format!("{file}:{l}: {msg}")),
            None => self.0.push(format!("{file}: {msg}")),
        }
    }
}

fn read(root: &Path, file: &str, errs: &mut Errors) -> Option<String> {
    match std::fs::read_to_string(root.join(file)) {
        Ok(s) => Some(s),
        Err(e) => {
            let hint = if file.starts_with("data/map/build") {
                " (run `cargo run -p mapgen --release -- build`)"
            } else {
                ""
            };
            errs.push(file, None, format!("{e}{hint}"));
            None
        }
    }
}

fn toml_file<T: for<'de> Deserialize<'de>>(
    root: &Path,
    file: &str,
    errs: &mut Errors,
) -> Option<T> {
    let text = read(root, file, errs)?;
    match toml::from_str(&text) {
        Ok(v) => Some(v),
        Err(e) => {
            errs.push(file, None, e.to_string().replace('\n', " "));
            None
        }
    }
}

/// Reads a CSV with a header row into typed records, with line numbers.
fn csv_file<T: for<'de> Deserialize<'de>>(
    root: &Path,
    file: &str,
    errs: &mut Errors,
) -> Vec<(u64, T)> {
    let Some(text) = read(root, file, errs) else {
        return Vec::new();
    };
    let mut rdr = csv::ReaderBuilder::new()
        .comment(Some(b'#'))
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let headers = match rdr.headers() {
        Ok(h) => h.clone(),
        Err(e) => {
            errs.push(file, None, e);
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for rec in rdr.records() {
        let rec = match rec {
            Ok(r) => r,
            Err(e) => {
                errs.push(
                    file,
                    e.position().map(|p| p.line()),
                    e.to_string().replace('\n', " "),
                );
                continue;
            }
        };
        let line = rec.position().map_or(0, |p| p.line());
        match rec.deserialize::<T>(Some(&headers)) {
            Ok(v) => out.push((line, v)),
            Err(e) => errs.push(file, Some(line), e.to_string().replace('\n', " ")),
        }
    }
    out
}

fn table<T: for<'de> Deserialize<'de> + Default + Clone, K: Copy>(
    root: &Path,
    file: &str,
    keys: &[(K, &str)],
    errs: &mut Errors,
) -> Vec<T> {
    let raw: Option<BTreeMap<String, T>> = toml_file(root, file, errs);
    let raw = raw.unwrap_or_default();
    for k in raw.keys() {
        if !keys.iter().any(|(_, name)| name == k) {
            errs.push(file, None, format!("unknown entry [{k}]"));
        }
    }
    keys.iter()
        .map(|(_, name)| {
            raw.get(*name).cloned().unwrap_or_else(|| {
                errs.push(file, None, format!("missing entry [{name}]"));
                T::default()
            })
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CountryRow {
    tag: String,
    name: String,
    color: String,
    slice: u8,
    confidence: String,
    capital: u16,
    treasury: f64,
    loans: u32,
    tax_efficiency: f64,
    army_mult: f64,
    discipline: f64,
    aggression: f64,
    risk: f64,
    #[allow(dead_code)]
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeedRow {
    id: u16,
    name: String,
    owner: String,
    #[allow(dead_code)]
    lon: f64,
    #[allow(dead_code)]
    lat: f64,
    #[allow(dead_code)]
    confidence: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProvinceRow {
    id: u16,
    #[allow(dead_code)]
    name: String,
    terrain: String,
    good: String,
    fort: u8,
    pop_k: f64,
    #[allow(dead_code)]
    confidence: String,
}

#[derive(Deserialize)]
struct MapProvinceRow {
    id: u16,
    cx: f64,
    cy: f64,
}

#[derive(Deserialize)]
struct AdjRow {
    a: u16,
    b: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArmyRow {
    owner: String,
    province: u16,
    name: String,
    infantry: u32,
    cavalry: u32,
    artillery: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiplomacyRow {
    kind: String,
    a: String,
    b: String,
    value: Option<f64>,
    #[allow(dead_code)]
    note: Option<String>,
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Map raster pixel -> (lon, lat) for the Miller projection used by mapgen.
fn unproject(x: f64, y: f64, lon_min: f64, lat_max: f64, ppd: f64) -> [f64; 2] {
    let ppu = ppd * 180.0 / std::f64::consts::PI;
    let y_top = 1.25
        * (std::f64::consts::FRAC_PI_4 + 0.4 * lat_max.to_radians())
            .tan()
            .ln();
    let ym = y_top - y / ppu;
    let lat = ((ym / 1.25).exp().atan() - std::f64::consts::FRAC_PI_4) / 0.4;
    [lon_min + x / ppd, lat.to_degrees()]
}

#[derive(Deserialize)]
struct MapMeta {
    ppd: f64,
    bbox: [f64; 4],
}

pub fn load(root: &Path, seed: u64) -> Result<Scenario, Vec<String>> {
    let mut errs = Errors(Vec::new());

    // Rules.
    let defines: Option<Defines> = toml_file(root, files::DEFINES, &mut errs);
    let terrain_keys: Vec<(Terrain, &str)> = Terrain::ALL.iter().map(|t| (*t, t.key())).collect();
    let terrain: Vec<TerrainDef> = table(root, files::TERRAIN, &terrain_keys, &mut errs);
    let good_keys: Vec<(Good, &str)> = Good::ALL.iter().map(|t| (*t, t.key())).collect();
    let goods: Vec<GoodDef> = table(root, files::GOODS, &good_keys, &mut errs);
    let unit_keys: Vec<(UnitKind, &str)> = UnitKind::ALL.iter().map(|t| (*t, t.key())).collect();
    let units: Vec<UnitDef> = table(root, files::UNITS, &unit_keys, &mut errs);
    for (u, (_, name)) in units.iter().zip(&unit_keys) {
        if u.cost <= 0.0 || u.upkeep <= 0.0 || u.power <= 0.0 || u.days == 0 {
            errs.push(
                files::UNITS,
                None,
                format!("[{name}] needs positive cost, upkeep, power and days"),
            );
        }
    }

    // Countries.
    let crows: Vec<(u64, CountryRow)> = csv_file(root, files::COUNTRIES, &mut errs);
    let mut tag_idx: BTreeMap<String, CountryId> = BTreeMap::new();
    for (line, r) in &crows {
        if tag_idx
            .insert(r.tag.clone(), CountryId(tag_idx.len() as u16))
            .is_some()
        {
            errs.push(
                files::COUNTRIES,
                Some(*line),
                format!("duplicate tag {}", r.tag),
            );
        }
        if !["A", "B", "C"].contains(&r.confidence.as_str()) {
            errs.push(
                files::COUNTRIES,
                Some(*line),
                "confidence must be A, B or C",
            );
        }
        if !(0.5..=1.5).contains(&r.discipline) {
            errs.push(
                files::COUNTRIES,
                Some(*line),
                "discipline must be within 0.5..1.5",
            );
        }
        if !(0.0..=1.0).contains(&r.aggression) || !(0.0..=1.0).contains(&r.risk) {
            errs.push(
                files::COUNTRIES,
                Some(*line),
                "aggression and risk must be within 0..1",
            );
        }
    }

    // Provinces: owners from the map seeds, attributes from history.
    let seeds: Vec<(u64, SeedRow)> = csv_file(root, files::SEEDS, &mut errs);
    let prows: Vec<(u64, ProvinceRow)> = csv_file(root, files::PROVINCES, &mut errs);
    let mrows: Vec<(u64, MapProvinceRow)> = csv_file(root, files::MAP_PROVINCES, &mut errs);
    let adj: Vec<(u64, AdjRow)> = csv_file(root, files::MAP_ADJACENCY, &mut errs);
    let meta: Option<MapMeta> = toml_file(root, files::MAP_META, &mut errs);

    let mut dense: BTreeMap<u16, ProvinceId> = BTreeMap::new();
    for (i, (_, s)) in seeds.iter().enumerate() {
        dense.insert(s.id, ProvinceId(i as u16));
    }
    let attrs: BTreeMap<u16, (u64, &ProvinceRow)> =
        prows.iter().map(|(l, r)| (r.id, (*l, r))).collect();
    for (line, r) in &prows {
        if !dense.contains_key(&r.id) {
            errs.push(
                files::PROVINCES,
                Some(*line),
                format!("province {} has no seed in {}", r.id, files::SEEDS),
            );
        }
    }
    let centers: BTreeMap<u16, (f64, f64)> =
        mrows.iter().map(|(_, r)| (r.id, (r.cx, r.cy))).collect();
    let (lon_min, lat_max, ppd) = meta
        .as_ref()
        .map_or((0.0, 0.0, 1.0), |m| (m.bbox[0], m.bbox[3], m.ppd));

    let mut provinces_def = Vec::new();
    let mut provinces = Vec::new();
    for (line, s) in &seeds {
        let owner = tag_idx.get(&s.owner).copied();
        if owner.is_none() {
            errs.push(
                files::SEEDS,
                Some(*line),
                format!("unknown owner {}", s.owner),
            );
        }
        let (terrain_v, good_v, fort, pop) = match attrs.get(&s.id) {
            Some((pl, r)) => {
                let t = Terrain::from_key(&r.terrain);
                let g = Good::from_key(&r.good);
                if t.is_none() {
                    errs.push(
                        files::PROVINCES,
                        Some(*pl),
                        format!("unknown terrain {}", r.terrain),
                    );
                }
                if g.is_none() {
                    errs.push(
                        files::PROVINCES,
                        Some(*pl),
                        format!("unknown good {}", r.good),
                    );
                }
                if r.fort > 3 {
                    errs.push(files::PROVINCES, Some(*pl), "fort must be 0..=3");
                }
                if r.pop_k <= 0.0 {
                    errs.push(files::PROVINCES, Some(*pl), "pop_k must be positive");
                }
                (
                    t.unwrap_or(Terrain::Plains),
                    g.unwrap_or(Good::Grain),
                    r.fort,
                    r.pop_k,
                )
            }
            None => {
                errs.push(
                    files::PROVINCES,
                    None,
                    format!("missing attributes for province {} {}", s.id, s.name),
                );
                (Terrain::Plains, Good::Grain, 0, 1.0)
            }
        };
        let lonlat = match centers.get(&s.id) {
            Some(&(x, y)) => unproject(x, y, lon_min, lat_max, ppd),
            None => {
                errs.push(
                    files::MAP_PROVINCES,
                    None,
                    format!("province {} {} missing from the map build", s.id, s.name),
                );
                [0.0, 0.0]
            }
        };
        provinces_def.push(ProvinceDef {
            map_id: s.id,
            name: s.name.clone(),
            terrain: terrain_v,
            neighbors: Vec::new(),
            lonlat,
        });
        provinces.push(Province {
            owner,
            controller: owner,
            pop_k: pop,
            good: good_v,
            fort,
            devastation: 0.0,
            siege: None,
            conquered: None,
        });
    }
    for (line, r) in &adj {
        match (dense.get(&r.a), dense.get(&r.b)) {
            (Some(&a), Some(&b)) => {
                let km = (sim::defs::haversine_km(
                    provinces_def[a.index()].lonlat,
                    provinces_def[b.index()].lonlat,
                ) * 10.0)
                    .round()
                    / 10.0;
                provinces_def[a.index()].neighbors.push((b, km));
                provinces_def[b.index()].neighbors.push((a, km));
            }
            _ => errs.push(
                files::MAP_ADJACENCY,
                Some(*line),
                format!("unknown province in pair {}-{}", r.a, r.b),
            ),
        }
    }
    for p in &mut provinces_def {
        p.neighbors.sort_by_key(|n| n.0);
        p.neighbors.dedup_by_key(|n| n.0);
    }

    // Country definitions and state.
    let mut countries_def = Vec::new();
    let mut countries = Vec::new();
    for (line, r) in &crows {
        let color = parse_hex(&r.color).unwrap_or_else(|| {
            errs.push(
                files::COUNTRIES,
                Some(*line),
                format!("bad color {}", r.color),
            );
            [128, 128, 128]
        });
        let capital = dense.get(&r.capital).copied().unwrap_or_else(|| {
            errs.push(
                files::COUNTRIES,
                Some(*line),
                format!("capital {} is not a province", r.capital),
            );
            ProvinceId(0)
        });
        let id = tag_idx[&r.tag];
        if provinces.get(capital.index()).and_then(|p| p.owner) != Some(id) {
            errs.push(
                files::COUNTRIES,
                Some(*line),
                format!("{} does not own its capital {}", r.tag, r.capital),
            );
        }
        countries_def.push(CountryDef {
            tag: r.tag.clone(),
            name: r.name.clone(),
            color,
            playable: r.slice == 1,
            capital,
            tax_efficiency: r.tax_efficiency,
            army_mult: r.army_mult,
            discipline: r.discipline,
            aggression: r.aggression,
            risk: r.risk,
        });
        countries.push(Country {
            alive: true,
            active: r.slice == 1,
            treasury: r.treasury,
            loans: Vec::new(),
            manpower: 0.0,
            stability: 0,
            war_exhaustion: 0.0,
            tax_level: 1,
            maintenance: 1.0,
            bankrupt_until: None,
            stability_recovery: Date::START,
            ledger: Ledger::default(),
        });
    }

    let (Some(defines), true) = (defines, errs.0.is_empty()) else {
        return Err(errs.0);
    };
    let defs = Defs {
        defines,
        terrain: terrain
            .try_into()
            .map_err(|_| vec!["terrain table".to_string()])?,
        goods: goods
            .try_into()
            .map_err(|_| vec!["goods table".to_string()])?,
        units: units
            .try_into()
            .map_err(|_| vec!["units table".to_string()])?,
        provinces: provinces_def,
        countries: countries_def,
    };
    let n = defs.countries.len();
    let mut world = World {
        date: Date::START,
        seed,
        player: None,
        provinces,
        countries,
        armies: BTreeMap::new(),
        next_army: 0,
        battles: Vec::new(),
        wars: Vec::new(),
        next_war: 0,
        relations: Relations::new(n),
        claims: BTreeMap::new(),
        fabrications: Vec::new(),
        recruits: Vec::new(),
        pending: Vec::new(),
        next_pending: 0,
        log: Vec::new(),
        next_log: 0,
    };

    // Starting manpower, loans and ledgers.
    for (i, (_, r)) in crows.iter().enumerate() {
        let c = CountryId(i as u16);
        world.countries[i].manpower = sim::rules::max_manpower(&defs, &world, c);
        for _ in 0..r.loans {
            let (amount, rate) = sim::rules::next_loan(&defs, &world, c);
            world.countries[i].loans.push(Loan { amount, rate });
        }
        world.countries[i].ledger.tax = sim::rules::tax_income(&defs, &world, c);
    }

    // Armies.
    for (line, r) in csv_file::<ArmyRow>(root, files::ARMIES, &mut errs) {
        let Some(&owner) = tag_idx.get(&r.owner) else {
            errs.push(
                files::ARMIES,
                Some(line),
                format!("unknown owner {}", r.owner),
            );
            continue;
        };
        let Some(&p) = dense.get(&r.province) else {
            errs.push(
                files::ARMIES,
                Some(line),
                format!("unknown province {}", r.province),
            );
            continue;
        };
        if world.province(p).owner != Some(owner) {
            errs.push(
                files::ARMIES,
                Some(line),
                format!("{} does not own province {}", r.owner, r.province),
            );
        }
        if !defs.country(owner).playable {
            errs.push(
                files::ARMIES,
                Some(line),
                format!("{} is not active in this scenario", r.owner),
            );
        }
        sim::military::spawn_army(
            &defs,
            &mut world,
            owner,
            p,
            r.name,
            [r.infantry, r.cavalry, r.artillery],
        );
    }

    // Diplomacy.
    for (line, r) in csv_file::<DiplomacyRow>(root, files::DIPLOMACY, &mut errs) {
        let Some(&a) = tag_idx.get(&r.a) else {
            errs.push(files::DIPLOMACY, Some(line), format!("unknown tag {}", r.a));
            continue;
        };
        let country_b = tag_idx.get(&r.b).copied();
        match (r.kind.as_str(), country_b) {
            ("alliance", Some(b)) => {
                world.relations.alliances.insert(pair(a, b));
            }
            ("rival", Some(b)) => {
                world.relations.rivals.insert((a, b));
            }
            ("truce", Some(b)) => match r.note.as_deref().and_then(Date::parse) {
                Some(until) => {
                    world.relations.truces.insert(pair(a, b), until);
                }
                None => errs.push(
                    files::DIPLOMACY,
                    Some(line),
                    "truce rows need the end date (YYYY-MM-DD) in `note`",
                ),
            },
            ("opinion", Some(b)) => {
                *world.relations.memory_mut(a, b) = r.value.unwrap_or(0.0);
            }
            ("claim", _) => match r.b.parse::<u16>().ok().and_then(|id| dense.get(&id)) {
                Some(&p) => {
                    world
                        .claims
                        .insert((a, p), Date::START.add_years(defs.defines.war.claim_years));
                }
                None => errs.push(
                    files::DIPLOMACY,
                    Some(line),
                    format!("claim on unknown province {}", r.b),
                ),
            },
            (k, _) => errs.push(
                files::DIPLOMACY,
                Some(line),
                format!("bad row kind={k} b={}", r.b),
            ),
        }
    }
    if !errs.0.is_empty() {
        return Err(errs.0);
    }
    Ok(Scenario { defs, world })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unproject_inverts_mapgen_projection() {
        // Top-left corner maps to (lon_min, lat_max).
        let ll = unproject(0.0, 0.0, 4.0, 58.0, 120.0);
        assert!((ll[0] - 4.0).abs() < 1e-9 && (ll[1] - 58.0).abs() < 1e-9);
        let ll = unproject(120.0, 0.0, 4.0, 58.0, 120.0);
        assert!((ll[0] - 5.0).abs() < 1e-9);
    }

    #[test]
    fn real_data_loads_and_validates() {
        let root = find_root();
        if !root.join(files::MAP_PROVINCES).exists() {
            panic!("map build missing: run scripts/fetch_natural_earth.sh and `cargo run -p mapgen --release -- build`");
        }
        let s = load(&root, 1).unwrap_or_else(|e| panic!("{}", e.join("\n")));
        assert_eq!(s.defs.provinces.len(), s.world.provinces.len());
        let pru = s.defs.country_by_tag("PRU").expect("Prussia");
        assert!(s.defs.country(pru).playable);
        assert!(s.world.armies_of(pru).count() >= 3);
        let silesia_claims = s
            .world
            .claims
            .keys()
            .filter(|(c, _)| s.defs.country(*c).tag == "AUS")
            .count();
        assert_eq!(silesia_claims, 8);
        // Every playable country's capital has neighbors (the graph is connected locally).
        for c in &s.defs.countries {
            if c.playable {
                assert!(
                    !s.defs.province(c.capital).neighbors.is_empty(),
                    "{} capital isolated",
                    c.tag
                );
            }
        }
    }
}
