//! A scan (a triangle mesh with thousands of small, uneven triangles) made into something to edit (#591).
//!
//! Furniture, cabinets and rooms are mostly flat sides at right angles. So: find the scan's three directions and square it
//! up, find the flat planes across each of them, cut space into cells along those planes, keep the cells that are inside
//! the scan, and the outside of what is kept is a solid with whole flat faces. Rounded parts come out as steps or are left
//! out; `Fit::covers` says how much of the scan the result really follows.

use anyhow::{bail, Result};
use glam::{DMat3, DVec2, DVec3};

/// A scan as read from its file.
#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub points: Vec<DVec3>,
    pub tris: Vec<[u32; 3]>,
    /// where each corner is in the picture (empty: none)
    pub uvs: Vec<[DVec2; 3]>,
    /// the picture of each triangle (an index into `pictures`), `u32::MAX`: none
    pub picture: Vec<u32>,
    pub pictures: Vec<image::RgbImage>,
}

/// The most triangles a scan may have.
pub const MAX_TRIS: usize = 2_000_000;

/// The most places (along one direction) where the lines `inside` looks along may meet the surface, and the most
/// line-and-triangle pairs it may try. A real scan has small triangles and needs a small part of this; many large
/// surfaces inside one another would fill the memory.
const MAX_HITS: usize = 8_000_000;
const MAX_TRIED: usize = 200_000_000;

impl Scan {
    fn tri(&self, i: usize) -> [DVec3; 3] {
        self.tris[i].map(|k| self.points[k as usize])
    }

    pub fn bounds(&self) -> (DVec3, DVec3) {
        self.tris.iter().flatten().map(|&k| self.points[k as usize]).fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| (a.min(p), b.max(p)))
    }

    /// Turned and scaled, then moved so that it stands on the ground with its middle over the origin.
    pub fn placed(&mut self, turn: DMat3, scale: f64) {
        for p in &mut self.points {
            *p = turn * *p * scale;
        }
        let (lo, hi) = self.bounds();
        let d = DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z);
        for p in &mut self.points {
            *p -= d;
        }
    }

    /// Without the crumbs: pieces that are less than a hundredth of the whole surface.
    pub fn without_crumbs(&mut self) {
        let mut root: Vec<u32> = (0..self.points.len() as u32).collect();
        fn find(r: &mut [u32], mut i: u32) -> u32 {
            while r[i as usize] != i {
                r[i as usize] = r[r[i as usize] as usize];
                i = r[i as usize];
            }
            i
        }
        // corners in the same place are one corner (a picture's seams double them)
        let mut at: std::collections::HashMap<[u64; 3], u32> = Default::default();
        for (i, p) in self.points.iter().enumerate() {
            let first = *at.entry(p.to_array().map(f64::to_bits)).or_insert(i as u32);
            let (a, b) = (find(&mut root, first), find(&mut root, i as u32));
            root[b as usize] = a;
        }
        for t in &self.tris {
            let a = find(&mut root, t[0]);
            for &k in &t[1..] {
                let b = find(&mut root, k);
                root[b as usize] = a;
            }
        }
        let mut area: std::collections::HashMap<u32, f64> = Default::default();
        let roots: Vec<u32> = self.tris.iter().map(|t| find(&mut root, t[0])).collect();
        for (i, r) in roots.iter().enumerate() {
            *area.entry(*r).or_default() += area_of(self.tri(i));
        }
        let least = area.values().sum::<f64>() * 0.01;
        let keep: Vec<bool> = roots.iter().map(|r| area[r] >= least).collect();
        let mut it = keep.iter();
        self.tris.retain(|_| *it.next().unwrap());
        for_kept(&mut self.uvs, &keep);
        for_kept(&mut self.picture, &keep);
    }

    /// `n` points spread evenly over the surface, with the colors of the pictures (gray where there is none).
    pub fn sprinkle(&self, n: usize) -> (Vec<f32>, Vec<u8>) {
        let total: f64 = (0..self.tris.len()).map(|i| area_of(self.tri(i))).sum();
        let (mut pts, mut cols) = (Vec::with_capacity(n * 3), Vec::with_capacity(n * 3));
        let (mut owed, mut k) = (0.0, 0u32);
        for i in 0..self.tris.len() {
            let t = self.tri(i);
            owed += area_of(t) / total.max(1e-300) * n as f64;
            while owed >= 1.0 {
                owed -= 1.0;
                k = k.wrapping_add(1);
                // the R2 sequence, folded into the triangle: evenly spread, and the same every time
                let (mut a, mut b) = ((k as f64 * 0.754_877_666_246_693).fract(), (k as f64 * 0.569_840_290_998_053).fract());
                if a + b > 1.0 {
                    (a, b) = (1.0 - a, 1.0 - b);
                }
                let p = t[0] + (t[1] - t[0]) * a + (t[2] - t[0]) * b;
                pts.extend(p.to_array().map(|v| v as f32));
                cols.extend(self.color(i, a, b));
            }
        }
        (pts, cols)
    }

    fn color(&self, tri: usize, a: f64, b: f64) -> [u8; 3] {
        let gray = [180, 178, 172];
        let (Some(uv), Some(img)) = (self.uvs.get(tri), self.picture.get(tri).and_then(|&p| self.pictures.get(p as usize))) else { return gray };
        let at = uv[0] + (uv[1] - uv[0]) * a + (uv[2] - uv[0]) * b;
        let (w, h) = img.dimensions();
        if w == 0 || h == 0 || !at.is_finite() {
            return gray;
        }
        let x = (at.x.rem_euclid(1.0) * w as f64) as u32;
        let y = ((1.0 - at.y.rem_euclid(1.0)) * h as f64) as u32;
        img.get_pixel(x.min(w - 1), y.min(h - 1)).0
    }
}

fn for_kept<T>(v: &mut Vec<T>, keep: &[bool]) {
    if v.len() == keep.len() {
        let mut it = keep.iter();
        v.retain(|_| *it.next().unwrap());
    }
}

fn cross(t: [DVec3; 3]) -> DVec3 {
    (t[1] - t[0]).cross(t[2] - t[0])
}

fn area_of(t: [DVec3; 3]) -> f64 {
    cross(t).length() / 2.0
}

/// The turn that squares a scan up: its three flat directions onto x, y and z, its own up staying up (the nearest of
/// the three to `up`).
pub fn square_up(s: &Scan, up: DVec3) -> DMat3 {
    // each triangle's normal, as long as its area
    let normals: Vec<DVec3> = (0..s.tris.len()).map(|i| cross(s.tri(i)) / 2.0).filter(|n| n.length() > 0.0).collect();
    if normals.is_empty() {
        return DMat3::IDENTITY;
    }
    // how much surface faces a direction (either way), within about 12 degrees
    let facing = |d: DVec3, only: Option<DVec3>| -> (f64, DVec3) {
        normals.iter().fold((0.0, DVec3::ZERO), |(w, sum), n| {
            let l = n.length();
            let c = n.dot(d) / l;
            if c.abs() < 0.978 || only.is_some_and(|o| n.dot(o).abs() / l > 0.2) {
                return (w, sum);
            }
            (w + l, sum + *n * c.signum())
        })
    };
    let best = |only: Option<DVec3>| -> DVec3 {
        let mut top = (0.0, only.map_or(DVec3::Z, |o| o.any_orthonormal_vector()));
        // directions all over a half ball, then settled on the mean of what faces that way
        const N: usize = 900;
        for k in 0..N {
            let z = (k as f64 + 0.5) / N as f64;
            let (r, a) = ((1.0 - z * z).sqrt(), k as f64 * 2.399_963_229_728_653);
            let d = DVec3::new(r * a.cos(), r * a.sin(), z);
            if only.is_some_and(|o| o.dot(d).abs() > 0.3) {
                continue;
            }
            let (w, sum) = facing(d, only);
            if w > top.0 {
                top = (w, sum.normalize_or(d));
            }
        }
        for _ in 0..8 {
            top.1 = facing(top.1, only).1.normalize_or(top.1);
        }
        top.1
    };
    let a = best(None);
    let b = best(Some(a));
    let b = (b - a * a.dot(b)).normalize_or(a.any_orthonormal_vector());
    let mut axes = [a, b, a.cross(b)];
    // all three together, so that no one of them gets to be exact at the cost of the others
    for _ in 0..12 {
        let mut turn = DVec3::ZERO;
        let mut weight = 0.0;
        for n in &normals {
            let l = n.length();
            for d in axes {
                let c = n.dot(d) / l;
                if c.abs() > 0.966 {
                    turn += d.cross(*n * c.signum());
                    weight += l;
                }
            }
        }
        // a direction is turned by what faces the other two as well, so two thirds of the surface speak about each turn
        let turn = turn / (weight * 2.0 / 3.0_f64).max(1e-300);
        if turn.length() < 1e-9 {
            break;
        }
        let q = DMat3::from_axis_angle(turn.normalize(), turn.length().min(0.2));
        axes = axes.map(|d| q * d);
    }
    let k = (0..3).max_by(|&i, &j| axes[i].dot(up).abs().total_cmp(&axes[j].dot(up).abs())).unwrap();
    let z = axes[k] * axes[k].dot(up).signum();
    // the way that has the most surface facing it is the front (a chest of drawers is wider than it is deep)
    let (p, q) = (axes[(k + 1) % 3], axes[(k + 2) % 3]);
    let y = if facing(p, None).0 >= facing(q, None).0 { p } else { q };
    let x = y.cross(z).normalize();
    DMat3::from_cols(x, z.cross(x), z).transpose()
}

pub struct Fit {
    /// the flat faces of the cells, to be merged with `csg::to_group`
    pub faces: Vec<crate::csg::Poly>,
    /// the share of the scan's surface that has a face of the result right by it, 0 to 1
    pub covers: f64,
    pub planes: usize,
}

/// Flat faces for a squared-up scan. `finest`: the smallest step kept, as a share of its largest side (0.02: a chest of
/// drawers 90 cm tall keeps steps of 2 cm).
pub fn fit(s: &Scan, finest: f64, color: Option<String>) -> Result<Fit> {
    let (lo, hi) = s.bounds();
    let size = (hi - lo).max_element();
    if s.tris.is_empty() || !size.is_finite() || size <= 0.0 {
        bail!("there is nothing in this scan");
    }
    let step = size * finest.clamp(0.005, 0.2);
    let total: f64 = (0..s.tris.len()).map(|i| area_of(s.tri(i))).sum();
    let mut cuts: [Vec<f64>; 3] = Default::default();
    for (axis, cuts) in cuts.iter_mut().enumerate() {
        // the surface that faces along this direction, by where it is
        const BINS: usize = 2048;
        let (from, width) = (lo[axis] - size * 0.01, (hi[axis] - lo[axis] + size * 0.02) / BINS as f64);
        // (how much, where on average times how much)
        let mut hist = vec![(0.0, 0.0); BINS];
        for i in 0..s.tris.len() {
            let t = s.tri(i);
            let n = cross(t);
            let l = n.length();
            if l > 0.0 && (n[axis] / l).abs() > 0.94 {
                let at = (t[0][axis] + t[1][axis] + t[2][axis]) / 3.0;
                let h = &mut hist[(((at - from) / width) as usize).min(BINS - 1)];
                *h = (h.0 + l / 2.0, h.1 + at * l / 2.0);
            }
        }
        // the strongest place first; what is within half a step of it belongs to it
        let reach = ((step / 2.0 / width).round() as usize).max(1);
        let mut left = hist.clone();
        loop {
            let sums: Vec<f64> = (0..BINS).map(|b| left[b.saturating_sub(reach)..(b + reach + 1).min(BINS)].iter().map(|h| h.0).sum()).collect();
            let top = (0..BINS).max_by(|&a, &b| sums[a].total_cmp(&sums[b])).unwrap();
            if sums[top] < total * 0.0007 || cuts.len() >= 48 {
                break;
            }
            let range = top.saturating_sub(reach)..(top + reach + 1).min(BINS);
            let at = left[range.clone()].iter().map(|h| h.1).sum::<f64>() / sums[top];
            left[range].fill((0.0, 0.0));
            if cuts.iter().all(|c| (c - at).abs() >= step * 0.75) {
                cuts.push(at);
            }
        }
        // what stands out past the last flat side (or a side that is missing, like the bottom, which no photo sees)
        for end in [lo[axis], hi[axis]] {
            if cuts.iter().all(|c| (c - end).abs() >= step) {
                cuts.push(end);
            }
        }
        cuts.sort_by(f64::total_cmp);
    }
    let n = [0, 1, 2].map(|a| cuts[a].len() - 1);
    if n.contains(&0) {
        bail!("this scan is flat: there is no solid in it");
    }

    let full = inside(s, &cuts)?;
    let cells: Vec<[usize; 3]> = (0..n[0]).flat_map(|x| (0..n[1]).flat_map(move |y| (0..n[2]).map(move |z| [x, y, z]))).collect();
    let is_full = |c: [isize; 3]| -> bool { (0..3).all(|a| c[a] >= 0 && (c[a] as usize) < n[a]) && full[(c[0] as usize * n[1] + c[1] as usize) * n[2] + c[2] as usize] };

    let mut faces = Vec::new();
    for c in &cells {
        let here = c.map(|v| v as isize);
        if !is_full(here) {
            continue;
        }
        for a in 0..3 {
            for side in [0usize, 1] {
                let mut next = here;
                next[a] += if side == 1 { 1 } else { -1 };
                if is_full(next) {
                    continue;
                }
                let (u, v) = ((a + 1) % 3, (a + 2) % 3);
                let corner = |fu: usize, fv: usize| {
                    let mut p = DVec3::ZERO;
                    p[a] = cuts[a][c[a] + side];
                    p[u] = cuts[u][c[u] + fu];
                    p[v] = cuts[v][c[v] + fv];
                    p
                };
                let mut q = vec![corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)];
                if side == 0 {
                    q.reverse();
                }
                faces.extend(crate::csg::Poly::new(q, color.clone()));
            }
        }
    }
    if faces.is_empty() {
        bail!("no flat-sided shape was found in this scan");
    }

    // how much of the scan has a face by it
    let near = step * 0.75;
    let boxes: Vec<(DVec3, DVec3)> = faces.iter().map(|f| f.pts.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)))).collect();
    let (pts, _) = s.sprinkle(4000);
    let spots: Vec<DVec3> = pts.chunks_exact(3).map(|p| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)).collect();
    let by = crate::par::map(&spots, 64, |p| boxes.iter().any(|(a, b)| (*p - p.clamp(*a, *b)).length() <= near));
    let covers = by.iter().filter(|b| **b).count() as f64 / by.len().max(1) as f64;
    Ok(Fit { faces, covers, planes: cuts.iter().map(Vec::len).sum() })
}

/// Which of the cells between the cuts are inside the scan, x first, then y, then z.
///
/// From 27 places in a cell, look along all six directions and count the surface that is passed through: out of it once
/// more than into it means the place is inside. A hole (the bottom that no photo sees) spoils one direction's answer, so
/// the six vote.
fn inside(s: &Scan, cuts: &[Vec<f64>; 3]) -> Result<Vec<bool>> {
    // not quite in the middle, so that a line seldom runs along the triangles' own edges
    const PLACES: [f64; 3] = [0.213, 0.497, 0.789];
    let at: [Vec<f64>; 3] = [0, 1, 2].map(|a| cuts[a].windows(2).flat_map(|w| PLACES.map(|f| w[0] + (w[1] - w[0]) * f)).collect());
    let m = [0, 1, 2].map(|a| at[a].len());
    // a scan turned inside out counts the other way round
    let out = (0..s.tris.len()).map(|i| { let t = s.tri(i); t[0].dot(t[1].cross(t[2])) }).sum::<f64>().signum();
    let axes = crate::par::map(&[0usize, 1, 2], 1, |&a| {
        let (u, v) = ((a + 1) % 3, (a + 2) % 3);
        // where each line along this direction goes through the surface, and which way
        let mut hits: Vec<Vec<(f64, i32)>> = vec![Vec::new(); m[u] * m[v]];
        let (mut tried, mut found) = (0usize, 0usize);
        for i in 0..s.tris.len() {
            let t = s.tri(i);
            let p = t.map(|p| DVec2::new(p[u], p[v]));
            let twice = (p[1] - p[0]).perp_dot(p[2] - p[0]);
            if twice == 0.0 {
                continue;
            }
            let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
            let way = if twice * out > 0.0 { 1 } else { -1 };
            let us = at[u].partition_point(|x| *x < lo.x)..at[u].partition_point(|x| *x <= hi.x);
            let vs = at[v].partition_point(|x| *x < lo.y)..at[v].partition_point(|x| *x <= hi.y);
            tried += us.len() * vs.len();
            if tried > MAX_TRIED || found > MAX_HITS {
                return None;
            }
            for iu in us {
                for iv in vs.clone() {
                    let q = DVec2::new(at[u][iu], at[v][iv]);
                    let w = [0, 1, 2].map(|k| (p[(k + 1) % 3] - q).perp_dot(p[(k + 2) % 3] - q) / twice);
                    if w.iter().all(|w| *w >= 0.0) {
                        found += 1;
                        hits[iu * m[v] + iv].push((t[0][a] * w[0] + t[1][a] * w[1] + t[2][a] * w[2], way));
                    }
                }
            }
        }
        // votes at each place along each line
        let mut votes = vec![0u8; m[0] * m[1] * m[2]];
        for iu in 0..m[u] {
            for iv in 0..m[v] {
                // the places come in order, so one walk along the line's hits does for all of them
                let h = &mut hits[iu * m[v] + iv];
                h.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let mut ahead: i32 = h.iter().map(|(_, w)| w).sum();
                let mut behind = 0;
                let mut k = 0;
                for (ia, x) in at[a].iter().enumerate() {
                    while k < h.len() && h[k].0 <= *x {
                        ahead -= h[k].1;
                        behind -= h[k].1;
                        k += 1;
                    }
                    let mut c = [0; 3];
                    (c[a], c[u], c[v]) = (ia, iu, iv);
                    votes[(c[0] * m[1] + c[1]) * m[2] + c[2]] = (ahead > 0) as u8 + (behind > 0) as u8;
                }
            }
        }
        Some(votes)
    });
    let Some(axes) = axes.into_iter().collect::<Option<Vec<_>>>() else {
        bail!("this scan has too many large surfaces inside one another to find its solid; clean it up, or export it with less detail");
    };
    let n = m.map(|m| m / 3);
    let mut full = Vec::with_capacity(n.iter().product());
    for x in 0..n[0] {
        for y in 0..n[1] {
            for z in 0..n[2] {
                let mut sum = 0u32;
                for k in 0..27 {
                    let i = ((x * 3 + k / 9) * m[1] + y * 3 + k / 3 % 3) * m[2] + z * 3 + k % 3;
                    sum += axes.iter().map(|v| v[i] as u32).sum::<u32>();
                }
                full.push(sum > 81);
            }
        }
    }
    Ok(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Boxes as one closed surface each, cut fine, with every corner a little off, and turned.
    fn scan(boxes: &[([f64; 3], [f64; 3])], noise: f64, turn: DMat3, bottom: bool) -> Scan {
        let mut s = Scan::default();
        for (lo, hi) in boxes {
            for a in 0..3 {
                for side in [0, 1] {
                    if !bottom && a == 2 && side == 0 && lo[2] == 0.0 {
                        continue;
                    }
                    let (u, v) = ((a + 1) % 3, (a + 2) % 3);
                    const K: usize = 24;
                    let first = s.points.len() as u32;
                    for i in 0..=K {
                        for j in 0..=K {
                            let mut p = DVec3::ZERO;
                            p[a] = if side == 0 { lo[a] } else { hi[a] };
                            p[u] = lo[u] + (hi[u] - lo[u]) * i as f64 / K as f64;
                            p[v] = lo[v] + (hi[v] - lo[v]) * j as f64 / K as f64;
                            let f = |q: f64| (p.dot(DVec3::new(91.7, 47.3, 68.9)) * q).sin() * noise;
                            s.points.push(turn * (p + DVec3::new(f(1.0), f(1.7), f(2.3))));
                        }
                    }
                    for i in 0..K as u32 {
                        for j in 0..K as u32 {
                            let w = K as u32 + 1;
                            let q = [first + i * w + j, first + (i + 1) * w + j, first + (i + 1) * w + j + 1, first + i * w + j + 1];
                            let t = [[q[0], q[1], q[2]], [q[0], q[2], q[3]]];
                            s.tris.extend(t.map(|t| if side == 1 { t } else { [t[0], t[2], t[1]] }));
                        }
                    }
                }
            }
        }
        s
    }

    fn made(boxes: &[([f64; 3], [f64; 3])], noise: f64, bottom: bool) -> (Fit, f64, DVec3) {
        let turn = DMat3::from_rotation_z(0.7) * DMat3::from_rotation_x(0.12);
        let mut s = scan(boxes, noise, turn, bottom);
        let q = square_up(&s, DVec3::Z);
        s.placed(q, 1.0);
        let (lo, hi) = s.bounds();
        let f = fit(&s, 0.02, None).unwrap();
        let v = crate::csg::volume(&f.faces);
        (f, v, hi - lo)
    }

    #[test]
    fn a_crooked_noisy_box_is_six_faces_at_its_size() {
        let (f, v, size) = made(&[([0.0, 0.0, 0.0], [0.9, 0.45, 0.75])], 0.002, true);
        assert!((v / (0.9 * 0.45 * 0.75) - 1.0).abs() < 0.02, "{v}");
        assert!((size - DVec3::new(0.9, 0.45, 0.75)).abs().max_element() < 0.02, "{size}");
        let mut e = crate::Engine::new();
        crate::csg::to_group(&mut e.model, &f.faces, "Box").unwrap();
        assert_eq!(e.model.faces.len(), 6);
        assert!(f.covers > 0.99, "{}", f.covers);
    }

    #[test]
    fn a_table_with_an_unseen_bottom_keeps_its_legs() {
        let mut b = vec![([0.0, 0.0, 0.7], [1.2, 0.7, 0.74])];
        for (x, y) in [(0.05, 0.05), (1.09, 0.05), (0.05, 0.59), (1.09, 0.59)] {
            b.push(([x, y, 0.0], [x + 0.06, y + 0.06, 0.7]));
        }
        let (f, v, _) = made(&b, 0.001, false);
        let real = 1.2 * 0.7 * 0.04 + 4.0 * 0.06 * 0.06 * 0.7;
        assert!((v / real - 1.0).abs() < 0.06, "{v} {real}");
        assert!(f.covers > 0.95, "{}", f.covers);
    }

    #[test]
    fn a_ball_says_it_is_not_flat_sided() {
        let mut s = scan(&[([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0])], 0.0, DMat3::IDENTITY, true);
        s.points.iter_mut().for_each(|p| *p = p.normalize());
        let covers = fit(&s, 0.02, None).map_or(0.0, |f| f.covers);
        assert!(covers < 0.8, "{covers}");
        assert!(fit(&Scan::default(), 0.02, None).is_err());
    }

    #[test]
    fn shells_inside_shells_are_refused_before_they_fill_the_memory() {
        let mut s = Scan::default();
        for k in 0..12_000 {
            let r = 1.0 - (k % 40) as f64 * 0.02;
            let first = s.points.len() as u32;
            s.points.extend((0..8).map(|c| DVec3::new([-r, r][c & 1], [-r, r][c >> 1 & 1], [-r, r][c >> 2])));
            for q in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]] {
                let q = q.map(|i: u32| first + i);
                s.tris.extend([[q[0], q[1], q[2]], [q[0], q[2], q[3]]]);
            }
        }
        let e = fit(&s, 0.005, None).err().unwrap().to_string();
        assert!(e.contains("inside one another"), "{e}");
    }

    #[test]
    fn crumbs_go_and_points_take_the_pictures_colors() {
        let mut s = scan(&[([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]), ([3.0, 3.0, 3.0], [3.01, 3.01, 3.01])], 0.0, DMat3::IDENTITY, true);
        s.uvs = vec![[DVec2::new(0.25, 0.75); 3]; s.tris.len()];
        s.picture = vec![0; s.tris.len()];
        s.pictures = vec![image::RgbImage::from_fn(2, 2, |x, y| image::Rgb([if (x, y) == (0, 0) { 200 } else { 0 }, 10, 20]))];
        s.without_crumbs();
        assert!(s.bounds().1.max_element() < 1.001);
        let (p, c) = s.sprinkle(1000);
        assert!((990..=1010).contains(&(p.len() / 3)));
        assert!(c.chunks(3).all(|c| c == [200, 10, 20]));
    }
}
