//! Where a door or window goes on a wall: centred on the click along the wall, moved along to fit, a door on the wall's
//! foot and a window at its sill.

use glam::DVec3;

/// Room an opening must leave at a wall's end and under its top.
const EDGE: f64 = 1e-3;

/// Why an opening can't go there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoFit {
    /// not the side of a wall
    NotUpright,
    /// the wall is only this wide
    Wide(f64),
    /// it would come out of the top of the wall, which is this tall
    Tall(f64),
}

/// The start along the wall and the foot height of a `w` x `h` opening centred at `centre`, `up` above the foot of a wall
/// that runs `along.0` to `along.1` and `z.0` to `z.1`.
pub fn place(along: (f64, f64), z: (f64, f64), centre: f64, w: f64, h: f64, up: f64) -> Result<(f64, f64), NoFit> {
    if w > along.1 - along.0 - EDGE {
        return Err(NoFit::Wide(along.1 - along.0));
    }
    let foot = z.0 + up;
    if foot + h > z.1 - EDGE {
        return Err(NoFit::Tall(z.1 - z.0));
    }
    // (max then min, not clamp: that stops the program on a wall measured as not a number)
    Ok(((centre - w / 2.0).max(along.0).min(along.1 - w), foot))
}

/// The way along a wall with outward normal `n`: (-n) x Z. None when the face is not upright.
pub fn along(n: DVec3) -> Option<DVec3> {
    if n.z.abs() > 1e-3 || n.length() < 0.5 {
        return None;
    }
    (-n).cross(DVec3::Z).try_normalize()
}

/// The corners (lower left, lower right, upper right, upper left) of the opening on the upright face `outer`.
pub fn corners(outer: &[DVec3], n: DVec3, at: DVec3, w: f64, h: f64, up: f64) -> Result<[DVec3; 4], NoFit> {
    let dir = along(n).ok_or(NoFit::NotUpright)?;
    let (Some(&p0), true) = (outer.first(), outer.len() >= 3) else { return Err(NoFit::NotUpright) };
    let ext = |g: &dyn Fn(&DVec3) -> f64| outer.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(g(p)), h.max(g(p))));
    let (left, foot) = place(ext(&|p| p.dot(dir)), ext(&|p| p.z), at.dot(dir), w, h, up)?;
    // on the face's plane: from a corner, along and up within it
    let on = |s: f64, z: f64| (p0 + dir * (s - p0.dot(dir))).with_z(z);
    Ok([on(left, foot), on(left + w, foot), on(left + w, foot + h), on(left, foot + h)])
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: DVec3 = DVec3::NEG_Y;
    /// the front of a 6 m wall along x, 2.7 m tall
    fn wall() -> [DVec3; 4] {
        [[0.0, -0.1, 0.0], [6.0, -0.1, 0.0], [6.0, -0.1, 2.7], [0.0, -0.1, 2.7]].map(DVec3::from)
    }

    #[test]
    fn centres_on_the_click_at_its_sill_and_stays_in_the_wall() {
        let c = corners(&wall(), N, DVec3::new(2.0, -0.1, 1.7), 1.0, 1.2, 0.9).unwrap();
        assert!(c[0].distance(DVec3::new(1.5, -0.1, 0.9)) < 1e-12 && c[2].distance(DVec3::new(2.5, -0.1, 2.1)) < 1e-12);
        let end = corners(&wall(), N, DVec3::new(5.9, -0.1, 1.0), 0.9, 2.1, 0.0).unwrap();
        assert!((end[1].x - 6.0).abs() < 1e-12 && end[0].z == 0.0);
    }

    #[test]
    fn says_why_it_does_not_fit() {
        let at = DVec3::new(3.0, -0.1, 1.0);
        assert_eq!(corners(&wall(), N, at, 7.0, 2.1, 0.0), Err(NoFit::Wide(6.0)));
        assert_eq!(corners(&wall(), N, at, 1.0, 2.5, 0.9), Err(NoFit::Tall(2.7)));
        assert_eq!(corners(&wall(), DVec3::Z, at, 1.0, 1.0, 0.0), Err(NoFit::NotUpright));
        assert_eq!(corners(&[], N, at, 1.0, 1.0, 0.0), Err(NoFit::NotUpright));
    }
}
