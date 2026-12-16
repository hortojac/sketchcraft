//! The Texture Paint brush: which texels of a picture a dab reaches, and how strongly. The engine paints the real picture
//! with it (core's texpaint.rs) and the window the preview.

use glam::DVec3;

/// How far (in pixels) a triangle's texels are grown so a seam leaves no unpainted line between islands.
pub const BLEED: f64 = 0.75;

/// Brush weight 0..1 at distance `d` from the centre of a brush of radius `r`: full inside `hardness * r`, then a smooth
/// fall to nothing at `r`. Hardness 1 is a hard disc; 0 is a fully soft brush.
pub fn falloff(d: f64, r: f64, hardness: f64) -> f64 {
    if r <= 0.0 || d >= r {
        return 0.0;
    }
    let inner = hardness.clamp(0.0, 1.0) * r;
    if d <= inner {
        return 1.0;
    }
    let t = ((d - inner) / (r - inner)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// The pixel (x right, y down, fractional) a texture coordinate (tiles, v up) lands on.
pub fn uv_to_pixel(uv: [f64; 2], w: u32, h: u32) -> [f64; 2] {
    [uv[0] * w as f64, (1.0 - uv[1]) * h as f64]
}

/// A triangle of a face: its corners in 3D and where they land on the picture (pixels).
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Tri {
    pub p: [DVec3; 3],
    pub px: [[f64; 2]; 3],
}

/// The texels from `x0` to `x1` and `y0` to `y1`, all four in it (none when an end comes before its start).
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub x0: i64,
    pub x1: i64,
    pub y0: i64,
    pub y1: i64,
}

impl Span {
    fn clipped(lo: [f64; 2], hi: [f64; 2], w: u32, h: u32) -> Span {
        Span {
            x0: lo[0].floor().max(0.0) as i64,
            x1: hi[0].ceil().min(w as f64 - 1.0) as i64,
            y0: lo[1].floor().max(0.0) as i64,
            y1: hi[1].ceil().min(h as f64 - 1.0) as i64,
        }
    }
    /// How many texels it has.
    pub fn area(&self) -> u64 {
        ((self.x1 - self.x0 + 1).max(0) as u64) * ((self.y1 - self.y0 + 1).max(0) as u64)
    }
}

/// The texels `row` walks for a pixel triangle: its box within `lo..=hi`, grown by the bleed, clipped to the `w` x `h`
/// picture (None for a triangle that isn't numbers).
pub fn span(t: &[[f64; 2]; 3], w: u32, h: u32, lo: [f64; 2], hi: [f64; 2], bleed: f64) -> Option<Span> {
    let grow = bleed.max(0.0);
    let [a, b, c] = *t;
    let min = [a[0].min(b[0]).min(c[0]), a[1].min(b[1]).min(c[1])];
    let max = [a[0].max(b[0]).max(c[0]), a[1].max(b[1]).max(c[1])];
    if ![min[0], max[0], min[1], max[1]].iter().all(|v| v.is_finite()) {
        return None;
    }
    Some(Span::clipped([min[0].max(lo[0]) - grow, min[1].max(lo[1]) - grow], [max[0].min(hi[0]) + grow, max[1].min(hi[1]) + grow], w, h))
}

/// The texels of row `y` of a triangle's span: `f(x, barycentric)` for each whose centre is inside the triangle or within
/// `bleed` pixels of it (the coordinates are then pulled back inside, so a point on the triangle is used). A negative bleed
/// takes only texels strictly inside (no growing, none on an edge).
pub fn row(t: &[[f64; 2]; 3], s: &Span, y: i64, bleed: f64, mut f: impl FnMut(u32, [f64; 3])) {
    for x in s.x0..=s.x1 {
        let q = [x as f64 + 0.5, y as f64 + 0.5];
        let Some(mut l) = bary(t, q) else { return };
        if bleed < 0.0 {
            if l.iter().any(|v| *v <= 1e-9) {
                continue;
            }
        } else if l.iter().any(|v| *v < 0.0) {
            let d = seg_dist(t[0], t[1], q).min(seg_dist(t[1], t[2], q)).min(seg_dist(t[2], t[0], q));
            if d > bleed {
                continue;
            }
            l = l.map(|v| v.max(0.0));
            let s: f64 = l.iter().sum();
            if s <= 0.0 {
                continue;
            }
            l = l.map(|v| v / s);
        }
        f(x as u32, l);
    }
}

/// Barycentric coordinates of pixel point `q` in the pixel triangle (None for a degenerate triangle).
fn bary(t: &[[f64; 2]; 3], q: [f64; 2]) -> Option<[f64; 3]> {
    let d = (t[1][1] - t[2][1]) * (t[0][0] - t[2][0]) + (t[2][0] - t[1][0]) * (t[0][1] - t[2][1]);
    if d.abs() < 1e-12 {
        return None;
    }
    let l0 = ((t[1][1] - t[2][1]) * (q[0] - t[2][0]) + (t[2][0] - t[1][0]) * (q[1] - t[2][1])) / d;
    let l1 = ((t[2][1] - t[0][1]) * (q[0] - t[2][0]) + (t[0][0] - t[2][0]) * (q[1] - t[2][1])) / d;
    Some([l0, l1, 1.0 - l0 - l1])
}

fn seg_dist(a: [f64; 2], b: [f64; 2], q: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-18 { 0.0 } else { (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) };
    dist([a[0] + dx * t, a[1] + dy * t], q)
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt()
}

/// Barycentric coordinates of a point on the triangle's plane (3D).
pub fn bary3(p: &[DVec3; 3], q: DVec3) -> Option<[f64; 3]> {
    let (v0, v1, v2) = (p[1] - p[0], p[2] - p[0], q - p[0]);
    let (d00, d01, d11, d20, d21) = (v0.dot(v0), v0.dot(v1), v1.dot(v1), v2.dot(v0), v2.dot(v1));
    let den = d00 * d11 - d01 * d01;
    if den.abs() < 1e-18 {
        return None;
    }
    let b1 = (d11 * d20 - d01 * d21) / den;
    let b2 = (d00 * d21 - d01 * d20) / den;
    Some([1.0 - b1 - b2, b1, b2])
}

/// The largest stretch (pixels per metre) of the map from a triangle's plane to the picture; a bound for how far a dab
/// can reach on the picture. None for a degenerate triangle.
fn max_stretch(t: &Tri) -> Option<f64> {
    let e1 = t.p[1] - t.p[0];
    let e2 = t.p[2] - t.p[0];
    let n = e1.cross(e2);
    if n.length() < 1e-14 {
        return None;
    }
    let a = e1.normalize();
    let b = n.normalize().cross(a);
    // plane coordinates of the corners: (0,0), (|e1|, 0), (e2.a, e2.b)
    let m = [[e1.length(), 0.0], [e2.dot(a), e2.dot(b)]];
    let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
    if det.abs() < 1e-18 {
        return None;
    }
    let dp = [[t.px[1][0] - t.px[0][0], t.px[1][1] - t.px[0][1]], [t.px[2][0] - t.px[0][0], t.px[2][1] - t.px[0][1]]];
    // J (2x2, columns: d px / d a, d px / d b) = dp^T * m^-1
    let inv = [[m[1][1] / det, -m[0][1] / det], [-m[1][0] / det, m[0][0] / det]];
    let j = |r: usize, c: usize| dp[0][r & 1] * inv[0][c & 1] + dp[1][r & 1] * inv[1][c & 1];
    let (p, q, s) = (j(0, 0) * j(0, 0) + j(1, 0) * j(1, 0), j(0, 0) * j(0, 1) + j(1, 0) * j(1, 1), j(0, 1) * j(0, 1) + j(1, 1) * j(1, 1));
    let tr = p + s;
    let disc = ((p - s) * (p - s) / 4.0 + q * q).sqrt();
    Some((tr / 2.0 + disc).max(0.0).sqrt())
}

/// A triangle as a brush goes over it. What a dab needs of it is worked out at the first one that comes near.
pub struct Painted<'a> {
    pub tri: &'a Tri,
    lo: DVec3,
    hi: DVec3,
    /// the plane's normal and the stretch; Some(None): it has no area
    plane: Option<Option<(DVec3, f64)>>,
}

impl<'a> Painted<'a> {
    pub fn new(tri: &'a Tri) -> Painted<'a> {
        let [a, b, c] = tri.p;
        Painted { tri, lo: a.min(b).min(c), hi: a.max(b).max(c), plane: None }
    }

    /// The pixel box a dab at `q` can reach on the triangle's picture; None when it doesn't come near.
    pub fn dab(&mut self, q: DVec3, radius: f64) -> Option<([f64; 2], [f64; 2])> {
        if (self.lo - q).max(q - self.hi).max(DVec3::ZERO).length() >= radius {
            return None;
        }
        let Tri { p, px } = self.tri;
        let (n, stretch) = (*self.plane.get_or_insert_with(|| Some(((p[1] - p[0]).cross(p[2] - p[0]).normalize(), max_stretch(self.tri)?))))?;
        // where the dab's centre lands on the picture (extrapolated if it is outside the triangle), and how far the brush
        // can reach in the triangle's plane
        let height = (q - p[0]).dot(n);
        if height.abs() >= radius {
            return None;
        }
        let rho = (radius * radius - height.abs() * height.abs()).sqrt();
        let bc = bary3(p, q - n * height)?;
        let c = [bc[0] * px[0][0] + bc[1] * px[1][0] + bc[2] * px[2][0], bc[0] * px[0][1] + bc[1] * px[1][1] + bc[2] * px[2][1]];
        let reach = rho * stretch + 1.5;
        Some(([c[0] - reach, c[1] - reach], [c[0] + reach, c[1] + reach]))
    }
}

/// A row of a dab at `q` on the model: `f(x, weight)` for each texel it reaches. Distances are measured in 3D, so a brush
/// that straddles a seam paints both sides, wherever each lands on the picture.
pub fn dab_row(t: &Tri, s: &Span, y: i64, q: DVec3, radius: f64, hardness: f64, mut f: impl FnMut(u32, f64)) {
    row(&t.px, s, y, BLEED, |x, l| {
        let p = t.p[0] * l[0] + t.p[1] * l[1] + t.p[2] * l[2];
        let wt = falloff(p.distance(q), radius, hardness);
        if wt > 0.0 {
            f(x, wt);
        }
    });
}

/// A round dab straight on the picture: its middle and its radius, in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Disc {
    c: [f64; 2],
    r: f64,
}

impl Disc {
    /// `uv` in tiles (v up), `radius` in tiles of the picture's width.
    pub fn new(uv: [f64; 2], radius: f64, w: u32, h: u32) -> Disc {
        Disc { c: uv_to_pixel(uv, w, h), r: radius * w as f64 }
    }
    pub fn span(&self, w: u32, h: u32) -> Span {
        let Disc { c, r } = *self;
        Span::clipped([c[0] - r, c[1] - r], [c[0] + r, c[1] + r], w, h)
    }
    pub fn row(&self, s: &Span, y: i64, hardness: f64, mut f: impl FnMut(u32, f64)) {
        for x in s.x0..=s.x1 {
            let wt = falloff(dist([x as f64 + 0.5, y as f64 + 0.5], self.c), self.r, hardness);
            if wt > 0.0 {
                f(x as u32, wt);
            }
        }
    }
}
