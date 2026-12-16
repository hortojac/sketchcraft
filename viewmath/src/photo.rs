//! Match Photo: find the camera that took a photo from lines drawn along
//! its edges. Two lines that are parallel along the red axis in the world
//! meet at a vanishing point in the photo; so do two along the green axis.
//! From those two points (and the photo's center as the lens axis):
//!
//! - focal length: the directions to two perpendicular vanishing points are
//!   perpendicular, so f^2 = -(v_red . v_green) (centered pixel coordinates)
//! - orientation: the red and green axes point at (or away from) their
//!   vanishing points, the way the first line of each pair is drawn; blue
//!   is their cross product, kept pointing up in the photo
//! - position: the world origin sits on the ray through the origin marker,
//!   `distance` meters out (that sets the scale)
//!
//! - with a pair of lines along upright edges too, the camera is the one that fits all six best (`fit`): a hand places a line
//!   a pixel or two off, and on a dresser's short side that alone can make its depth 15% wrong. The third pair halves it
//!
//! Sizes (#357): a photo alone has no scale, and a point in it is a whole ray. But a point on one of the three faces that meet
//! at the origin marker is one place, so a line drawn on such a face has a length. One whose real length is known gives the
//! distance, and with that every other line gives its own.

use glam::{DMat3, DMat4, DQuat, DVec2, DVec3, DVec4};

/// Two points in photo pixels: x1, y1, x2, y2.
pub type Line = [f64; 4];

/// Why lines make no camera, or no size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// a pair of lines is parallel in the photo
    Parallel,
    /// the vanishing points are on the same side of the photo's center
    NoPerspective,
    /// an end of the known size isn't on its face: past the horizon, or the face is seen edge on
    OffFace,
}

impl Wrong {
    pub fn says(self) -> &'static str {
        match self {
            Wrong::Parallel => "each pair of lines must point toward a common point (they're parallel in the photo)",
            Wrong::NoPerspective => "those lines don't make a real perspective: the red and green vanishing points must be on opposite sides of the photo's center",
            Wrong::OffFace => "the known size isn't on that face: draw it on one of the faces that meet at the yellow dot, and say which",
        }
    }
}

/// A face through the origin marker, by the axes that run in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Face {
    /// red and blue
    #[default]
    Front,
    /// green and blue
    Side,
    /// red and green: the top, or the floor
    Flat,
}

impl Face {
    pub fn normal(self) -> DVec3 {
        match self {
            Face::Front => DVec3::Y,
            Face::Side => DVec3::X,
            Face::Flat => DVec3::Z,
        }
    }
}

/// The camera that took the photo, but for how far away it was.
pub struct PhotoCamera {
    /// to the world from the camera (x right, y up, looking down -z)
    turn: DMat3,
    /// from the camera to the origin marker, in the world
    to_origin: DVec3,
    center: DVec2,
    /// in pixels
    focal: f64,
    /// vertical field of view, degrees
    pub fov: f64,
}

/// A line this close to an axis of its face was meant to run along it: the cosine of 4 degrees.
const STRAIGHT: f64 = 0.997_564;

impl PhotoCamera {
    pub fn eye(&self, distance: f64) -> DVec3 {
        -self.to_origin * distance
    }

    pub fn target(&self, distance: f64) -> DVec3 {
        self.eye(distance) + self.turn * DVec3::new(0.0, 0.0, -distance)
    }

    /// Where a photo point is on a face, with the camera `distance` from the origin.
    pub fn on_face(&self, p: DVec2, face: Face, distance: f64) -> Option<DVec3> {
        let ray = (self.turn * DVec3::new(p.x - self.center.x, self.center.y - p.y, -self.focal)).normalize();
        let n = face.normal();
        let (eye, toward) = (self.eye(distance), n.dot(ray));
        let t = -n.dot(eye) / toward;
        // in front of the camera, and not so far along a grazing face that a pixel is worth meters
        (toward.abs() > 1e-4 && t > 0.0 && t < distance * 25.0).then(|| {
            let at = eye + ray * t;
            at - n * n.dot(at)
        })
    }

    /// The two ends of a line drawn on a face, the second moved onto the axis it nearly follows.
    pub fn ends(&self, l: Line, face: Face, distance: f64) -> Option<(DVec3, DVec3)> {
        let a = self.on_face(DVec2::new(l[0], l[1]), face, distance)?;
        let b = self.on_face(DVec2::new(l[2], l[3]), face, distance)?;
        let d = b - a;
        let long = d.length();
        if long < distance * 1e-6 {
            return None;
        }
        let straight = [DVec3::X, DVec3::Y, DVec3::Z].into_iter().find(|k| d.dot(*k).abs() >= long * STRAIGHT);
        Some((a, straight.map_or(b, |k| a + k * d.dot(k))))
    }

    /// How far the camera was, for a line on a face to be `length` long.
    pub fn distance_for(&self, l: Line, face: Face, length: f64) -> Result<f64, Wrong> {
        // sizes grow with the distance, so one look from one meter away tells it
        let (a, b) = self.ends(l, face, 1.0).ok_or(Wrong::OffFace)?;
        Ok(length / a.distance(b))
    }
}

/// Where two image lines (x1, y1, x2, y2) meet.
fn meet(a: [f64; 4], b: [f64; 4]) -> Option<DVec2> {
    let (p, r) = (DVec2::new(a[0], a[1]), DVec2::new(a[2] - a[0], a[3] - a[1]));
    let (q, s) = (DVec2::new(b[0], b[1]), DVec2::new(b[2] - b[0], b[3] - b[1]));
    let den = r.perp_dot(s);
    if den.abs() < 1e-9 * r.length() * s.length() {
        return None;
    }
    Some(p + r * ((q - p).perp_dot(s) / den))
}

/// How far the ends of the six lines are, in pixels, from lines that do run along the axes `m` with the lens `f`.
fn misses(m: &DMat3, f: f64, lines: &[(DVec3, DVec2, DVec2); 6]) -> [f64; 12] {
    let mut out = [0.0; 12];
    for ((axis, a, b), o) in lines.iter().zip(out.chunks_exact_mut(2)) {
        let v = *m * *axis;
        let mid = (*a + *b) / 2.0;
        // from the line's middle, toward where that axis vanishes
        let side = DVec2::new(-f * v.x - mid.x * v.z, -f * v.y - mid.y * v.z).perp().normalize_or_zero();
        if let [p, q] = o {
            *p = side.dot(*a - mid);
            *q = side.dot(*b - mid);
        }
    }
    out
}

/// The axes and lens that fit all six lines best (least squares, from a first answer; a few steps of Gauss-Newton).
fn fit(start: DMat3, f: f64, lines: &[(DVec3, DVec2, DVec2); 6]) -> Option<(DMat3, f64)> {
    const STEP: f64 = 1e-6;
    let (mut m, mut lens) = (start, f);
    let turned = |m: &DMat3, by: DVec3| DMat3::from_quat(DQuat::from_scaled_axis(by)) * *m;
    for _ in 0..30 {
        let now = misses(&m, lens, lines);
        let tries = [misses(&turned(&m, DVec3::X * STEP), lens, lines), misses(&turned(&m, DVec3::Y * STEP), lens, lines), misses(&turned(&m, DVec3::Z * STEP), lens, lines), misses(&m, lens * (1.0 + STEP), lines)];
        // the normal equations: how each of the four changes every miss
        let (mut a, mut b) = (DMat4::ZERO, DVec4::ZERO);
        let [x, y, z, w] = &tries;
        for ((((e, x), y), z), w) in now.iter().zip(x).zip(y).zip(z).zip(w) {
            let j = (DVec4::new(*x, *y, *z, *w) - DVec4::splat(*e)) / STEP;
            a += DMat4::from_cols(j * j.x, j * j.y, j * j.z, j * j.w);
            b += j * *e;
        }
        let damp = (a.x_axis.x + a.y_axis.y + a.z_axis.z + a.w_axis.w) * 1e-9;
        let by = -((a + DMat4::from_diagonal(DVec4::splat(damp))).inverse() * b);
        if !by.is_finite() {
            return None;
        }
        m = turned(&m, by.truncate());
        lens *= 1.0 + by.w.clamp(-0.3, 0.3);
        if by.length() < 1e-12 {
            break;
        }
    }
    // a lens nothing like the first answer's is a worse one
    (lens.is_finite() && lens > f * 0.2 && lens < f * 5.0).then_some((m, lens))
}

/// Solve the camera. Lines and the origin are in photo pixels (x right,
/// y down); `width` x `height` is the photo's size. `blue`: two lines along
/// upright edges, when there are some, for a closer answer.
pub fn solve(width: f64, height: f64, red: [Line; 2], green: [Line; 2], blue: Option<[Line; 2]>, origin: [f64; 2]) -> Result<PhotoCamera, Wrong> {
    let c = DVec2::new(width / 2.0, height / 2.0);
    // centered, y up
    let cen = |p: DVec2| DVec2::new(p.x - c.x, c.y - p.y);
    let (Some(vr), Some(vg)) = (meet(red[0], red[1]), meet(green[0], green[1])) else {
        return Err(Wrong::Parallel);
    };
    let (vr, vg) = (cen(vr), cen(vg));
    let f2 = -vr.dot(vg);
    if f2 <= 0.0 {
        return Err(Wrong::NoPerspective);
    }
    let f = f2.sqrt();
    // camera space: x right, y up, looking down -z
    // A vanishing point can't tell +axis from -axis. The first line of each
    // pair is drawn toward +axis: if going that way approaches the vanishing
    // point, the axis points into the photo, else out of it.
    let o = cen(DVec2::new(origin[0], origin[1]));
    let along = |l: [f64; 4]| DVec2::new(l[2] - l[0], l[1] - l[3]);
    let ahead = |vp: DVec2, l: [f64; 4]| if (vp - o).dot(along(l)) >= 0.0 { 1.0 } else { -1.0 };
    let x = DVec3::new(vr.x, vr.y, -f).normalize() * ahead(vr, red[0]);
    let y = DVec3::new(vg.x, vg.y, -f).normalize() * ahead(vg, green[0]);
    let mut z = x.cross(y).normalize();
    if z.y < 0.0 {
        // blue must point up in the photo (green follows from blue x red)
        z = -z;
    }
    let y = z.cross(x).normalize();
    // world axes in camera space are the columns: camera <- world
    let mut m = DMat3::from_cols(x, y, z);
    let mut f = f;
    if let Some([b0, b1]) = blue {
        let [r0, r1] = red;
        let [g0, g1] = green;
        let l = |axis: DVec3, l: Line| (axis, cen(DVec2::new(l[0], l[1])), cen(DVec2::new(l[2], l[3])));
        let lines = [l(DVec3::X, r0), l(DVec3::X, r1), l(DVec3::Y, g0), l(DVec3::Y, g1), l(DVec3::Z, b0), l(DVec3::Z, b1)];
        (m, f) = fit(m, f, &lines).ok_or(Wrong::NoPerspective)?;
    }
    let world_from_cam = m.transpose();
    let to_origin = world_from_cam * DVec3::new(o.x, o.y, -f).normalize();
    let fov = 2.0 * (height / 2.0 / f).atan().to_degrees();
    Ok(PhotoCamera { turn: world_from_cam, to_origin, center: c, focal: f, fov })
}
