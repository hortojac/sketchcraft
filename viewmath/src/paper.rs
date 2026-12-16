//! Where things go on a sheet of paper: arcs through three points, a dimension's lines, the title block. Paper millimetres
//! from the page's top left (x right, y down). The engine draws the sheet with these, and the window its previews.

use core::f64::consts::TAU;

pub type P = [f64; 2];

/// Two places closer than this (paper mm) are the same place.
pub const EPS: f64 = 1e-6;

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Arc {
    pub c: P,
    pub r: f64,
    /// radians, in the sheet's own x/y (y down)
    pub a0: f64,
    /// signed, less than one full turn
    pub sweep: f64,
}

impl Arc {
    /// The arc through three points (start, a point on it, end), or None when they are not three distinct points
    /// on a circle (two the same, or in a line).
    pub fn from_three(p0: P, pm: P, p1: P) -> Option<Arc> {
        let (u, v) = (sub(pm, p0), sub(p1, p0));
        if len(u) < EPS || len(v) < EPS || len(sub(pm, p1)) < EPS {
            return None;
        }
        let d = 2.0 * (u[0] * v[1] - u[1] * v[0]);
        // nearly in a line: the circle through them is enormous
        if d.abs() < 1e-9 * len(u) * len(v) {
            return None;
        }
        let (uu, vv) = (dot(u, u), dot(v, v));
        let ux = (v[1] * uu - u[1] * vv) / d;
        let uy = (u[0] * vv - v[0] * uu) / d;
        let c = [p0[0] + ux, p0[1] + uy];
        let r = len([ux, uy]);
        if !r.is_finite() || r > 1e7 || r < EPS {
            return None;
        }
        let ang = |p: P| (p[1] - c[1]).atan2(p[0] - c[0]);
        let (a0, am, a1) = (ang(p0), ang(pm), ang(p1));
        let to_end = (a1 - a0).rem_euclid(TAU);
        let to_mid = (am - a0).rem_euclid(TAU);
        let sweep = if to_mid < to_end { to_end } else { to_end - TAU };
        (sweep.abs() > 1e-9).then_some(Arc { c, r, a0, sweep })
    }
}

/// Which way a dimension measures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Horizontal,
    Vertical,
    /// along the line from the first point to the last
    Aligned,
}

/// Between the lines of a baseline set, one for each span.
const STACK: f64 = 7.0;

/// A dimension as it lies on the paper.
#[derive(Clone, Copy, Debug)]
pub struct DimLine {
    /// along the line
    pub dir: P,
    /// the side a positive offset goes: up the sheet for a level line, to the right for a plumb one
    pub nrm: P,
    /// 1 or -1: the side it is on
    pub sign: f64,
    /// how far out, along `nrm`, the first line is
    out: f64,
}

impl DimLine {
    /// The line `offset` out from the outermost of the points.
    pub fn new(points: &[P], way: Way, offset: f64) -> DimLine {
        let (dir, nrm) = axes(points, way);
        let sign = if offset >= 0.0 { 1.0 } else { -1.0 };
        let (lo, hi) = reach(points, nrm);
        DimLine { dir, nrm, sign, out: (if sign > 0.0 { hi } else { lo }) + offset }
    }
    /// Where on line `k` a point is measured: 0, or the span's place in a baseline set, which stacks one line per span.
    pub fn on(&self, p: P, k: usize) -> P {
        let DimLine { dir, nrm, sign, out } = *self;
        let (along, out) = (dot(p, dir), out + sign * STACK * k as f64);
        [dir[0] * along + nrm[0] * out, dir[1] * along + nrm[1] * out]
    }
}

fn axes(points: &[P], way: Way) -> (P, P) {
    let dir = match (way, points) {
        (Way::Vertical, _) => [0.0, 1.0],
        (Way::Aligned, [first, .., last]) => {
            let d = sub(*last, *first);
            let l = len(d);
            if l < 1e-9 {
                [1.0, 0.0]
            } else {
                [d[0] / l, d[1] / l]
            }
        }
        _ => [1.0, 0.0],
    };
    (dir, [dir[1], -dir[0]])
}

fn reach(points: &[P], nrm: P) -> (f64, f64) {
    points.iter().map(|p| dot(*p, nrm)).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

/// The offset (to 0.1 mm) that puts a dimension's line through the paper point `at`. Past the points on either side it is
/// that far beyond the outermost one; between them it goes to the nearer side. Never right on the points, where the line
/// would be drawn over the model: at least 2 mm out.
pub fn dim_offset(points: &[P], way: Way, at: P) -> f64 {
    if points.len() < 2 {
        return 8.0;
    }
    let (_, nrm) = axes(points, way);
    let (lo, hi) = reach(points, nrm);
    let c = dot(at, nrm);
    let off = if c >= (hi + lo) / 2.0 { (c - hi).max(2.0) } else { (c - lo).min(-2.0) };
    (off * 10.0 + 0.5).floor() / 10.0
}

/// The sheet's border sits this far in from the paper's edge.
pub const MARGIN: f64 = 10.0;

/// The title block: its place on a page, and how much of its height the project's row takes (the rest is the page's name).
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct TitleBlock {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub project: f64,
}

pub fn title_block(page_w: f64, page_h: f64) -> TitleBlock {
    let (w, h) = (110.0f64.min(page_w * 0.4), 32.0);
    TitleBlock { x: page_w - MARGIN - w, y: page_h - MARGIN - h, w, h, project: 14.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arcs() {
        let a = Arc::from_three([0.0, 0.0], [10.0, -10.0], [20.0, 0.0]).unwrap();
        assert!(len(sub(a.c, [10.0, 0.0])) < 1e-9 && (a.r - 10.0).abs() < 1e-9);
        assert!((a.sweep - TAU / 2.0).abs() < 1e-9, "over the top, y down");
        assert!((Arc::from_three([0.0, 0.0], [10.0, 10.0], [20.0, 0.0]).unwrap().sweep + TAU / 2.0).abs() < 1e-9);
        assert_eq!(Arc::from_three([0.0, 0.0], [5.0, 0.0], [10.0, 0.0]), None);
        assert_eq!(Arc::from_three([0.0, 0.0], [5.0, 1.0], [0.0, 0.0]), None);
    }

    #[test]
    fn a_dimension_goes_through_the_mouse() {
        let pts = [[0.0, 100.0], [50.0, 120.0]];
        for way in [Way::Horizontal, Way::Vertical, Way::Aligned] {
            for at in [[20.0, 70.0], [20.0, 160.0], [-30.0, 110.0], [90.0, 90.0]] {
                let off = dim_offset(&pts, way, at);
                let d = DimLine::new(&pts, way, off);
                let on = d.on(pts[0], 0);
                assert!((dot(on, d.nrm) - dot(at, d.nrm)).abs() <= 0.05 + 1e-9 || off.abs() == 2.0, "{way:?} {at:?}");
            }
        }
        assert_eq!(dim_offset(&[[0.0, 100.0], [50.0, 100.0]], Way::Horizontal, [20.0, 100.0]).abs(), 2.0);
        let d = DimLine::new(&[[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]], Way::Aligned, 5.0);
        assert_eq!((d.on([10.0, 0.0], 0), d.on([20.0, 0.0], 1)), ([10.0, -5.0], [20.0, -12.0]));
    }
}
