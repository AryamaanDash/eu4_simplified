//! Border extraction: pixel-edge boundaries between regions → chains → simplified,
//! smoothed polylines for vector rendering.

use std::collections::HashMap;

/// A polyline between two regions `a < b` (0 = sea / no data).
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    pub a: u16,
    pub b: u16,
    pub closed: bool,
    pub pts: Vec<[f32; 2]>,
}

/// Extracts boundary chains between differing region ids. Chains break at junctions
/// (where edges of a different pair meet), so smoothing keeps junctions fixed and
/// neighboring borders stay connected.
pub fn extract_chains(ids: &[u16], w: usize, h: usize) -> Vec<Chain> {
    let vid = |x: usize, y: usize| (y * (w + 1) + x) as u32;
    let mut edges: Vec<(u32, u32, (u16, u16))> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let a = ids[y * w + x];
            if x + 1 < w {
                let b = ids[y * w + x + 1];
                if a != b {
                    edges.push((vid(x + 1, y), vid(x + 1, y + 1), (a.min(b), a.max(b))));
                }
            }
            if y + 1 < h {
                let b = ids[(y + 1) * w + x];
                if a != b {
                    edges.push((vid(x, y + 1), vid(x + 1, y + 1), (a.min(b), a.max(b))));
                }
            }
        }
    }
    let mut at: HashMap<u32, Vec<u32>> = HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        at.entry(e.0).or_default().push(i as u32);
        at.entry(e.1).or_default().push(i as u32);
    }
    let pos = |v: u32| {
        let v = v as usize;
        [(v % (w + 1)) as f32, (v / (w + 1)) as f32]
    };
    let mut used = vec![false; edges.len()];
    let mut chains = Vec::new();

    // Continue from vertex `v` along an unused edge of the same pair, if `v` is not a junction.
    let next = |v: u32, pair: (u16, u16), used: &[bool]| -> Option<u32> {
        let list = &at[&v];
        if list.len() != 2 {
            return None; // junction (3+) or checkerboard crossing (4)
        }
        list.iter()
            .copied()
            .find(|&e| !used[e as usize] && edges[e as usize].2 == pair)
    };

    // Deterministic order: iterate edges in creation order.
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let (v0, v1, pair) = edges[start];
        // Walk forward from v1.
        let mut fwd = vec![v0, v1];
        let mut cur = v1;
        while let Some(e) = next(cur, pair, &used) {
            used[e as usize] = true;
            let (a, b, _) = edges[e as usize];
            cur = if a == cur { b } else { a };
            fwd.push(cur);
        }
        let closed = cur == v0 && fwd.len() > 2;
        if !closed {
            // Walk backward from v0.
            let mut back = Vec::new();
            let mut cur = v0;
            while let Some(e) = next(cur, pair, &used) {
                used[e as usize] = true;
                let (a, b, _) = edges[e as usize];
                cur = if a == cur { b } else { a };
                back.push(cur);
            }
            back.reverse();
            back.extend(fwd);
            fwd = back;
        } else {
            fwd.pop(); // drop duplicated start vertex
        }
        chains.push(Chain {
            a: pair.0,
            b: pair.1,
            closed,
            pts: fwd.into_iter().map(pos).collect(),
        });
    }
    chains
}

fn perp_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)).sqrt();
    }
    ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len2.sqrt()
}

/// Douglas–Peucker simplification of an open polyline (endpoints kept).
pub fn simplify(pts: &[[f32; 2]], eps: f32) -> Vec<[f32; 2]> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((s, e)) = stack.pop() {
        let (mut idx, mut dmax) = (0, 0.0);
        for i in s + 1..e {
            let d = perp_dist(pts[i], pts[s], pts[e]);
            if d > dmax {
                dmax = d;
                idx = i;
            }
        }
        if dmax > eps {
            keep[idx] = true;
            stack.push((s, idx));
            stack.push((idx, e));
        }
    }
    pts.iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

/// Chaikin corner cutting. Open chains keep their endpoints fixed.
pub fn chaikin(pts: &[[f32; 2]], closed: bool, iterations: u32) -> Vec<[f32; 2]> {
    let mut cur = pts.to_vec();
    for _ in 0..iterations {
        if cur.len() < 3 {
            break;
        }
        let n = cur.len();
        let mut out = Vec::with_capacity(n * 2);
        if !closed {
            out.push(cur[0]);
        }
        let segs = if closed { n } else { n - 1 };
        for i in 0..segs {
            let p = cur[i];
            let q = cur[(i + 1) % n];
            let a = [0.75 * p[0] + 0.25 * q[0], 0.75 * p[1] + 0.25 * q[1]];
            let b = [0.25 * p[0] + 0.75 * q[0], 0.25 * p[1] + 0.75 * q[1]];
            if closed || i > 0 {
                out.push(a);
            }
            if closed || i + 1 < segs {
                out.push(b);
            }
        }
        if !closed {
            out.push(cur[n - 1]);
        }
        cur = out;
    }
    cur
}

/// Moving-average smoothing (window radius `r`, `passes` times). Open chains keep
/// their endpoints fixed and shrink the window near them so junctions stay put.
pub fn moving_average(pts: &[[f32; 2]], closed: bool, r: usize, passes: usize) -> Vec<[f32; 2]> {
    let n = pts.len();
    if n < 3 || r == 0 {
        return pts.to_vec();
    }
    let mut cur = pts.to_vec();
    for _ in 0..passes {
        let prev = cur.clone();
        for (i, out) in cur.iter_mut().enumerate() {
            let k = if closed {
                r.min((n - 1) / 2)
            } else {
                r.min(i).min(n - 1 - i)
            };
            if k == 0 {
                continue;
            }
            let (mut sx, mut sy) = (0.0f32, 0.0f32);
            for d in 0..=2 * k {
                let j = if closed {
                    (i + n + d - k) % n
                } else {
                    i + d - k
                };
                sx += prev[j][0];
                sy += prev[j][1];
            }
            let m = (2 * k + 1) as f32;
            *out = [sx / m, sy / m];
        }
    }
    cur
}

/// Turns a pixel-edge staircase into a smooth polyline: moving-average smoothing
/// (removes the stairs without zigzags), then a light Douglas–Peucker pass to cut
/// the vertex count. Closed loops are split in two for simplification.
pub fn smooth_chain(c: &Chain, eps: f32, radius: usize) -> Vec<[f32; 2]> {
    let smoothed = moving_average(&c.pts, c.closed, radius, 2);
    if !c.closed {
        return simplify(&smoothed, eps);
    }
    if smoothed.len() < 4 {
        return smoothed;
    }
    let half = smoothed.len() / 2;
    let mut first = simplify(&smoothed[..=half], eps);
    let mut second: Vec<[f32; 2]> = smoothed[half..].to_vec();
    second.push(smoothed[0]);
    let second = simplify(&second, eps);
    first.pop();
    first.extend(second);
    first.pop(); // closing duplicate
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_square_is_one_closed_chain() {
        // 4x4 grid of sea with a 2x2 island.
        let w = 4;
        let mut ids = vec![0u16; 16];
        for (x, y) in [(1, 1), (2, 1), (1, 2), (2, 2)] {
            ids[y * w + x] = 5;
        }
        let chains = extract_chains(&ids, 4, 4);
        assert_eq!(chains.len(), 1);
        assert!(chains[0].closed);
        assert_eq!(chains[0].pts.len(), 8);
        assert_eq!((chains[0].a, chains[0].b), (0, 5));
    }

    #[test]
    fn chains_break_at_junctions() {
        // Three regions meeting at a T: 1 | 2 on top, 3 across the bottom.
        let ids = vec![1, 1, 2, 2, 1, 1, 2, 2, 3, 3, 3, 3];
        let chains = extract_chains(&ids, 4, 3);
        let mut pairs: Vec<_> = chains.iter().map(|c| (c.a, c.b)).collect();
        pairs.sort();
        assert_eq!(pairs, vec![(1, 2), (1, 3), (2, 3)]);
        assert!(chains.iter().all(|c| !c.closed));
    }

    #[test]
    fn staircase_simplifies_to_a_line() {
        let stairs: Vec<[f32; 2]> = (0..10)
            .flat_map(|i| [[i as f32, i as f32], [i as f32 + 1.0, i as f32]])
            .collect();
        let s = simplify(&stairs, 0.8);
        assert_eq!(s.len(), 2);
    }

    #[test]
    fn smoothing_turns_stairs_into_a_straight_line() {
        // Staircase approximating y = 0.5 x, from (0,0) to (40,20).
        let mut pts = vec![[0.0f32, 0.0]];
        for i in 0..20 {
            let (x, y) = (2.0 * i as f32, i as f32);
            pts.push([x + 2.0, y]);
            pts.push([x + 2.0, y + 1.0]);
        }
        let c = Chain {
            a: 1,
            b: 2,
            closed: false,
            pts,
        };
        let out = smooth_chain(&c, 0.2, 3);
        assert_eq!(out[0], [0.0, 0.0]);
        assert_eq!(*out.last().unwrap(), [40.0, 20.0]);
        // Interior points lie within half a pixel of the ideal line and the
        // simplified result has far fewer vertices than the staircase.
        for p in &out[1..out.len() - 1] {
            let d = (p[1] - 0.5 * p[0]).abs() / 1.25f32.sqrt();
            assert!(d < 0.6, "{p:?} is {d} px off the line");
        }
        assert!(out.len() < 12, "{} vertices", out.len());
    }

    #[test]
    fn moving_average_keeps_open_endpoints() {
        let pts = vec![[0.0, 0.0], [1.0, 5.0], [2.0, 0.0], [3.0, 5.0], [4.0, 0.0]];
        let out = moving_average(&pts, false, 2, 3);
        assert_eq!(out[0], [0.0, 0.0]);
        assert_eq!(out[4], [4.0, 0.0]);
        assert!(out[2][1] > 0.5 && out[2][1] < 4.5);
    }

    #[test]
    fn chaikin_keeps_open_endpoints() {
        let pts = vec![[0.0, 0.0], [1.0, 1.0], [2.0, 0.0]];
        let out = chaikin(&pts, false, 2);
        assert_eq!(out[0], [0.0, 0.0]);
        assert_eq!(*out.last().unwrap(), [2.0, 0.0]);
        assert!(out.len() > pts.len());
    }
}
