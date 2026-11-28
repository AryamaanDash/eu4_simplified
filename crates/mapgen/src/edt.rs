//! Exact Euclidean distance transform (Felzenszwalb & Huttenlocher, 2012).

const INF: f64 = 1e20;

/// 1D squared-distance transform of `f` into `d` (lower envelope of parabolas).
fn dt1d(f: &[f64], d: &mut [f64], v: &mut [usize], z: &mut [f64]) {
    let n = f.len();
    let mut k = 0usize;
    v[0] = 0;
    z[0] = -INF;
    z[1] = INF;
    for q in 1..n {
        loop {
            let p = v[k];
            let s =
                ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * (q as f64 - p as f64));
            if s <= z[k] && k > 0 {
                k -= 1;
            } else if s <= z[k] {
                // k == 0: replace the first parabola
                v[0] = q;
                z[0] = -INF;
                z[1] = INF;
                break;
            } else {
                k += 1;
                v[k] = q;
                z[k] = s;
                z[k + 1] = INF;
                break;
            }
        }
    }
    k = 0;
    for (q, out) in d.iter_mut().enumerate() {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        let dq = q as f64 - p as f64;
        *out = dq * dq + f[p];
    }
}

/// Distance (in pixels) from every pixel to the nearest pixel where `mask` is true.
/// Pixels where nothing is set get a very large value.
pub fn edt(mask: &[bool], w: usize, h: usize) -> Vec<f32> {
    assert_eq!(mask.len(), w * h);
    let mut grid: Vec<f64> = mask.iter().map(|&m| if m { 0.0 } else { INF }).collect();
    let n = w.max(h);
    let mut f = vec![0f64; n];
    let mut d = vec![0f64; n];
    let mut v = vec![0usize; n];
    let mut z = vec![0f64; n + 1];
    // columns
    for x in 0..w {
        for y in 0..h {
            f[y] = grid[y * w + x];
        }
        dt1d(&f[..h], &mut d[..h], &mut v[..h], &mut z[..h + 1]);
        for y in 0..h {
            grid[y * w + x] = d[y];
        }
    }
    // rows
    for y in 0..h {
        let row = &mut grid[y * w..(y + 1) * w];
        f[..w].copy_from_slice(row);
        dt1d(&f[..w], &mut d[..w], &mut v[..w], &mut z[..w + 1]);
        row.copy_from_slice(&d[..w]);
    }
    grid.iter().map(|&s| s.sqrt() as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_brute_force() {
        let (w, h) = (17, 11);
        let pts = [(2usize, 3usize), (15, 9), (8, 0)];
        let mut mask = vec![false; w * h];
        for &(x, y) in &pts {
            mask[y * w + x] = true;
        }
        let d = edt(&mask, w, h);
        for y in 0..h {
            for x in 0..w {
                let want = pts
                    .iter()
                    .map(|&(px, py)| {
                        ((x as f32 - px as f32).powi(2) + (y as f32 - py as f32).powi(2)).sqrt()
                    })
                    .fold(f32::MAX, f32::min);
                assert!(
                    (d[y * w + x] - want).abs() < 1e-3,
                    "({x},{y}) {} vs {want}",
                    d[y * w + x]
                );
            }
        }
    }
}
