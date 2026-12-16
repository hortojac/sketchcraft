//! Turns as the animation's channels keep them: degrees about X, then Y, then Z. And what the channels become when somebody
//! moves, turns or stretches an animated object.

use glam::{DMat3, DQuat, DVec3, EulerRot};

/// The turn of the rotation channels (Rz * Ry * Rx).
pub fn rotation(degrees: DVec3) -> DMat3 {
    let [x, y, z] = degrees.to_array().map(f64::to_radians);
    DMat3::from_euler(EulerRot::ZYX, z, y, x)
}

/// The degrees about X, Y and Z of a turn: the other way round.
pub fn degrees(m: DMat3) -> DVec3 {
    let sy = (-m.x_axis.z).clamp(-1.0, 1.0);
    // looking straight along Z, only X and Z together say anything: all of it goes to X
    let (x, z) = if sy.abs() > 0.999999 { ((-m.z_axis.y).atan2(m.y_axis.y), 0.0) } else { (m.y_axis.z.atan2(m.z_axis.z), m.x_axis.y.atan2(m.x_axis.x)) };
    DVec3::new(x.to_degrees(), sy.asin().to_degrees(), z.to_degrees())
}

/// The one turn that takes something turned `from` to turned `to`: an axis, and degrees about it.
pub fn between(from: DVec3, to: DVec3) -> (DVec3, f64) {
    let q = DQuat::from_mat3(&(rotation(to) * rotation(from).transpose()));
    let q = if q.w < 0.0 { -q } else { q };
    let half = q.xyz().length().atan2(q.w);
    if half < 1e-9 {
        return (DVec3::Z, 0.0);
    }
    (q.xyz().normalize_or(DVec3::Z), (2.0 * half).to_degrees())
}

/// A place, a turn (degrees) and a size along its own axes.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Pose {
    pub position: DVec3,
    pub rotation: DVec3,
    pub scale: DVec3,
}

/// A component's transform, taken apart. `axes`: where its three go.
pub fn split(axes: DMat3, position: DVec3) -> Pose {
    let scale = DVec3::new(axes.x_axis.length(), axes.y_axis.length(), axes.z_axis.length());
    let unit = |a: DVec3, l: f64, flat: DVec3| if l > 1e-12 { a / l } else { flat };
    let turn = DMat3::from_cols(unit(axes.x_axis, scale.x, DVec3::X), unit(axes.y_axis, scale.y, DVec3::Y), unit(axes.z_axis, scale.z, DVec3::Z));
    Pose { position, rotation: degrees(turn), scale }
}

/// What somebody did to an animated object.
#[derive(Clone, Copy, Debug)]
pub enum Edit {
    Move(DVec3),
    /// about a point: the axis, and degrees
    Turn(DVec3, DVec3, f64),
    /// from a point: how much along each axis
    Stretch(DVec3, DVec3),
}

/// The channels to key so that the object does the same on top of its animation. `pose` is what the animation gives now,
/// about `pivot`.
pub fn keyed(pose: &Pose, pivot: DVec3, edit: Edit) -> Pose {
    let here = pivot + pose.position;
    let (there, rotation, scale) = match edit {
        Edit::Move(by) => (here + by, pose.rotation, pose.scale),
        Edit::Turn(centre, axis, by) => {
            let turn = DMat3::from_quat(DQuat::from_axis_angle(axis.normalize_or(DVec3::Z), by.to_radians()));
            (centre + turn * (here - centre), degrees(turn * rotation(pose.rotation)), pose.scale)
        }
        Edit::Stretch(centre, by) => (centre + (here - centre) * by, pose.rotation, pose.scale * by),
    };
    Pose { position: there - pivot, rotation, scale }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(a: DMat3, b: DMat3) -> bool {
        a.abs_diff_eq(b, 1e-9)
    }

    #[test]
    fn degrees_and_back() {
        for x in -5..=5 {
            for y in -6..=6 {
                for z in -5..=5 {
                    let d = DVec3::new(x as f64 * 35.0, y as f64 * 15.0, z as f64 * 35.0);
                    let m = rotation(d);
                    assert!(m.abs_diff_eq(rotation(degrees(m)), 1e-6), "{d}");
                }
            }
        }
        assert!((rotation(DVec3::new(0.0, 0.0, 90.0)) * DVec3::X - DVec3::Y).length() < 1e-12);
    }

    #[test]
    fn one_turn_between_two() {
        for (a, b) in [([0.0, 0.0, 20.0], [0.0, 0.0, 50.0]), ([10.0, 20.0, 30.0], [-50.0, 80.0, 170.0]), ([0.0, 0.0, 0.0], [0.0, 180.0, 0.0])] {
            let (a, b) = (DVec3::from(a), DVec3::from(b));
            let (axis, by) = between(a, b);
            assert!(same(DMat3::from_axis_angle(axis, by.to_radians()) * rotation(a), rotation(b)), "{a} {b}");
        }
        assert_eq!(between(DVec3::X, DVec3::X), (DVec3::Z, 0.0));
    }

    #[test]
    fn a_turn_about_elsewhere_moves_it_too() {
        let pose = Pose { position: DVec3::X, rotation: DVec3::ZERO, scale: DVec3::ONE };
        let k = keyed(&pose, DVec3::ZERO, Edit::Turn(DVec3::ZERO, DVec3::Z * 3.0, 90.0));
        assert!((k.position - DVec3::Y).length() < 1e-12 && (k.rotation - DVec3::Z * 90.0).length() < 1e-9);
        let k = keyed(&pose, DVec3::X, Edit::Stretch(DVec3::ZERO, DVec3::new(2.0, 1.0, 3.0)));
        assert_eq!((k.position, k.scale), (DVec3::X * 3.0, DVec3::new(2.0, 1.0, 3.0)));
    }

    #[test]
    fn a_transform_apart() {
        let d = DVec3::new(10.0, -40.0, 100.0);
        let p = split(rotation(d) * DMat3::from_diagonal(DVec3::new(2.0, 0.5, 3.0)), DVec3::ONE);
        assert!((p.rotation - d).length() < 1e-9 && (p.scale - DVec3::new(2.0, 0.5, 3.0)).length() < 1e-12);
    }
}
