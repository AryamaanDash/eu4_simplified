//! Map data that depends on current ownership: border classes, the country-border
//! distance field, and country label placement. Rebuilt when ownership changes.

use super::data::{MapData, Segment};
use crate::game::Game;
use std::collections::BTreeSet;

const KIND_COUNTRY: u32 = 0;
const KIND_PROVINCE: u32 = 1;
const KIND_COAST: u32 = 2;
const KIND_RIVER: u32 = 3;

/// Owner (sim country index + 1, 0 = none) per map raster id.
fn owners(map: &MapData, game: &Game) -> Vec<u16> {
    (0..map.provinces.len())
        .map(|id| game.owner_of_map_id(id as u16).map_or(0, |c| c.0 + 1))
        .collect()
}

pub fn classify_segments(map: &MapData, game: &Game) -> Vec<Segment> {
    let own = owners(map, game);
    map.segments
        .iter()
        .map(|s| {
            let mut s = *s;
            if s.kind & 0xff == KIND_RIVER {
                return s;
            }
            let [a, b] = s.sides;
            s.kind = if a == 0 || b == 0 {
                KIND_COAST
            } else if own.get(a as usize) != own.get(b as usize) {
                KIND_COUNTRY
            } else {
                KIND_PROVINCE
            };
            s
        })
        .collect()
}

/// Copy of the static fields with the country-border distance (R) recomputed.
pub fn country_fields(map: &MapData, game: &Game) -> Vec<u8> {
    let own = owners(map, game);
    let (w, h) = (map.width as usize, map.height as usize);
    let owner_px: Vec<u16> = map
        .ids
        .iter()
        .map(|&id| own.get(id as usize).copied().unwrap_or(0))
        .collect();
    let mut edge = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let o = owner_px[i];
            if o == 0 {
                continue;
            }
            let differs = |j: usize| owner_px[j] != 0 && owner_px[j] != o;
            if (x > 0 && differs(i - 1))
                || (x + 1 < w && differs(i + 1))
                || (y > 0 && differs(i - w))
                || (y + 1 < h && differs(i + w))
            {
                edge[i] = true;
            }
        }
    }
    let d = mapgen::edt::edt(&edge, w, h);
    let mut out = map.fields.clone();
    for i in 0..w * h {
        out[i * 4] = if owner_px[i] != 0 {
            (d[i] * 8.0).round().clamp(0.0, 255.0) as u8
        } else {
            255
        };
    }
    out
}

#[derive(Clone, Debug)]
pub struct CountryLabel {
    pub name: String,
    pub color: [u8; 3],
    pub pos: [f32; 2],
    pub angle: f32,
    pub len: f32,
    pub r: f32,
}

/// Label placement for every country: the precomputed 1750 placement while a country
/// still holds exactly its 1750 provinces, otherwise a fit to its largest connected piece.
pub fn country_labels(map: &MapData, game: &Game) -> Vec<CountryLabel> {
    let own = owners(map, game);
    let defs = &game.sim.defs;
    let mut out = Vec::new();
    for (ci, cdef) in defs.countries.iter().enumerate() {
        let me = ci as u16 + 1;
        if !game.sim.world.countries[ci].alive {
            continue;
        }
        let mine: BTreeSet<u16> = (0..own.len())
            .filter(|&i| own[i] == me)
            .map(|i| i as u16)
            .collect();
        if mine.is_empty() {
            continue;
        }
        let color = super::modes::display_color(game, sim::ids::CountryId(ci as u16));
        let original = map.countries.iter().position(|c| c.tag == cdef.tag);
        let original_set: BTreeSet<u16> = match original {
            Some(oi) => map
                .provinces
                .iter()
                .flatten()
                .filter(|p| p.owner as usize == oi)
                .map(|p| p.id)
                .collect(),
            None => BTreeSet::new(),
        };
        if let (Some(oi), true) = (original, original_set == mine) {
            let c = &map.countries[oi];
            out.push(CountryLabel {
                name: cdef.name.clone(),
                color,
                pos: c.label,
                angle: c.label_angle,
                len: c.label_len,
                r: c.label_r,
            });
            continue;
        }
        // Largest connected piece by area.
        let mut seen = BTreeSet::new();
        let mut best: Vec<u16> = Vec::new();
        let mut best_px = 0u64;
        for &start in &mine {
            if seen.contains(&start) {
                continue;
            }
            let mut comp = vec![start];
            seen.insert(start);
            let mut i = 0;
            while i < comp.len() {
                if let Some(p) = map.province(comp[i]) {
                    for &n in &p.neighbors {
                        if mine.contains(&n) && seen.insert(n) {
                            comp.push(n);
                        }
                    }
                }
                i += 1;
            }
            let px: u64 = comp
                .iter()
                .filter_map(|&id| map.province(id))
                .map(|p| p.pixels as u64)
                .sum();
            if px > best_px {
                best_px = px;
                best = comp;
            }
        }
        let pieces: Vec<([f32; 2], f32)> = best
            .iter()
            .filter_map(|&id| map.province(id))
            .map(|p| (p.centroid, p.pixels as f32))
            .collect();
        let total: f32 = pieces.iter().map(|p| p.1).sum::<f32>().max(1.0);
        let mx = pieces.iter().map(|p| p.0[0] * p.1).sum::<f32>() / total;
        let my = pieces.iter().map(|p| p.0[1] * p.1).sum::<f32>() / total;
        let (mut cxx, mut cyy, mut cxy) = (0.0, 0.0, 0.0);
        for (c, wt) in &pieces {
            let (dx, dy) = (c[0] - mx, c[1] - my);
            let own_spread = wt / (4.0 * std::f32::consts::PI);
            cxx += wt * (dx * dx + own_spread);
            cyy += wt * (dy * dy + own_spread);
            cxy += wt * dx * dy;
        }
        let angle = (0.5 * (2.0 * cxy).atan2(cxx - cyy)).clamp(-0.6, 0.6);
        let (sa, ca) = angle.sin_cos();
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for (c, wt) in &pieces {
            let r = (wt / std::f32::consts::PI).sqrt();
            let t = (c[0] - mx) * ca + (c[1] - my) * sa;
            lo = lo.min(t - r);
            hi = hi.max(t + r);
        }
        let span = (hi - lo).max(1.0);
        // Snap the anchor to the nearest owned province label so it stays on land.
        let pos = best
            .iter()
            .filter_map(|&id| map.province(id))
            .map(|p| p.label)
            .min_by(|a, b| {
                let da = (a[0] - mx).powi(2) + (a[1] - my).powi(2);
                let db = (b[0] - mx).powi(2) + (b[1] - my).powi(2);
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|l| [0.5 * (l[0] + mx), 0.5 * (l[1] + my)])
            .unwrap_or([mx, my]);
        out.push(CountryLabel {
            name: cdef.name.clone(),
            color,
            pos,
            angle,
            len: span * 0.8,
            r: total / span * 0.4,
        });
    }
    out
}
