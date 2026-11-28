//! Province assignment: each owned land pixel goes to the nearest seed of the same
//! owner (a Voronoi diagram constrained by country borders), with a small domain
//! warp so province borders look organic rather than ruler-straight.

/// A province seed in pixel coordinates.
#[derive(Clone, Debug)]
pub struct Seed {
    pub id: u16,
    pub owner: u16,
    pub x: f32,
    pub y: f32,
}

fn hash2(x: i32, y: i32, salt: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6b343)
        ^ (y as u32).wrapping_mul(0xd8163841)
        ^ salt.wrapping_mul(0xcb1ab31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0 * 2.0 - 1.0
}

/// Smooth value noise in [-1, 1].
pub fn value_noise(x: f32, y: f32, salt: u32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (tx, ty) = (x - x0, y - y0);
    let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let (ix, iy) = (x0 as i32, y0 as i32);
    let a = hash2(ix, iy, salt);
    let b = hash2(ix + 1, iy, salt);
    let c = hash2(ix, iy + 1, salt);
    let d = hash2(ix + 1, iy + 1, salt);
    let top = a + (b - a) * sx;
    let bot = c + (d - c) * sx;
    top + (bot - top) * sy
}

/// Warp amplitude and wavelength in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Warp {
    pub amplitude: f32,
    pub wavelength: f32,
}

fn warp(x: f32, y: f32, w: Warp) -> (f32, f32) {
    if w.amplitude == 0.0 {
        return (x, y);
    }
    let f = 1.0 / w.wavelength;
    let dx = value_noise(x * f, y * f, 1) + 0.5 * value_noise(x * f * 2.7, y * f * 2.7, 3);
    let dy = value_noise(x * f, y * f, 2) + 0.5 * value_noise(x * f * 2.7, y * f * 2.7, 4);
    (x + dx * w.amplitude, y + dy * w.amplitude)
}

/// Returns a province id per pixel (0 where `owner` is 0 or the owner has no seeds).
pub fn assign(owner: &[u16], w: usize, h: usize, seeds: &[Seed], warp_cfg: Warp) -> Vec<u16> {
    let max_owner = owner.iter().copied().max().unwrap_or(0) as usize;
    let mut by_owner: Vec<Vec<&Seed>> = vec![Vec::new(); max_owner + 1];
    for s in seeds {
        if (s.owner as usize) <= max_owner {
            by_owner[s.owner as usize].push(s);
        }
    }
    let mut out = vec![0u16; w * h];
    for y in 0..h {
        for x in 0..w {
            let o = owner[y * w + x] as usize;
            if o == 0 || by_owner[o].is_empty() {
                continue;
            }
            let (px, py) = warp(x as f32 + 0.5, y as f32 + 0.5, warp_cfg);
            let mut best = f32::MAX;
            let mut best_id = 0;
            for s in &by_owner[o] {
                let d = (s.x - px).powi(2) + (s.y - py).powi(2);
                if d < best {
                    best = d;
                    best_id = s.id;
                }
            }
            out[y * w + x] = best_id;
        }
    }
    out
}

/// Labels 4-connected components of equal non-zero value. Returns (component id per
/// pixel, size per component, value per component). Component ids start at 1.
pub fn components(ids: &[u16], w: usize, h: usize) -> (Vec<u32>, Vec<u32>, Vec<u16>) {
    let mut comp = vec![0u32; ids.len()];
    let mut sizes = vec![0u32];
    let mut values = vec![0u16];
    let mut stack = Vec::new();
    for start in 0..ids.len() {
        if comp[start] != 0 || ids[start] == 0 {
            continue;
        }
        let c = sizes.len() as u32;
        let v = ids[start];
        sizes.push(0);
        values.push(v);
        comp[start] = c;
        stack.push(start);
        while let Some(i) = stack.pop() {
            sizes[c as usize] += 1;
            let (x, y) = (i % w, i / w);
            let neighbors = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                (y > 0).then(|| i - w),
                (y + 1 < h).then(|| i + w),
            ];
            for j in neighbors.into_iter().flatten() {
                if comp[j] == 0 && ids[j] == v {
                    comp[j] = c;
                    stack.push(j);
                }
            }
        }
    }
    (comp, sizes, values)
}

/// Merges stray fragments (not the largest piece of their province) into the
/// same-owner neighboring province they share the longest border with. Fragments
/// with no same-owner neighbor (islands, exclaves) are kept. Returns pixels moved.
pub fn merge_fragments(
    ids: &mut [u16],
    owner_of: &dyn Fn(u16) -> u16,
    w: usize,
    h: usize,
) -> usize {
    let (comp, sizes, values) = components(ids, w, h);
    let max_id = values.iter().copied().max().unwrap_or(0) as usize;
    let mut largest = vec![0u32; max_id + 1];
    for c in 1..sizes.len() {
        let v = values[c] as usize;
        if largest[v] == 0 || sizes[c] > sizes[largest[v] as usize] {
            largest[v] = c as u32;
        }
    }
    // For each fragment, count shared edges with each other province of the same owner.
    let mut contacts: std::collections::BTreeMap<u32, std::collections::BTreeMap<u16, u32>> =
        Default::default();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let c = comp[i];
            if c == 0 || largest[values[c as usize] as usize] == c {
                continue;
            }
            let me = ids[i];
            let neighbors = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                (y > 0).then(|| i - w),
                (y + 1 < h).then(|| i + w),
            ];
            for j in neighbors.into_iter().flatten() {
                let other = ids[j];
                if other != 0 && other != me && owner_of(other) == owner_of(me) {
                    *contacts.entry(c).or_default().entry(other).or_insert(0) += 1;
                }
            }
        }
    }
    let target: std::collections::BTreeMap<u32, u16> = contacts
        .into_iter()
        .filter_map(|(c, m)| {
            m.into_iter()
                .max_by_key(|&(id, n)| (n, std::cmp::Reverse(id)))
                .map(|(id, _)| (c, id))
        })
        .collect();
    let mut moved = 0;
    for (i, id) in ids.iter_mut().enumerate() {
        if let Some(&t) = target.get(&comp[i]) {
            *id = t;
            moved += 1;
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_seed_of_same_owner_wins() {
        // Two owners side by side; owner 2's seed is closer to the left half but must
        // not take owner 1's pixels.
        let (w, h) = (10, 2);
        let owner: Vec<u16> = (0..w * h).map(|i| if i % w < 5 { 1 } else { 2 }).collect();
        let seeds = [
            Seed {
                id: 7,
                owner: 1,
                x: 0.5,
                y: 1.0,
            },
            Seed {
                id: 9,
                owner: 2,
                x: 5.5,
                y: 1.0,
            },
        ];
        let ids = assign(
            &owner,
            w,
            h,
            &seeds,
            Warp {
                amplitude: 0.0,
                wavelength: 1.0,
            },
        );
        assert!(ids[..5].iter().all(|&v| v == 7));
        assert!(ids[5..10].iter().all(|&v| v == 9));
    }

    #[test]
    fn fragments_merge_into_neighbor() {
        // Province 1 has a stray pixel inside province 2 (same owner).
        let (w, h) = (5, 3);
        let mut ids = vec![1, 1, 2, 2, 2, 1, 1, 2, 1, 2, 1, 1, 2, 2, 2];
        let moved = merge_fragments(&mut ids, &|_| 1, w, h);
        assert_eq!(moved, 1);
        assert_eq!(ids[8], 2);
    }

    #[test]
    fn island_fragments_are_kept() {
        let (w, h) = (5, 1);
        let mut ids = vec![1, 1, 0, 0, 1];
        assert_eq!(merge_fragments(&mut ids, &|_| 1, w, h), 0);
        assert_eq!(ids, vec![1, 1, 0, 0, 1]);
    }

    #[test]
    fn noise_is_bounded_and_continuous() {
        let a = value_noise(3.2, 4.7, 1);
        let b = value_noise(3.2001, 4.7, 1);
        assert!(a.abs() <= 1.0 && (a - b).abs() < 1e-2);
    }
}
