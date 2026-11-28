//! Map modes: each builds the palette texture (2 rows × province count, RGBA).
//! Row 0 is the fill color, row 1 the owner index (r = low byte, g = high byte).

use super::data::MapData;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapMode {
    Political,
    /// Every province a distinct color (checks raster and borders).
    Provinces,
}

impl MapMode {
    pub const ALL: [MapMode; 2] = [MapMode::Political, MapMode::Provinces];

    pub fn label(self) -> &'static str {
        match self {
            MapMode::Political => "Political",
            MapMode::Provinces => "Provinces",
        }
    }
}

fn hash(s: &[u8], seed: u64) -> u64 {
    // FNV-1a, then a splitmix finalizer for better bit spread.
    let mut h = 0xcbf29ce484222325u64 ^ seed;
    for &b in s {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58476d1ce4e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d049bb133111eb);
    h ^ (h >> 31)
}

fn unit(h: u64, shift: u32) -> f32 {
    ((h >> shift) & 0xffff) as f32 / 65535.0
}

pub fn hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
    let (r, g, b) = match i as i32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8]
}

fn scale(c: [u8; 3], k: f32) -> [u8; 3] {
    c.map(|v| (v as f32 * k).round().clamp(0.0, 255.0) as u8)
}

pub fn build_palette(map: &MapData, mode: MapMode) -> Vec<u8> {
    let n = map.palette_len() as usize;
    let mut out = vec![0u8; n * 8];
    for id in 0..n {
        let Some(p) = &map.provinces[id] else {
            continue;
        };
        let rgb = match mode {
            MapMode::Political => {
                // Very subtle per-province variation keeps large countries from looking flat.
                let jitter = 1.0 + (unit(hash(&(id as u32).to_le_bytes(), 2), 0) - 0.5) * 0.05;
                scale(map.countries[p.owner as usize].color, jitter)
            }
            MapMode::Provinces => {
                let h = hash(&(id as u32).to_le_bytes(), 3);
                hsv(
                    unit(h, 0),
                    0.35 + unit(h, 16) * 0.3,
                    0.65 + unit(h, 32) * 0.3,
                )
            }
        };
        out[id * 4..id * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        let row1 = (n + id) * 4;
        // Owner index + 1 so that 0 always means "water".
        let o = p.owner + 1;
        out[row1..row1 + 4].copy_from_slice(&[(o & 0xff) as u8, (o >> 8) as u8, 0, 255]);
    }
    out
}

/// Relative luminance (0..1) of an sRGB color, for choosing label contrast.
pub fn luminance(c: [u8; 3]) -> f32 {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_primaries() {
        assert_eq!(hsv(0.0, 1.0, 1.0), [255, 0, 0]);
        assert_eq!(hsv(1.0 / 3.0, 1.0, 1.0), [0, 255, 0]);
        assert_eq!(hsv(0.5, 0.0, 0.5), [127, 127, 127]);
    }

    #[test]
    fn luminance_extremes() {
        assert!(luminance([0, 0, 0]) < 0.001);
        assert!(luminance([255, 255, 255]) > 0.999);
    }
}
