//! Snapping ("inference"): what the cursor means in the model. Nearest first within a step, the first step that finds
//! something wins: an endpoint or a crossing of guides; a center or the origin; a midpoint; a scan's point; a guide point;
//! along an axis from the last point, or parallel to an edge; in line with two points rested on earlier; on an edge, a
//! guide or a drawing axis; past an edge's end; in line with one point; the drawing plane, the face or the ground.

use glam::{DMat4, DVec2, DVec3};

/// How near (px) the cursor must be to a point to lock onto it: endpoints and the crossings of guides (#732) alike.
pub const ENDPOINT_RADIUS: f64 = 12.0;
/// To a midpoint, a guide point, or a line from a point.
const POINT_RADIUS: f64 = 10.0;
/// To a guide to ride along it; a little more than an edge, which it must not lose to.
const GUIDE_LINE_RADIUS: f64 = 10.0;
const EDGE_LINE_RADIUS: f64 = 7.0;
/// To a line through a point (or past an edge) rested on earlier.
const EARLIER_RADIUS: f64 = 7.0;
/// To the place on an axis that is level with a point rested on earlier.
const LEVEL_RADIUS: f64 = 9.0;
/// To a guide to pick it (Select) or erase it (Eraser).
const GUIDE_PICK_RADIUS: f64 = 6.0;
/// The drawing axes are drawn this long (m) from the origin, and guides cross them within it.
const AXIS_LENGTH: f64 = 300.0;
/// Two points closer than this (m) are one.
const SAME_POINT: f64 = 1e-6;
/// This near (m) to the drawing plane is on it.
const ON_PLANE: f64 = 1e-3;

pub type Axes = [DVec3; 3];

/// An edge's two ends, as the window has them.
pub type Edge = [[f32; 3]; 2];

fn ends(e: &Edge) -> (DVec3, DVec3) {
    let [a, b] = *e;
    (DVec3::from(a.map(f64::from)), DVec3::from(b.map(f64::from)))
}

/// A guide line, or a guide point when `dir` is zero.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Guide {
    pub p: DVec3,
    pub dir: DVec3,
}

impl Guide {
    fn line(&self) -> Option<DVec3> {
        self.dir.try_normalize()
    }
}

/// What there is to snap to.
#[derive(Debug, Clone, Copy)]
pub struct Scene<'a> {
    pub edges: &'a [Edge],
    pub guides: &'a [Guide],
    /// the centers of arcs and circles ([`centers`])
    pub centers: &'a [DVec3],
    /// where guides cross something ([`crossings`])
    pub crossings: &'a [DVec3],
    pub origin: DVec3,
}

#[derive(Debug, Clone, Copy)]
pub struct Ray {
    pub o: DVec3,
    pub d: DVec3,
}

impl Ray {
    /// The closest point to it on the infinite line (o, d).
    pub fn closest(&self, o: DVec3, d: DVec3) -> DVec3 {
        o + d * self.closest_at(o, d)
    }

    /// How far along `d` from `o` that is.
    pub fn closest_at(&self, o: DVec3, d: DVec3) -> f64 {
        let w = o - self.o;
        let b = d.dot(self.d);
        let den = d.length_squared() - b * b;
        if den.abs() < 1e-9 {
            return 0.0;
        }
        (b * self.d.dot(w) - w.dot(d)) / den
    }

    /// Where it meets a plane ahead of it.
    fn meets(&self, plane: Plane) -> Option<DVec3> {
        let den = plane.n.dot(self.d);
        let off = plane.off(self.o);
        if den == 0.0 {
            return (off == 0.0).then_some(self.o);
        }
        let t = -off / den;
        (t >= 0.0).then(|| self.o + self.d * t)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Plane {
    pub o: DVec3,
    pub n: DVec3,
}

impl Plane {
    fn off(&self, p: DVec3) -> f64 {
        (p - self.o).dot(self.n)
    }
}

/// The view, and the cursor in it.
#[derive(Debug, Clone, Copy)]
pub struct View {
    /// the camera's projection times its view matrix
    pub m: DMat4,
    /// the view's size and the cursor, in pixels
    pub size: DVec2,
    pub cursor: DVec2,
    pub ray: Ray,
}

impl View {
    /// Pixels right of and below the cursor, given a clip space position.
    fn off(&self, q: glam::DVec4) -> DVec2 {
        DVec2::new((q.x / q.w * 0.5 + 0.5) * self.size.x, (q.y / q.w * -0.5 + 0.5) * self.size.y) - self.cursor
    }

    /// How far from the cursor a point is on screen, in pixels; None behind the camera.
    pub fn away(&self, p: DVec3) -> Option<f64> {
        let q = self.m * p.extend(1.0);
        (q.z / q.w <= 1.0).then(|| self.off(q).length())
    }

    /// Whether an edge may come within `r` pixels: a quick look at its box on screen, as most of a big model is nowhere
    /// near. It only rules out what is further away than that.
    pub fn may_reach(&self, a: DVec3, b: DVec3, r: f64) -> bool {
        let (qa, qb) = (self.m * a.extend(1.0), self.m * b.extend(1.0));
        if qa.w <= 0.0 && qb.w <= 0.0 {
            return false;
        }
        if qa.w <= 0.0 || qb.w <= 0.0 {
            return true; // runs past the camera: where it is on screen isn't between its ends
        }
        let (a, b, far) = (self.off(qa), self.off(qb), r + 0.5);
        let misses = |a: f64, b: f64| (a > far && b > far) || (a < -far && b < -far);
        !misses(a.x, b.x) && !misses(a.y, b.y)
    }
}

/// The first edge from `i` on with an end (or its middle) within `r` pixels of the cursor.
///
/// This and [`next_line`] go over every edge at every move, so they stay small functions: as plain JavaScript (the window
/// on macOS 10.15) the browser doesn't optimize a function as long as [`infer`], and this ran ten times slower inside it.
#[inline(never)]
fn next_point(view: &View, edges: &[Edge], mut i: usize, r: f64, middle: bool) -> Option<usize> {
    let near = |p: DVec3| view.away(p).is_some_and(|d| d < r);
    while let Some(e) = edges.get(i) {
        let (a, b) = ends(e);
        if if middle { near((a + b) * 0.5) } else { near(a) || near(b) } {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The first edge from `i` on that may come within `r` pixels of the cursor.
#[inline(never)]
fn next_line(view: &View, edges: &[Edge], mut i: usize, r: f64) -> Option<usize> {
    while let Some(e) = edges.get(i) {
        let (a, b) = ends(e);
        if view.may_reach(a, b, r) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The ends of the edges that `next` finds.
fn found<'a>(edges: &'a [Edge], next: impl Fn(usize) -> Option<usize> + 'a) -> impl Iterator<Item = (DVec3, DVec3)> + 'a {
    let mut from = 0;
    std::iter::from_fn(move || {
        let i = next(from)?;
        from = i + 1;
        edges.get(i).map(ends)
    })
}

/// The surface under the cursor.
#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub at: DVec3,
    pub distance: f64,
    /// of its face, when it is one
    pub normal: Option<DVec3>,
    /// a see-through picture there (a reference image, a traced GIF's board)
    pub sheet: Option<Plane>,
}

/// What the tool wants.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ask {
    /// the last point
    pub anchor: Option<DVec3>,
    /// the axis the cursor is held to (Shift, the arrow keys)
    pub lock: Option<usize>,
    /// keep to this plane (a rectangle's second corner)
    pub plane: Option<Plane>,
    pub hit: Option<Hit>,
    pub ground: f64,
}

/// The order is app/src/inference.ts's KINDS.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Endpoint,
    Intersection,
    Center,
    Origin,
    Midpoint,
    GuidePoint,
    ScanPoint,
    Axis,
    Parallel,
    OnEdge,
    Extension,
    OnGuide,
    Face,
    Ground,
    Plane,
}

/// What the label says after the axis, if it names one. The order is app/src/inference.ts's WORDS.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    None,
    Endpoint,
    Intersection,
    Center,
    Origin,
    Midpoint,
    GuidePoint,
    ScanPoint,
    OnEdge,
    OnGuide,
    Extension,
    Parallel,
    FromPoint,
    FromPoints,
    OnFace,
    OnGround,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snap {
    pub p: DVec3,
    pub kind: Kind,
    pub word: Word,
    /// the axis the label names
    pub named: Option<usize>,
    pub axis: Option<usize>,
    pub axis2: Option<usize>,
    /// points it lines up with
    pub from: Option<DVec3>,
    pub from2: Option<DVec3>,
    /// the way along the edge or guide it is on
    pub along: Option<DVec3>,
    /// the edge it follows
    pub edge: Option<(DVec3, DVec3)>,
    /// of the plane it lies in
    pub normal: DVec3,
    /// it is on the face under the cursor
    pub face: bool,
}

impl Snap {
    fn new(p: DVec3, kind: Kind, word: Word, normal: DVec3) -> Snap {
        Snap { p, kind, word, normal, named: None, axis: None, axis2: None, from: None, from2: None, along: None, edge: None, face: false }
    }
    fn on_axis(p: DVec3, k: usize, word: Word, normal: DVec3) -> Snap {
        Snap { axis: Some(k), ..Snap::new(p, Kind::Axis, word, normal) }
    }
}

/// The last few things of a kind, oldest first.
#[derive(Debug, Clone, Copy)]
struct Last<T, const N: usize>([Option<T>; N]);

impl<T: Copy, const N: usize> Last<T, N> {
    const NONE: Self = Last([None; N]);

    fn iter(&self) -> impl Iterator<Item = T> + Clone + '_ {
        self.0.iter().flatten().copied()
    }
    /// Keep those that pass, in order.
    fn keep(&mut self, pass: impl Fn(T) -> bool) {
        let old = *self;
        *self = Self::NONE;
        for (to, x) in self.0.iter_mut().zip(old.iter().filter(|&x| pass(x))) {
            *to = Some(x);
        }
    }
    fn push(&mut self, x: T) {
        if self.0.iter().all(|s| s.is_some()) {
            self.0.rotate_left(1);
            if let Some(last) = self.0.last_mut() {
                *last = None;
            }
        }
        if let Some(free) = self.0.iter_mut().find(|s| s.is_none()) {
            *free = Some(x);
        }
    }
}

/// What the cursor rested on: points to line up with later ("From Point"), and edges to draw parallel to or run past the
/// end of (#520).
#[derive(Debug, Clone, Copy)]
pub struct Recent {
    points: Last<DVec3, 4>,
    edges: Last<(DVec3, DVec3), 2>,
}

impl Default for Recent {
    fn default() -> Self {
        Recent::NONE
    }
}

fn same_edge(a: (DVec3, DVec3), b: (DVec3, DVec3)) -> bool {
    let same = |p: DVec3, q: DVec3| p.distance(q) < SAME_POINT;
    (same(a.0, b.0) && same(a.1, b.1)) || (same(a.0, b.1) && same(a.1, b.0))
}

impl Recent {
    pub const NONE: Recent = Recent { points: Last::NONE, edges: Last::NONE };

    pub fn is_empty(&self) -> bool {
        self.points.iter().next().is_none() && self.edges.iter().next().is_none()
    }
    fn point(&mut self, p: DVec3) {
        if !self.points.iter().any(|r| r.distance(p) < SAME_POINT) {
            self.points.push(p);
        }
    }
    fn edge(&mut self, a: DVec3, b: DVec3) {
        self.edges.keep(|e| !same_edge(e, (a, b)));
        self.edges.push((a, b));
    }
    /// Drop what the model no longer has (#516): after an erase, an undo or a new model they were invisible things to
    /// line up with, so an empty view still had "From Point" snaps.
    pub fn prune(&mut self, s: &Scene) {
        let near = |p: DVec3, q: DVec3| (p - q).abs().max_element() < SAME_POINT;
        self.points.keep(|r| {
            near(s.origin, r)
                || s.edges.iter().map(ends).any(|(a, b)| near(a, r) || near(b, r) || near((a + b) / 2.0, r))
                || s.guides.iter().any(|g| g.line().is_none() && near(g.p, r))
                || s.centers.iter().any(|&c| near(c, r))
        });
        self.edges.keep(|e| s.edges.iter().any(|x| same_edge(ends(x), e)));
    }
}

/// Where the lines (o1, d1) and (o2, d2) meet: None when they are parallel or pass each other. The scene's points are
/// rounded to 0.01 mm, so lines within a tenth of a millimetre meet.
pub fn crossing(o1: DVec3, d1: DVec3, o2: DVec3, d2: DVec3) -> Option<DVec3> {
    let w = o2 - o1;
    let b = d1.dot(d2);
    let (l1, l2) = (d1.length_squared(), d2.length_squared());
    let den = l1 * l2 - b * b;
    if den < 1e-9 {
        return None;
    }
    let p = o1 + d1 * ((w.dot(d1) * l2 - b * w.dot(d2)) / den);
    let q = o2 + d2 * ((b * w.dot(d1) - w.dot(d2) * l1) / den);
    (p.distance(q) < 1e-4).then(|| (p + q) * 0.5)
}

/// Put `p` at the end of the first `n` of `out`, unless it is there already or there is no room. How many there are now.
fn add(out: &mut [DVec3], n: usize, p: DVec3) -> usize {
    let there = out.get(..n).unwrap_or_default().iter().any(|o| o.distance_squared(p) < SAME_POINT * SAME_POINT);
    match out.get_mut(n) {
        Some(free) if !there => {
            *free = p;
            n + 1
        }
        _ => n,
    }
}

/// The points where a guide line crosses another, an edge or a drawing axis (#732), as many as `out` has room for. How many
/// there are. Guide points are not lines and cross nothing.
pub fn crossings(guides: &[Guide], edges: &[Edge], origin: DVec3, axes: &Axes, out: &mut [DVec3]) -> usize {
    let lines = || guides.iter().filter_map(|g| g.line().map(|d| (g.p, d)));
    let mut n = 0;
    for (i, (o, d)) in lines().enumerate() {
        for (o2, d2) in lines().skip(i + 1) {
            if let Some(q) = crossing(o, d, o2, d2) {
                n = add(out, n, q);
            }
        }
    }
    if lines().next().is_none() {
        return 0;
    }
    for (a, b) in edges.iter().map(ends).chain(axes.iter().map(|&k| (origin, origin + k * AXIS_LENGTH))) {
        if n >= out.len() {
            break;
        }
        let len = a.distance(b);
        if len < 1e-9 {
            continue;
        }
        let dir = (b - a) / len;
        for (o, d) in lines() {
            if let Some(q) = crossing(o, d, a, dir) {
                // between the segment's ends
                if (-SAME_POINT..=len + SAME_POINT).contains(&(q - a).dot(dir)) {
                    n = add(out, n, q);
                }
            }
        }
    }
    n
}

/// The center of the circle through three points (None when they are in a line).
fn circumcenter(a: DVec3, b: DVec3, c: DVec3) -> Option<DVec3> {
    let (ab, ac) = (b - a, c - a);
    let n = ab.cross(ac);
    let nn = n.length_squared();
    if nn < 1e-18 {
        return None;
    }
    Some(a + (n.cross(ab) * ac.length_squared() + ac.cross(n) * ab.length_squared()) / (2.0 * nn))
}

/// The centers of the curves that are round: `points` holds the ends of each curve's edges, one curve after another, and
/// `counts` how many each has. Works in place: the centers are the first points afterwards. How many there are.
pub fn centers(points: &mut [DVec3], counts: &[u32]) -> usize {
    let (mut made, mut from) = (0, 0);
    for &count in counts {
        let mut n = 0;
        // (a curve's center goes where its points were, or before: there are fewer centers than points)
        let mut center = None;
        if let Some(curve) = points.get_mut(from..from + count as usize) {
            for i in 0..curve.len() {
                if let Some(&p) = curve.get(i) {
                    n = add(curve, n, p);
                }
            }
            let curve = curve.get(..n).unwrap_or_default();
            if let (3.., Some(&a), Some(&b), Some(&c)) = (n, curve.first(), curve.get(n / 3), curve.get(2 * n / 3)) {
                center = circumcenter(a, b, c).filter(|c| {
                    let r = c.distance(a);
                    r >= 1e-6 && curve.iter().all(|p| (p.distance(*c) - r).abs() <= r * 0.01 + 1e-6)
                });
            }
        }
        from += count as usize;
        if let Some(c) = center {
            made = add(points, made, c);
        }
    }
    made
}

/// The guide under the cursor, the nearest: for Select and the Eraser (#732). A guide line is drawn `half` metres each way.
pub fn guide_at(view: &View, guides: &[Guide], half: f64) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for (i, g) in guides.iter().enumerate() {
        let mut q = g.p;
        if let Some(d) = g.line() {
            q = view.ray.closest(q, d);
            if (q - g.p).dot(d).abs() > half {
                continue;
            }
        }
        if let Some(d) = view.away(q) {
            if d <= GUIDE_PICK_RADIUS && best.map_or(true, |b| d < b.0) {
                best = Some((d, i));
            }
        }
    }
    best.map(|b| b.1)
}

/// The nearest thing so far.
struct Best<T>(Option<(f64, T)>);

impl<T> Best<T> {
    const NONE: Self = Best(None);
    /// `x`, `away` pixels off, when that is within `r` and nearer than what there is.
    fn offer(&mut self, away: Option<f64>, r: f64, x: T) {
        if let Some(d) = away {
            if d < r && self.0.as_ref().map_or(true, |b| d < b.0) {
                self.0 = Some((d, x));
            }
        }
    }
    fn found(self) -> Option<T> {
        self.0.map(|b| b.1)
    }
}

fn numbered(axes: &Axes) -> impl Iterator<Item = (usize, DVec3)> + Clone + '_ {
    axes.iter().copied().enumerate()
}

/// What the cursor means. `scan`: the point of a scan under it, asked for only when none of the model's own points is
/// there. None: it was needed and `scan` is None (call again with it).
pub fn infer(view: &View, s: &Scene, axes: &Axes, ask: &Ask, scan: Option<Option<DVec3>>, recent: &mut Recent) -> Option<Snap> {
    let ray = view.ray;
    let hit = ask.hit;
    let face = hit.and_then(|h| h.normal);
    // over a see-through picture its plane is the drawing plane: snaps off it (From Point toward the camera, the tracing of
    // the frame before under onion skin) pulled what you traced off the picture
    let sheet = hit.and_then(|h| h.sheet);
    let plane = ask.plane.or(sheet);
    let up = DVec3::Z;
    let normal = plane.map(|p| p.n).or(face).unwrap_or(up);
    let plane_normal = plane.map_or(up, |p| p.n);

    let on_plane = |q: DVec3| plane.map_or(true, |p| p.off(q).abs() < ON_PLANE);
    // not hidden behind the surface under the cursor (with slack, so points on that very surface's edges count)
    let visible = |q: DVec3| hit.map_or(true, |h| (q - ray.o).dot(ray.d) <= h.distance * 1.02 + 0.15);
    let seen = |q: DVec3| if on_plane(q) && visible(q) { view.away(q) } else { None };
    // on the face under the cursor, as far as it is one
    let on_face = |snap: Snap| Some(Snap { face: face.is_some(), ..snap });

    // points
    let mut best: Best<(DVec3, Kind, Word)> = Best::NONE;
    let consider = |q: DVec3, kind: Kind, word: Word, r: f64, best: &mut Best<_>| {
        let d = view.away(q).filter(|&d| d < r);
        if d.is_some() && on_plane(q) && visible(q) {
            best.offer(d, r, (q, kind, word));
        }
    };
    for (a, b) in found(s.edges, |i| next_point(view, s.edges, i, ENDPOINT_RADIUS, false)) {
        consider(a, Kind::Endpoint, Word::Endpoint, ENDPOINT_RADIUS, &mut best);
        consider(b, Kind::Endpoint, Word::Endpoint, ENDPOINT_RADIUS, &mut best);
    }
    // where guides cross: as firm as an endpoint, the nearer of the two wins (#732)
    for &q in s.crossings {
        consider(q, Kind::Intersection, Word::Intersection, ENDPOINT_RADIUS, &mut best);
    }
    if best.0.is_none() {
        for &q in s.centers {
            consider(q, Kind::Center, Word::Center, ENDPOINT_RADIUS, &mut best);
        }
    }
    if best.0.is_none() {
        consider(s.origin, Kind::Origin, Word::Origin, ENDPOINT_RADIUS, &mut best);
    }
    if best.0.is_none() {
        for (a, b) in found(s.edges, |i| next_point(view, s.edges, i, POINT_RADIUS, true)) {
            consider((a + b) * 0.5, Kind::Midpoint, Word::Midpoint, POINT_RADIUS, &mut best);
        }
    }
    let guide_points = |best: &mut Best<_>| {
        if best.0.is_none() {
            for g in s.guides.iter().filter(|g| g.line().is_none()) {
                consider(g.p, Kind::GuidePoint, Word::GuidePoint, POINT_RADIUS, best);
            }
        }
    };
    if let (Some(o), Some((k, along))) = (ask.anchor, numbered(axes).find(|a| Some(a.0) == ask.lock)) {
        // still inferring while locked: a point under the cursor sets how far along the axis, where it projects onto it
        // (as SketchUp does), #253
        guide_points(&mut best);
        let best = best.found();
        let p = best.map_or_else(|| ray.closest(o, along), |(q, ..)| o + along * (q - o).dot(along));
        let word = best.map_or(Word::None, |b| b.2);
        return Some(Snap { named: Some(k), from: best.map(|b| b.0), ..Snap::on_axis(p, k, word, plane_normal) });
    }
    // a point of a scan (after the model's own points, before guides)
    if best.0.is_none() {
        if let Some(q) = scan?.filter(|&q| on_plane(q)) {
            recent.point(q);
            return on_face(Snap::new(q, Kind::ScanPoint, Word::ScanPoint, normal));
        }
    }
    guide_points(&mut best);
    if let Some((p, kind, word)) = best.found() {
        if kind != Kind::GuidePoint {
            recent.point(p);
        }
        return on_face(Snap::new(p, kind, word, normal));
    }

    // along an axis from the last point
    if let Some(o) = ask.anchor {
        let away = |q: DVec3| if on_plane(q) && q.distance(o) >= 1e-4 { view.away(q) } else { None };
        let mut best = Best::NONE;
        for (k, along) in numbered(axes) {
            let q = ray.closest(o, along);
            best.offer(away(q), POINT_RADIUS, (q, k, along));
        }
        if let Some((p, k, along)) = best.found() {
            // ...and level with a point rested on earlier?
            for r in recent.points.iter() {
                let q = o + along * (r - o).dot(along);
                if q.distance(r) >= SAME_POINT && on_plane(q) && view.away(q).is_some_and(|d| d < LEVEL_RADIUS) {
                    return Some(Snap { named: Some(k), from: Some(r), ..Snap::on_axis(q, k, Word::FromPoint, plane_normal) });
                }
            }
            return Some(Snap { named: Some(k), ..Snap::on_axis(p, k, Word::None, plane_normal) });
        }
        // ...or parallel to an edge rested on earlier (#520); along an axis is the case above
        let mut best = Best::NONE;
        for (a, b) in recent.edges.iter() {
            let Some(dir) = (b - a).try_normalize() else { continue };
            if axes.iter().any(|x| (dir.dot(*x).abs() - 1.0).abs() < 1e-6) {
                continue;
            }
            let q = ray.closest(o, dir);
            best.offer(away(q), POINT_RADIUS, (q, dir, (a, b)));
        }
        if let Some((p, dir, edge)) = best.found() {
            return Some(Snap { along: Some(dir), edge: Some(edge), ..Snap::new(p, Kind::Parallel, Word::Parallel, plane_normal) });
        }
    }

    // what's under the cursor: a point lined up with an earlier one mustn't leave it, or the line tool went up or down off
    // the ground (or off a face) with nothing there to see (#516). In the sky, anything goes. (Drawing on from a point that
    // is itself off that surface, lining up at its height is the point, so no rule then.)
    let ground = Plane { o: up * ask.ground, n: up };
    let under = match (plane, hit) {
        (Some(_), _) => None,
        (None, Some(h)) => h.normal.map(|n| Plane { o: h.at, n }),
        (None, None) => ray.meets(ground).map(|_| ground),
    };
    let under = under.filter(|u| ask.anchor.map_or(true, |a| u.off(a).abs() <= ON_PLANE));
    // only along an axis that leaves that surface (blue over the ground): level with a point at some height stays
    let leaves = |dir: DVec3| under.is_some_and(|u| dir.dot(u.n).abs() > 0.9);

    // in line with two points rested on earlier at once: where their axis lines cross (the middle of a board, from the
    // midpoints of two of its sides). It is a point, so it catches the cursor from further than the single line below
    let mut pairs = Best::NONE;
    for (i, a) in recent.points.iter().enumerate() {
        for b in recent.points.iter().skip(i + 1) {
            for (ka, da) in numbered(axes) {
                for (kb, db) in numbered(axes).filter(|b| b.0 != ka) {
                    if leaves(da) || leaves(db) {
                        continue;
                    }
                    let Some(q) = crossing(a, da, b, db) else { continue };
                    // (a crossing at one of the two points is that point: nothing new to line up with)
                    if q.distance(a) >= SAME_POINT && q.distance(b) >= SAME_POINT {
                        pairs.offer(seen(q), POINT_RADIUS, (q, a, b, ka, kb));
                    }
                }
            }
        }
    }
    if let Some((p, a, b, ka, kb)) = pairs.found() {
        return Some(Snap { from: Some(a), from2: Some(b), axis2: Some(kb), ..Snap::on_axis(p, ka, Word::FromPoints, normal) });
    }

    // on an edge, a guide or a drawing axis. Before "From Point": an edge drawn along an axis lies on the axis lines
    // through its own corners, so From Point used to win over most of a rectangle's sides (#231)
    let mut line = Best::NONE;
    for (a, b) in found(s.edges, |i| next_line(view, s.edges, i, EDGE_LINE_RADIUS)) {
        if let Some((q, dir)) = on_segment(ray, a, b) {
            line.offer(seen(q), EDGE_LINE_RADIUS, (q, dir, Some((a, b)), None));
        }
    }
    for g in s.guides {
        if let Some(dir) = g.line() {
            let q = ray.closest(g.p, dir);
            line.offer(seen(q), GUIDE_LINE_RADIUS, (q, dir, None, None));
        }
    }
    // the drawing axes, when no edge or guide is nearer
    if line.0.is_none() {
        for (k, along) in numbered(axes) {
            let (a, b) = (s.origin, s.origin + along * AXIS_LENGTH);
            if let Some((q, dir)) = on_segment(ray, a, b) {
                line.offer(seen(q), EDGE_LINE_RADIUS, (q, dir, Some((a, b)), Some(k)));
            }
        }
    }
    if let Some((p, dir, edge, axis)) = line.found() {
        if let Some((a, b)) = edge {
            recent.edge(a, b);
        }
        let (kind, word) = match (edge, axis) {
            (None, _) => (Kind::OnGuide, Word::OnGuide),
            (_, None) => (Kind::OnEdge, Word::OnEdge),
            (_, Some(_)) => (Kind::OnEdge, Word::None),
        };
        return on_face(Snap { along: Some(dir), named: axis, ..Snap::new(p, kind, word, normal) });
    }

    // past the end of an edge rested on earlier, along its line (#520); not off the surface under the cursor
    let mut past = Best::NONE;
    for (a, b) in recent.edges.iter() {
        let len = a.distance(b);
        if len < 1e-9 {
            continue;
        }
        let dir = (b - a) / len;
        let q = ray.closest(a, dir);
        let t = (q - a).dot(dir);
        if leaves(dir) || (-SAME_POINT..=len + SAME_POINT).contains(&t) || under.is_some_and(|u| u.off(q).abs() > ON_PLANE) {
            continue;
        }
        past.offer(seen(q), EARLIER_RADIUS, (q, dir, (a, b), if t < 0.0 { a } else { b }));
    }
    if let Some((p, dir, edge, end)) = past.found() {
        return on_face(Snap { from: Some(end), along: Some(dir), edge: Some(edge), ..Snap::new(p, Kind::Extension, Word::Extension, normal) });
    }

    // in line with a point rested on earlier, along an axis
    let mut level = Best::NONE;
    for r in recent.points.iter() {
        for (k, along) in numbered(axes) {
            let q = ray.closest(r, along);
            if q.distance(r) >= 0.05 && !leaves(along) {
                level.offer(seen(q), EARLIER_RADIUS, (q, k, r));
            }
        }
    }
    if let Some((p, k, r)) = level.found() {
        return Some(Snap { from: Some(r), ..Snap::on_axis(p, k, Word::FromPoint, normal) });
    }

    // the tool's drawing plane, the surface, the ground
    if let Some(p) = ask.plane {
        if let Some(q) = ray.meets(p) {
            return Some(Snap::new(q, Kind::Plane, Word::None, p.n));
        }
    }
    if let Some(h) = hit {
        return on_face(Snap::new(h.at, Kind::Face, Word::OnFace, face.unwrap_or(up)));
    }
    let p = ray.meets(ground).or(ask.anchor).unwrap_or_default();
    Some(Snap::new(p, Kind::Ground, Word::OnGround, up))
}

/// The closest point on the segment a-b to the ray, and the way along it; None past its ends.
fn on_segment(ray: Ray, a: DVec3, b: DVec3) -> Option<(DVec3, DVec3)> {
    let len = a.distance(b);
    if len < 1e-9 {
        return None;
    }
    let dir = (b - a) / len;
    let q = ray.closest(a, dir);
    let t = (q - a).dot(dir) / len;
    (0.0..=1.0).contains(&t).then_some((q, dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AXES: Axes = [DVec3::X, DVec3::Y, DVec3::Z];
    const SIZE: DVec2 = DVec2::new(1000.0, 700.0);

    /// Numbers from -1 to 1, the same ones each time.
    struct Rnd(u64);
    impl Rnd {
        fn next(&mut self) -> f64 {
            self.0 = self.0 * 16807 % 2147483647;
            self.0 as f64 / 2147483647.0 * 2.0 - 1.0
        }
        fn point(&mut self, r: f64) -> DVec3 {
            DVec3::new(self.next(), self.next(), self.next()) * r
        }
    }
    /// Looking at the origin, the cursor at the middle of the view.
    fn views() -> [View; 2] {
        let eye = DVec3::new(6.0, -8.0, 5.0);
        let look = DMat4::look_at_rh(eye, DVec3::ZERO, DVec3::Z);
        let ray = Ray { o: eye, d: -eye.normalize() };
        [DMat4::perspective_rh_gl(0.87, SIZE.x / SIZE.y, 0.1, 500.0), DMat4::orthographic_rh_gl(-10.0, 10.0, -7.0, 7.0, -100.0, 500.0)].map(|m| View { m: m * look, size: SIZE, cursor: SIZE / 2.0, ray })
    }

    /// The quick look that skips most of a big model must never skip something the full measure would take.
    #[test]
    fn every_edge_within_reach_passes_the_quick_look() {
        let mut r = Rnd(7);
        let (mut reached, mut skipped) = (0, 0);
        for view in views() {
            for n in 0..4000 {
                let (a, b) = (r.point(12.0), r.point(12.0));
                // the cursor near a point along the edge, or anywhere
                let mut v = view;
                v.cursor = DVec2::ZERO;
                let q = v.m * a.lerp(b, (r.next() + 1.0) / 2.0).extend(1.0);
                v.cursor = if n % 2 == 0 { v.off(q) + DVec2::new(r.next(), r.next()) * 9.0 } else { (DVec2::new(r.next(), r.next()) + 1.0) * SIZE / 2.0 };
                let near = (0..=60).filter_map(|k| v.away(a.lerp(b, k as f64 / 60.0))).fold(f64::INFINITY, f64::min);
                let passes = v.may_reach(a, b, 7.0);
                if near < 7.0 {
                    reached += 1;
                    assert!(passes, "{a} {b} is {near} px away");
                } else if !passes {
                    skipped += 1;
                }
            }
        }
        assert!(reached > 500 && skipped > 500, "{reached} {skipped}");
    }

    #[test]
    fn nothing_behind_the_camera_is_near_the_cursor() {
        let [view, _] = views();
        assert!(view.away(DVec3::ZERO).unwrap() < 1e-6);
        assert_eq!(view.away(view.ray.o - view.ray.d * 5.0), None);
    }

    #[test]
    fn lines_cross_or_do_not() {
        let (a, b) = (DVec3::new(2.0, 0.5, 0.0), DVec3::new(2.0, 2.5, 0.0));
        assert_eq!(crossing(a, DVec3::Y, b, DVec3::Y), None, "one and the same line");
        assert_eq!(crossing(a, DVec3::X, b, DVec3::X), None, "parallel");
        assert_eq!(crossing(a, DVec3::X, b + DVec3::Z, DVec3::Y), None, "past each other");
        assert_eq!(crossing(a, DVec3::X, b, DVec3::Y), Some(a));
    }

    #[test]
    fn guides_cross_each_other_edges_within_their_ends_and_the_axes() {
        let edge: Edge = [[2.0, 2.0, 0.0], [6.0, 2.0, 0.0]];
        let line = |x: f64| Guide { p: DVec3::new(x, 0.0, 5.0), dir: DVec3::Z };
        let mut out = [DVec3::ZERO; 8];
        let flat = [Guide { p: DVec3::new(4.0, 9.0, 0.0), dir: DVec3::Y * 3.0 }, Guide { p: DVec3::new(1.0, 1.0, 0.0), dir: DVec3::ZERO }];
        let n = crossings(&flat, &[edge], DVec3::ZERO, &AXES, &mut out);
        assert_eq!(&out[..n], &[DVec3::new(4.0, 2.0, 0.0), DVec3::new(4.0, 0.0, 0.0)]);
        // beside the edge, and as many as there is room for
        assert_eq!(crossings(&[Guide { p: DVec3::new(9.0, 9.0, 0.0), dir: DVec3::Y }], &[edge], DVec3::ZERO, &AXES, &mut out), 1);
        let many: Vec<Guide> = (1..9).map(|x| line(x as f64)).collect();
        assert_eq!(crossings(&many, &[], DVec3::ZERO, &AXES, &mut out[..3]), 3);
    }

    #[test]
    fn only_round_curves_have_a_center() {
        let at = |i: usize, c: DVec3, rx: f64, ry: f64| {
            let a = i as f64 / 12.0 * std::f64::consts::TAU;
            c + DVec3::new(a.cos() * rx, a.sin() * ry, 0.0)
        };
        let curve = |c: DVec3, rx: f64, ry: f64| (0..12).flat_map(move |i| [at(i, c, rx, ry), at(i + 1, c, rx, ry)]);
        let (one, two) = (DVec3::new(3.0, 1.0, 2.0), DVec3::new(-4.0, 0.0, 0.0));
        let mut pts: Vec<DVec3> = curve(DVec3::ZERO, 2.0, 1.0).chain(curve(one, 1.0, 1.0)).chain(curve(two, 0.5, 0.5)).chain([DVec3::X, DVec3::Y]).collect();
        let n = centers(&mut pts, &[24, 24, 24, 2]);
        assert_eq!(n, 2, "not the oval, nor a single line");
        assert!(pts[0].distance(one) < 1e-9 && pts[1].distance(two) < 1e-9, "{:?}", &pts[..2]);
    }

    #[test]
    fn what_was_rested_on_goes_with_the_model() {
        let edges: [Edge; 1] = [[[2.0, 0.0, 0.0], [4.0, 0.0, 0.0]]];
        let scene = Scene { edges: &edges, guides: &[], centers: &[], crossings: &[], origin: DVec3::ZERO };
        let (a, b) = ends(&edges[0]);
        let mut r = Recent::NONE;
        for p in [a, (a + b) / 2.0, DVec3::ONE] {
            r.point(p);
        }
        r.edge(b, a);
        r.edge(DVec3::ONE, DVec3::ZERO);
        r.prune(&scene);
        assert_eq!(r.points.iter().collect::<Vec<_>>(), [a, (a + b) / 2.0]);
        assert_eq!(r.edges.iter().collect::<Vec<_>>(), [(b, a)]);
        r.prune(&Scene { edges: &[], ..scene });
        assert!(r.is_empty());
    }

    #[test]
    fn it_remembers_the_last_four_points_and_two_edges() {
        let mut r = Recent::NONE;
        for i in 0..6 {
            let p = DVec3::X * f64::from(i);
            r.point(p);
            r.edge(p, p + DVec3::Y);
        }
        assert_eq!(r.points.iter().map(|p| p.x).collect::<Vec<_>>(), [2.0, 3.0, 4.0, 5.0]);
        assert_eq!(r.edges.iter().map(|e| e.0.x).collect::<Vec<_>>(), [4.0, 5.0]);
    }
}
