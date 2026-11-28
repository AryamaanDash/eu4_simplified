//! Offline map pipeline: source polygons → province-ID raster, metadata and adjacency.
//!
//! The raster is the source of truth for everything downstream (rendering, adjacency,
//! centroids). Computing adjacency from shared raster pixels avoids the sliver and gap
//! problems of polygon topology.

pub mod assign;
pub mod edt;
pub mod lines;

use std::collections::BTreeMap;

/// Geographic bounding box in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BBox {
    pub lon_min: f64,
    pub lat_min: f64,
    pub lon_max: f64,
    pub lat_max: f64,
}

impl BBox {
    pub fn intersects(&self, other: &BBox) -> bool {
        self.lon_min < other.lon_max
            && other.lon_min < self.lon_max
            && self.lat_min < other.lat_max
            && other.lat_min < self.lat_max
    }
}

/// Miller cylindrical projection, y in radians-equivalent units.
pub fn miller_y(lat_deg: f64) -> f64 {
    let phi = lat_deg.to_radians();
    1.25 * (std::f64::consts::FRAC_PI_4 + 0.4 * phi).tan().ln()
}

/// Maps lon/lat to raster pixel coordinates for a given bbox and resolution.
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    pub bbox: BBox,
    /// Pixels per degree of longitude.
    pub ppd: f64,
    pub width: u32,
    pub height: u32,
    y_top: f64,
    px_per_unit: f64,
}

impl Projection {
    pub fn new(bbox: BBox, ppd: f64) -> Self {
        let px_per_unit = ppd * 180.0 / std::f64::consts::PI;
        let y_top = miller_y(bbox.lat_max);
        let y_bottom = miller_y(bbox.lat_min);
        let width = ((bbox.lon_max - bbox.lon_min) * ppd).round() as u32;
        let height = ((y_top - y_bottom) * px_per_unit).round() as u32;
        Self {
            bbox,
            ppd,
            width,
            height,
            y_top,
            px_per_unit,
        }
    }

    pub fn project(&self, lon: f64, lat: f64) -> (f64, f64) {
        let x = (lon - self.bbox.lon_min) * self.ppd;
        let y = (self.y_top - miller_y(lat)) * self.px_per_unit;
        (x, y)
    }
}

/// A row-major raster of province IDs. ID 0 means "no province" (sea / outside data).
pub struct IdRaster {
    pub width: u32,
    pub height: u32,
    pub ids: Vec<u16>,
}

impl IdRaster {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            ids: vec![0; (width * height) as usize],
        }
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> u16 {
        self.ids[(y * self.width + x) as usize]
    }

    /// Fills a polygon (any number of rings, already in pixel coordinates) with `id`
    /// using the even-odd rule, sampling at pixel centers. Holes are handled because
    /// all rings contribute crossings.
    pub fn fill_polygon(&mut self, rings: &[Vec<(f64, f64)>], id: u16) {
        let mut ymin = f64::INFINITY;
        let mut ymax = f64::NEG_INFINITY;
        for ring in rings {
            for &(_, y) in ring {
                ymin = ymin.min(y);
                ymax = ymax.max(y);
            }
        }
        if !ymin.is_finite() {
            return;
        }
        let row_start = (ymin - 0.5).ceil().max(0.0) as i64;
        let row_end = ((ymax - 0.5).floor() as i64).min(self.height as i64 - 1);
        let mut xs: Vec<f64> = Vec::new();
        for row in row_start..=row_end {
            let sy = row as f64 + 0.5;
            xs.clear();
            for ring in rings {
                let n = ring.len();
                if n < 3 {
                    continue;
                }
                for i in 0..n {
                    let (x0, y0) = ring[i];
                    let (x1, y1) = ring[(i + 1) % n];
                    // Half-open rule so shared vertices are counted once.
                    if (y0 <= sy && y1 > sy) || (y1 <= sy && y0 > sy) {
                        let t = (sy - y0) / (y1 - y0);
                        xs.push(x0 + t * (x1 - x0));
                    }
                }
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            for pair in xs.as_chunks::<2>().0 {
                let c0 = (pair[0] - 0.5).ceil().max(0.0) as i64;
                let c1 = ((pair[1] - 0.5).floor() as i64).min(self.width as i64 - 1);
                let base = row as usize * self.width as usize;
                for col in c0..=c1 {
                    self.ids[base + col as usize] = id;
                }
            }
        }
    }
}

/// Per-province statistics computed from the raster.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProvinceStats {
    pub pixels: u32,
    /// Centroid in pixel coordinates.
    pub cx: f64,
    pub cy: f64,
    /// Number of 4-connected components (1 = contiguous).
    pub components: u32,
}

/// Computes pixel count, centroid and connected-component count for IDs `1..=max_id`.
pub fn province_stats(r: &IdRaster, max_id: u16) -> Vec<ProvinceStats> {
    let n = max_id as usize + 1;
    let mut sx = vec![0f64; n];
    let mut sy = vec![0f64; n];
    let mut count = vec![0u32; n];
    for y in 0..r.height {
        for x in 0..r.width {
            let id = r.get(x, y) as usize;
            count[id] += 1;
            sx[id] += x as f64 + 0.5;
            sy[id] += y as f64 + 0.5;
        }
    }
    let components = count_components(r, max_id);
    (0..n)
        .map(|i| ProvinceStats {
            pixels: count[i],
            cx: if count[i] > 0 {
                sx[i] / count[i] as f64
            } else {
                0.0
            },
            cy: if count[i] > 0 {
                sy[i] / count[i] as f64
            } else {
                0.0
            },
            components: components[i],
        })
        .collect()
}

fn count_components(r: &IdRaster, max_id: u16) -> Vec<u32> {
    let mut comps = vec![0u32; max_id as usize + 1];
    let mut seen = vec![false; r.ids.len()];
    let mut stack = Vec::new();
    let w = r.width as usize;
    let h = r.height as usize;
    for start in 0..r.ids.len() {
        if seen[start] {
            continue;
        }
        let id = r.ids[start];
        comps[id as usize] += 1;
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            let mut visit = |j: usize| {
                if !seen[j] && r.ids[j] == id {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
    }
    comps
}

/// Adjacency from 4-connected raster neighbors. Returns `(a, b) -> shared edge pixels`
/// with `a < b`, excluding ID 0. Pairs below `min_shared` are dropped.
pub fn adjacency(r: &IdRaster, min_shared: u32) -> BTreeMap<(u16, u16), u32> {
    let mut adj: BTreeMap<(u16, u16), u32> = BTreeMap::new();
    let mut add = |a: u16, b: u16| {
        if a != b && a != 0 && b != 0 {
            *adj.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    };
    for y in 0..r.height {
        for x in 0..r.width {
            let a = r.get(x, y);
            if x + 1 < r.width {
                add(a, r.get(x + 1, y));
            }
            if y + 1 < r.height {
                add(a, r.get(x, y + 1));
            }
        }
    }
    adj.retain(|_, v| *v >= min_shared);
    adj
}

/// Encodes IDs into an RGB image: R = low byte, G = high byte, B = 0.
pub fn encode_rgb(r: &IdRaster) -> Vec<u8> {
    let mut out = Vec::with_capacity(r.ids.len() * 3);
    for &id in &r.ids {
        out.extend_from_slice(&[(id & 0xff) as u8, (id >> 8) as u8, 0]);
    }
    out
}

/// Decodes an RGB image produced by [`encode_rgb`].
pub fn decode_rgb(rgb: &[u8]) -> Vec<u16> {
    rgb.as_chunks::<3>()
        .0
        .iter()
        .map(|p| p[0] as u16 | ((p[1] as u16) << 8))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<(f64, f64)> {
        vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
    }

    #[test]
    fn fills_square_exactly() {
        let mut r = IdRaster::new(10, 10);
        r.fill_polygon(&[square(2.0, 2.0, 5.0, 6.0)], 7);
        let filled = r.ids.iter().filter(|&&v| v == 7).count();
        assert_eq!(filled, 3 * 4);
        assert_eq!(r.get(2, 2), 7);
        assert_eq!(r.get(5, 2), 0);
    }

    #[test]
    fn holes_are_left_empty() {
        let mut r = IdRaster::new(10, 10);
        r.fill_polygon(&[square(0.0, 0.0, 9.0, 9.0), square(3.0, 3.0, 6.0, 6.0)], 1);
        assert_eq!(r.get(4, 4), 0);
        assert_eq!(r.get(1, 1), 1);
    }

    #[test]
    fn adjacent_squares_share_no_pixels_and_are_adjacent() {
        let mut r = IdRaster::new(10, 4);
        r.fill_polygon(&[square(0.0, 0.0, 5.0, 4.0)], 1);
        r.fill_polygon(&[square(5.0, 0.0, 10.0, 4.0)], 2);
        assert_eq!(r.ids.iter().filter(|&&v| v == 0).count(), 0, "no gaps");
        let adj = adjacency(&r, 1);
        assert_eq!(adj.get(&(1, 2)), Some(&4));
    }

    #[test]
    fn detects_exclaves() {
        let mut r = IdRaster::new(10, 3);
        r.fill_polygon(&[square(0.0, 0.0, 2.0, 3.0), square(7.0, 0.0, 9.0, 3.0)], 1);
        let stats = province_stats(&r, 1);
        assert_eq!(stats[1].components, 2);
        assert_eq!(stats[1].pixels, 12);
    }

    #[test]
    fn miller_is_monotonic_and_zero_at_equator() {
        assert!(miller_y(0.0).abs() < 1e-12);
        assert!(miller_y(50.0) > miller_y(40.0));
        let p = Projection::new(
            BBox {
                lon_min: 0.0,
                lat_min: 40.0,
                lon_max: 10.0,
                lat_max: 50.0,
            },
            10.0,
        );
        assert_eq!(p.width, 100);
        let (_, ytop) = p.project(0.0, 50.0);
        assert!(ytop.abs() < 1e-9);
    }

    #[test]
    fn rgb_roundtrip() {
        let mut r = IdRaster::new(3, 1);
        r.ids = vec![0, 513, 65535];
        assert_eq!(decode_rgb(&encode_rgb(&r)), r.ids);
    }
}
