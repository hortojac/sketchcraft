//! How a picture lies on a face: the affine maps that move, turn, scale and lean it, and the four pins of Position Texture.
//!
//! Two flat spaces. "Face space" is metres on the face's plane, along two axes picked on it. "Picture space" is the
//! face's texture coordinates times the tile's size, in metres. Every corner of the face has both, and the map between
//! them is affine: picture = [`Plane::l`] (face). The whole picture (one tile) is a rectangle in picture space; the pins
//! are its corners, taken back to the face.

use glam::DVec3;

pub type P = [f64; 2];

/// An affine map of a plane: p' = [a c; b d] p + [e f].
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(transparent)]
pub struct Affine(pub [f64; 6]);

impl Affine {
    pub const IDENTITY: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn apply(&self, p: P) -> P {
        let [a, b, c, d, e, f] = self.0;
        [a * p[0] + c * p[1] + e, b * p[0] + d * p[1] + f]
    }

    pub fn det(&self) -> f64 {
        self.0[0] * self.0[3] - self.0[1] * self.0[2]
    }

    /// `self` after `first`.
    pub fn after(&self, first: &Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = first.0;
        Affine([a * a2 + c * b2, b * a2 + d * b2, a * c2 + c * d2, b * c2 + d * d2, a * e2 + c * f2 + e, b * e2 + d * f2 + f])
    }

    /// The way back; none when the map squashes the plane to a line.
    pub fn inverse(&self) -> Option<Affine> {
        let det = self.det();
        if !det.is_finite() || det.abs() < 1e-12 {
            return None;
        }
        let [a, b, c, d, e, f] = self.0;
        let [ia, ib, ic, id] = [d / det, -b / det, -c / det, a / det];
        Some(Affine([ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)]))
    }

    /// The map that sends three points to three others; none when the first three are on a line.
    pub fn between(from: [P; 3], to: [P; 3]) -> Option<Affine> {
        let corner = |[o, a, b]: [P; 3]| Affine([a[0] - o[0], a[1] - o[1], b[0] - o[0], b[1] - o[1], o[0], o[1]]);
        Some(corner(to).after(&corner(from).inverse()?))
    }

    pub fn shift(by: P) -> Affine {
        Affine([1.0, 0.0, 0.0, 1.0, by[0], by[1]])
    }

    /// The same turn, scale and lean, with `pivot` staying where it is.
    pub fn around(&self, pivot: P) -> Affine {
        let [a, b, c, d, ..] = self.0;
        Affine([a, b, c, d, pivot[0] - (a * pivot[0] + c * pivot[1]), pivot[1] - (b * pivot[0] + d * pivot[1])])
    }

    /// Scale by `s`, then turn by `degrees` (from the first axis to the second).
    pub fn turn(degrees: f64, s: P) -> Affine {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Affine([cos * s[0], sin * s[0], -sin * s[1], cos * s[1], 0.0, 0.0])
    }

    /// Scale by `s`, shear by `skew` (degrees: x is the u axis leaning along v, y the v axis leaning along u), turn by
    /// `rotation` degrees, all about `pivot`, then move by `offset`.
    pub fn about(pivot: P, offset: P, rotation: f64, s: P, skew: P) -> Affine {
        let shear = Affine([1.0, skew[1].to_radians().tan(), skew[0].to_radians().tan(), 1.0, 0.0, 0.0]);
        let lin = Affine::turn(rotation, [1.0, 1.0]).after(&shear).after(&Affine([s[0], 0.0, 0.0, s[1], 0.0, 0.0]));
        Affine::shift(offset).after(&lin.around(pivot))
    }

    /// Whether it is no use as a change: not all numbers, or it squashes the picture to nothing.
    pub fn is_flat(&self) -> bool {
        self.0.iter().any(|v| !v.is_finite()) || self.det().abs() < 1e-9
    }
}

/// A face's plane, and the map from face space to picture space.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Plane {
    pub origin: DVec3,
    pub e1: DVec3,
    pub e2: DVec3,
    pub l: Affine,
}

impl Plane {
    /// From a face's normal, its outline's points and their places in picture space. None when they are all on a line.
    /// `points` is used as room to work in.
    pub fn of(normal: DVec3, points: &mut [DVec3], picture: &[P]) -> Option<Plane> {
        let n = normal.normalize_or_zero();
        let up = if n.z.abs() < 0.9 { DVec3::Z } else { DVec3::X };
        let e1 = up.cross(n).normalize_or_zero();
        let e2 = n.cross(e1);
        let origin = *points.first()?;
        for p in points.iter_mut() {
            let q = *p - origin;
            *p = DVec3::new(q.dot(e1), q.dot(e2), 0.0);
        }
        // the three corners of the biggest triangle give the map
        let mut best = None;
        let mut area = 1e-12;
        let corners = || points.iter().zip(picture).enumerate();
        for (i, a) in corners() {
            for (j, b) in corners().skip(i + 1) {
                for (_, c) in corners().skip(j + 1) {
                    let twice = (*b.0 - *a.0).cross(*c.0 - *a.0).z.abs();
                    if twice > area {
                        area = twice;
                        best = Some([a, b, c]);
                    }
                }
            }
        }
        let best = best?;
        Some(Plane { origin, e1, e2, l: Affine::between(best.map(|(s, _)| [s.x, s.y]), best.map(|(_, p)| *p))? })
    }

    pub fn to_face(&self, p: DVec3) -> P {
        let q = p - self.origin;
        [q.dot(self.e1), q.dot(self.e2)]
    }

    pub fn to_world(&self, s: P) -> DVec3 {
        self.origin + self.e1 * s[0] + self.e2 * s[1]
    }

    /// Where a ray meets the plane; none when it runs along it or away from it.
    pub fn hit(&self, from: DVec3, way: DVec3) -> Option<P> {
        let n = self.e1.cross(self.e2);
        let toward = way.dot(n);
        if toward.abs() < 1e-9 {
            return None;
        }
        let t = (self.origin - from).dot(n) / toward;
        (t > 0.0).then(|| self.to_face(from + way * t))
    }

    /// The pins on the picture (one `tile`) under the middle of the corners at `picture`.
    pub fn pins(&self, picture: &[P], tile: P) -> Option<Pins> {
        let back = self.l.inverse()?;
        if picture.is_empty() {
            return None;
        }
        let n = picture.len() as f64;
        let mid = picture.iter().fold([0.0, 0.0], |m, p| [m[0] + p[0] / n, m[1] + p[1] / n]);
        let [w, h] = tile;
        let [x, y] = [(mid[0] / w).floor() * w, (mid[1] / h).floor() * h];
        let at = |x, y| back.apply([x, y]);
        Some(Pins { red: at(x, y), green: at(x + w, y), blue: at(x, y + h), yellow: at(x + w, y + h) })
    }

    /// A change of the picture on the face, as the change of the corners' places in picture space that makes it (what
    /// `texture_position` takes): the picture goes one way, so what a corner reads comes from the other.
    pub fn in_picture(&self, change: &Affine) -> Option<Affine> {
        Some(self.l.after(&change.inverse()?.after(&self.l.inverse()?)))
    }
}

/// The corners of the picture on the face: where it starts, along its width, up its height, and the far one.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Pins {
    pub red: P,
    pub green: P,
    pub blue: P,
    pub yellow: P,
}

#[derive(Clone, Copy, Debug)]
pub enum Pin {
    /// moves the picture, as dragging the picture itself does
    Red,
    /// turns and scales evenly about red
    Green,
    /// stretches or leans the height: red and green stay
    Blue,
    /// skews along the far diagonal: the other diagonal stays (an affine stand-in for a free "distort")
    Yellow,
}

#[derive(Clone, Copy, Debug)]
pub enum Op {
    FlipH,
    FlipV,
    Turn(f64),
}

impl Pins {
    /// The change, in face space, when `pin` is dragged by `d`. One that would flatten the picture changes nothing.
    pub fn drag(&self, pin: Pin, d: P) -> Affine {
        let sub = |a: P, b: P| [a[0] - b[0], a[1] - b[1]];
        let add = |a: P, b: P| [a[0] + b[0], a[1] + b[1]];
        let a = sub(self.green, self.red);
        let b = sub(self.blue, self.red);
        let zero = [0.0, 0.0];
        let lin = match pin {
            Pin::Red => return Affine::shift(d),
            Pin::Green => {
                let to = add(a, d);
                let size = a[0] * a[0] + a[1] * a[1];
                if size < 1e-18 || to[0] * to[0] + to[1] * to[1] < 1e-12 {
                    return Affine::IDENTITY;
                }
                let cos = (a[0] * to[0] + a[1] * to[1]) / size;
                let sin = (a[0] * to[1] - a[1] * to[0]) / size;
                return Affine([cos, sin, -sin, cos, 0.0, 0.0]).around(self.red);
            }
            Pin::Blue => Affine::between([zero, a, b], [zero, a, add(b, d)]),
            Pin::Yellow => {
                let far = add(a, b);
                let other = sub(b, a);
                Affine::between([zero, far, other], [zero, add(far, d), other])
            }
        };
        lin.filter(|m| m.det().abs() > 1e-6).map_or(Affine::IDENTITY, |m| m.around(self.red))
    }

    /// The change, in face space, of a flip or a turn about the picture's middle.
    pub fn op(&self, op: Op) -> Option<Affine> {
        let Pins { red, green, blue, yellow } = *self;
        match op {
            Op::FlipH => Affine::between([red, green, blue], [green, red, yellow]),
            Op::FlipV => Affine::between([red, green, blue], [blue, yellow, red]),
            Op::Turn(by) => Some(Affine::turn(by, [1.0, 1.0]).around([(red[0] + yellow[0]) / 2.0, (red[1] + yellow[1]) / 2.0])),
        }
    }
}

/// The perspective map from a `w` x `h` box (x right, y down) to four points on the screen, for its corners (0, 0), (w, 0),
/// (w, h), (0, h): a CSS `matrix3d`. None when the last three are on a line.
pub fn perspective(w: f64, h: f64, to: [P; 4]) -> Option<[f64; 16]> {
    let [[x0, y0], [x1, y1], [x2, y2], [x3, y3]] = to;
    let (sx, sy) = (x0 - x1 + x2 - x3, y0 - y1 + y2 - y3);
    let (ax, ay, bx, by) = (x1 - x2, y1 - y2, x3 - x2, y3 - y2);
    let det = ax * by - bx * ay;
    if det.is_nan() || det.abs() < 1e-10 {
        return None;
    }
    let g = (sx * by - bx * sy) / det;
    let k = (ax * sy - sx * ay) / det;
    let (a, d) = (x1 - x0 + g * x1, y1 - y0 + g * y1);
    let (b, e) = (x3 - x0 + k * x3, y3 - y0 + k * y3);
    Some([a / w, d / w, 0.0, g / w, b / h, e / h, 0.0, k / h, 0.0, 0.0, 1.0, 0.0, x0, y0, 0.0, 1.0])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: P, b: P) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    #[test]
    fn move_adds_the_offset() {
        let a = Affine::about([0.3, 0.4], [1.0, -2.0], 0.0, [1.0, 1.0], [0.0, 0.0]);
        assert!(close(a.apply([5.0, 5.0]), [6.0, 3.0]));
    }

    #[test]
    fn rotate_turns_about_the_pivot_and_leaves_it_put() {
        let a = Affine::about([1.0, 1.0], [0.0, 0.0], 90.0, [1.0, 1.0], [0.0, 0.0]);
        assert!(close(a.apply([1.0, 1.0]), [1.0, 1.0]));
        assert!(close(a.apply([2.0, 1.0]), [1.0, 2.0]));
    }

    #[test]
    fn scale_grows_away_from_the_pivot() {
        let a = Affine::about([1.0, 0.0], [0.0, 0.0], 0.0, [2.0, 3.0], [0.0, 0.0]);
        assert!(close(a.apply([2.0, 1.0]), [3.0, 3.0]));
    }

    #[test]
    fn skew_leans_one_axis_along_the_other() {
        let a = Affine::about([0.0, 0.0], [0.0, 0.0], 0.0, [1.0, 1.0], [45.0, 0.0]);
        assert!(close(a.apply([0.0, 2.0]), [2.0, 2.0]));
        assert!(close(a.apply([3.0, 0.0]), [3.0, 0.0]));
    }

    #[test]
    fn compose_and_flip() {
        let flip = Affine::about([0.5, 0.0], [0.0, 0.0], 0.0, [-1.0, 1.0], [0.0, 0.0]);
        assert!(close(flip.apply([0.0, 1.0]), [1.0, 1.0]));
        let twice = flip.after(&flip);
        assert!(close(twice.apply([0.2, 0.7]), [0.2, 0.7]));
        let t = Affine::about([0.0; 2], [1.0, 0.0], 0.0, [1.0; 2], [0.0; 2]);
        let r = Affine::about([0.0; 2], [0.0; 2], 90.0, [1.0; 2], [0.0; 2]);
        // rotate then move
        assert!(close(t.after(&r).apply([1.0, 0.0]), [1.0, 1.0]));
    }

    #[test]
    fn a_flat_or_broken_map_is_known() {
        assert!(Affine::about([0.0; 2], [0.0; 2], 0.0, [0.0, 1.0], [0.0; 2]).is_flat());
        assert!(Affine([f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]).is_flat());
        assert!(!Affine::IDENTITY.is_flat());
    }

    #[test]
    fn three_points_to_three_and_back() {
        let m = Affine::between([[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], [[2.0, 3.0], [4.0, 3.0], [2.0, 7.0]]).unwrap();
        assert!(close(m.apply([1.0, 1.0]), [4.0, 7.0]));
        assert!(close(m.inverse().unwrap().apply([4.0, 7.0]), [1.0, 1.0]));
        assert!(Affine::between([[0.0; 2], [1.0; 2], [2.0; 2]], [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]).is_none());
    }

    /// a leaning face with its picture turned and stretched on it
    fn leaning() -> (Plane, Vec<P>) {
        let (o, x, y) = (DVec3::new(3.0, -1.0, 2.0), DVec3::new(0.6, 0.8, 0.0), DVec3::new(0.0, 0.0, 1.0));
        let corners = [[0.0, 0.0], [4.0, 0.0], [4.0, 2.5], [1.0, 3.0]];
        let lay = Affine::about([0.0; 2], [0.2, 0.7], 25.0, [1.5, 0.8], [0.0; 2]);
        let picture: Vec<P> = corners.iter().map(|c| lay.apply(*c)).collect();
        let points = corners.map(|[a, b]| o + x * a + y * b);
        let plane = Plane::of(x.cross(y), &mut points.clone(), &picture).unwrap();
        for (p, want) in points.iter().zip(&picture) {
            assert!(close(plane.l.apply(plane.to_face(*p)), *want));
            assert!(plane.to_world(plane.to_face(*p)).distance(*p) < 1e-9);
        }
        (plane, picture)
    }

    #[test]
    fn a_dragged_pin_follows_the_pointer_and_the_others_keep_their_word() {
        let (plane, picture) = leaning();
        let pins = plane.pins(&picture, [2.0, 1.0]).unwrap();
        let d = [0.3, -0.2];
        let to = |p: P| [p[0] + d[0], p[1] + d[1]];
        for (pin, moved, stays) in [(Pin::Green, pins.green, vec![pins.red]), (Pin::Blue, pins.blue, vec![pins.red, pins.green]), (Pin::Yellow, pins.yellow, vec![pins.red])] {
            let m = pins.drag(pin, d);
            assert!(close(m.apply(moved), to(moved)), "{pin:?}");
            assert!(stays.iter().all(|p| close(m.apply(*p), *p)), "{pin:?}");
            // what the engine is told puts the picture's corner where the pin went
            let new = plane.in_picture(&m).unwrap().after(&plane.l);
            assert!(close(new.apply(to(moved)), plane.l.apply(moved)), "{pin:?}");
        }
    }

    #[test]
    fn corners_on_a_line_have_no_plane() {
        let mut line = [DVec3::ZERO, DVec3::X, DVec3::X * 2.0];
        assert!(Plane::of(DVec3::Z, &mut line, &[[0.0; 2], [1.0, 0.0], [2.0, 0.0]]).is_none());
        assert!(Plane::of(DVec3::Z, &mut [], &[]).is_none());
    }

    #[test]
    fn perspective_puts_the_box_on_the_four_points() {
        let to = [[10.0, 20.0], [210.0, 30.0], [190.0, 140.0], [0.0, 120.0]];
        let m = perspective(100.0, 50.0, to).unwrap();
        for ([x, y], want) in [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]].into_iter().zip(to) {
            let w = m[3] * x + m[7] * y + m[15];
            assert!(close([(m[0] * x + m[4] * y + m[12]) / w, (m[1] * x + m[5] * y + m[13]) / w], want));
        }
        assert!(perspective(1.0, 1.0, [[0.0; 2], [1.0; 2], [2.0; 2], [3.0; 2]]).is_none());
    }
}
