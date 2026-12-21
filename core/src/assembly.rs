//! Assembly helpers: involute spur gears and a contact / clearance lint.
//!
//! Dimensions at the command boundary are millimetres (like `print_check`); the model itself is in meters.
//!
//! Gear: the outline is one closed ring (flanks, tip arcs, root arcs) plus an optional round bore, built flat and pulled
//! to the face width through `Model::text_3d`, which already nests rings (the bore is a hole), builds faces and
//! pushes them into a solid. The flank is the exact involute of the base circle, sampled at `FLANK_STEPS` points.
//! Limits: no root fillet (the root is an arc, joined to the flank by a radial line when the root circle is under
//! the base circle), no undercut correction, so very small tooth counts (under 8) are refused.
//!
//! Lint: groups and component placements are the "solids". Broad phase: their world bounding boxes grown by the clearance.
//! Narrow phase: triangles of every face, an edge-through-triangle test for crossings, a ray-cast point-in-solid test for
//! one solid sitting wholly inside another, and exact triangle-triangle distance otherwise. Limits: touching without
//! crossing is a contact (distance ~0), not an interference; a solid that is not closed cannot be tested for containment;
//! a pair with more than `MAX_TRI_PAIRS` triangle pairs is reported with its bounding-box gap and `approximate: true`.

use crate::model::{Id, Model};
use anyhow::{bail, Result};
use glam::DVec3;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const FLANK_STEPS: usize = 8;
const ARC_STEP_DEG: f64 = 6.0;
const MM: f64 = 0.001;
const MAX_TEETH: u32 = 400;
const MAX_TRI_PAIRS: usize = 25_000_000;
const MAX_SOLIDS: usize = 2000;

/// Gear parameters; lengths in millimetres.
#[derive(Debug, Clone)]
pub struct GearSpec {
    pub module: f64,
    pub teeth: u32,
    pub pressure_angle_deg: f64,
    pub width: f64,
    pub bore: f64,
}

fn inv(a: f64) -> f64 {
    a.tan() - a
}

/// The outline (counter-clockwise, in mm, x/y plane about the origin) and `(pitch, tip, root, base)` radii.
pub fn gear_outline(s: &GearSpec) -> Result<(Vec<[f64; 2]>, [f64; 4])> {
    if !(s.module > 0.0) || !s.module.is_finite() {
        bail!("module must be above 0 (millimetres)");
    }
    if s.teeth < 8 || s.teeth > MAX_TEETH {
        bail!("teeth must be from 8 to {MAX_TEETH} (fewer would need undercut)");
    }
    if !(s.pressure_angle_deg > 5.0 && s.pressure_angle_deg < 35.0) {
        bail!("pressure_angle must be between 5 and 35 degrees");
    }
    let z = s.teeth as f64;
    let alpha = s.pressure_angle_deg.to_radians();
    let rp = s.module * z / 2.0;
    let rb = rp * alpha.cos();
    let ra = rp + s.module;
    let rf = rp - 1.25 * s.module;
    if rf <= 0.0 {
        bail!("too few teeth for this module");
    }
    // half the tooth's angular thickness at radius r
    let half = |r: f64| std::f64::consts::PI / (2.0 * z) + inv(alpha) - inv((rb / r).clamp(0.0, 1.0).acos());
    if half(ra) <= 1e-3 {
        bail!("the teeth would be pointed at this tooth count and pressure angle; use more teeth or a lower pressure angle");
    }
    let r0 = rb.max(rf);
    let pitch = 2.0 * std::f64::consts::PI / z;
    let pt = |r: f64, a: f64| [r * a.cos(), r * a.sin()];
    let arc = |out: &mut Vec<[f64; 2]>, r: f64, a0: f64, a1: f64| {
        let n = ((a1 - a0).abs().to_degrees() / ARC_STEP_DEG).ceil().max(1.0) as usize;
        for i in 1..n {
            out.push(pt(r, a0 + (a1 - a0) * i as f64 / n as f64));
        }
    };
    let mut ring = Vec::new();
    for k in 0..s.teeth {
        let c = pitch * k as f64;
        // right flank, rising
        for i in 0..=FLANK_STEPS {
            let r = r0 + (ra - r0) * i as f64 / FLANK_STEPS as f64;
            ring.push(pt(r, c - half(r)));
        }
        arc(&mut ring, ra, c - half(ra), c + half(ra));
        // left flank, falling
        for i in (0..=FLANK_STEPS).rev() {
            let r = r0 + (ra - r0) * i as f64 / FLANK_STEPS as f64;
            ring.push(pt(r, c + half(r)));
        }
        if rf < rb {
            ring.push(pt(rf, c + half(rb)));
        }
        let (a0, a1) = (c + half(r0), c + pitch - half(r0));
        arc(&mut ring, rf.max(r0.min(rf)), a0, a1);
        if rf < rb {
            ring.push(pt(rf, a1));
        }
    }
    Ok((ring, [rp, ra, rf, rb]))
}

/// Build a gear as its own group, axis +z through `at` (meters).
pub fn make_gear(m: &mut Model, s: &GearSpec, at: DVec3, name: Option<String>) -> Result<Value> {
    if !(s.width > 0.0) || !s.width.is_finite() {
        bail!("width must be above 0 (millimetres)");
    }
    let (outline, [rp, ra, rf, rb]) = gear_outline(s)?;
    if s.bore < 0.0 || s.bore / 2.0 >= rf * 0.95 {
        bail!("bore must be from 0 to under {:.2} mm for this gear", rf * 2.0 * 0.95);
    }
    let to_m = |p: &[f64; 2]| [p[0] * MM, p[1] * MM];
    let mut rings = vec![outline.iter().map(to_m).collect::<Vec<_>>()];
    if s.bore > 0.0 {
        let n = 48;
        rings.push((0..n).map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            [s.bore / 2.0 * MM * a.cos(), s.bore / 2.0 * MM * a.sin()]
        }).collect());
    }
    let g = m.begin_group(name.unwrap_or_else(|| format!("Gear {}T m{}", s.teeth, s.module)));
    let r = m.text_3d(&rings, at, DVec3::X, DVec3::Y, s.width * MM);
    m.active_group = m.groups.get(&g).and_then(|g| g.parent);
    let faces = r?;
    Ok(json!({
        "group": g, "faces": faces, "teeth": s.teeth, "module_mm": s.module,
        "pitch_diameter_mm": rp * 2.0, "tip_diameter_mm": ra * 2.0, "root_diameter_mm": rf * 2.0,
        "base_diameter_mm": rb * 2.0, "width_mm": s.width, "bore_mm": s.bore,
        "center_distance_with_same_size_mm": rp * 2.0,
    }))
}

// ---------------------------------------------------------------- clearance lint

type Tri = [DVec3; 3];

struct Solid {
    id: Id,
    name: String,
    tris: Vec<Tri>,
    lo: DVec3,
    hi: DVec3,
}

fn collect(m: &Model, only: &[Id]) -> Result<Vec<Solid>> {
    let mut by: BTreeMap<Id, Vec<Tri>> = BTreeMap::new();
    for f in m.world_faces() {
        let key = match f.group {
            Some(g) => g,
            None if f.owner != 0 => f.owner,
            None => continue,
        };
        if !only.is_empty() && !only.contains(&key) {
            continue;
        }
        by.entry(key).or_default().extend(crate::geom::triangulate(&f.outer, &f.holes, f.normal));
    }
    if by.len() > MAX_SOLIDS {
        bail!("too many solids to lint ({}; the limit is {MAX_SOLIDS}): select fewer", by.len());
    }
    Ok(by
        .into_iter()
        .filter(|(_, t)| !t.is_empty())
        .map(|(id, tris)| {
            let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
            for p in tris.iter().flatten() {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
            let name = m.groups.get(&id).map(|g| g.name.clone()).or_else(|| m.instances.get(&id).map(|i| i.name.clone())).unwrap_or_default();
            Solid { id, name, tris, lo, hi }
        })
        .collect())
}

/// A segment `a`..`b` through the interior of triangle `t` (ends excluded).
fn segment_crosses(a: DVec3, b: DVec3, t: &Tri) -> bool {
    let d = b - a;
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-18 {
        return false; // parallel or in the plane
    }
    let inv_det = 1.0 / det;
    let s = a - t[0];
    let u = s.dot(p) * inv_det;
    let q = s.cross(e1);
    let v = d.dot(q) * inv_det;
    let w = e2.dot(q) * inv_det;
    const E: f64 = 1e-9;
    u >= -E && v >= -E && u + v <= 1.0 + E && w > 1e-7 && w < 1.0 - 1e-7
}

fn inside_solid(p: DVec3, tris: &[Tri]) -> bool {
    let dir = DVec3::new(0.577_350_3, 0.314_159_3, 0.753_2).normalize();
    // far enough to leave the solid, near enough that the hit's share of the segment stays above segment_crosses' end margin
    let reach = tris.iter().flatten().fold(0.0_f64, |m, q| m.max(q.distance(p))) * 2.0 + 1e-3;
    let far = p + dir * reach;
    let hits = tris.iter().filter(|t| segment_crosses(p, far, t)).count();
    hits % 2 == 1
}

fn closest_on_triangle(p: DVec3, t: &Tri) -> DVec3 {
    let (a, b, c) = (t[0], t[1], t[2]);
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

fn segment_distance(p1: DVec3, q1: DVec3, p2: DVec3, q2: DVec3) -> f64 {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (d1.dot(d1), d2.dot(d2), d2.dot(r));
    let (s, t);
    if a < 1e-18 && e < 1e-18 {
        return r.length();
    }
    if a < 1e-18 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e < 1e-18 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s0 = if denom > 1e-18 { ((b * f - c * e) / denom).clamp(0.0, 1.0) } else { 0.0 };
            let mut t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t0 = 0.0;
                s0 = (-c / a).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t0 = 1.0;
                s0 = ((b - c) / a).clamp(0.0, 1.0);
            }
            s = s0;
            t = t0;
        }
    }
    ((p1 + d1 * s) - (p2 + d2 * t)).length()
}

/// Distance between two triangles that do not cross.
fn tri_distance(a: &Tri, b: &Tri) -> f64 {
    let mut best = f64::MAX;
    for p in a {
        best = best.min(p.distance(closest_on_triangle(*p, b)));
    }
    for p in b {
        best = best.min(p.distance(closest_on_triangle(*p, a)));
    }
    for i in 0..3 {
        for j in 0..3 {
            best = best.min(segment_distance(a[i], a[(i + 1) % 3], b[j], b[(j + 1) % 3]));
        }
    }
    best
}

fn tri_box(t: &Tri) -> (DVec3, DVec3) {
    (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]))
}

enum Relation {
    Crossing,
    Contained,
    Gap { dist: f64, approximate: bool },
}

fn relate(a: &Solid, b: &Solid, clearance: f64) -> Relation {
    let boxes_a: Vec<_> = a.tris.iter().map(tri_box).collect();
    let boxes_b: Vec<_> = b.tris.iter().map(tri_box).collect();
    if a.tris.len().saturating_mul(b.tris.len()) > MAX_TRI_PAIRS {
        let gap = (a.lo - b.hi).max(b.lo - a.hi).max(DVec3::ZERO).length();
        return Relation::Gap { dist: gap, approximate: true };
    }
    let mut best = f64::MAX;
    for (i, ta) in a.tris.iter().enumerate() {
        let (alo, ahi) = boxes_a[i];
        // an agent's or a plugin's call has a time limit: the pair loop is where a model of long slivers spends it
        crate::deadline::poll();
        for (j, tb) in b.tris.iter().enumerate() {
            let (blo, bhi) = boxes_b[j];
            let bound = clearance.min(best);
            let gap = (alo - bhi).max(blo - ahi).max(DVec3::ZERO);
            if gap.length() > bound {
                continue;
            }
            crate::deadline::poll();
            let cross = (0..3).any(|k| segment_crosses(ta[k], ta[(k + 1) % 3], tb)) || (0..3).any(|k| segment_crosses(tb[k], tb[(k + 1) % 3], ta));
            if cross {
                return Relation::Crossing;
            }
            best = best.min(tri_distance(ta, tb));
        }
    }
    // no surface crossing: one may still sit wholly inside the other
    if inside_solid(a.tris[0][0], &b.tris) || inside_solid(b.tris[0][0], &a.tris) {
        return Relation::Contained;
    }
    Relation::Gap { dist: best, approximate: false }
}

/// Lint solids (all groups and placements, or `only`) for interference and for pairs closer than `min_clearance_mm`.
pub fn lint_clearance(m: &Model, only: &[Id], min_clearance_mm: f64) -> Result<Value> {
    if !(min_clearance_mm >= 0.0) || !min_clearance_mm.is_finite() {
        bail!("min_clearance must be 0 or more (millimetres)");
    }
    let clearance = min_clearance_mm * MM;
    let solids = collect(m, only)?;
    let (mut interferences, mut too_close, mut approx) = (vec![], vec![], vec![]);
    for i in 0..solids.len() {
        for j in (i + 1)..solids.len() {
            crate::deadline::poll();
            let (a, b) = (&solids[i], &solids[j]);
            let pad = DVec3::splat(clearance);
            if (a.lo - pad).cmpgt(b.hi).any() || (b.lo - pad).cmpgt(a.hi).any() {
                continue; // broad phase
            }
            let ov = (a.hi.min(b.hi) - a.lo.max(b.lo)).max(DVec3::ZERO) / MM;
            let item = |extra: Value| {
                let mut v = json!({"a": a.id, "b": b.id, "a_name": a.name, "b_name": b.name});
                v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
                v
            };
            match relate(a, b, clearance) {
                Relation::Crossing => interferences.push(item(json!({"kind": "crossing", "distance_mm": 0.0, "overlap_box_mm": [ov.x, ov.y, ov.z]}))),
                Relation::Contained => interferences.push(item(json!({"kind": "contained", "distance_mm": 0.0, "overlap_box_mm": [ov.x, ov.y, ov.z]}))),
                Relation::Gap { dist, approximate } => {
                    if approximate {
                        approx.push(item(json!({"bbox_gap_mm": dist / MM})));
                    } else if dist < clearance {
                        too_close.push(item(json!({"distance_mm": dist / MM})));
                    }
                }
            }
        }
    }
    Ok(json!({
        "solids_checked": solids.len(), "min_clearance_mm": min_clearance_mm,
        "clean": interferences.is_empty() && too_close.is_empty() && approx.is_empty(),
        "interferences": interferences, "too_close": too_close, "approximate": approx,
        "method": "bbox broad phase, triangle crossing + ray-cast containment, exact triangle distance",
    }))
}
