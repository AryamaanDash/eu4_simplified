//! Loads the map build outputs produced by `mapgen build`.

use std::path::Path;

#[derive(Clone, Debug)]
pub struct ProvinceInfo {
    pub id: u16,
    pub code: String,
    pub name: String,
    pub country: String,
    pub pixels: u32,
    pub centroid: [f32; 2],
    pub neighbors: Vec<u16>,
}

pub struct MapData {
    pub width: u32,
    pub height: u32,
    /// Row-major province IDs; 0 = sea / no data.
    pub ids: Vec<u16>,
    /// Indexed by province ID (index 0 is a placeholder for "no province").
    pub provinces: Vec<Option<ProvinceInfo>>,
    /// Distinct country names, indexed by country index.
    pub countries: Vec<String>,
    /// Country index per province ID (0 for missing).
    pub country_of: Vec<u16>,
}

impl MapData {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let png = dir.join("province_ids.png");
        let img = image::open(&png)
            .map_err(|e| {
                format!(
                    "{}: {e}\nRun `cargo run -p mapgen --release -- build` first.",
                    png.display()
                )
            })?
            .to_rgb8();
        let (width, height) = img.dimensions();
        let ids: Vec<u16> = img
            .as_raw()
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| p[0] as u16 | ((p[1] as u16) << 8))
            .collect();
        let max_id = ids.iter().copied().max().unwrap_or(0) as usize;

        let csv_path = dir.join("provinces.csv");
        let csv = std::fs::read_to_string(&csv_path)
            .map_err(|e| format!("{}: {e}", csv_path.display()))?;
        let mut provinces: Vec<Option<ProvinceInfo>> = vec![None; max_id + 1];
        for (line_no, line) in csv.lines().enumerate().skip(1) {
            let f = split_csv(line);
            let err = |what: &str| format!("{}:{}: bad {what}", csv_path.display(), line_no + 1);
            if f.len() < 9 {
                return Err(err("column count"));
            }
            let id: u16 = f[0].parse().map_err(|_| err("id"))?;
            let info = ProvinceInfo {
                id,
                code: f[1].clone(),
                name: f[2].clone(),
                country: f[3].clone(),
                pixels: f[5].parse().map_err(|_| err("pixels"))?,
                centroid: [
                    f[6].parse().map_err(|_| err("cx"))?,
                    f[7].parse().map_err(|_| err("cy"))?,
                ],
                neighbors: Vec::new(),
            };
            let slot = provinces
                .get_mut(id as usize)
                .ok_or_else(|| err("id (not in raster)"))?;
            *slot = Some(info);
        }

        let adj_path = dir.join("adjacency.csv");
        let adj = std::fs::read_to_string(&adj_path)
            .map_err(|e| format!("{}: {e}", adj_path.display()))?;
        for line in adj.lines().skip(1) {
            let mut it = line.split(',');
            let (Some(a), Some(b)) = (it.next(), it.next()) else {
                continue;
            };
            let (Ok(a), Ok(b)) = (a.parse::<u16>(), b.parse::<u16>()) else {
                continue;
            };
            for (x, y) in [(a, b), (b, a)] {
                if let Some(Some(p)) = provinces.get_mut(x as usize) {
                    p.neighbors.push(y);
                }
            }
        }

        let mut countries: Vec<String> = Vec::new();
        let mut country_of = vec![0u16; max_id + 1];
        for p in provinces.iter().flatten() {
            let idx = match countries.iter().position(|c| *c == p.country) {
                Some(i) => i,
                None => {
                    countries.push(p.country.clone());
                    countries.len() - 1
                }
            };
            country_of[p.id as usize] = idx as u16;
        }

        Ok(Self {
            width,
            height,
            ids,
            provinces,
            countries,
            country_of,
        })
    }

    pub fn province_at(&self, x: f32, y: f32) -> Option<&ProvinceInfo> {
        if x < 0.0 || y < 0.0 || x >= self.width as f32 || y >= self.height as f32 {
            return None;
        }
        let id = self.ids[y as usize * self.width as usize + x as usize];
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
    use super::split_csv;

    #[test]
    fn csv_quotes() {
        assert_eq!(
            split_csv(r#"1,"a, b","say ""hi""",x"#),
            vec!["1", "a, b", r#"say "hi""#, "x"]
        );
    }
}
