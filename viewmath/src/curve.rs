//! The Curve tool's smooth curve: centripetal Catmull-Rom through the clicked points, so it never loops or cusps on
//! unevenly spaced clicks.

use glam::DVec3;

/// Most pieces one span (the stretch between two clicked points) is cut into.
pub const MAX_SPAN_SEGMENTS: usize = 256;
/// Two points closer than this are one point.
pub const SAME: f64 = 1e-9;

/// Move the points that are finite and not a repeat of the one before to the front; how many there are.
pub fn distinct(pts: &mut [DVec3]) -> usize {
    let mut n = 0;
    let mut last: Option<DVec3> = None;
    for i in 0..pts.len() {
        let Some(&p) = pts.get(i) else { break };
        if p.is_finite() && last.is_none_or(|q| q.distance(p) > SAME) {
            if let Some(slot) = pts.get_mut(n) {
                *slot = p;
            }
            last = Some(p);
            n += 1;
        }
    }
    n
}

/// `distinct`, and for a closed curve without a last point that is the first one again.
pub fn clean(pts: &mut [DVec3], closed: bool) -> usize {
    let n = distinct(pts);
    match (pts.first(), pts.get(n.wrapping_sub(1))) {
        (Some(a), Some(b)) if closed && n > 1 && a.distance(*b) <= SAME => n - 1,
        _ => n,
    }
}

/// How many spans a curve through `n` cleaned points has (0: too few points for one).
pub fn spans(n: usize, closed: bool) -> usize {
    match (closed, n) {
        (true, 3..) => n,
        (false, 2..) => n - 1,
        _ => 0,
    }
}

/// The curve through the cleaned points `pts`, given to `put` point by point: `segments` pieces a span (held to 1 to
/// `MAX_SPAN_SEGMENTS`), the given points exactly. `closed` ends on the first point again.
pub fn spline(pts: &[DVec3], closed: bool, segments: usize, mut put: impl FnMut(DVec3)) {
    let n = pts.len();
    let spans = spans(n, closed);
    if spans == 0 {
        return;
    }
    let k = segments.clamp(1, MAX_SPAN_SEGMENTS);
    let pt = |i: usize| pts.get(i).copied().unwrap_or_default();
    // the point `i` steps along (from -1), wrapping when closed and continuing the end tangent when open
    let at = |i: isize| -> DVec3 {
        if closed {
            return pt((i + n as isize) as usize % n.max(1));
        }
        if i < 0 {
            return pt(0) * 2.0 - pt(1);
        }
        if i as usize >= n {
            return pt(n - 1) * 2.0 - pt(n - 2);
        }
        pt(i as usize)
    };
    put(pt(0));
    for s in 0..spans as isize {
        let (p0, p1, p2, p3) = (at(s - 1), at(s), at(s + 1), at(s + 2));
        // centripetal knots (alpha 1/2)
        let knot = |a: DVec3, b: DVec3, t: f64| t + a.distance(b).sqrt().max(1e-6);
        let t0 = 0.0;
        let t1 = knot(p0, p1, t0);
        let t2 = knot(p1, p2, t1);
        let t3 = knot(p2, p3, t2);
        for j in 1..k {
            let t = t1 + (t2 - t1) * j as f64 / k as f64;
            let a1 = p0 * ((t1 - t) / (t1 - t0)) + p1 * ((t - t0) / (t1 - t0));
            let a2 = p1 * ((t2 - t) / (t2 - t1)) + p2 * ((t - t1) / (t2 - t1));
            let a3 = p2 * ((t3 - t) / (t3 - t2)) + p3 * ((t - t2) / (t3 - t2));
            let b1 = a1 * ((t2 - t) / (t2 - t0)) + a2 * ((t - t0) / (t2 - t0));
            let b2 = a2 * ((t3 - t) / (t3 - t1)) + a3 * ((t - t1) / (t3 - t1));
            put(b1 * ((t2 - t) / (t2 - t1)) + b2 * ((t - t1) / (t2 - t1)));
        }
        // land exactly on the clicked point
        put(p2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn through(pts: &[[f64; 3]], closed: bool, k: usize) -> Vec<DVec3> {
        let mut p: Vec<DVec3> = pts.iter().map(|&q| q.into()).collect();
        let n = clean(&mut p, closed);
        let mut out = vec![];
        spline(&p[..n], closed, k, |q| out.push(q));
        out
    }

    #[test]
    fn goes_through_the_points_with_the_pieces_asked_for() {
        let pts = [[0.0, 0.0, 0.0], [2.0, 3.0, 0.0], [5.0, 1.0, 1.0], [8.0, 4.0, 0.5]];
        let out = through(&pts, false, 6);
        assert_eq!(out.len(), 3 * 6 + 1);
        for (i, p) in pts.iter().enumerate() {
            assert_eq!(out[i * 6], DVec3::from(*p));
        }
        let closed = through(&pts, true, 6);
        assert_eq!(closed.len(), 4 * 6 + 1);
        assert_eq!(closed[0], closed[24]);
        assert_eq!(through(&pts, false, 100_000).len(), 3 * MAX_SPAN_SEGMENTS + 1);
    }

    #[test]
    fn leaves_out_repeats_and_what_is_not_a_number() {
        assert_eq!(through(&[[0.0; 3], [0.0; 3], [f64::NAN, 0.0, 0.0], [5.0, 0.0, 0.0]], false, 4).len(), 5);
        assert!(through(&[[1.0; 3], [1.0; 3]], false, 4).is_empty());
        assert!(through(&[[0.0; 3], [4.0, 0.0, 0.0]], true, 4).is_empty());
        assert_eq!(through(&[[0.0; 3], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0; 3]], true, 3).len(), 10);
    }
}
