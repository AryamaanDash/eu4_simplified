//! Map modes build the palette texture: 3 rows x province count, RGBA.
//! Row 0: fill color. Row 1: owner index + 1 (unused by the shader for now).
//! Row 2: occupier color, alpha 255 when the province is occupied (drawn as stripes).

use super::data::MapData;
use crate::game::Game;
use sim::ids::CountryId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapMode {
    Political,
    Diplomatic,
    Military,
    Provinces,
}

impl MapMode {
    pub const ALL: [MapMode; 4] = [
        MapMode::Political,
        MapMode::Diplomatic,
        MapMode::Military,
        MapMode::Provinces,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MapMode::Political => "Political",
            MapMode::Diplomatic => "Diplomatic",
            MapMode::Military => "Military",
            MapMode::Provinces => "Provinces",
        }
    }
}

pub const PALETTE_ROWS: u32 = 3;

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

pub fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    [0, 1, 2].map(|i| (a[i] as f32 * (1.0 - t) + b[i] as f32 * t).round() as u8)
}

const GREY: [u8; 3] = [138, 143, 150];

/// Country color as shown on the political map: inactive (scenery) countries are muted.
pub fn display_color(game: &Game, c: CountryId) -> [u8; 3] {
    let color = game.sim.defs.country(c).color;
    if game.sim.world.country(c).active {
        color
    } else {
        mix(color, GREY, 0.45)
    }
}

fn diplomatic_color(game: &Game, me: CountryId, c: CountryId) -> [u8; 3] {
    let w = &game.sim.world;
    if c == me {
        [216, 177, 90]
    } else if !w.country(c).active {
        [104, 110, 118]
    } else if w.hostile(me, c) {
        [209, 96, 90]
    } else if w.relations.allied(me, c) {
        [111, 191, 122]
    } else if w.relations.rivals.contains(&(me, c)) || w.relations.rivals.contains(&(c, me)) {
        [224, 149, 79]
    } else if w.relations.truce(me, c).is_some_and(|d| d > w.date) {
        [138, 160, 184]
    } else {
        [185, 179, 167]
    }
}

pub fn build_palette(
    map: &MapData,
    game: &Game,
    mode: MapMode,
    focus: Option<CountryId>,
) -> Vec<u8> {
    let n = map.palette_len() as usize;
    let mut out = vec![0u8; n * 4 * PALETTE_ROWS as usize];
    let w = &game.sim.world;
    for (id, slot) in map.provinces.iter().enumerate() {
        if slot.is_none() {
            continue;
        }
        let Some(p) = game.by_map_id.get(id).copied().flatten() else {
            continue;
        };
        let prov = w.province(p);
        let Some(owner) = prov.owner else { continue };
        let jitter = 1.0 + (unit(hash(&(id as u32).to_le_bytes(), 2), 0) - 0.5) * 0.05;
        let rgb = match mode {
            MapMode::Political => scale(display_color(game, owner), jitter),
            MapMode::Diplomatic => match focus {
                Some(me) => diplomatic_color(game, me, owner),
                None => scale(display_color(game, owner), jitter),
            },
            MapMode::Military => {
                let base = mix(display_color(game, owner), GREY, 0.55);
                let base = scale(base, 1.0 - 0.16 * prov.fort as f32);
                if prov.siege.is_some() {
                    mix(base, [220, 80, 60], 0.35)
                } else {
                    base
                }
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
        let o = owner.0 + 1;
        out[row1..row1 + 4].copy_from_slice(&[(o & 0xff) as u8, (o >> 8) as u8, 0, 255]);
        if let Some(ctl) = prov.controller.filter(|&ctl| ctl != owner) {
            let c = display_color(game, ctl);
            let row2 = (2 * n + id) * 4;
            out[row2..row2 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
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

    #[test]
    fn mix_endpoints() {
        assert_eq!(mix([0, 0, 0], [200, 100, 50], 0.0), [0, 0, 0]);
        assert_eq!(mix([0, 0, 0], [200, 100, 50], 1.0), [200, 100, 50]);
    }
}
