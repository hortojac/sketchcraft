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
        Some(paths) if paths.is_empty() => Ok(vec![Poly2 { outer: points.to_vec(), holes: vec![] }]),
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
