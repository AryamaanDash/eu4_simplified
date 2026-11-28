//! Loads the map build outputs produced by `mapgen build`.

use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct ProvinceInfo {
    pub id: u16,
    pub name: String,
    /// Index into `MapData::countries`.
    pub owner: u16,
    pub pixels: u32,
    pub centroid: [f32; 2],
    /// Label anchor (pole of inaccessibility) and its clearance radius in map px.
    pub label: [f32; 2],
    pub label_r: f32,
    pub confidence: String,
    pub neighbors: Vec<u16>,
}

#[derive(Clone, Debug)]
pub struct CountryInfo {
    pub tag: String,
    pub name: String,
    pub color: [u8; 3],
    pub slice: bool,
    pub confidence: String,
    pub provinces: u32,
    pub label: [f32; 2],
    pub label_angle: f32,
    pub label_len: f32,
    pub label_r: f32,
}

/// Map georeference (Miller projection) for the graticule.
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    pub lon_min: f32,
    pub lat_max: f32,
    pub ppd: f32,
}

/// One border or river segment in map pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Segment {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub kind: u32,
}

pub struct MapData {
    pub width: u32,
    pub height: u32,
    pub geo: Geo,
    /// Row-major province IDs; 0 = water / no data.
    pub ids: Vec<u16>,
    /// RGBA distance fields (see mapgen).
    pub fields: Vec<u8>,
    pub segments: Vec<Segment>,
    /// Indexed by province ID (index 0 is unused).
    pub provinces: Vec<Option<ProvinceInfo>>,
    pub countries: Vec<CountryInfo>,
}

fn read(dir: &Path, name: &str) -> Result<String, String> {
    let p = dir.join(name);
    std::fs::read_to_string(&p).map_err(|e| {
        format!(
            "{}: {e}\nRun `cargo run -p mapgen --release -- build` first.",
            p.display()
        )
    })
}

fn rows(text: &str) -> Vec<BTreeMap<String, String>> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next().map(split_csv).unwrap_or_default();
    lines
        .map(|l| header.iter().cloned().zip(split_csv(l)).collect())
        .collect()
}

fn num<T: std::str::FromStr>(
    r: &BTreeMap<String, String>,
    k: &str,
    file: &str,
) -> Result<T, String> {
    r.get(k)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("{file}: bad or missing `{k}` in row {r:?}"))
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

impl MapData {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let open_rgba = |name: &str| -> Result<image::RgbaImage, String> {
            let p = dir.join(name);
            Ok(image::open(&p)
                .map_err(|e| {
                    format!(
                        "{}: {e}\nRun `cargo run -p mapgen --release -- build` first.",
                        p.display()
                    )
                })?
                .to_rgba8())
        };
        let ids_img = open_rgba("province_ids.png")?;
        let (width, height) = ids_img.dimensions();
        let ids: Vec<u16> = ids_img
            .pixels()
            .map(|p| p[0] as u16 | ((p[1] as u16) << 8))
            .collect();
        let fields_img = open_rgba("fields.png")?;
        if fields_img.dimensions() != (width, height) {
            return Err("fields.png size does not match province_ids.png".into());
        }
        let fields = fields_img.into_raw();

        // map.toml (tiny hand parser: `key = value` lines).
        let meta = read(dir, "map.toml")?;
        let mut ppd = 0.0f32;
        let mut bbox = [0.0f32; 4];
        for line in meta.lines() {
            if let Some(v) = line.strip_prefix("ppd = ") {
                ppd = v.trim().parse().map_err(|_| "map.toml: bad ppd")?;
            } else if let Some(v) = line.strip_prefix("bbox = ") {
                let v: Vec<f32> = v
                    .trim_matches(|c| c == '[' || c == ']')
                    .split(',')
                    .filter_map(|s| s.trim().parse().ok())
                    .collect();
                if v.len() == 4 {
                    bbox.copy_from_slice(&v);
                }
            }
        }
        let geo = Geo {
            lon_min: bbox[0],
            lat_max: bbox[3],
            ppd,
        };

        let ctext = read(dir, "countries.csv")?;
        let mut countries = Vec::new();
        let mut tag_idx = BTreeMap::new();
        for r in rows(&ctext) {
            let f = "countries.csv";
            tag_idx.insert(r["tag"].clone(), countries.len() as u16);
            countries.push(CountryInfo {
                tag: r["tag"].clone(),
                name: r["name"].clone(),
                color: parse_hex(&r["color"])
                    .ok_or_else(|| format!("{f}: bad color {}", r["color"]))?,
                slice: r["slice"] == "1",
                confidence: r["confidence"].clone(),
                provinces: num(&r, "provinces", f)?,
                label: [num(&r, "label_x", f)?, num(&r, "label_y", f)?],
                label_angle: num(&r, "label_angle", f)?,
                label_len: num(&r, "label_len", f)?,
                label_r: num(&r, "label_r", f)?,
            });
        }

        let max_id = ids.iter().copied().max().unwrap_or(0) as usize;
        let ptext = read(dir, "provinces.csv")?;
        let mut provinces: Vec<Option<ProvinceInfo>> = Vec::new();
        for r in rows(&ptext) {
            let f = "provinces.csv";
            let id: u16 = num(&r, "id", f)?;
            let owner = *tag_idx
                .get(&r["owner"])
                .ok_or_else(|| format!("{f}: unknown owner {}", r["owner"]))?;
            if provinces.len() <= id as usize {
                provinces.resize(id as usize + 1, None);
            }
            provinces[id as usize] = Some(ProvinceInfo {
                id,
                name: r["name"].clone(),
                owner,
                pixels: num(&r, "pixels", f)?,
                centroid: [num(&r, "cx", f)?, num(&r, "cy", f)?],
                label: [num(&r, "label_x", f)?, num(&r, "label_y", f)?],
                label_r: num(&r, "label_r", f)?,
                confidence: r["confidence"].clone(),
                neighbors: Vec::new(),
            });
        }
        if provinces.len() <= max_id {
            provinces.resize(max_id + 1, None);
        }

        for line in read(dir, "adjacency.csv")?.lines().skip(1) {
            let mut it = line.split(',');
            let (Some(Ok(a)), Some(Ok(b))) = (
                it.next().map(str::parse::<u16>),
                it.next().map(str::parse::<u16>),
            ) else {
                continue;
            };
            for (x, y) in [(a, b), (b, a)] {
                if let Some(Some(p)) = provinces.get_mut(x as usize) {
                    p.neighbors.push(y);
                }
            }
        }

        let bin_path = dir.join("borders.bin");
        let bin = std::fs::read(&bin_path).map_err(|e| format!("{}: {e}", bin_path.display()))?;
        if bin.len() < 8 || &bin[..4] != b"BRD1" {
            return Err("borders.bin: bad header".into());
        }
        let n = u32::from_le_bytes([bin[4], bin[5], bin[6], bin[7]]) as usize;
        let body = &bin[8..];
        if body.len() != n * std::mem::size_of::<Segment>() {
            return Err("borders.bin: truncated".into());
        }
        let segments: Vec<Segment> = bytemuck::pod_collect_to_vec(body);

        Ok(Self {
            width,
            height,
            geo,
            ids,
            fields,
            segments,
            provinces,
            countries,
        })
    }

    pub fn province_at(&self, x: f32, y: f32) -> Option<&ProvinceInfo> {
        if x < 0.0 || y < 0.0 || x >= self.width as f32 || y >= self.height as f32 {
            return None;
        }
        let id = self.ids[y as usize * self.width as usize + x as usize];
        self.province(id)
    }

    pub fn province(&self, id: u16) -> Option<&ProvinceInfo> {
        self.provinces.get(id as usize)?.as_ref()
    }

    pub fn palette_len(&self) -> u32 {
        self.provinces.len() as u32
    }
}

/// Minimal CSV splitter supporting double-quoted fields.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_quotes() {
        assert_eq!(
            split_csv(r#"1,"a, b","say ""hi""",x"#),
            vec!["1", "a, b", r#"say "hi""#, "x"]
        );
    }

    #[test]
    fn hex_colors() {
        assert_eq!(parse_hex("#62779a"), Some([0x62, 0x77, 0x9a]));
        assert_eq!(parse_hex("62779a"), None);
    }

    #[test]
    fn segment_layout_matches_mapgen() {
        assert_eq!(std::mem::size_of::<Segment>(), 20);
    }
}
