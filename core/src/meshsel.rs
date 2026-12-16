//! Mesh selection helpers (0.3.13 Modeler): edge loops and rings, and growing or shrinking a selection by one step.
//!
//! A loop carries straight on through each point where exactly four quads meet (the edge across from the one it came
//! in on). It stops where the quads stop: at an n-gon, a triangle, an open border or a point with more or fewer edges.
//! When an edge has no loop at all (both its ends are corners, like a box's top edge or the rim of a pushed circle),
//! the loop is the outline of the face beside it: the n-gon if there is one (a cylinder's cap), else the face facing
//! the hint, else the face facing most up.
//!
//! A ring is the edges across from each other over a strip of quads; it stops at the first face that isn't a quad.
//!
//! Everything here reads the model and never changes it. Only edges and faces in the seed's own group are followed.

use crate::model::{pairs, Id, Model};
use anyhow::{bail, Result};
use glam::DVec3;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Who touches whom in one group: the edges at each point and the faces on each edge.
pub(crate) struct Topo {
    /// point -> edges at it
    pub vert_edges: HashMap<Id, Vec<Id>>,
    /// edge -> faces using it
    pub edge_faces: HashMap<Id, Vec<Id>>,
    /// (low point, high point) -> edge
    pub by_ends: HashMap<(Id, Id), Id>,
}

pub(crate) fn key(a: Id, b: Id) -> (Id, Id) {
    if a < b { (a, b) } else { (b, a) }
}

impl Topo {
    pub fn of(m: &Model, group: Option<Id>) -> Topo {
        let mut vert_edges: HashMap<Id, Vec<Id>> = HashMap::new();
        let mut by_ends = HashMap::new();
        for (&id, e) in m.edges.iter().filter(|(_, e)| e.group == group) {
            vert_edges.entry(e.a).or_default().push(id);
            vert_edges.entry(e.b).or_default().push(id);
            by_ends.insert(key(e.a, e.b), id);
        }
        let mut edge_faces: HashMap<Id, Vec<Id>> = HashMap::new();
        for (&fid, f) in m.faces.iter().filter(|(_, f)| f.group == group) {
            for l in f.loops() {
                for (a, b) in pairs(l) {
                    if let Some(&e) = by_ends.get(&key(a, b)) {
                        let v = edge_faces.entry(e).or_default();
                        if !v.contains(&fid) {
                            v.push(fid);
                        }
                    }
                }
            }
        }
        Topo { vert_edges, edge_faces, by_ends }
    }

    pub fn faces_of(&self, e: Id) -> &[Id] {
        self.edge_faces.get(&e).map_or(&[], |v| v.as_slice())
    }

    pub fn edges_at(&self, v: Id) -> &[Id] {
        self.vert_edges.get(&v).map_or(&[], |v| v.as_slice())
    }
}

/// A face with four corners and no holes.
pub(crate) fn is_quad(m: &Model, f: Id) -> bool {
    m.faces.get(&f).is_some_and(|f| f.holes.is_empty() && f.outer.len() == 4)
}

/// The edge of quad `f` across from edge (a, b).
fn opposite(m: &Model, t: &Topo, f: Id, a: Id, b: Id) -> Option<Id> {
    let o = &m.faces.get(&f)?.outer;
    if o.len() != 4 {
        return None;
    }
    let i = (0..4).find(|&i| key(o[i], o[(i + 1) % 4]) == key(a, b))?;
    t.by_ends.get(&key(o[(i + 2) % 4], o[(i + 3) % 4])).copied()
}

fn ends(m: &Model, e: Id) -> Option<(Id, Id)> {
    m.edges.get(&e).map(|e| (e.a, e.b))
}

impl Model {
    fn edge_group(&self, edge: Id) -> Result<Option<Id>> {
        match self.edges.get(&edge) {
            Some(e) => Ok(e.group),
            None => bail!("{edge} isn't an edge: pick an edge to select its loop or ring"),
        }
    }

    /// The edge loop through `edge` (see the module notes). `hint`: a face beside the edge, or a direction to prefer
    /// when the loop falls back to a face's outline.
    pub fn select_loop(&self, edge: Id, hint: Option<Id>, toward: Option<DVec3>) -> Result<Vec<Id>> {
        let group = self.edge_group(edge)?;
        let t = Topo::of(self, group);
        let (a0, b0) = ends(self, edge).unwrap();
        let mut out = vec![edge];
        let mut seen: HashSet<Id> = HashSet::from([edge]);
        let mut closed = false;
        // walk from each end in turn
        for start in [b0, a0] {
            if closed {
                break;
            }
            let (mut e, mut v) = (edge, start);
            loop {
                let Some(next) = self.loop_step(&t, e, v) else { break };
                if next == edge {
                    closed = true;
                    break;
                }
                if !seen.insert(next) {
                    break;
                }
                if start == b0 { out.push(next) } else { out.insert(0, next) }
                let (na, nb) = ends(self, next).unwrap();
                v = if na == v { nb } else { na };
                e = next;
            }
        }
        if out.len() > 1 {
            return Ok(out);
        }
        // no loop runs through it: the outline of the face beside it
        let faces = t.faces_of(edge);
        if faces.is_empty() {
            return Ok(out);
        }
        let face = if let Some(h) = hint.filter(|h| faces.contains(h)) {
            h
        } else if let Some(&ngon) = faces.iter().find(|&&f| !is_quad(self, f)).filter(|_| faces.iter().any(|&f| is_quad(self, f))) {
            ngon
        } else {
            let up = toward.unwrap_or(DVec3::Z);
            *faces.iter().max_by(|&&x, &&y| self.normal(x).dot(up).total_cmp(&self.normal(y).dot(up))).unwrap()
        };
        let f = &self.faces[&face];
        Ok(pairs(&f.outer).filter_map(|(a, b)| t.by_ends.get(&key(a, b)).copied()).collect())
    }

    /// The next edge of a loop arriving at `v` along `e`: the one across, where exactly four quads meet.
    fn loop_step(&self, t: &Topo, e: Id, v: Id) -> Option<Id> {
        let at = t.edges_at(v);
        if at.len() != 4 {
            return None;
        }
        let mut around: BTreeSet<Id> = BTreeSet::new();
        for &x in at {
            let fs = t.faces_of(x);
            if fs.len() != 2 {
                return None;
            }
            around.extend(fs.iter().copied());
        }
        if around.len() != 4 || !around.iter().all(|&f| is_quad(self, f)) {
            return None;
        }
        let mine: BTreeSet<Id> = t.faces_of(e).iter().copied().collect();
        // across: shares no face with the edge it came in on
        at.iter().copied().find(|&x| x != e && t.faces_of(x).iter().all(|f| !mine.contains(f)))
    }

    /// The edge ring through `edge`: the edges across from each other over strips of quads, in order, and whether it closes on itself (round a cylinder).
    pub fn select_ring_closed(&self, edge: Id) -> Result<(Vec<Id>, bool)> {
        let group = self.edge_group(edge)?;
        let t = Topo::of(self, group);
        let mut out = vec![edge];
        let mut closed = false;
        let mut seen: HashSet<Id> = HashSet::from([edge]);
        let first = t.faces_of(edge).to_vec();
        for (side, &f0) in first.iter().enumerate().take(2) {
            let (mut e, mut f) = (edge, f0);
            loop {
                if !is_quad(self, f) {
                    break;
                }
                let (a, b) = ends(self, e).unwrap();
                let Some(o) = opposite(self, &t, f, a, b) else { break };
                if o == edge {
                    closed = true;
                }
                if !seen.insert(o) {
                    break;
                }
                if side == 0 { out.push(o) } else { out.insert(0, o) }
                let fs = t.faces_of(o);
                let Some(&nf) = fs.iter().find(|&&x| x != f) else { break };
                if fs.len() != 2 {
                    break;
                }
                e = o;
                f = nf;
            }
            if closed {
                break;
            }
        }
        Ok((out, closed))
    }

    /// Grow (or shrink) a selection by `steps`. Faces grow to the faces sharing a point with them, edges to the
    /// edges sharing a point, points to the points one edge away. Shrinking takes away what's on the selection's
    /// rim. Ids that are neither are left as they are. Returns (faces, edges, points).
    pub fn select_grow(&self, ids: &[Id], shrink: bool, steps: usize) -> Result<(Vec<Id>, Vec<Id>, Vec<Id>)> {
        let mut faces: BTreeSet<Id> = ids.iter().copied().filter(|i| self.faces.contains_key(i)).collect();
        let mut edges: BTreeSet<Id> = ids.iter().copied().filter(|i| self.edges.contains_key(i)).collect();
        let mut verts: BTreeSet<Id> = ids.iter().copied().filter(|i| self.vertices.contains_key(i)).collect();
        if faces.is_empty() && edges.is_empty() && verts.is_empty() {
            bail!("select faces, edges or points to grow or shrink the selection");
        }
        let groups: BTreeSet<Option<Id>> = faces.iter().map(|f| self.faces[f].group).chain(edges.iter().map(|e| self.edges[e].group)).chain(verts.iter().map(|v| self.vertices[v].group)).collect();
        let topos: HashMap<Option<Id>, Topo> = groups.iter().map(|&g| (g, Topo::of(self, g))).collect();
        // faces at each point, per group
        let mut vert_faces: HashMap<Id, Vec<Id>> = HashMap::new();
        for (&fid, f) in self.faces.iter().filter(|(_, f)| groups.contains(&f.group)) {
            for &v in f.loops().flatten() {
                vert_faces.entry(v).or_default().push(fid);
            }
        }
        let face_verts = |f: Id| -> Vec<Id> { self.faces[&f].loops().flatten().copied().collect() };
        let topo_of_v = |v: Id| -> &Topo { &topos[&self.vertices[&v].group] };
        for _ in 0..steps.max(1) {
            // each step is a pass over the whole selection: stop at the clock, and once a step changes nothing (more
            // steps can't either)
            self.check_deadline()?;
            let sizes = (faces.len(), edges.len(), verts.len());
            if !faces.is_empty() {
                let pts: BTreeSet<Id> = faces.iter().flat_map(|&f| face_verts(f)).collect();
                faces = if shrink {
                    let rim: BTreeSet<Id> = pts.iter().copied().filter(|v| vert_faces.get(v).into_iter().flatten().any(|f| !faces.contains(f))).collect();
                    faces.iter().copied().filter(|&f| face_verts(f).iter().all(|v| !rim.contains(v))).collect()
                } else {
                    pts.iter().flat_map(|v| vert_faces.get(v).into_iter().flatten().copied()).chain(faces.iter().copied()).collect()
                };
            }
            if !edges.is_empty() {
                let pts: BTreeSet<Id> = edges.iter().flat_map(|e| [self.edges[e].a, self.edges[e].b]).collect();
                edges = if shrink {
                    let rim: BTreeSet<Id> = pts.iter().copied().filter(|&v| topo_of_v(v).edges_at(v).iter().any(|e| !edges.contains(e))).collect();
                    edges.iter().copied().filter(|e| !rim.contains(&self.edges[e].a) && !rim.contains(&self.edges[e].b)).collect()
                } else {
                    pts.iter().flat_map(|&v| topo_of_v(v).edges_at(v).iter().copied()).chain(edges.iter().copied()).collect()
                };
            }
            if !verts.is_empty() {
                let other = |v: Id, e: Id| -> Id { let e = &self.edges[&e]; if e.a == v { e.b } else { e.a } };
                verts = if shrink {
                    verts.iter().copied().filter(|&v| topo_of_v(v).edges_at(v).iter().all(|&e| verts.contains(&other(v, e)))).collect()
                } else {
                    verts.iter().flat_map(|&v| topo_of_v(v).edges_at(v).iter().map(move |&e| other(v, e))).chain(verts.iter().copied()).collect()
                };
            }
            if sizes == (faces.len(), edges.len(), verts.len()) {
                break;
            }
        }
        Ok((faces.into_iter().collect(), edges.into_iter().collect(), verts.into_iter().collect()))
    }
}
