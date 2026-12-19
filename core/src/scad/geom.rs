//! The geometry an OpenSCAD script makes (#815). A [`Shape`] is either a 3D solid (a soup of `csg::Poly`, combined with
//! the engine's own solid booleans) or a 2D region (outlines with holes, combined with `geo`'s 2D booleans and turned
//! into a solid by `linear_extrude`). Primitives, transforms and booleans live here; the language that drives them is in
//! `eval`.
//!
//! Resolution ($fn/$fa/$fs) follows OpenSCAD: a given $fn wins, else the finer of the $fa (angle) and $fs (size) counts,
//! never fewer than 5 for a full circle.

use crate::csg::{self, Op, Poly};
use crate::geom::triangulate;
use anyhow::{bail, Result};
use glam::{DMat4, DVec2, DVec3};

/// A 2D outline with its holes (points counter-clockwise for the outline, the winding of holes does not matter: fill is
/// even-odd through `geo`).
#[derive(Clone, Default)]
pub struct Poly2 {
    pub outer: Vec<DVec2>,
    pub holes: Vec<Vec<DVec2>>,
}

/// A region in the plane: zero or more outlines with holes.
pub type Flat = Vec<Poly2>;

/// What an OpenSCAD object evaluates to.
#[derive(Clone)]
pub enum Shape {
    Empty,
    Solid(Vec<Poly>),
    Flat(Flat),
}

impl Shape {
    pub fn is_empty(&self) -> bool {
        match self {
            Shape::Empty => true,
            Shape::Solid(p) => p.is_empty(),
            Shape::Flat(f) => f.is_empty(),
        }
    }
}

/// How many straight sides stand in for a circle of radius `r`, from the special variables (OpenSCAD's rule).
pub fn fragments(fa: f64, fs: f64, fnum: f64, r: f64) -> usize {
    if fnum >= 1.0 {
        return (fnum as usize).max(3);
    }
    if r < 1e-9 {
        return 3;
    }
    let by_angle = 360.0 / fa.max(0.01);
    let by_size = (r * std::f64::consts::TAU) / fs.max(0.01);
    (by_angle.min(by_size).ceil() as usize).max(5)
}

// ---- 3D primitives ----

/// An axis-aligned box of size `s`, its near-bottom-left corner at the origin (or centred when `center`).
pub fn cube(s: DVec3, center: bool) -> Vec<Poly> {
    let o = if center { -s / 2.0 } else { DVec3::ZERO };
    let c = |x: f64, y: f64, z: f64| o + DVec3::new(x * s.x, y * s.y, z * s.z);
    // six faces, each counter-clockwise seen from outside
    let faces = [
        [c(0., 0., 0.), c(0., 1., 0.), c(1., 1., 0.), c(1., 0., 0.)], // bottom (-z)
        [c(0., 0., 1.), c(1., 0., 1.), c(1., 1., 1.), c(0., 1., 1.)], // top (+z)
        [c(0., 0., 0.), c(1., 0., 0.), c(1., 0., 1.), c(0., 0., 1.)], // -y
        [c(1., 0., 0.), c(1., 1., 0.), c(1., 1., 1.), c(1., 0., 1.)], // +x
        [c(1., 1., 0.), c(0., 1., 0.), c(0., 1., 1.), c(1., 1., 1.)], // +y
        [c(0., 1., 0.), c(0., 0., 0.), c(0., 0., 1.), c(0., 1., 1.)], // -x
    ];
    faces.into_iter().filter_map(|f| Poly::new(f.to_vec(), None)).collect()
}

/// A sphere of radius `r`, with `seg` sides around and about half that in rings top to bottom.
pub fn sphere(r: f64, seg: usize) -> Vec<Poly> {
    let rings = (seg / 2).max(2);
    let sides = seg.max(3);
    let pt = |i: usize, j: usize| {
        let phi = std::f64::consts::PI * (j as f64) / (rings as f64); // 0..PI top to bottom
        let theta = std::f64::consts::TAU * (i as f64) / (sides as f64);
        DVec3::new(r * phi.sin() * theta.cos(), r * phi.sin() * theta.sin(), r * phi.cos())
    };
    let mut out = Vec::new();
    for j in 0..rings {
        for i in 0..sides {
            let (a, b) = (pt(i, j), pt(i, j + 1));
            let (c, d) = (pt(i + 1, j + 1), pt(i + 1, j));
            // top and bottom rings are triangles (poles)
            let quad = [a, d, c, b];
            let ring: Vec<DVec3> = if j == 0 {
                vec![a, c, b] // around the top pole (a==d)
            } else if j + 1 == rings {
                vec![a, d, b] // around the bottom pole (c==b)
            } else {
                quad.to_vec()
            };
            out.extend(Poly::new(ring, None));
        }
    }
    out
}

/// A cylinder (or cone/frustum) of height `h`, bottom radius `r1`, top radius `r2`, with `seg` sides; centred in z when
/// `center`.
pub fn cylinder(h: f64, r1: f64, r2: f64, seg: usize, center: bool) -> Vec<Poly> {
    let sides = seg.max(3);
    let (z0, z1) = if center { (-h / 2.0, h / 2.0) } else { (0.0, h) };
    let ring = |r: f64, z: f64| -> Vec<DVec3> {
        (0..sides)
            .map(|i| {
                let t = std::f64::consts::TAU * (i as f64) / (sides as f64);
                DVec3::new(r * t.cos(), r * t.sin(), z)
            })
            .collect()
    };
    let bottom = ring(r1, z0);
    let top = ring(r2, z1);
    let mut out = Vec::new();
    // caps (bottom faces -z, so clockwise seen from +z → reverse for outward)
    if r1 > 1e-12 {
        let mut b = bottom.clone();
        b.reverse();
        out.extend(Poly::new(b, None));
    }
    if r2 > 1e-12 {
        out.extend(Poly::new(top.clone(), None));
    }
    for i in 0..sides {
        let j = (i + 1) % sides;
        let face = vec![bottom[i], bottom[j], top[j], top[i]];
        out.extend(Poly::new(face, None));
    }
    out
}

/// A polyhedron from `points` and `faces` (each a list of indices, as OpenSCAD gives them: clockwise seen from outside,
/// which we reverse to the engine's counter-clockwise). Non-triangular faces are triangulated.
pub fn polyhedron(points: &[DVec3], faces: &[Vec<usize>]) -> Result<Vec<Poly>> {
    let mut out = Vec::new();
    for f in faces {
        if f.len() < 3 {
            continue;
        }
        let mut loop_: Vec<DVec3> = Vec::with_capacity(f.len());
        for &i in f {
            let p = points.get(i).ok_or_else(|| anyhow::anyhow!("a polyhedron face names point {i}, which doesn't exist"))?;
            loop_.push(*p);
        }
        loop_.reverse(); // OpenSCAD winds faces clockwise-from-outside; the engine wants counter-clockwise
        if loop_.len() == 3 {
            out.extend(Poly::new(loop_, None));
        } else {
            let n = crate::geom::newell(&loop_);
            for tri in triangulate(&loop_, &[], n) {
                out.extend(Poly::new(tri.to_vec(), None));
            }
        }
    }
    if out.is_empty() {
        bail!("that polyhedron has no usable faces");
    }
    Ok(out)
}

// ---- 2D primitives ----

pub fn square(s: DVec2, center: bool) -> Flat {
    let o = if center { -s / 2.0 } else { DVec2::ZERO };
    vec![Poly2 {
        outer: vec![o, o + DVec2::new(s.x, 0.0), o + DVec2::new(s.x, s.y), o + DVec2::new(0.0, s.y)],
        holes: vec![],
    }]
}

pub fn circle(r: f64, seg: usize) -> Flat {
    let sides = seg.max(3);
    let outer = (0..sides)
        .map(|i| {
            let t = std::f64::consts::TAU * (i as f64) / (sides as f64);
            DVec2::new(r * t.cos(), r * t.sin())
        })
        .collect();
    vec![Poly2 { outer, holes: vec![] }]
}

/// A polygon from `points`; `paths` (when given) names the loops, the first the outline and the rest holes. With no
/// paths, the points are one outline.
pub fn polygon(points: &[DVec2], paths: Option<&[Vec<usize>]>) -> Result<Flat> {
    let loop_of = |idx: &[usize]| -> Result<Vec<DVec2>> {
        idx.iter()
            .map(|&i| points.get(i).copied().ok_or_else(|| anyhow::anyhow!("a polygon path names point {i}, which doesn't exist")))
            .collect()
    };
    match paths {
        None => Ok(vec![Poly2 { outer: points.to_vec(), holes: vec![] }]),
        Some([]) => Ok(vec![Poly2 { outer: points.to_vec(), holes: vec![] }]),
        Some(paths) => {
            let outer = loop_of(&paths[0])?;
            let holes = paths[1..].iter().map(|p| loop_of(p)).collect::<Result<Vec<_>>>()?;
            Ok(vec![Poly2 { outer, holes }])
        }
    }
}

// ---- transforms ----

/// Apply a 4×4 transform to a shape. A solid's points move through it (faces re-wound when the transform mirrors, so
/// normals keep pointing out); a 2D region moves through the transform's in-plane part.
pub fn transform(shape: Shape, m: DMat4) -> Shape {
    let mirrors = m.determinant() < 0.0;
    match shape {
        Shape::Empty => Shape::Empty,
        Shape::Solid(polys) => {
            let out = polys
                .into_iter()
                .filter_map(|p| {
                    let mut pts: Vec<DVec3> = p.pts.iter().map(|&q| m.transform_point3(q)).collect();
                    if mirrors {
                        pts.reverse();
                    }
                    Poly::new(pts, p.material.clone())
                })
                .collect();
            Shape::Solid(out)
        }
        Shape::Flat(flat) => {
            let xy = |p: DVec2| {
                let q = m.transform_point3(DVec3::new(p.x, p.y, 0.0));
                DVec2::new(q.x, q.y)
            };
            let out = flat
                .into_iter()
                .map(|poly| Poly2 {
                    outer: poly.outer.iter().map(|&p| xy(p)).collect(),
                    holes: poly.holes.iter().map(|h| h.iter().map(|&p| xy(p)).collect()).collect(),
                })
                .collect();
            Shape::Flat(out)
        }
    }
}

// ---- booleans ----

/// Combine many child shapes with one operator. `union` of nothing is empty; `difference` subtracts the rest from the
/// first; `intersection` keeps the overlap. 2D and 3D shapes can't be mixed.
pub fn combine(op: Op, children: Vec<Shape>) -> Result<Shape> {
    let mut kids: Vec<Shape> = children.into_iter().filter(|s| !s.is_empty()).collect();
    if kids.is_empty() {
        return Ok(Shape::Empty);
    }
    if kids.len() == 1 && op == Op::Union {
        return Ok(kids.pop().unwrap());
    }
    let flat = matches!(kids[0], Shape::Flat(_));
    if kids.iter().any(|s| matches!(s, Shape::Flat(_)) != flat) {
        bail!("a script can't combine 2D and 3D shapes in one operation");
    }
    if flat {
        let mut acc = as_flat(kids.remove(0));
        for k in kids {
            acc = flat_boolean(acc, as_flat(k), op);
        }
        Ok(Shape::Flat(acc))
    } else {
        let mut acc = as_solid(kids.remove(0));
        for k in kids {
            let b = as_solid(k);
            acc = csg::boolean_within(acc, b, op, None, csg::MAX_PIECES_UNTRUSTED)?;
        }
        Ok(Shape::Solid(acc))
    }
}

fn as_solid(s: Shape) -> Vec<Poly> {
    match s {
        Shape::Solid(p) => p,
        _ => Vec::new(),
    }
}
fn as_flat(s: Shape) -> Flat {
    match s {
        Shape::Flat(f) => f,
        _ => Vec::new(),
    }
}

// ---- 2D booleans through `geo` ----

fn to_geo(flat: &Flat) -> geo::MultiPolygon<f64> {
    use geo::{Coord, LineString, Polygon};
    let ring = |pts: &[DVec2]| LineString(pts.iter().map(|p| Coord { x: p.x, y: p.y }).collect());
    geo::MultiPolygon(flat.iter().map(|p| Polygon::new(ring(&p.outer), p.holes.iter().map(|h| ring(h)).collect())).collect())
}

fn from_geo(mp: geo::MultiPolygon<f64>) -> Flat {
    let ring = |ls: &geo::LineString<f64>| -> Vec<DVec2> {
        let mut v: Vec<DVec2> = ls.0.iter().map(|c| DVec2::new(c.x, c.y)).collect();
        if v.len() > 1 && v.first() == v.last() {
            v.pop(); // geo closes rings; OpenSCAD outlines don't repeat the first point
        }
        v
    };
    mp.0.iter().map(|poly| Poly2 { outer: ring(poly.exterior()), holes: poly.interiors().iter().map(ring).collect() }).collect()
}

fn flat_boolean(a: Flat, b: Flat, op: Op) -> Flat {
    use geo::BooleanOps;
    let (ga, gb) = (to_geo(&a), to_geo(&b));
    let r = match op {
        Op::Union => ga.union(&gb),
        Op::Subtract => ga.difference(&gb),
        Op::Intersect => ga.intersection(&gb),
    };
    from_geo(r)
}

// ---- extrusion ----

/// Extrude a 2D region straight up by `height` (centred in z when `center`). `twist` turns the top face that many
/// degrees about z over the height, `scale` sizes it, both interpolated over `slices` layers. Caps are triangulated;
/// walls join matching edges of neighbouring layers.
pub fn linear_extrude(flat: &Flat, height: f64, center: bool, twist: f64, slices: usize, scale: DVec2) -> Result<Vec<Poly>> {
    if flat.is_empty() || height.abs() < 1e-12 {
        bail!("linear_extrude needs a 2D shape and a non-zero height");
    }
    let layers = if twist.abs() > 1e-9 || (scale - DVec2::ONE).length() > 1e-9 { slices.max(1) } else { 1 };
    let (z0, z1) = if center { (-height / 2.0, height / 2.0) } else { (0.0, height) };
    let mut out = Vec::new();
    let place = |p: DVec2, layer: usize| -> DVec3 {
        let f = layer as f64 / layers as f64;
        let ang = -twist.to_radians() * f;
        let s = DVec2::ONE.lerp(scale, f);
        let q = DVec2::new(p.x * s.x, p.y * s.y);
        let (c, si) = (ang.cos(), ang.sin());
        DVec3::new(q.x * c - q.y * si, q.x * si + q.y * c, z0 + (z1 - z0) * f)
    };
    for poly in flat {
        let outer3: Vec<DVec3> = poly.outer.iter().map(|&p| DVec3::new(p.x, p.y, 0.0)).collect();
        let holes3: Vec<Vec<DVec3>> = poly.holes.iter().map(|h| h.iter().map(|&p| DVec3::new(p.x, p.y, 0.0)).collect()).collect();
        let tris = triangulate(&outer3, &holes3, DVec3::Z);
        // bottom cap (facing -z: reverse), top cap (facing +z)
        for t in &tris {
            let bot: Vec<DVec3> = t.iter().rev().map(|p| place(DVec2::new(p.x, p.y), 0)).collect();
            out.extend(Poly::new(bot, None));
            let top: Vec<DVec3> = t.iter().map(|p| place(DVec2::new(p.x, p.y), layers)).collect();
            out.extend(Poly::new(top, None));
        }
        // walls, every ring, every layer
        for ring in std::iter::once(&poly.outer).chain(poly.holes.iter()) {
            let n = ring.len();
            if n < 2 {
                continue;
            }
            for layer in 0..layers {
                for i in 0..n {
                    let a = ring[i];
                    let b = ring[(i + 1) % n];
                    let face = vec![place(a, layer), place(b, layer), place(b, layer + 1), place(a, layer + 1)];
                    out.extend(Poly::new(face, None));
                }
            }
        }
    }
    Ok(out)
}

/// Revolve a 2D region `angle` degrees about the Z axis (OpenSCAD's `rotate_extrude`), with `seg` sides for a full turn.
/// The region's x becomes the radius and its y becomes the height; x below zero is clamped to the axis. A full turn is a
/// closed surface; a partial turn is capped at both ends.
pub fn rotate_extrude(flat: &Flat, angle: f64, seg: usize) -> Result<Vec<Poly>> {
    if flat.is_empty() {
        bail!("rotate_extrude needs a 2D shape");
    }
    let full = angle.abs() >= 360.0 - 1e-9;
    let a = if full { 360.0 } else { angle.clamp(-360.0, 360.0) };
    let steps = (((seg.max(3)) as f64) * (a.abs() / 360.0)).ceil().max(2.0) as usize;
    let at = |p: DVec2, i: usize| -> DVec3 {
        let t = (a * i as f64 / steps as f64).to_radians();
        let r = p.x.max(0.0);
        DVec3::new(r * t.cos(), r * t.sin(), p.y)
    };
    let mut out = Vec::new();
    for poly in flat {
        for ring in std::iter::once(&poly.outer).chain(poly.holes.iter()) {
            let n = ring.len();
            if n < 2 {
                continue;
            }
            for s in 0..steps {
                for i in 0..n {
                    let (p, q) = (ring[i], ring[(i + 1) % n]);
                    let face = vec![at(q, s), at(p, s), at(p, s + 1), at(q, s + 1)];
                    out.extend(Poly::new(face, None));
                }
            }
        }
        if !full {
            // end caps: the profile triangulated, at the start (facing back) and end (facing forward) of the sweep
            let outer3: Vec<DVec3> = poly.outer.iter().map(|&p| DVec3::new(p.x.max(0.0), p.y, 0.0)).collect();
            let holes3: Vec<Vec<DVec3>> = poly.holes.iter().map(|h| h.iter().map(|&p| DVec3::new(p.x.max(0.0), p.y, 0.0)).collect()).collect();
            for tri in triangulate(&outer3, &holes3, DVec3::Z) {
                let start: Vec<DVec3> = tri.iter().map(|p| at(DVec2::new(p.x, p.y), 0)).collect();
                out.extend(Poly::new(start.iter().rev().copied().collect(), None));
                let end: Vec<DVec3> = tri.iter().map(|p| at(DVec2::new(p.x, p.y), steps)).collect();
                out.extend(Poly::new(end, None));
            }
        }
    }
    Ok(out)
}

// ---- projection ----

/// The flat shadow of a solid on the XY plane (OpenSCAD's `projection(cut = false)`): every face dropped to z = 0 and
/// unioned.
pub fn project(polys: &[Poly]) -> Flat {
    let faces: Flat = polys
        .iter()
        .filter_map(|p| {
            let outer: Vec<DVec2> = p.pts.iter().map(|q| DVec2::new(q.x, q.y)).collect();
            (crate::geom::signed_area(&outer).abs() > 1e-9).then_some(Poly2 { outer, holes: vec![] })
        })
        .collect();
    if faces.is_empty() {
        return Vec::new();
    }
    // union them all
    let mut acc = vec![faces[0].clone()];
    for f in &faces[1..] {
        acc = flat_boolean(acc, vec![f.clone()], Op::Union);
    }
    acc
}

// ---- offset ----

/// Grow (`r > 0`) or shrink (`r < 0`) a 2D region by `r`, with rounded joins and `seg` sides to a full circle — OpenSCAD's
/// `offset(r = …)`. Built from the region's boundary dilated by |r| (a disk at every vertex, a band along every edge):
/// union that with the region to grow it, subtract it to shrink it. Winding-independent, holes included.
pub fn offset(flat: &Flat, r: f64, seg: usize) -> Flat {
    if r.abs() < 1e-12 || flat.is_empty() {
        return flat.to_vec();
    }
    let n = seg.max(8);
    let rad = r.abs();
    let mut band: Flat = Vec::new();
    for poly in flat {
        for ring in std::iter::once(&poly.outer).chain(poly.holes.iter()) {
            let m = ring.len();
            if m < 2 {
                continue;
            }
            for i in 0..m {
                let (a, b) = (ring[i], ring[(i + 1) % m]);
                band.push(ngon(a, rad, n));
                let d = b - a;
                let len = d.length();
                if len > 1e-12 {
                    let nrm = DVec2::new(-d.y, d.x) / len * rad; // left normal, length rad
                    band.push(Poly2 { outer: vec![a - nrm, b - nrm, b + nrm, a + nrm], holes: vec![] });
                }
            }
        }
    }
    let band = union_all(band);
    if band.is_empty() {
        return flat.to_vec();
    }
    flat_boolean(flat.to_vec(), band, if r > 0.0 { Op::Union } else { Op::Subtract })
}

/// A regular `n`-gon of radius `r` centred at `c`, counter-clockwise.
fn ngon(c: DVec2, r: f64, n: usize) -> Poly2 {
    let outer = (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            c + DVec2::new(r * t.cos(), r * t.sin())
        })
        .collect();
    Poly2 { outer, holes: vec![] }
}

/// Union a pile of (possibly overlapping) 2D polygons into a clean region, one at a time so each `geo` call sees valid input.
fn union_all(polys: Flat) -> Flat {
    let mut it = polys.into_iter();
    let mut acc = match it.next() {
        Some(p) => vec![p],
        None => return Vec::new(),
    };
    for p in it {
        acc = flat_boolean(acc, vec![p], Op::Union);
    }
    acc
}

// ---- convex hull ----

/// The convex hull of points in the plane (Andrew's monotone chain), counter-clockwise.
pub fn hull_2d(pts: &[DVec2]) -> Vec<DVec2> {
    let mut p: Vec<DVec2> = pts.to_vec();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup_by(|a, b| a.distance(*b) < 1e-9);
    if p.len() < 3 {
        return p;
    }
    let cross = |o: DVec2, a: DVec2, b: DVec2| (a - o).perp_dot(b - o);
    let mut lower: Vec<DVec2> = Vec::new();
    for &pt in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], pt) <= 0.0 {
            lower.pop();
        }
        lower.push(pt);
    }
    let mut upper: Vec<DVec2> = Vec::new();
    for &pt in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], pt) <= 0.0 {
            upper.pop();
        }
        upper.push(pt);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The convex hull of points in space (incremental), as outward-facing triangles. Returns an error when the points are
/// all on one plane (no volume): `hull` of flat input belongs in 2D.
pub fn hull_3d(points: &[DVec3]) -> Result<Vec<Poly>> {
    let mut pts: Vec<DVec3> = Vec::new();
    for &p in points {
        if !pts.iter().any(|q| q.distance(p) < 1e-9) {
            pts.push(p);
        }
    }
    if pts.len() < 4 {
        bail!("hull needs points that aren't all on one line or plane");
    }
    // a starting tetrahedron: two far-apart points, then the farthest from that line, then the farthest from that plane
    let i0 = 0;
    let i1 = (1..pts.len()).max_by(|&a, &b| pts[i0].distance(pts[a]).total_cmp(&pts[i0].distance(pts[b]))).unwrap();
    let line = pts[i1] - pts[i0];
    let i2 = (0..pts.len()).max_by(|&a, &b| line.cross(pts[a] - pts[i0]).length().total_cmp(&line.cross(pts[b] - pts[i0]).length())).unwrap();
    let normal = (pts[i1] - pts[i0]).cross(pts[i2] - pts[i0]);
    if normal.length() < 1e-9 {
        bail!("hull needs points that aren't all on one line or plane");
    }
    let i3 = (0..pts.len()).max_by(|&a, &b| normal.dot(pts[a] - pts[i0]).abs().total_cmp(&normal.dot(pts[b] - pts[i0]).abs())).unwrap();
    if normal.dot(pts[i3] - pts[i0]).abs() < 1e-9 {
        bail!("hull needs points that aren't all on one plane");
    }
    // faces as index triples, wound so their normal points away from the hull's inside
    let center = (pts[i0] + pts[i1] + pts[i2] + pts[i3]) / 4.0;
    let mut faces: Vec<[usize; 3]> = Vec::new();
    let add_face = |faces: &mut Vec<[usize; 3]>, a: usize, b: usize, c: usize| {
        let n = (pts[b] - pts[a]).cross(pts[c] - pts[a]);
        if n.dot(center - pts[a]) > 0.0 {
            faces.push([a, c, b]);
        } else {
            faces.push([a, b, c]);
        }
    };
    add_face(&mut faces, i0, i1, i2);
    add_face(&mut faces, i0, i1, i3);
    add_face(&mut faces, i0, i2, i3);
    add_face(&mut faces, i1, i2, i3);

    for (pi, &p) in pts.iter().enumerate() {
        if [i0, i1, i2, i3].contains(&pi) {
            continue;
        }
        // faces this point can "see" (it is in front of their outward plane)
        let visible: Vec<usize> = faces
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                let n = (pts[f[1]] - pts[f[0]]).cross(pts[f[2]] - pts[f[0]]);
                n.dot(p - pts[f[0]]) > 1e-9
            })
            .map(|(i, _)| i)
            .collect();
        if visible.is_empty() {
            continue; // inside the hull so far
        }
        // the horizon: edges on the border between visible and hidden faces
        let mut edge_count: std::collections::HashMap<(usize, usize), i32> = std::collections::HashMap::new();
        for &fi in &visible {
            let f = faces[fi];
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                let key = if a < b { (a, b) } else { (b, a) };
                *edge_count.entry(key).or_insert(0) += 1;
            }
        }
        let mut horizon: Vec<(usize, usize)> = Vec::new();
        for &fi in &visible {
            let f = faces[fi];
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                let key = if a < b { (a, b) } else { (b, a) };
                if edge_count[&key] == 1 {
                    horizon.push((a, b)); // keep the directed edge from the visible face
                }
            }
        }
        let vis: std::collections::HashSet<usize> = visible.into_iter().collect();
        faces = faces.iter().enumerate().filter(|(i, _)| !vis.contains(i)).map(|(_, f)| *f).collect();
        for (a, b) in horizon {
            add_face(&mut faces, a, b, pi);
        }
    }

    let mut out = Vec::new();
    for f in faces {
        out.extend(Poly::new(vec![pts[f[0]], pts[f[1]], pts[f[2]]], None));
    }
    if out.is_empty() {
        bail!("hull made no solid");
    }
    Ok(out)
}

/// The points of a shape, for hulling: a solid's vertices, or a 2D region's points lifted to z = 0.
pub fn points_of(shape: &Shape) -> Vec<DVec3> {
    match shape {
        Shape::Empty => Vec::new(),
        Shape::Solid(polys) => polys.iter().flat_map(|p| p.pts.iter().copied()).collect(),
        Shape::Flat(flat) => flat
            .iter()
            .flat_map(|p| std::iter::once(&p.outer).chain(p.holes.iter()))
            .flatten()
            .map(|p| DVec3::new(p.x, p.y, 0.0))
            .collect(),
    }
}

// ---- minkowski ----

/// The area of a 2D region (outlines minus their holes).
fn flat_area(flat: &Flat) -> f64 {
    flat.iter().map(|p| crate::geom::signed_area(&p.outer).abs() - p.holes.iter().map(|h| crate::geom::signed_area(h).abs()).sum::<f64>()).sum()
}

/// Refuse a 3D shape that isn't convex: a convex mesh equals its own hull, so its volume does.
fn require_convex_3d(polys: &[Poly], pts: &[DVec3]) -> Result<()> {
    let v = csg::volume(polys);
    let hv = csg::volume(&hull_3d(pts)?);
    if (hv - v).abs() > v.max(1.0) * 0.01 {
        bail!("minkowski needs convex shapes here, and one isn't yet supported — round or offset a convex piece instead");
    }
    Ok(())
}

/// Refuse a 2D region that isn't convex (holes included).
fn require_convex_2d(flat: &Flat, pts: &[DVec2]) -> Result<()> {
    let a = flat_area(flat);
    let h = hull_2d(pts);
    let ha = if h.len() >= 3 { crate::geom::signed_area(&h).abs() } else { 0.0 };
    if (ha - a).abs() > a.max(1.0) * 0.01 {
        bail!("minkowski needs convex shapes here, and one isn't yet supported — round or offset a convex piece instead");
    }
    Ok(())
}

fn flat_points(flat: &Flat) -> Vec<DVec2> {
    flat.iter().flat_map(|p| std::iter::once(&p.outer).chain(p.holes.iter())).flatten().copied().collect()
}

/// The Minkowski sum of two shapes. Correct when both are convex — then the sum is the convex hull of every pairwise
/// vertex sum — and refused otherwise, since the general (non-convex) sum isn't built yet.
pub fn minkowski(a: &Shape, b: &Shape) -> Result<Shape> {
    let cap = |na: usize, nb: usize| -> Result<()> {
        if na.saturating_mul(nb) > 300_000 {
            bail!("minkowski's shapes are too detailed — use a coarser $fn");
        }
        Ok(())
    };
    match (a, b) {
        (Shape::Empty, _) | (_, Shape::Empty) => Ok(Shape::Empty),
        (Shape::Solid(pa), Shape::Solid(pb)) => {
            let (va, vb) = (points_of(a), points_of(b));
            cap(va.len(), vb.len())?;
            require_convex_3d(pa, &va)?;
            require_convex_3d(pb, &vb)?;
            let sums: Vec<DVec3> = va.iter().flat_map(|&x| vb.iter().map(move |&y| x + y)).collect();
            Ok(Shape::Solid(hull_3d(&sums)?))
        }
        (Shape::Flat(fa), Shape::Flat(fb)) => {
            let (pa, pb) = (flat_points(fa), flat_points(fb));
            cap(pa.len(), pb.len())?;
            require_convex_2d(fa, &pa)?;
            require_convex_2d(fb, &pb)?;
            let sums: Vec<DVec2> = pa.iter().flat_map(|&x| pb.iter().map(move |&y| x + y)).collect();
            let h = hull_2d(&sums);
            if h.len() < 3 {
                Ok(Shape::Empty)
            } else {
                Ok(Shape::Flat(vec![Poly2 { outer: h, holes: vec![] }]))
            }
        }
        _ => bail!("minkowski can't mix 2D and 3D shapes"),
    }
}

// ---- text ----

/// An OutlinePen that collects a glyph's contours as flattened polylines, in em units, shifted by the pen's x.
struct Pen {
    contours: Vec<Vec<DVec2>>,
    cur: Vec<DVec2>,
    last: DVec2,
    dx: f64,
    scale: f64,
    seg: usize,
}
impl Pen {
    fn at(&self, x: f32, y: f32) -> DVec2 {
        DVec2::new(self.dx + x as f64 * self.scale, y as f64 * self.scale)
    }
    fn flush(&mut self) {
        if self.cur.len() >= 3 {
            self.contours.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
    }
}
impl skrifa::outline::OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.flush();
        self.last = self.at(x, y);
        self.cur.push(self.last);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.last = self.at(x, y);
        self.cur.push(self.last);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (a, c, e) = (self.last, self.at(cx, cy), self.at(x, y));
        for i in 1..=self.seg {
            let t = i as f64 / self.seg as f64;
            let m = 1.0 - t;
            self.cur.push(a * (m * m) + c * (2.0 * m * t) + e * (t * t));
        }
        self.last = e;
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (a, c0, c1, e) = (self.last, self.at(cx0, cy0), self.at(cx1, cy1), self.at(x, y));
        for i in 1..=self.seg {
            let t = i as f64 / self.seg as f64;
            let m = 1.0 - t;
            self.cur.push(a * (m * m * m) + c0 * (3.0 * m * m * t) + c1 * (3.0 * m * t * t) + e * (t * t * t));
        }
        self.last = e;
    }
    fn close(&mut self) {
        self.flush();
    }
}

/// Is `p` inside the polygon `ring`? Even-odd ray cast.
fn point_in(ring: &[DVec2], p: DVec2) -> bool {
    let mut inside = false;
    let n = ring.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (ring[i], ring[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Nest a glyph's raw contours into outlines-with-holes: a contour inside an odd number of others is a hole of the
/// smallest that holds it. Outlines are wound CCW, holes CW, as `geo` and the triangulator expect.
fn nest(contours: Vec<Vec<DVec2>>) -> Flat {
    let mut cs: Vec<(Vec<DVec2>, f64)> = contours.into_iter().map(|c| { let area = crate::geom::signed_area(&c); (c, area) }).filter(|(_, a)| a.abs() > 1e-9).collect();
    cs.sort_by(|x, y| y.1.abs().total_cmp(&x.1.abs()));
    let mut out: Vec<Poly2> = Vec::new();
    for i in 0..cs.len() {
        let rep = cs[i].0[0];
        let depth = cs[..i].iter().filter(|(bigger, _)| point_in(bigger, rep)).count();
        if depth % 2 == 0 {
            let mut outer = cs[i].0.clone();
            if crate::geom::signed_area(&outer) < 0.0 {
                outer.reverse();
            }
            out.push(Poly2 { outer, holes: vec![] });
        } else if let Some(parent) = out.iter_mut().rev().find(|p| point_in(&p.outer, rep)) {
            let mut hole = cs[i].0.clone();
            if crate::geom::signed_area(&hole) > 0.0 {
                hole.reverse();
            }
            parent.holes.push(hole);
        }
    }
    out
}

/// Lay out a string as 2D outlines, tracing the bundled drawing font (Inter). `size` is the em height; `halign`
/// (left/center/right) and `valign` (baseline/top/bottom/center) place it; `spacing` scales the advance; `seg` sets how
/// finely curves are flattened. Unknown glyphs draw as the font's "missing" box.
pub fn text(s: &str, size: f64, halign: &str, valign: &str, spacing: f64, seg: usize) -> Flat {
    use crate::draft::font;
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::DrawSettings;
    use skrifa::{GlyphId, MetadataProvider};

    let bez = (seg / 4).clamp(2, 24);
    let mut contours: Vec<Vec<DVec2>> = Vec::new();
    let mut dx = 0.0_f64; // pen x, em units
    for c in s.chars() {
        let (fi, gid) = font::glyph(c, false);
        let face = &font::fonts().faces[fi];
        let mut pen = Pen { contours: vec![], cur: vec![], last: DVec2::ZERO, dx, scale: 1.0 / face.upem as f64, seg: bez };
        if let Some(g) = face.font.outline_glyphs().get(GlyphId::new(gid as u32)) {
            let _ = g.draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut pen);
        }
        pen.flush();
        contours.append(&mut pen.contours);
        dx += font::advance_1000(fi, gid) / 1000.0 * spacing;
    }
    let polys = nest(contours);
    if polys.is_empty() {
        return Vec::new();
    }
    // alignment, from the font's own metrics (in 1/1000 em)
    let (asc, desc, _, _) = font::fonts().faces[0].measures();
    let (asc, desc) = (asc as f64 / 1000.0, desc as f64 / 1000.0); // desc < 0
    let ox = match halign {
        "center" => -dx / 2.0,
        "right" => -dx,
        _ => 0.0,
    };
    let oy = match valign {
        "top" => -asc,
        "bottom" => -desc,
        "center" => -(asc + desc) / 2.0,
        _ => 0.0,
    };
    let shift = DVec2::new(ox, oy);
    let map = |r: &[DVec2]| -> Vec<DVec2> { r.iter().map(|p| (*p + shift) * size).collect() };
    polys.iter().map(|p| Poly2 { outer: map(&p.outer), holes: p.holes.iter().map(|h| map(h)).collect() }).collect()
}
