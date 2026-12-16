//! Catmull-Clark: one step takes a cage of faces to a smoother one of quads, one per corner of every old face. Edges marked
//! as creases stay sharp; open borders keep their outline. The engine builds the surface with it (core's subd.rs), and the
//! window draws it while a cage is dragged.

use glam::DVec3;

#[derive(Clone, Copy)]
pub struct Mesh<'a> {
    pub points: &'a [DVec3],
    /// how many corners each face has; None: four each
    pub sizes: Option<&'a [u32]>,
    /// the faces' corners in a row, as places in `points`
    pub corners: &'a [u32],
    /// for each corner, 1 when the edge from it to the face's next one is creased
    pub creased: &'a [u8],
}

impl Mesh<'_> {
    fn faces(&self) -> usize {
        self.sizes.map_or(self.corners.len() / 4, |s| s.len())
    }
    /// Each face's corners, from which to which.
    fn each(&self) -> impl Iterator<Item = core::ops::Range<usize>> + '_ {
        let mut at = 0;
        (0..self.faces()).map(move |f| {
            let from = at;
            at += self.sizes.map_or(4, |s| s.get(f).copied().unwrap_or(0) as usize);
            from..at
        })
    }
}

/// Room to work in: what is in it before doesn't matter.
pub struct Work<'a> {
    /// one for each face
    pub centres: &'a mut [DVec3],
    /// one for each point
    pub around: &'a mut [Around],
    /// one for each corner (there are no more edges than corners)
    pub edges: &'a mut [Edge],
    /// one for each corner
    pub sides: &'a mut [Side],
    /// two for each corner
    pub order: &'a mut [u32],
    /// one for each point, and one more
    pub starts: &'a mut [u32],
}

/// What is round a point.
#[derive(Clone, Copy, Default)]
pub struct Around {
    centres: DVec3,
    mids: DVec3,
    faces: u32,
    edges: u32,
    sharp: u32,
    /// the far ends of its first two sharp edges
    along: [u32; 2],
}

#[derive(Clone, Copy, Default)]
pub struct Edge {
    ends: [u32; 2],
    faces: u32,
    /// the first two
    on: [u32; 2],
    creased: u32,
}

impl Edge {
    /// A crease, a border, or where more than two faces meet.
    fn sharp(&self) -> bool {
        self.faces != 2 || self.creased != 0
    }
}

/// A face's side, from one corner to the next.
#[derive(Clone, Copy, Default)]
pub struct Side {
    /// lower first
    ends: [u32; 2],
    face: u32,
    edge: u32,
}

/// The smoother mesh, all quads: four corners for each old one, in the old faces' order.
pub struct Out<'a> {
    /// room for as many as the old points, corners and faces together
    pub points: &'a mut [DVec3],
    pub corners: &'a mut [u32],
    pub creased: &'a mut [u8],
}

/// One step. How many points it made, or None when a corner isn't in the list of points or there isn't the room. The old
/// points come first, moved, then one for each edge (by its ends, lower first), then one for each face.
pub fn step(m: &Mesh, work: Work, out: Out) -> Option<usize> {
    let Work { centres, around, edges, sides, order, starts } = work;
    let n = m.points.len();
    let point = |i: u32| m.points.get(i as usize).copied();
    let around = around.get_mut(..n)?;
    around.fill(Around::default());
    for (f, (face, centre)) in m.each().zip(centres.iter_mut()).enumerate() {
        let corners = m.corners.get(face.clone())?;
        let mut sum = DVec3::ZERO;
        for &i in corners {
            sum += point(i)?;
        }
        *centre = sum / corners.len() as f64;
        let next = corners.iter().skip(1).chain(corners.first());
        for ((&a, &b), side) in corners.iter().zip(next).zip(sides.get_mut(face)?) {
            *side = Side { ends: [a.min(b), a.max(b)], face: f as u32, edge: 0 };
            let v = around.get_mut(a as usize)?;
            v.centres += *centre;
            v.faces += 1;
        }
    }

    // the sides by their ends, lower first: those with the same two are one edge
    let count = m.corners.len();
    let (first, second) = order.split_at_mut_checked(count)?;
    let second = second.get_mut(..count)?;
    let starts = starts.get_mut(..n + 1)?;
    first.iter_mut().enumerate().for_each(|(i, o)| *o = i as u32);
    sort(sides, 1, first, second, starts)?;
    sort(sides, 0, second, first, starts)?;
    let mut made = 0;
    let mut last = None;
    for &i in first.iter() {
        let side = sides.get_mut(i as usize)?;
        if last != Some(side.ends) {
            last = Some(side.ends);
            *edges.get_mut(made)? = Edge { ends: side.ends, ..Edge::default() };
            made += 1;
        }
        side.edge = made as u32 - 1;
        let e = edges.get_mut(made - 1)?;
        if let Some(on) = e.on.get_mut(e.faces as usize) {
            *on = side.face;
        }
        e.faces += 1;
        e.creased |= m.creased.get(i as usize).copied().unwrap_or(0) as u32;
    }
    let edges = edges.get(..made)?;

    for e in edges {
        let [a, b] = e.ends;
        let mid = (point(a)? + point(b)?) / 2.0;
        for (v, other) in [(a, b), (b, a)] {
            let v = around.get_mut(v as usize)?;
            v.mids += mid;
            v.edges += 1;
            if e.sharp() {
                if let Some(to) = v.along.get_mut(v.sharp as usize) {
                    *to = other;
                }
                v.sharp += 1;
            }
        }
    }

    for ((&p, v), to) in m.points.iter().zip(around.iter()).zip(out.points.iter_mut()) {
        *to = match v.sharp {
            // a corner (3+ sharp edges) stays put
            3.. => p,
            // on a crease or a border: only the crease neighbors pull
            2 => (p * 6.0 + point(v.along[0])? + point(v.along[1])?) / 8.0,
            _ if v.edges == 0 || v.faces == 0 => p,
            _ => {
                let nv = v.edges as f64;
                (v.centres / v.faces as f64 + v.mids / nv * 2.0 + p * (nv - 3.0)) / nv
            }
        };
    }
    for (e, to) in edges.iter().zip(out.points.get_mut(n..n + made)?) {
        let ends = point(e.ends[0])? + point(e.ends[1])?;
        let on = |k: u32| centres.get(k as usize).copied();
        *to = if e.sharp() { ends / 2.0 } else { (ends + on(e.on[0])? + on(e.on[1])?) / 4.0 };
    }
    let base = n + made;
    let total = base + m.faces();
    out.points.get_mut(base..total)?.iter_mut().zip(centres.iter()).for_each(|(to, p)| *to = *p);

    let mut quads = out.corners.as_chunks_mut().0.iter_mut().zip(out.creased.as_chunks_mut().0);
    for (f, face) in m.each().enumerate() {
        let sides = sides.get(face.clone())?;
        let mut before = sides.last()?;
        for (&corner, side) in m.corners.get(face)?.iter().zip(sides) {
            let (quad, creased) = quads.next()?;
            let crease = |s: &Side| edges.get(s.edge as usize).map_or(0, |e| e.creased as u8);
            // a crease splits in two and stays a crease
            *quad = [corner, n as u32 + side.edge, (base + f) as u32, n as u32 + before.edge];
            *creased = [crease(side), 0, 0, crease(before)];
            before = side;
        }
    }
    Some(total)
}

/// `from`, sorted by one end of each side, into `to`; those with the same one stay in the order they were.
fn sort(sides: &[Side], end: usize, from: &[u32], to: &mut [u32], starts: &mut [u32]) -> Option<()> {
    let of = |i: u32| Some(*sides.get(i as usize)?.ends.get(end)? as usize);
    starts.fill(0);
    for &i in from {
        *starts.get_mut(of(i)? + 1)? += 1;
    }
    let mut sum = 0;
    for s in starts.iter_mut() {
        sum += *s;
        *s = sum;
    }
    for &i in from {
        let at = starts.get_mut(of(i)?)?;
        *to.get_mut(*at as usize)? = i;
        *at += 1;
    }
    Some(())
}

/// The two triangles of a quad (as places in it), split along the shorter diagonal.
pub fn halves(p: &[DVec3; 4]) -> [[usize; 3]; 2] {
    if p[0].distance(p[2]) <= p[1].distance(p[3]) {
        [[0, 1, 2], [0, 2, 3]]
    } else {
        [[0, 1, 3], [1, 2, 3]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn smooth(points: &[DVec3], sizes: &[u32], corners: &[u32], creased: &[u8]) -> Option<(Vec<DVec3>, Vec<u32>, Vec<u8>)> {
        let (n, f, k) = (points.len(), sizes.len(), corners.len());
        let (mut p, mut c, mut s) = (vec![DVec3::ZERO; n + f + k], vec![0; 4 * k], vec![0; 4 * k]);
        let work = Work {
            centres: &mut vec![DVec3::ZERO; f],
            around: &mut vec![Around::default(); n],
            edges: &mut vec![Edge::default(); k],
            sides: &mut vec![Side::default(); k],
            order: &mut vec![0; 2 * k],
            starts: &mut vec![0; n + 1],
        };
        let made = step(&Mesh { points, sizes: Some(sizes), corners, creased }, work, Out { points: &mut p, corners: &mut c, creased: &mut s })?;
        p.truncate(made);
        Some((p, c, s))
    }

    fn cube() -> Vec<DVec3> {
        (0..8).map(|i| DVec3::new((i & 1) as f64, (i >> 1 & 1) as f64, (i >> 2) as f64) * 2.0 - 1.0).collect()
    }
    const SIDES: [u32; 24] = [0, 2, 3, 1, 4, 5, 7, 6, 0, 1, 5, 4, 2, 6, 7, 3, 0, 4, 6, 2, 1, 3, 7, 5];

    #[test]
    fn a_cube_rounds() {
        let (p, c, s) = smooth(&cube(), &[4; 6], &SIDES, &[0; 24]).unwrap();
        // 8 corners, 12 edges, 6 faces
        assert_eq!((p.len(), c.len()), (26, 96));
        assert!(p[..8].iter().all(|q| (q.abs() - DVec3::splat(5.0 / 9.0)).length() < 1e-12));
        assert!(p[8..20].iter().all(|q| (q.length() - 0.75 * 2f64.sqrt()).abs() < 1e-12));
        assert!(p[20..].iter().all(|q| (q.length() - 1.0).abs() < 1e-12));
        assert!(s.iter().all(|s| *s == 0));
    }

    #[test]
    fn creases_and_borders_stay() {
        // every edge creased: the cube keeps its corners, and the halves are still creased
        let (p, _, s) = smooth(&cube(), &[4; 6], &SIDES, &[1; 24]).unwrap();
        assert_eq!(p[..8], cube()[..]);
        assert_eq!(s.iter().filter(|s| **s == 1).count(), 48);
        // a lone triangle's edges stay straight
        let t = [DVec3::ZERO, DVec3::X, DVec3::Y];
        let (p, ..) = smooth(&t, &[3], &[0, 1, 2], &[0; 3]).unwrap();
        assert_eq!(p[3..6], [DVec3::X / 2.0, DVec3::Y / 2.0, DVec3::new(0.5, 0.5, 0.0)]);
    }

    #[test]
    fn a_corner_that_is_not_there() {
        assert!(smooth(&cube(), &[3], &[0, 1, 8], &[0; 3]).is_none());
        assert!(smooth(&cube(), &[4], &[0, 1, 2], &[0; 3]).is_none());
    }
}
