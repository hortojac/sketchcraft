//! Snapping on a sheet of paper: where a dragged frame, a handle or a clicked point lands. Paper millimetres from the
//! page's top left, y down. Points win over lines, lines over the grid; a frame takes each axis on its own, by whichever
//! of its two edges and its middle is nearest a line.

use crate::paper::P;

/// x, y, width, height
pub type Rect = [f64; 4];

/// The smallest frame a drag makes, mm.
pub const MIN_SIZE: f64 = 5.0;

/// The lines to snap to: where the upright ones are across the page, and the level ones down it.
#[derive(Clone, Copy, Debug)]
pub struct Lines<'a> {
    pub xs: &'a [f64],
    pub ys: &'a [f64],
}

#[derive(Clone, Copy, Debug)]
pub struct Reach {
    /// the grid's spacing, mm; 0: no grid
    pub grid: f64,
    /// how near counts, mm
    pub near: f64,
}

/// Which upright and which level line something snapped to: their places in [`Lines`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Took {
    pub x: Option<usize>,
    pub y: Option<usize>,
}

impl Reach {
    /// The nearest place on the grid (halfway goes up).
    pub fn grid(&self, v: f64) -> f64 {
        if self.grid > 0.0 {
            (v / self.grid + 0.5).floor() * self.grid
        } else {
            v
        }
    }

    /// The line nearest any of `at`, when one is near enough, and how far it is from there. Of two as near, the first.
    fn line(&self, at: &[f64], lines: &[f64]) -> Option<(usize, f64)> {
        let mut best: Option<(usize, f64)> = None;
        for v in at {
            for (i, line) in lines.iter().enumerate() {
                let d = line - v;
                if d.abs() <= self.near && best.is_none_or(|(_, b)| d.abs() < b.abs() - 1e-9) {
                    best = Some((i, d));
                }
            }
        }
        best
    }

    /// One coordinate: to a line, else to the grid.
    fn one(&self, v: f64, lines: &[f64], took: &mut Option<usize>) -> f64 {
        match self.line(&[v], lines) {
            Some((i, d)) => {
                *took = Some(i);
                lines.get(i).copied().unwrap_or(v + d)
            }
            None => self.grid(v),
        }
    }

    /// A frame moved to `r`.
    pub fn frame(&self, [x, y, w, h]: Rect, lines: Lines) -> (Rect, Took) {
        let axis = |v: f64, size: f64, lines: &[f64]| match self.line(&[v, v + size / 2.0, v + size], lines) {
            Some((i, d)) => (v + d, Some(i)),
            None => (self.grid(v), None),
        };
        let (x, tx) = axis(x, w, lines.xs);
        let (y, ty) = axis(y, h, lines.ys);
        ([x, y, w, h], Took { x: tx, y: ty })
    }

    /// A frame with one of its eight handles dragged to `p`: 0 top left, 1 top, and on clockwise to 7, left. It never gets
    /// smaller than [`MIN_SIZE`], and an edge dragged past the opposite one stops there.
    pub fn handle(&self, [x, y, w, h]: Rect, handle: u32, p: P, lines: Lines) -> (Rect, Took) {
        let (mut l, mut t, mut r, mut b) = (x, y, x + w, y + h);
        let mut took = Took::default();
        match handle {
            0 | 6 | 7 => l = self.one(p[0], lines.xs, &mut took.x).min(r - MIN_SIZE),
            2..=4 => r = self.one(p[0], lines.xs, &mut took.x).max(l + MIN_SIZE),
            _ => {}
        }
        match handle {
            0..=2 => t = self.one(p[1], lines.ys, &mut took.y).min(b - MIN_SIZE),
            4..=6 => b = self.one(p[1], lines.ys, &mut took.y).max(t + MIN_SIZE),
            _ => {}
        }
        ([l, t, r - l, b - t], took)
    }

    /// Which of `points` is near enough to `p`, the nearest (of two as near, the last).
    pub fn point(&self, p: P, points: &[P]) -> Option<usize> {
        let mut best = None;
        let mut near = self.near;
        for (i, q) in points.iter().enumerate() {
            let d = (q[0] - p[0]).hypot(q[1] - p[1]);
            if d <= near {
                near = d;
                best = Some(i);
            }
        }
        best
    }

    /// A point with none near it: each coordinate to a line, else to the grid.
    pub fn free(&self, p: P, lines: Lines) -> (P, Took) {
        let mut took = Took::default();
        let x = self.one(p[0], lines.xs, &mut took.x);
        let y = self.one(p[1], lines.ys, &mut took.y);
        ([x, y], took)
    }
}

/// `p` moved so that its line from `a` is level, upright or at 45°, whichever is nearest.
pub fn straight(a: P, p: P) -> P {
    let d = [p[0] - a[0], p[1] - a[1]];
    if d[0].hypot(d[1]) < 1e-9 {
        return p;
    }
    let eighth = core::f64::consts::FRAC_PI_4;
    let (sin, cos) = ((d[1].atan2(d[0]) / eighth + 0.5).floor() * eighth).sin_cos();
    let along = d[0] * cos + d[1] * sin;
    [a[0] + along * cos, a[1] + along * sin]
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: Lines = Lines { xs: &[0.0, 420.0, 10.0, 410.0, 210.0], ys: &[0.0, 297.0, 10.0, 287.0, 148.5] };
    const NONE: Lines = Lines { xs: &[], ys: &[] };
    const GRID: Reach = Reach { grid: 5.0, near: 2.0 };
    const FREE: Reach = Reach { grid: 0.0, near: 2.0 };

    #[test]
    fn a_frame_takes_a_line_by_its_edges_or_its_middle() {
        assert_eq!(FREE.frame([10.8, 20.0, 100.0, 60.0], PAGE), ([10.0, 20.0, 100.0, 60.0], Took { x: Some(2), y: None }));
        assert_eq!(FREE.frame([319.1, 20.0, 100.0, 60.0], PAGE).0[0], 320.0);
        assert_eq!(FREE.frame([160.5, 20.0, 100.0, 60.0], PAGE), ([160.0, 20.0, 100.0, 60.0], Took { x: Some(4), y: None }));
        assert_eq!(GRID.frame([32.4, 27.6, 100.0, 60.0], NONE), ([30.0, 30.0, 100.0, 60.0], Took::default()));
    }

    #[test]
    fn a_handle_moves_its_own_edges_and_never_turns_the_frame_over() {
        let r = [20.0, 20.0, 100.0, 60.0];
        assert_eq!(GRID.handle(r, 3, [151.2, 999.0], NONE).0, [20.0, 20.0, 130.0, 60.0]);
        assert_eq!(GRID.handle(r, 0, [12.4, 7.6], NONE).0, [10.0, 10.0, 110.0, 70.0]);
        assert_eq!(FREE.handle(r, 5, [0.0, 286.5], PAGE), ([20.0, 20.0, 100.0, 267.0], Took { x: None, y: Some(3) }));
        assert_eq!(FREE.handle(r, 7, [500.0, 0.0], NONE).0, [115.0, 20.0, 5.0, 60.0]);
        assert_eq!(FREE.handle(r, 1, [0.0, 500.0], NONE).0, [20.0, 75.0, 100.0, 5.0]);
    }

    #[test]
    fn points_then_lines_then_the_grid() {
        assert_eq!(GRID.point([100.6, 52.0], &[[90.0, 50.0], [100.0, 51.0], [102.0, 52.0]]), Some(1));
        assert_eq!(GRID.point([100.6, 52.0], &[[90.0, 50.0]]), None);
        assert_eq!(GRID.free([11.2, 77.7], PAGE), ([10.0, 80.0], Took { x: Some(2), y: None }));
        assert_eq!(FREE.free([61.2, 77.7], PAGE).0, [61.2, 77.7]);
    }

    #[test]
    fn straight_lines_are_the_nearest_of_eight() {
        assert_eq!(straight([0.0, 0.0], [10.0, 0.4]), [10.0, 0.0]);
        let d = straight([1.0, 1.0], [-9.0, 10.0]);
        assert!((d[0] - 1.0 + d[1] - 1.0).abs() < 1e-9 && d[1] > 10.0);
        assert_eq!(straight([3.0, 3.0], [3.0, 3.0]), [3.0, 3.0]);
    }
}
