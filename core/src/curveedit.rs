//! Editing a curve by its points (#770). A curve is a chain of edges with one `curve` id; `Edge::knots` marks the places
//! the curve was drawn through, so the points follow it wherever it is moved, turned, scaled or copied. A curve with no
//! marks (an arc, a circle, welded or imported lines, an older file) gets points that draw the same shape.
//!
//! Changing the points reshapes the chain in place: what is joined to it follows, and faces it bounds stay its faces.
//! See docs/dev/small-tools.md.

use crate::curves::{self_crossings, spline_points};
use crate::model::{Edge, Face, Id, Model, Vertex};
use anyhow::{bail, Result};
use glam::DVec3;
use std::collections::{BTreeSet, HashMap, HashSet};

/// `Edge::knots`: the curve was drawn through the edge's `a` end, its `b` end.
pub const KNOT_A: u8 = 1;
pub const KNOT_B: u8 = 2;
/// The most points worked out for a curve that has none marked.
const MAX_FITTED: usize = 60;
/// The most evenly spaced points tried first.
const MAX_EVEN: usize = 12;
/// How far (as a share of the curve's size) the worked-out points' curve may be from the edges.
const FIT: f64 = 0.01;
/// Pieces per span the fit is measured with.
const FIT_PIECES: usize = 16;

/// A curve's edges in order.
struct Run {
    curve: Id,
    edges: Vec<Id>,
    /// its corners in order; a closed curve's first is not repeated
    verts: Vec<Id>,
    closed: bool,
}

/// What a curve is drawn through.
#[derive(serde::Serialize)]
pub struct CurvePoints {
    pub curve: Id,
    pub points: Vec<[f64; 3]>,
    pub closed: bool,
    /// edges from one point to the next
    pub segments: usize,
    /// false: worked out from the shape, not drawn
    pub drawn: bool,
}

pub struct CurveEdited {
    pub curve: Id,
    pub edges: Vec<Id>,
    pub points: usize,
}

impl Model {
    fn curve_run(&self, edge: Id) -> Result<Run> {
        let Some(e) = self.edges.get(&edge) else { bail!("no edge {edge}") };
        let Some(curve) = e.curve else { bail!("that line isn't part of a curve: weld lines into one first, or draw one with the Curve tool") };
        let mut at: HashMap<Id, Vec<Id>> = HashMap::new();
        let mut count = 0;
        for (&k, x) in self.edges.iter().filter(|(_, x)| x.curve == Some(curve) && x.group == e.group) {
            at.entry(x.a).or_default().push(k);
            at.entry(x.b).or_default().push(k);
            count += 1;
        }
        if at.values().any(|u| u.len() > 2) {
            bail!("that curve branches, so it has no one line of points");
        }
        let other = |k: Id, v: Id| if self.edges[&k].a == v { self.edges[&k].b } else { self.edges[&k].a };
        let closed = at.values().all(|u| u.len() == 2);
        // the same start and direction every time: the oldest end, or a closed curve's oldest point, towards its older neighbour
        let start = if closed {
            let marked = self.knots_of(curve);
            at.keys().filter(|v| marked.contains(v)).min().or(at.keys().min()).copied()
        } else {
            at.iter().filter(|(_, u)| u.len() == 1).map(|(&v, _)| v).min()
        };
        let Some(start) = start else { bail!("that curve has no length") };
        let mut next = at[&start].iter().copied().min_by_key(|&k| other(k, start));
        let (mut verts, mut edges) = (vec![start], Vec::with_capacity(count));
        while let Some(k) = next {
            edges.push(k);
            let v = other(k, *verts.last().unwrap());
            if v == start {
                break;
            }
            verts.push(v);
            next = at[&v].iter().copied().find(|&x| x != k);
        }
        if edges.len() != count {
            bail!("that curve is in separate pieces now: explode it, then weld each piece");
        }
        Ok(Run { curve, edges, verts, closed })
    }

    /// The corners a curve is marked as drawn through.
    fn knots_of(&self, curve: Id) -> HashSet<Id> {
        let mut out = HashSet::new();
        for e in self.edges.values().filter(|e| e.curve == Some(curve) && e.knots != 0) {
            if e.knots & KNOT_A != 0 {
                out.insert(e.a);
            }
            if e.knots & KNOT_B != 0 {
                out.insert(e.b);
            }
        }
        out
    }

    /// Remember the points a new curve was drawn through.
    pub(crate) fn mark_knots(&mut self, curve: Id, points: &[DVec3]) {
        let mine: Vec<Id> = self.edges.iter().filter(|(_, e)| e.curve == Some(curve)).map(|(&k, _)| k).collect();
        let key = |p: DVec3| (p * 1e6).round().to_array().map(|x| x as i64);
        let at: HashSet<[i64; 3]> = points.iter().map(|&p| key(p)).collect();
        for k in mine {
            let (a, b) = (self.p(self.edges[&k].a), self.p(self.edges[&k].b));
            self.edges.get_mut(&k).unwrap().knots = if at.contains(&key(a)) { KNOT_A } else { 0 } | if at.contains(&key(b)) { KNOT_B } else { 0 };
        }
    }

    /// The points a curve goes through: those it was drawn with, else points that draw the same shape.
    pub fn curve_points(&self, edge: Id) -> Result<CurvePoints> {
        let run = self.curve_run(edge)?;
        Ok(self.run_points(&run))
    }

    fn run_points(&self, run: &Run) -> CurvePoints {
        let pts = self.pts(&run.verts);
        let marked = self.knots_of(run.curve);
        let mut at: Vec<usize> = (0..pts.len()).filter(|&i| marked.contains(&run.verts[i])).collect();
        let drawn = at.len() >= if run.closed { 3 } else { 2 };
        if !drawn {
            at = fit(&pts, run.closed);
        } else if !run.closed {
            // (an end is always a point, even where the curve was cut since)
            at.extend([0, pts.len() - 1]);
            at.sort_unstable();
            at.dedup();
        }
        let spans = if run.closed { at.len() } else { at.len() - 1 }.max(1);
        // (worked-out points: never coarser than the curve is now)
        let per = run.edges.len() as f64 / spans as f64;
        let segments = (if drawn { per.round() } else { per.ceil() } as usize).max(1);
        CurvePoints { curve: run.curve, points: at.iter().map(|&i| pts[i].to_array()).collect(), closed: run.closed, segments, drawn }
    }

    /// Draw a curve through other points. With as many edges as before its corners only move, and everything joined to
    /// them follows. With more or fewer, its inside is made again: that needs faces to have all of the curve on their
    /// outline, and nothing else joined to its middle. `most`: the most edges it may have.
    pub fn curve_edit(&mut self, edge: Id, points: &[DVec3], segments: Option<usize>, most: usize) -> Result<CurveEdited> {
        let run = self.curve_run(edge)?;
        self.check_unlocked(&run.edges)?;
        let k = segments.unwrap_or_else(|| self.run_points(&run).segments).clamp(1, crate::curves::MAX_SPAN_SEGMENTS);
        let mut new = spline_points(points, run.closed, k)?;
        if run.closed {
            new.pop();
        }
        if new.len() > most {
            bail!("that curve would have {} edges; the most is {most} (use fewer points or segments)", new.len());
        }
        let whole: Vec<Id> = self.faces.iter().filter(|(_, f)| f.loops().any(|l| find_run(l, &run).is_some())).map(|(&k, _)| k).collect();
        for f in &whole {
            for l in self.faces[f].loops().filter(|l| find_run(l, &run).is_some()) {
                let mut ring = splice(l, &run, &new, |v| self.p(v));
                ring.push(ring[0]);
                if self_crossings(&ring, true).is_some_and(|n| n > 0) {
                    bail!("the curve would cross the outline of its face");
                }
            }
        }
        let (edges, moved) = if new.len() == run.verts.len() { self.move_run(&run, &new)? } else { self.remake_run(&run, &new, &whole)? };
        for (i, e) in edges.iter().enumerate() {
            let (a, knot) = (moved[i], |j: usize| if run.closed { (j % moved.len()) % k == 0 } else { j % k == 0 });
            let e = self.edges.get_mut(e).unwrap();
            let (first, second) = if e.a == a { (KNOT_A, KNOT_B) } else { (KNOT_B, KNOT_A) };
            e.knots = if knot(i) { first } else { 0 } | if knot(i + 1) { second } else { 0 };
        }
        self.fold(&moved.iter().copied().collect());
        Ok(CurveEdited { curve: run.curve, edges, points: points.len() })
    }

    /// The same corners in new places.
    fn move_run(&mut self, run: &Run, new: &[DVec3]) -> Result<(Vec<Id>, Vec<Id>)> {
        let to: HashMap<Id, DVec3> = run.verts.iter().copied().zip(new.iter().copied()).collect();
        let moved: BTreeSet<Id> = run.verts.iter().copied().collect();
        let folds = self.plan_opening_folds(&moved, |v| to[&v])?;
        for (v, p) in to {
            self.vertices.get_mut(&v).unwrap().p = p;
        }
        let mut look = crate::model::Lookup::default();
        for (face, triangles) in folds {
            self.replace_folded_face(face, triangles, &mut look);
        }
        Ok((run.edges.clone(), run.verts.clone()))
    }

    /// Other corners between the same ends (a closed curve keeps its first).
    fn remake_run(&mut self, run: &Run, new: &[DVec3], whole: &[Id]) -> Result<(Vec<Id>, Vec<Id>)> {
        let last = if run.closed { None } else { run.verts.last().copied() };
        let gone: HashSet<Id> = run.verts[1..].iter().copied().filter(|&v| Some(v) != last).collect();
        let mine: HashSet<Id> = run.edges.iter().copied().collect();
        let whole: HashSet<Id> = whole.iter().copied().collect();
        // (a corner between the ends that something else uses can't go)
        let joined = self.edges.iter().any(|(k, e)| !mine.contains(k) && (gone.contains(&e.a) || gone.contains(&e.b)))
            || self.faces.iter().any(|(k, f)| f.loops().any(|l| l.iter().any(|v| gone.contains(v)) && (!whole.contains(k) || find_run(l, run).is_none())));
        if joined {
            bail!("something is joined to the middle of this curve, so points can't be added or removed. Moving its points still works");
        }
        let like = Edge { knots: 0, ..self.edges[&run.edges[0]].clone() };
        let mut verts = vec![run.verts[0]];
        for _ in 1..new.len() - last.is_some() as usize {
            let id = self.new_id();
            self.vertices.insert(id, Vertex { p: DVec3::ZERO, group: like.group });
            verts.push(id);
        }
        verts.extend(last);
        for (v, p) in verts.iter().zip(new) {
            self.vertices.get_mut(v).unwrap().p = *p;
        }
        for f in whole {
            let old = self.faces[&f].clone();
            let put = |l: &Vec<Id>| splice(l, run, &verts, |v| v);
            // (what was kept corner by corner no longer has its corners)
            let face = Face { outer: put(&old.outer), holes: old.holes.iter().map(put).collect(), uv: None, uv2: None, vcol: None, ..old };
            self.faces.insert(f, face);
        }
        for e in &run.edges {
            self.edges.remove(e);
        }
        for v in gone {
            self.vertices.remove(&v);
        }
        let sides = if run.closed { verts.len() } else { verts.len() - 1 };
        let edges = (0..sides)
            .map(|i| {
                let id = self.new_id();
                self.edges.insert(id, Edge { a: verts[i], b: verts[(i + 1) % verts.len()], ..like.clone() });
                id
            })
            .collect();
        Ok((edges, verts))
    }
}

/// Where all of the curve runs along a loop: the loop's index of its first corner, and whether the loop goes the same way.
fn find_run(l: &[Id], run: &Run) -> Option<(usize, bool)> {
    let (n, m) = (l.len(), run.verts.len());
    if m > n || (run.closed && m != n) {
        return None;
    }
    let at = l.iter().position(|&v| v == run.verts[0])?;
    let same = |forward: bool| (0..m).all(|i| l[(at + if forward { i } else { n - i }) % n] == run.verts[i]);
    if same(true) {
        Some((at, true))
    } else if same(false) {
        Some((at, false))
    } else {
        None
    }
}

/// The loop with the curve's corners replaced by `new` (a loop the curve isn't along stays as it is).
fn splice<T: Copy>(l: &[Id], run: &Run, new: &[T], keep: impl Fn(Id) -> T) -> Vec<T> {
    let Some((at, forward)) = find_run(l, run) else { return l.iter().map(|&v| keep(v)).collect() };
    let (n, m) = (l.len(), run.verts.len());
    let mut out: Vec<T> = new.to_vec();
    // the rest of the loop, from the curve's last corner back round to its first
    out.extend((m..n).map(|i| keep(l[(at + if forward { i } else { n - i }) % n])));
    if !forward {
        out.reverse();
    }
    out
}

/// Which corners of a chain to draw a curve through so that it keeps the chain's shape: as few as will do, evenly spaced
/// (an arc, a circle); else the ends and then the corner furthest from the curve, again and again until none is far.
fn fit(pts: &[DVec3], closed: bool) -> Vec<usize> {
    let n = pts.len();
    let least = if closed { 3 } else { 2 };
    if n <= least {
        return (0..n).collect();
    }
    let (lo, hi) = pts.iter().fold((pts[0], pts[0]), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let far = lo.distance(hi) * FIT;
    // (round a closed curve, or from one end to the other)
    let even = |k: usize| -> Vec<usize> {
        let (length, spans) = if closed { (n, k) } else { (n - 1, k - 1) };
        (0..k).map(|i| (i as f64 * length as f64 / spans as f64).round() as usize).collect()
    };
    // (first those that fall on the corners with the same number of edges between each)
    let exact = |k: &usize| if closed { n % k == 0 } else { (n - 1) % (k - 1) == 0 };
    let counts = least..=MAX_EVEN.min(n);
    for k in counts.clone().filter(exact).chain(counts.filter(|k| !exact(k))) {
        let at = even(k);
        if matches!(furthest(pts, &at, closed), Some((d, _)) if d <= far) {
            return at;
        }
    }
    let mut at = even(least);
    while at.len() < MAX_FITTED.min(n) {
        let Some((d, i)) = furthest(pts, &at, closed) else { break };
        if d <= far {
            break;
        }
        at.push(i);
        at.sort_unstable();
    }
    at
}

/// The corner furthest from the curve through corners `at`, and how far it is. None: no curve goes through those.
fn furthest(pts: &[DVec3], at: &[usize], closed: bool) -> Option<(f64, usize)> {
    let through: Vec<DVec3> = at.iter().map(|&i| pts[i]).collect();
    let line = spline_points(&through, closed, FIT_PIECES).ok()?;
    let spans = if closed { at.len() } else { at.len() - 1 };
    // (two corners in one place: the spans don't line up)
    if line.len() != FIT_PIECES * spans + 1 {
        return None;
    }
    let mut worst = (0.0, at[0]);
    for s in 0..spans {
        let to = at.get(s + 1).copied().unwrap_or(pts.len());
        let span = &line[s * FIT_PIECES..=(s + 1) * FIT_PIECES];
        for i in at[s] + 1..to {
            let d = span.windows(2).map(|w| to_segment(pts[i], w[0], w[1])).fold(f64::INFINITY, f64::min);
            if d > worst.0 {
                worst = (d, i);
            }
        }
    }
    Some(worst)
}

fn to_segment(p: DVec3, a: DVec3, b: DVec3) -> f64 {
    let d = b - a;
    let t = if d.length_squared() > 0.0 { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + d * t)
}
