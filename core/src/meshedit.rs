//! Mesh editing tools (0.3.13 Modeler) on ordinary geometry: insert edge loops.
//!
//! Insert Loop cuts across the strip of quads an edge belongs to (its ring, see `meshsel`): every edge of the ring is
//! split at the same fractions along it, and each quad of the strip is cut between its two new points with the Line
//! tool's own face cutting, so materials and per-corner data follow the split faces as they do for a drawn line.
//! Where the strip ends at a face that isn't a quad, the last point just joins that face's outline (no hole, no gap).

use crate::meshsel::{is_quad, key, Topo};
use crate::model::{Id, Model};
use anyhow::{bail, Result};
use glam::DVec3;
use std::collections::{BTreeSet, HashMap};

/// Edges by their ends, and the faces using each side and each corner, kept true while one command edits many parts of
/// a model (each edit through here keeps them up to date), so it doesn't go over the whole model for each part.
struct Mesh {
    ends: HashMap<(Id, Id), Id>,
    sides: HashMap<(Id, Id), Vec<Id>>,
    corners: HashMap<Id, u32>,
}

impl Mesh {
    fn of(m: &Model) -> Mesh {
        let mut ends = HashMap::new();
        for (&id, e) in &m.edges {
            ends.entry(key(e.a, e.b)).or_insert(id);
        }
        let mut mesh = Mesh { ends, sides: HashMap::new(), corners: HashMap::new() };
        for (&id, f) in &m.faces {
            mesh.add_face(id, f);
        }
        mesh
    }

    fn add_face(&mut self, id: Id, f: &crate::model::Face) {
        let mut seen: std::collections::HashSet<Id> = Default::default();
        for l in f.loops() {
            for (a, b) in crate::model::pairs(l) {
                let users = self.sides.entry(key(a, b)).or_default();
                if !users.contains(&id) {
                    users.push(id);
                }
                if seen.insert(a) {
                    *self.corners.entry(a).or_default() += 1;
                }
            }
        }
    }

    fn remove_face(&mut self, id: Id, f: &crate::model::Face) {
        let mut seen: std::collections::HashSet<Id> = Default::default();
        for l in f.loops() {
            for (a, b) in crate::model::pairs(l) {
                if let Some(users) = self.sides.get_mut(&key(a, b)) {
                    users.retain(|&u| u != id);
                }
                if seen.insert(a) {
                    if let Some(c) = self.corners.get_mut(&a) {
                        *c = c.saturating_sub(1);
                    }
                }
            }
        }
    }

    fn users(&self, a: Id, b: Id) -> usize {
        self.sides.get(&key(a, b)).map_or(0, |u| u.len())
    }

    /// `Model::edge`: the edge between `a` and `b`, made if there is none.
    fn edge(&mut self, m: &mut Model, a: Id, b: Id) -> Id {
        if let Some(&id) = self.ends.get(&key(a, b)) {
            return id;
        }
        let id = m.new_id();
        let group = m.vertices[&a].group;
        m.edges.insert(id, crate::model::Edge { a, b, group, ..Default::default() });
        self.ends.insert(key(a, b), id);
        id
    }

    /// `Model::insert_face`.
    fn insert_face(&mut self, m: &mut Model, face: crate::model::Face) -> Id {
        for l in face.loops().cloned().collect::<Vec<_>>() {
            for (a, b) in crate::model::pairs(&l) {
                self.edge(m, a, b);
            }
        }
        let id = m.new_id();
        self.add_face(id, &face);
        m.faces.insert(id, face);
        id
    }
}

/// Most loops one `insert_loop` makes.
pub const MAX_LOOPS: usize = 64;

/// The strip of quads across `edge`: the ring's edges, each as (from, to) so that the cuts at the same fraction line up,
/// and whether it closes on itself.
pub(crate) fn strip(m: &Model, edge: Id) -> Result<(Vec<(Id, Id)>, bool, Vec<Id>)> {
    let Some(e) = m.edges.get(&edge) else { bail!("{edge} isn't an edge: pick an edge to insert a loop across") };
    let t = Topo::of(m, e.group);
    let first = (e.a, e.b);
    let mut sides: [Vec<(Id, Id)>; 2] = [vec![], vec![]];
    // the quad between each side and the one before it (the first: between it and `first`)
    let mut quads: [Vec<Id>; 2] = [vec![], vec![]];
    let mut closing = None;
    let mut closed = false;
    for (side, &f0) in t.faces_of(edge).iter().enumerate().take(2) {
        let (mut cur, mut f) = (first, f0);
        loop {
            if !is_quad(m, f) {
                break;
            }
            let o = &m.faces[&f].outer;
            let Some(i) = (0..4).find(|&i| key(o[i], o[(i + 1) % 4]) == key(cur.0, cur.1)) else { break };
            let (c, d) = (o[(i + 2) % 4], o[(i + 3) % 4]);
            // the side from `cur.0` runs to d when the quad goes cur.0 -> cur.1, else to c
            let next = if o[i] == cur.0 { (d, c) } else { (c, d) };
            let Some(&next_id) = t.by_ends.get(&key(next.0, next.1)) else { break };
            if next_id == edge {
                closed = true;
                closing = Some(f);
                break;
            }
            if sides.iter().flatten().any(|s| key(s.0, s.1) == key(next.0, next.1)) {
                break;
            }
            sides[side].push(next);
            quads[side].push(f);
            let fs = t.faces_of(next_id);
            let Some(&nf) = fs.iter().find(|&&x| x != f) else { break };
            if fs.len() != 2 {
                break;
            }
            cur = next;
            f = nf;
        }
        if closed {
            break;
        }
    }
    let [after, before] = sides;
    let [qa, qb] = quads;
    let mut ring: Vec<(Id, Id)> = before.into_iter().rev().collect();
    ring.push(first);
    ring.extend(after);
    // quad k lies between ring[k] and ring[k + 1] (the last, when closed, between the last and the first)
    let mut faces: Vec<Id> = qb.into_iter().rev().collect();
    faces.extend(qa);
    faces.extend(closing);
    if ring.len() < 2 {
        bail!("no strip of four-sided faces runs across edge {edge}: Insert Loop cuts across quads (a cylinder's sides, a box's sides, a grid)");
    }
    Ok((ring, closed, faces))
}

impl Model {
    /// Insert `count` evenly spaced loops across the strip of quads through `edge`, or with `count` 1 one loop at
    /// fraction `t` (0..1) along it. Returns the new edges.
    pub fn insert_loop(&mut self, edge: Id, t: Option<f64>, count: usize) -> Result<Vec<Id>> {
        if count == 0 || count > MAX_LOOPS {
            bail!("insert 1 to {MAX_LOOPS} loops at once (got {count})");
        }
        let ts: Vec<f64> = match t {
            Some(t) if count == 1 => {
                if !(t > 0.0 && t < 1.0) {
                    bail!("t is where the loop crosses the edge, between 0 and 1 (got {t})");
                }
                vec![t]
            }
            Some(_) => bail!("give either t (one loop at that fraction) or count (that many evenly spaced), not both"),
            None => (1..=count).map(|k| k as f64 / (count + 1) as f64).collect(),
        };
        let (ring, closed, quads) = strip(self, edge)?;
        let group = self.edges[&edge].group;
        // where each cut crosses each edge, worked out before anything moves
        let pts: Vec<Vec<DVec3>> = ring.iter().map(|&(a, b)| {
            let (pa, pb) = (self.p(a), self.p(b));
            ts.iter().map(|&t| pa + (pb - pa) * t).collect()
        }).collect();
        let n = ring.len();
        let spans = if closed { n } else { n - 1 };
        if quads.len() != spans {
            bail!("the strip of faces across edge {edge} isn't a clean run of quads, so no loop was inserted");
        }
        let was = self.active_group;
        self.active_group = group;
        let r = self.keep_closed(|m| {
            let mut mesh = Mesh::of(m);
            let mut look = crate::model::Lookup::default();
            // the new points: each splits its ring edge (the piece still running on to the far end)
            let mut at: Vec<Vec<Id>> = Vec::with_capacity(n);
            for (i, &(a, b)) in ring.iter().enumerate() {
                m.check_deadline()?;
                let mut row = Vec::with_capacity(ts.len());
                let mut from = a;
                for &p in &pts[i] {
                    let v = match look.vertex(m, p, group)? {
                        Some(v) => v,
                        None => {
                            let v = m.new_id();
                            m.vertices.insert(v, crate::model::Vertex { p, group });
                            m.split_edge_at(&mut mesh, from, b, v);
                            v
                        }
                    };
                    row.push(v);
                    from = v;
                }
                at.push(row);
            }
            // the cuts: across each quad of the strip, between the new points on its two sides
            let mut made = vec![];
            for i in 0..spans {
                m.check_deadline()?;
                let j = (i + 1) % n;
                let mut parts = vec![quads[i]];
                for k in 0..ts.len() {
                    let (u, w) = (at[i][k], at[j][k]);
                    if u == w {
                        continue;
                    }
                    let Some((pi, ia, ib)) = parts.iter().enumerate().find_map(|(pi, f)| {
                        let o = &m.faces.get(f)?.outer;
                        Some((pi, o.iter().position(|&v| v == u)?, o.iter().position(|&v| v == w)?))
                    }) else {
                        bail!("a loop couldn't be cut across face {} cleanly, so none was inserted", quads[i]);
                    };
                    let len = m.faces[&parts[pi]].outer.len();
                    if (ia + 1) % len == ib || (ib + 1) % len == ia {
                        bail!("a loop couldn't be cut across face {} cleanly, so none was inserted", quads[i]);
                    }
                    made.push(mesh.edge(m, u, w));
                    let (f1, f2) = m.split_face_at(&mut mesh, parts[pi], ia, ib);
                    parts[pi] = f1;
                    parts.push(f2);
                }
            }
            Ok(made)
        });
        self.active_group = was;
        r
    }
}

impl Model {
    /// `split_edge` for the edge from `a` to `b`, at the new point `v` (already in `vertices`), and in the faces that
    /// use it, found through `mesh`.
    fn split_edge_at(&mut self, mesh: &mut Mesh, a: Id, b: Id, v: Id) {
        let Some(eid) = mesh.ends.remove(&key(a, b)) else { return };
        let Some(e) = self.edges.remove(&eid) else { return };
        if !self.sheet_items.is_empty() {
            let (pa, pb) = (self.p(e.a), self.p(e.b));
            let ab = pb - pa;
            let t = if ab.length_squared() > 0.0 { (self.p(v) - pa).dot(ab) / ab.length_squared() } else { 0.5 };
            self.note_remap(false, || crate::anchors::Remap::Split { a: e.a, b: e.b, v, t });
        }
        for (x, y) in [(e.a, v), (v, e.b)] {
            let id = mesh.edge(self, x, y);
            let ne = self.edges.get_mut(&id).unwrap();
            ne.soft = e.soft;
            ne.hidden = e.hidden;
        }
        let users = mesh.sides.remove(&key(a, b)).unwrap_or_default();
        for f in users {
            let Some(face) = self.faces.get_mut(&f) else { continue };
            for l in std::iter::once(&mut face.outer).chain(face.holes.iter_mut()) {
                let n = l.len();
                if let Some(i) = (0..n).find(|&i| key(l[i], l[(i + 1) % n]) == key(a, b)) {
                    l.insert(i + 1, v);
                }
            }
            for s in [key(a, v), key(v, b)] {
                mesh.sides.entry(s).or_default().push(f);
            }
            *mesh.corners.entry(v).or_default() += 1;
        }
    }

    /// `split_face` along the chord between outer-loop positions `ia` and `ib`, keeping `mesh` true.
    fn split_face_at(&mut self, mesh: &mut Mesh, fid: Id, ia: usize, ib: usize) -> (Id, Id) {
        let f = self.faces[&fid].clone();
        let n = f.outer.len();
        let walk = |from: usize, to: usize| -> Vec<Id> {
            let mut l = vec![];
            let mut i = from;
            loop {
                l.push(f.outer[i]);
                if i == to {
                    break;
                }
                i = (i + 1) % n;
            }
            l
        };
        let (l1, l2) = (walk(ia, ib), walk(ib, ia));
        let normal = self.normal(fid);
        let (u, v) = crate::geom::basis(normal);
        let poly1 = crate::geom::to2d(&self.pts(&l1), u, v);
        let (mut h1, mut h2) = (vec![], vec![]);
        for h in &f.holes {
            let q = crate::geom::to2d(&[self.p(h[0])], u, v)[0];
            if crate::geom::inside(q, &poly1) { h1.push(h.clone()) } else { h2.push(h.clone()) }
        }
        mesh.remove_face(fid, &f);
        let first = crate::model::Face { outer: l1, holes: h1, uv: None, uv2: None, ..f.clone() };
        mesh.add_face(fid, &first);
        self.faces.insert(fid, first);
        let other = mesh.insert_face(self, crate::model::Face { outer: l2, holes: h2, uv: None, uv2: None, ..f });
        (fid, other)
    }
}

/// Most faces one `inset` takes.
pub const MAX_INSET_FACES: usize = 10_000;

impl Model {
    /// Inset faces by `distance` (inward, in their plane), joined to where they were by a border of new faces; with
    /// `depth` the inset part also moves that far along the normal (+ out, - in) in the same step. Neighbouring faces
    /// are inset as one region (no wall between them) unless `individual`, where each face gets its own border.
    /// Returns (the inset faces, the border faces).
    pub fn inset(&mut self, faces: &[Id], distance: f64, depth: f64, individual: bool) -> Result<(Vec<Id>, Vec<Id>)> {
        if faces.is_empty() {
            bail!("pick the faces to inset");
        }
        if faces.len() > MAX_INSET_FACES {
            bail!("inset at most {MAX_INSET_FACES} faces at once");
        }
        if !(distance.is_finite() && distance > 0.0) || !depth.is_finite() {
            bail!("the inset distance is a length greater than 0 (got {distance})");
        }
        if distance < crate::model::MIN_SIZE {
            bail!("too small: below 0.01 mm");
        }
        let mut uniq: Vec<Id> = faces.to_vec();
        uniq.sort_unstable();
        uniq.dedup();
        for f in &uniq {
            if !self.faces.contains_key(f) {
                bail!("{f} isn't a face: pick faces to inset");
            }
        }
        self.check_unlocked(&uniq)?;
        let group = self.faces[&uniq[0]].group;
        if uniq.iter().any(|f| self.faces[f].group != group) {
            bail!("the faces to inset are in different groups: inset them one group at a time");
        }
        let regions: Vec<Vec<Id>> = if individual { uniq.iter().map(|&f| vec![f]).collect() } else { vec![uniq.clone()] };
        self.keep_closed(|m| {
            let mut borders = vec![];
            let mut mesh = Mesh::of(m);
            for r in &regions {
                borders.extend(m.lift_region(&mut mesh, r, distance, depth, None)?);
            }
            Ok((uniq.clone(), borders))
        })
    }

    /// Move a region of faces by `depth` (inset first by `d` in their plane, when `along` is None; else straight along
    /// `along` with no inset, for extruding), with a wall of new faces on each edge of its outline. Returns the walls.
    fn lift_region(&mut self, mesh: &mut Mesh, region: &[Id], d: f64, depth: f64, along: Option<DVec3>) -> Result<Vec<Id>> {
        self.check_deadline()?;
        let n = along.unwrap_or_else(|| self.normal(region[0]));
        if n.length_squared() < 0.5 {
            bail!("face {} has no area to inset", region[0]);
        }
        let plane = self.p(self.faces[&region[0]].outer[0]).dot(n);
        for &f in region.iter().filter(|_| along.is_none()) {
            let ok = self.normal(f).dot(n) > 1.0 - 1e-6 && self.faces[&f].loops().flatten().all(|&v| (self.p(v).dot(n) - plane).abs() < 1e-6);
            if !ok {
                bail!("inset a region of faces lying flat in one plane (face {f} isn't in the plane of face {}); turn on individual to inset each face on its own", region[0]);
            }
        }
        // the region's outline: directed edges used once within it (the region lies to their left)
        let mut uses: HashMap<(Id, Id), usize> = HashMap::new();
        let mut owner: HashMap<(Id, Id), Id> = HashMap::new();
        for &f in region {
            for l in self.faces[&f].loops() {
                for (a, b) in crate::model::pairs(l) {
                    *uses.entry(key(a, b)).or_default() += 1;
                    owner.insert((a, b), f);
                }
            }
        }
        let mut next: HashMap<Id, Id> = HashMap::new();
        for (&(a, b), _) in owner.iter().filter(|((a, b), _)| uses[&key(*a, *b)] == 1) {
            if next.insert(a, b).is_some() {
                bail!("the faces to inset only touch at a corner there: inset them individually, or pick a region joined along its edges");
            }
        }
        if next.is_empty() {
            bail!("these faces close up on themselves (no outline to inset from)");
        }
        // chain the outline into loops
        let mut loops: Vec<Vec<Id>> = vec![];
        let mut left: BTreeSet<Id> = next.keys().copied().collect();
        while let Some(&s) = left.iter().next() {
            let mut lp = vec![s];
            left.remove(&s);
            let mut v = next[&s];
            while v != s {
                if !left.remove(&v) {
                    bail!("the outline of the faces to inset doesn't close");
                }
                lp.push(v);
                v = *next.get(&v).ok_or_else(|| anyhow::anyhow!("the outline of the faces to inset doesn't close"))?;
            }
            loops.push(lp);
        }
        // the inner points: each outline point moved inward by d, mitred
        let mut moved: HashMap<Id, DVec3> = HashMap::new();
        for lp in &loops {
            let k = lp.len();
            for i in 0..k {
                let (a, b, c) = (self.p(lp[(i + k - 1) % k]), self.p(lp[i]), self.p(lp[(i + 1) % k]));
                let m = if d == 0.0 {
                    DVec3::ZERO
                } else {
                    let (l1, l2) = (n.cross(b - a).normalize(), n.cross(c - b).normalize());
                    (l1 + l2) * (d / (1.0 + l1.dot(l2)).max(0.2))
                };
                moved.insert(lp[i], b + m + n * depth);
            }
            // too far: an inner side turns round or vanishes
            for i in 0..k {
                let (a, b) = (lp[i], lp[(i + 1) % k]);
                let (pa, pb) = (self.p(a), self.p(b));
                let (qa, qb) = (moved[&a], moved[&b]);
                if (qb - qa).dot(pb - pa) <= 1e-9 * (pb - pa).length().max(1.0) || (qb - qa).length() < 1e-7 {
                    bail!("an inset of {d} m is too far for these faces: the inner outline folds over (try less)");
                }
            }
        }
        let inner: BTreeSet<Id> = region.iter().flat_map(|f| self.faces[f].loops().flatten().copied().collect::<Vec<_>>()).filter(|v| !moved.contains_key(v)).collect();
        if depth != 0.0 {
            // points inside the region ride along with it; they must belong to it alone
            let mut mine: HashMap<Id, u32> = HashMap::new();
            for f in region {
                let own: std::collections::HashSet<Id> = self.faces[f].loops().flatten().copied().filter(|v| inner.contains(v)).collect();
                for v in own {
                    *mine.entry(v).or_default() += 1;
                }
            }
            let outside = mine.iter().any(|(v, &c)| mesh.corners.get(v).copied().unwrap_or(0) > c);
            if outside {
                bail!("a point inside these faces is also used by other faces, so they can't move by a depth: inset without a depth, or pick the faces around it too");
            }
        }
        // the old edges inside the region that ran to the outline are replaced
        let inner_edges: Vec<(Id, Id)> = uses.iter().filter(|(_, &u)| u >= 2).map(|(&e, _)| e).filter(|(a, b)| moved.contains_key(a) || moved.contains_key(b)).collect();
        let group = self.faces[&region[0]].group;
        // new points
        let mut w: HashMap<Id, Id> = HashMap::new();
        let mut order: Vec<Id> = moved.keys().copied().collect();
        order.sort_unstable();
        for v in order {
            let id = self.new_id();
            self.vertices.insert(id, crate::model::Vertex { p: moved[&v], group });
            w.insert(v, id);
        }
        for &v in &inner {
            if let Some(x) = self.vertices.get_mut(&v) {
                x.p += n * depth;
            }
        }
        // the region's faces now run through the inner points
        for &f in region {
            let face = self.faces.get_mut(&f).unwrap();
            mesh.remove_face(f, face);
            for l in std::iter::once(&mut face.outer).chain(face.holes.iter_mut()) {
                for v in l.iter_mut() {
                    if let Some(&x) = w.get(v) {
                        *v = x;
                    }
                }
            }
            face.uv = None;
            face.uv2 = None;
            face.vcol = None;
            let loops: Vec<Vec<Id>> = face.loops().cloned().collect();
            mesh.add_face(f, face);
            for l in loops {
                for (a, b) in crate::model::pairs(&l) {
                    mesh.edge(self, a, b);
                }
            }
        }
        for (a, b) in inner_edges {
            if let Some(&e) = mesh.ends.get(&key(a, b)) {
                if mesh.users(a, b) == 0 {
                    self.edges.remove(&e);
                    mesh.ends.remove(&key(a, b));
                }
            }
        }
        // the border: one quad per outline edge
        let mut made = vec![];
        for lp in &loops {
            let k = lp.len();
            for i in 0..k {
                let (a, b) = (lp[i], lp[(i + 1) % k]);
                let src = &self.faces[&owner[&(a, b)]];
                let face = crate::model::Face { outer: vec![a, b, w[&b], w[&a]], material: src.material.clone(), back_material: src.back_material.clone(), group, tex: src.tex.clone(), ..Default::default() };
                made.push(mesh.insert_face(self, face));
            }
        }
        Ok(made)
    }
}

/// Most faces one `extrude_faces` takes.
pub const MAX_EXTRUDE_FACES: usize = 10_000;

impl Model {
    /// Push/Pull several faces at once by `distance` (+ out, - in). Region: faces that share edges move together as one
    /// block along their average normal, with walls only round the block's outline. Individual: each face along its
    /// own normal, with its own walls. Returns the walls made.
    pub fn extrude_faces(&mut self, faces: &[Id], distance: f64, individual: bool) -> Result<Vec<Id>> {
        if faces.is_empty() {
            bail!("pick the faces to push or pull");
        }
        if faces.len() > MAX_EXTRUDE_FACES {
            bail!("push or pull at most {MAX_EXTRUDE_FACES} faces at once");
        }
        if !distance.is_finite() || distance == 0.0 {
            bail!("push or pull by a distance other than 0 (got {distance})");
        }
        let mut uniq: Vec<Id> = faces.to_vec();
        uniq.sort_unstable();
        uniq.dedup();
        for f in &uniq {
            if !self.faces.contains_key(f) {
                bail!("{f} isn't a face: pick faces to push or pull");
            }
        }
        self.check_unlocked(&uniq)?;
        let group = self.faces[&uniq[0]].group;
        if uniq.iter().any(|f| self.faces[f].group != group) {
            bail!("the faces are in different groups: push or pull them one group at a time");
        }
        // regions: faces joined along edges (each face alone when individual)
        let regions: Vec<Vec<Id>> = if individual {
            uniq.iter().map(|&f| vec![f]).collect()
        } else {
            let mut by_edge: HashMap<(Id, Id), Vec<usize>> = HashMap::new();
            for (i, f) in uniq.iter().enumerate() {
                for l in self.faces[f].loops() {
                    for (a, b) in crate::model::pairs(l) {
                        by_edge.entry(key(a, b)).or_default().push(i);
                    }
                }
            }
            let mut root: Vec<usize> = (0..uniq.len()).collect();
            fn find(r: &mut [usize], mut i: usize) -> usize {
                while r[i] != i {
                    r[i] = r[r[i]];
                    i = r[i];
                }
                i
            }
            for v in by_edge.values() {
                for w in v.windows(2) {
                    let (x, y) = (find(&mut root, w[0]), find(&mut root, w[1]));
                    root[x] = y;
                }
            }
            let mut groups: std::collections::BTreeMap<usize, Vec<Id>> = Default::default();
            for i in 0..uniq.len() {
                let r = find(&mut root, i);
                groups.entry(r).or_default().push(uniq[i]);
            }
            groups.into_values().collect()
        };
        let dirs: Vec<DVec3> = regions.iter().map(|r| r.iter().map(|&f| self.normal(f) * self.face_area(f)).sum::<DVec3>()).collect();
        for (r, d) in regions.iter().zip(&dirs) {
            if d.length() < 1e-12 {
                bail!("the faces around face {} face every way at once, so they have no direction to move in: push or pull them individually", r[0]);
            }
        }
        self.keep_closed(|m| {
            let mut walls = vec![];
            let mut mesh = Mesh::of(m);
            for (r, d) in regions.iter().zip(&dirs) {
                walls.extend(m.lift_region(&mut mesh, r, 0.0, distance, Some(d.normalize()))?);
            }
            Ok(walls)
        })
    }
}

/// What a merge did.
#[derive(Default, Debug)]
pub struct Merged {
    /// points merged away into another
    pub points: usize,
    /// faces that collapsed (fewer than three corners, or no area) and were removed
    pub faces_removed: usize,
    /// edges that collapsed or doubled up and were removed
    pub edges_removed: usize,
}

/// The default tolerance of Merge by distance, in meters.
pub const MERGE_DISTANCE: f64 = 1e-4;
/// The largest tolerance Merge by distance takes (bigger would fold whole models up).
pub const MAX_MERGE_DISTANCE: f64 = 1.0;

impl Model {
    /// The points named by `ids` (points themselves, or the ends of edges), in the order given, each once.
    fn points_of(&self, ids: &[Id]) -> Result<Vec<Id>> {
        let mut out: Vec<Id> = vec![];
        let mut seen: std::collections::HashSet<Id> = Default::default();
        for (i, &id) in ids.iter().enumerate() {
            if i % 1024 == 0 {
                self.check_deadline()?;
            }
            let add: Vec<Id> = if self.vertices.contains_key(&id) {
                vec![id]
            } else if let Some(e) = self.edges.get(&id) {
                vec![e.a, e.b]
            } else if let Some(f) = self.faces.get(&id) {
                f.loops().flatten().copied().collect()
            } else {
                bail!("{id} isn't a point, edge or face");
            };
            for v in add {
                if seen.insert(v) {
                    out.push(v);
                }
            }
        }
        Ok(out)
    }

    /// Merge each cluster of points into its first, placed at the given point; faces and edges follow, and what
    /// collapses (a face down to a line or a point, an edge to a point, two edges onto one) is removed. Faces left
    /// bent are folded into flat triangles, as Move does.
    pub(crate) fn merge_clusters(&mut self, clusters: &[(Vec<Id>, DVec3)]) -> Merged {
        let mut to: HashMap<Id, Id> = HashMap::new();
        let mut reps: BTreeSet<Id> = BTreeSet::new();
        for (c, at) in clusters {
            let Some(&r) = c.first() else { continue };
            reps.insert(r);
            if let Some(v) = self.vertices.get_mut(&r) {
                v.p = *at;
            }
            for &v in &c[1..] {
                if v != r {
                    to.insert(v, r);
                }
            }
        }
        let mut out = Merged { points: to.len(), ..Default::default() };
        let map = |v: &mut Id| {
            if let Some(&r) = to.get(v) {
                *v = r;
            }
        };
        // faces: corners renamed, repeats in a row dropped, too-small loops gone
        let mut dead = vec![];
        for (&fid, f) in self.faces.iter_mut() {
            if !f.loops().flatten().any(|v| to.contains_key(v) || reps.contains(v)) {
                continue;
            }
            let fix = |l: &mut Vec<Id>| {
                l.iter_mut().for_each(map);
                l.dedup();
                while l.len() > 1 && l.first() == l.last() {
                    l.pop();
                }
            };
            let before = f.outer.len();
            fix(&mut f.outer);
            for h in f.holes.iter_mut() {
                fix(h);
            }
            f.holes.retain(|h| h.len() >= 3);
            if f.outer.len() < 3 {
                dead.push(fid);
            } else if f.outer.len() != before {
                // per-corner data no longer lines up with the corners
                f.uv = None;
                f.uv2 = None;
                f.vcol = None;
            }
        }
        for fid in dead {
            self.faces.remove(&fid);
            out.faces_removed += 1;
        }
        // edges: renamed; collapsed and doubled ones go
        let mut seen: HashMap<(Id, Id), Id> = HashMap::new();
        let mut drop = vec![];
        for (&eid, e) in self.edges.iter_mut() {
            map(&mut e.a);
            map(&mut e.b);
            if e.a == e.b {
                drop.push(eid);
            } else if let Some(&first) = seen.get(&key(e.a, e.b)) {
                let _ = first;
                drop.push(eid);
            } else {
                seen.insert(key(e.a, e.b), eid);
            }
        }
        for e in drop {
            self.edges.remove(&e);
            out.edges_removed += 1;
        }
        for v in to.keys() {
            self.vertices.remove(v);
        }
        // faces with no area left, then bent ones folded flat
        let flat_gone: Vec<Id> = self.faces.iter().filter(|(_, f)| f.outer.iter().any(|v| reps.contains(v))).map(|(&k, _)| k).filter(|&k| self.face_area(k) < 1e-12).collect();
        for fid in flat_gone {
            self.faces.remove(&fid);
            out.faces_removed += 1;
        }
        self.fold(&reps);
        out
    }

    /// Merge points (or the ends of edges, or a face's corners) into one, at their centre, at the first given or at
    /// the last.
    pub fn merge_vertices(&mut self, ids: &[Id], at: &str) -> Result<Merged> {
        let pts = self.points_of(ids)?;
        if pts.len() < 2 {
            bail!("pick two or more points (or edges) to merge");
        }
        let group = self.vertices[&pts[0]].group;
        if pts.iter().any(|v| self.vertices[v].group != group) {
            bail!("the points are in different groups: merge points within one group");
        }
        let target = match at {
            "center" | "centre" => pts.iter().map(|&v| self.p(v)).sum::<DVec3>() / pts.len() as f64,
            "first" => self.p(pts[0]),
            "last" => self.p(*pts.last().unwrap()),
            o => bail!("merge at center, first or last (got {o:?})"),
        };
        self.check_unlocked(&pts)?;
        self.keep_sound(false, |m| Ok(m.merge_clusters(&[(pts.clone(), target)])))
    }

    /// Shrink an edge to a point at its middle.
    pub fn collapse_edge(&mut self, edge: Id) -> Result<Merged> {
        let Some(e) = self.edges.get(&edge) else { bail!("{edge} isn't an edge: pick an edge to collapse") };
        let (a, b) = (e.a, e.b);
        self.check_unlocked(&[edge])?;
        let mid = (self.p(a) + self.p(b)) / 2.0;
        self.keep_sound(false, |m| Ok(m.merge_clusters(&[(vec![a, b], mid)])))
    }

    /// Merge every two points closer than `distance` (in the same group), each cluster at its first point. `ids`
    /// limits it to those faces', edges' and points' points (none: everything in the open group or the model).
    pub fn merge_by_distance(&mut self, ids: Option<&[Id]>, distance: f64) -> Result<Merged> {
        if !(distance > 0.0 && distance <= MAX_MERGE_DISTANCE) {
            bail!("the merge distance is between 0 and {MAX_MERGE_DISTANCE} m (got {distance})");
        }
        let pts: Vec<Id> = match ids {
            Some(ids) if !ids.is_empty() => self.points_of(ids)?,
            _ => self.vertices.iter().filter(|(_, v)| v.group == self.active_group).map(|(&k, _)| k).collect(),
        };
        self.check_unlocked(&pts)?;
        // a grid of cells `distance` wide: near points are in the same or a neighbouring cell
        let cell = |p: DVec3| [(p.x / distance).floor() as i64, (p.y / distance).floor() as i64, (p.z / distance).floor() as i64];
        let mut grid: HashMap<(Option<Id>, [i64; 3]), Vec<usize>> = HashMap::new();
        for (i, &v) in pts.iter().enumerate() {
            grid.entry((self.vertices[&v].group, cell(self.p(v)))).or_default().push(i);
        }
        let mut root: Vec<usize> = (0..pts.len()).collect();
        fn find(r: &mut [usize], mut i: usize) -> usize {
            while r[i] != i {
                r[i] = r[r[i]];
                i = r[i];
            }
            i
        }
        for (i, &v) in pts.iter().enumerate() {
            if i % 4096 == 0 {
                self.check_deadline()?;
            }
            let (g, c) = (self.vertices[&v].group, cell(self.p(v)));
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let Some(near) = grid.get(&(g, [c[0] + dx, c[1] + dy, c[2] + dz])) else { continue };
                        for &j in near {
                            if j > i && self.p(pts[j]).distance(self.p(v)) <= distance {
                                let (x, y) = (find(&mut root, i), find(&mut root, j));
                                if x != y {
                                    root[x.max(y)] = x.min(y);
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut clusters: std::collections::BTreeMap<usize, Vec<Id>> = Default::default();
        for i in 0..pts.len() {
            let r = find(&mut root, i);
            clusters.entry(r).or_default().push(pts[i]);
        }
        let clusters: Vec<(Vec<Id>, DVec3)> = clusters.into_values().filter(|c| c.len() > 1).map(|c| { let at = self.p(c[0]); (c, at) }).collect();
        if clusters.is_empty() {
            return Ok(Merged::default());
        }
        self.keep_sound(false, |m| Ok(m.merge_clusters(&clusters)))
    }

    /// Dissolve edges (join the two flat faces either side into one, as erasing the edge does) and points (a point
    /// between just two lines running straight on is taken out, joining them). What can't be dissolved is left and
    /// counted. Returns (dissolved, left).
    pub fn dissolve(&mut self, ids: &[Id]) -> Result<(usize, usize)> {
        if ids.is_empty() {
            bail!("pick the edges or points to dissolve");
        }
        self.check_unlocked(ids)?;
        self.keep_sound(false, |m| {
            let (mut done, mut left) = (0, 0);
            // which faces use each side: worked out once and kept true by `delete_with`, not looked up per edge
            let mut users: Option<HashMap<(Id, Id), Vec<Id>>> = None;
            for &id in ids {
                // an agent's or plugin's clock
                m.check_deadline()?;
                if let Some(e) = m.edges.get(&id).cloned() {
                    let ix = users.get_or_insert_with(|| m.side_users());
                    let mut fs: Vec<Id> = ix.get(&(e.a.min(e.b), e.a.max(e.b))).into_iter().flatten().copied().filter(|f| m.faces.contains_key(f)).collect();
                    fs.sort_unstable();
                    fs.dedup();
                    let flat = fs.len() == 2 && m.normal(fs[0]).dot(m.normal(fs[1])) > 1.0 - 1e-9 && {
                        let n = m.normal(fs[0]);
                        let p0 = m.p(m.faces[&fs[0]].outer[0]);
                        m.faces[&fs[1]].outer.iter().all(|&v| (m.p(v) - p0).dot(n).abs() < 1e-6)
                    };
                    if flat {
                        m.delete_with(&[id], &mut users, false)?;
                        done += 1;
                    } else {
                        left += 1;
                    }
                } else if m.vertices.contains_key(&id) {
                    let at: Vec<Id> = m.edges.iter().filter(|(_, e)| e.a == id || e.b == id).map(|(&k, _)| k).collect();
                    let straight = at.len() == 2 && {
                        let other = |k: Id| { let e = &m.edges[&k]; if e.a == id { e.b } else { e.a } };
                        let (a, b) = (m.p(other(at[0])), m.p(other(at[1])));
                        let v = m.p(id);
                        (a - v).normalize().dot((b - v).normalize()) < -1.0 + 1e-9
                    };
                    if straight {
                        let e = &m.edges[&at[0]];
                        let nb = if e.a == id { e.b } else { e.a };
                        let to = m.p(nb);
                        m.merge_clusters(&[(vec![nb, id], to)]);
                        // corners were renamed in the faces: the index of sides no longer matches
                        users = None;
                        done += 1;
                    } else {
                        left += 1;
                    }
                } else {
                    bail!("{id} isn't an edge or a point");
                }
            }
            m.gc();
            Ok((done, left))
        })
    }
}

/// Most points one `knife` cut takes.
pub const MAX_KNIFE_POINTS: usize = 1000;

impl Model {
    /// The faces (in the open group) that `p` lies on, edges and corners included.
    fn faces_at(&self, p: DVec3, look: &mut crate::model::Lookup) -> Vec<Id> {
        let g = self.active_group;
        // only the faces whose boxes reach the point (the index keeps the model from being gone over for each point)
        let near = look.faces_near(self, p, p).unwrap_or_else(|| self.faces.keys().copied().collect());
        near.iter().filter_map(|k| self.faces.get_key_value(k)).filter(|(_, f)| f.group == g && !f.hidden).filter_map(|(&k, f)| {
            let outer = self.pts(&f.outer);
            let n = crate::geom::newell(&outer);
            if n.length_squared() < 0.5 || (p - outer[0]).dot(n).abs() > 1e-6 {
                return None;
            }
            let (u, v) = crate::geom::basis(n);
            let q = crate::geom::to2d(&[p], u, v)[0];
            let on = crate::geom::inside_or_on(q, &crate::geom::to2d(&outer, u, v))
                && !f.holes.iter().any(|h| crate::geom::inside(q, &crate::geom::to2d(&self.pts(h), u, v)));
            on.then_some(k)
        }).collect()
    }

    /// Knife: cut the faces under a line of points. Each point lies on a face; two points on one face cut straight
    /// across it, two on neighbouring faces cut to the edge between them and on. `through` also cuts every face the
    /// line sweeps across going along `direction` (the view; default: into the first face), so a cut across a box's
    /// front splits its back too. Returns the new edges.
    pub fn knife(&mut self, points: &[DVec3], through: bool, direction: Option<DVec3>) -> Result<Vec<Id>> {
        if points.len() < 2 {
            bail!("the knife needs two or more points");
        }
        if points.len() > MAX_KNIFE_POINTS {
            bail!("the knife takes at most {MAX_KNIFE_POINTS} points");
        }
        if points.iter().any(|p| !p.is_finite()) {
            bail!("knife points are numbers");
        }
        // each point's faces, worked out before anything is cut
        let mut on: Vec<Vec<Id>> = Vec::with_capacity(points.len());
        let mut look = crate::model::Lookup::with_faces();
        for &p in points {
            self.check_deadline()?;
            on.push(self.faces_at(p, &mut look));
        }
        for (i, f) in on.iter().enumerate() {
            if f.is_empty() {
                bail!("knife point {} ({:.3}, {:.3}, {:.3}) isn't on a face", i + 1, points[i].x, points[i].y, points[i].z);
            }
        }
        // the path over the surface: straight within a face, through the shared edge between two
        let mut path: Vec<(DVec3, DVec3)> = vec![];
        for i in 0..points.len() - 1 {
            let (p, q) = (points[i], points[i + 1]);
            if p.distance(q) < 1e-9 {
                continue;
            }
            if on[i].iter().any(|f| on[i + 1].contains(f)) {
                path.push((p, q));
                continue;
            }
            // neighbouring faces: where the line between them crosses their shared edge
            let mut via = None;
            'find: for &a in &on[i] {
                for &b in &on[i + 1] {
                    let fa = &self.faces[&a];
                    for (x, y) in fa.loops().flat_map(|l| crate::model::pairs(l)) {
                        if self.faces[&b].uses_edge(x, y) {
                            let (ex, ey) = (self.p(x), self.p(y));
                            via = Some(closest_on_segment(ex, ey, p, q));
                            break 'find;
                        }
                    }
                }
            }
            let Some(x) = via else { bail!("knife points {} and {} are on faces that don't meet: add a point where the cut crosses between them", i + 1, i + 2) };
            path.push((p, x));
            path.push((x, q));
        }
        let dir = direction.filter(|d| d.length() > 1e-12).map(|d| d.normalize()).unwrap_or_else(|| -self.normal(on[0][0]));
        // a through cut: every other face the sweep crosses, edge to edge (planned before cutting)
        let mut extra: Vec<(DVec3, DVec3)> = vec![];
        if through {
            let g = self.active_group;
            let fids: Vec<Id> = self.faces.iter().filter(|(_, f)| f.group == g && !f.hidden).map(|(&k, _)| k).collect();
            for &(p, q) in &path {
                self.check_deadline()?;
                let along = q - p;
                let n = along.cross(dir);
                if n.length() < 1e-12 {
                    continue;
                }
                let u = along.normalize();
                for (k, &f) in fids.iter().enumerate() {
                    if k % 256 == 0 {
                        self.check_deadline()?;
                    }
                    for (s, t) in self.sweep_cut(f, p, n.normalize(), u, along.length(), &mut look) {
                        if !path.iter().any(|&(a, b)| (a.distance(s) < 1e-7 && b.distance(t) < 1e-7) || (a.distance(t) < 1e-7 && b.distance(s) < 1e-7)) {
                            extra.push((s, t));
                        }
                    }
                }
            }
        }
        self.keep_closed(|m| {
            let mut made = vec![];
            for &(a, b) in path.iter().chain(extra.iter()) {
                if a.distance(b) > 1e-9 {
                    made.extend(m.draw_line(a, b)?.edges);
                }
            }
            Ok(made)
        })
    }

    /// Where the plane through `p` with normal `n` cuts face `f` from one side of it to the other, within the band
    /// `0 < (x - p)·u < len`. Pieces that end inside the face (where the band stops) are left out.
    fn sweep_cut(&self, f: Id, p: DVec3, n: DVec3, u: DVec3, len: f64, look: &mut crate::model::Lookup) -> Vec<(DVec3, DVec3)> {
        let face = &self.faces[&f];
        let fn_ = self.normal(f);
        let line = fn_.cross(n);
        if line.length() < 1e-9 {
            return vec![];
        }
        let line = line.normalize();
        // a point on both planes
        let o0 = self.p(face.outer[0]);
        let (d1, d2) = (n.dot(p), fn_.dot(o0));
        let det = n.cross(fn_);
        let base = (fn_.cross(det) * d1 + det.cross(n) * d2) / det.length_squared();
        // where the face's outline crosses the line
        let mut hits: Vec<f64> = vec![];
        for l in face.loops() {
            for (a, b) in crate::model::pairs(l) {
                let (pa, pb) = (self.p(a), self.p(b));
                let (sa, sb) = ((pa - p).dot(n), (pb - p).dot(n));
                if (sa > 1e-9 && sb > 1e-9) || (sa < -1e-9 && sb < -1e-9) || (sa - sb).abs() < 1e-12 {
                    continue;
                }
                let x = pa + (pb - pa) * (sa / (sa - sb));
                hits.push((x - base).dot(line));
            }
        }
        hits.sort_by(f64::total_cmp);
        hits.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let mut out = vec![];
        for w in hits.chunks(2) {
            if let [s, t] = *w {
                let (a, b) = (base + line * s, base + line * t);
                let mid = (a + b) / 2.0;
                let (ka, kb) = ((a - p).dot(u), (b - p).dot(u));
                let inside = |k: f64| k > -1e-7 && k < len + 1e-7;
                // wholly within the band, with some length across it, and really inside the face
                if inside(ka) && inside(kb) && (a - b).length() > 1e-7 && (ka - kb).abs() > 1e-7 && self.faces_at(mid, look).contains(&f) {
                    out.push((a, b));
                }
            }
        }
        out
    }
}

/// The point of segment a-b nearest the line through p and q.
fn closest_on_segment(a: DVec3, b: DVec3, p: DVec3, q: DVec3) -> DVec3 {
    let (d1, d2, r) = (b - a, q - p, a - p);
    let (aa, ee, f) = (d1.dot(d1), d2.dot(d2), d2.dot(r));
    let c = d1.dot(r);
    let bb = d1.dot(d2);
    let denom = aa * ee - bb * bb;
    let s = if denom.abs() < 1e-15 { 0.5 } else { ((bb * f - c * ee) / denom).clamp(0.0, 1.0) };
    a + d1 * s
}
