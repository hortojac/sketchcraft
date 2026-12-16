//! What the window calls (app/src/viewmath.ts). The page owns the memory past `__heap_base`: it writes the numbers there,
//! passes where they are, and reads the answer from the room it set aside. All numbers are f64, points three in a row.

use crate::brush::{self, Disc, Painted, Tri};
use crate::lay::{self, Affine, Op, Pin, Pins};
use crate::marquee::{Mark, Marquee};
use crate::papersnap::{self, Lines, Reach, Took};
use crate::smooth;
use crate::snap::{self, Ask, Edge, Guide, Hit, Plane, Ray, Recent, Scene, View};
use crate::units::{self, Unit};
use crate::{curve, opening, paper, photo, turn};
use core::ptr::{addr_of, addr_of_mut};
use glam::{DMat4, DVec2, DVec3};

/// The curve through `n` points at `pts` (cleaned in place) into `out`, which has room for `room` points. How many points
/// it wrote; with too few points for a curve, how many cleaned ones there are at `pts`, as a negative number.
///
/// # Safety
/// `pts` holds `n` points and `out` has room for `room`, apart from each other.
#[no_mangle]
pub unsafe extern "C" fn spline(pts: *mut DVec3, n: usize, closed: u32, segments: usize, out: *mut DVec3, room: usize) -> i32 {
    let pts = std::slice::from_raw_parts_mut(pts, n);
    let closed = closed != 0;
    let n = curve::clean(pts, closed);
    if curve::spans(n, closed) == 0 {
        return -(n as i32);
    }
    let out = std::slice::from_raw_parts_mut(out, room);
    let mut k = 0;
    curve::spline(pts.get(..n).unwrap_or_default(), closed, segments, |p| {
        if let Some(o) = out.get_mut(k) {
            *o = p;
            k += 1;
        }
    });
    k as i32
}

/// Where an opening goes on the face whose `n` corners are at `outer`. `given`: the face's normal, the click, and (width,
/// height, sill), three numbers each. 0: its four corners are at `out`. 1: not a wall; 2: wider than the wall, whose
/// width is at `out`; 3: too tall.
///
/// # Safety
/// `outer` holds `n` points, `given` three and `out` has room for four.
#[no_mangle]
pub unsafe extern "C" fn opening(outer: *const DVec3, n: usize, given: *const DVec3, out: *mut DVec3) -> u32 {
    let outer = std::slice::from_raw_parts(outer, n);
    let &[normal, at, size] = &*(given as *const [DVec3; 3]);
    match opening::corners(outer, normal, at, size.x, size.y, size.z) {
        Ok(c) => {
            *(out as *mut [DVec3; 4]) = c;
            0
        }
        Err(opening::NoFit::NotUpright) => 1,
        Err(opening::NoFit::Wide(have)) => {
            *out = DVec3::splat(have);
            2
        }
        Err(opening::NoFit::Tall(_)) => 3,
    }
}

// ---- snapping ----
// The scene is written once, and stays where it is until the next one; a move writes `Given` and reads `Found`.

/// A missing point is not-a-number, a missing axis -1.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Given {
    matrix: [f64; 16],
    size: [f64; 2],
    cursor: [f64; 2],
    ray: [DVec3; 2],
    origin: DVec3,
    axes: [DVec3; 3],
    ground: f64,
    lock: f64,
    anchor: DVec3,
    plane: [DVec3; 2],
    /// not-a-number: nothing under the cursor
    distance: f64,
    at: DVec3,
    normal: DVec3,
    sheet: [DVec3; 2],
    /// 0: there is no scan's point, 1: ask, 2: there is one, at `scan`
    scans: f64,
    scan: DVec3,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Found {
    kind: f64,
    word: f64,
    named: f64,
    axis: f64,
    axis2: f64,
    face: f64,
    p: DVec3,
    normal: DVec3,
    from: DVec3,
    from2: DVec3,
    along: DVec3,
    edge: [DVec3; 2],
}

#[derive(Clone, Copy)]
struct Parts {
    edges: (*const Edge, usize),
    guides: (*const Guide, usize),
    centers: (*const DVec3, usize),
    crossings: (*const DVec3, usize),
}

static mut GIVEN: Given = Given {
    matrix: [0.0; 16],
    size: [0.0; 2],
    cursor: [0.0; 2],
    ray: [DVec3::ZERO; 2],
    origin: DVec3::ZERO,
    axes: [DVec3::ZERO; 3],
    ground: 0.0,
    lock: 0.0,
    anchor: DVec3::ZERO,
    plane: [DVec3::ZERO; 2],
    distance: 0.0,
    at: DVec3::ZERO,
    normal: DVec3::ZERO,
    sheet: [DVec3::ZERO; 2],
    scans: 0.0,
    scan: DVec3::ZERO,
};
static mut FOUND: Found = Found {
    kind: 0.0,
    word: 0.0,
    named: 0.0,
    axis: 0.0,
    axis2: 0.0,
    face: 0.0,
    p: DVec3::ZERO,
    normal: DVec3::ZERO,
    from: DVec3::ZERO,
    from2: DVec3::ZERO,
    along: DVec3::ZERO,
    edge: [DVec3::ZERO; 2],
};
static mut PARTS: Parts = Parts { edges: (core::ptr::null(), 0), guides: (core::ptr::null(), 0), centers: (core::ptr::null(), 0), crossings: (core::ptr::null(), 0) };
static mut RECENT: Recent = Recent::NONE;

fn some(p: DVec3) -> Option<DVec3> {
    (!p.x.is_nan()).then_some(p)
}
fn plane(p: [DVec3; 2]) -> Option<Plane> {
    let [o, n] = p;
    some(o).map(|o| Plane { o, n })
}
/// # Safety
/// What `snap_scene` was given is still there.
unsafe fn scene<'a>(origin: DVec3) -> Scene<'a> {
    unsafe fn list<'a, T>((at, n): (*const T, usize)) -> &'a [T] {
        if n == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(at, n)
        }
    }
    let p = *addr_of!(PARTS);
    Scene { edges: list(p.edges), guides: list(p.guides), centers: list(p.centers), crossings: list(p.crossings), origin }
}
fn view(g: &Given) -> View {
    let [o, d] = g.ray;
    View { m: DMat4::from_cols_array(&g.matrix), size: DVec2::from(g.size), cursor: DVec2::from(g.cursor), ray: Ray { o, d } }
}

/// Where the window writes [`Given`].
#[no_mangle]
pub extern "C" fn snap_given() -> *mut Given {
    addr_of_mut!(GIVEN)
}
/// Where it reads [`Found`].
#[no_mangle]
pub extern "C" fn snap_found() -> *const Found {
    addr_of!(FOUND)
}

/// The model to snap to: `edges` (six f32 each) and `guides` (point and way) stay where they are from now on, and so do the
/// answers: the centers, written over `points` (the ends of the round curves' edges, `counts` says how many each curve has),
/// and the guides' crossings at `out`, which has room for `room`. `Given`'s origin and axes are the drawing axes.
///
/// # Safety
/// Each pointer holds as many as said, apart from each other, until the next call.
#[no_mangle]
pub unsafe extern "C" fn snap_scene(edges: *const Edge, n_edges: usize, guides: *const Guide, n_guides: usize, points: *mut DVec3, n_points: usize, counts: *const u32, n_counts: usize, out: *mut DVec3, room: usize) {
    let g = *addr_of!(GIVEN);
    let n_centers = snap::centers(std::slice::from_raw_parts_mut(points, n_points), std::slice::from_raw_parts(counts, n_counts));
    *addr_of_mut!(PARTS) = Parts { edges: (edges, n_edges), guides: (guides, n_guides), centers: (points, n_centers), crossings: (out, 0) };
    let s = scene(g.origin);
    (*addr_of_mut!(PARTS)).crossings.1 = snap::crossings(s.guides, s.edges, g.origin, &g.axes, std::slice::from_raw_parts_mut(out, room));
}

/// How many crossings of guides the scene has (they are at `snap_scene`'s `out`).
#[no_mangle]
pub unsafe extern "C" fn snap_crossings() -> usize {
    (*addr_of!(PARTS)).crossings.1
}

/// What the cursor means: 1, and it is at `snap_found`; 0: look for a scan's point and call again.
#[no_mangle]
pub unsafe extern "C" fn snap() -> u32 {
    let g = *addr_of!(GIVEN);
    let hit = (!g.distance.is_nan()).then(|| Hit { at: g.at, distance: g.distance, normal: some(g.normal), sheet: plane(g.sheet) });
    let lock = (g.lock >= 0.0).then_some(g.lock as usize);
    let ask = Ask { anchor: some(g.anchor), lock, plane: plane(g.plane), hit, ground: g.ground };
    let scan = if g.scans == 1.0 { None } else { Some((g.scans == 2.0).then_some(g.scan)) };
    let Some(s) = snap::infer(&view(&g), &scene(g.origin), &g.axes, &ask, scan, &mut *addr_of_mut!(RECENT)) else { return 0 };
    let none = DVec3::NAN;
    let axis = |a: Option<usize>| a.map_or(-1.0, |a| a as f64);
    *addr_of_mut!(FOUND) = Found {
        kind: s.kind as u8 as f64,
        word: s.word as u8 as f64,
        named: axis(s.named),
        axis: axis(s.axis),
        axis2: axis(s.axis2),
        face: f64::from(u8::from(s.face)),
        p: s.p,
        normal: s.normal,
        from: s.from.unwrap_or(none),
        from2: s.from2.unwrap_or(none),
        along: s.along.unwrap_or(none),
        edge: s.edge.map_or([none; 2], |(a, b)| [a, b]),
    };
    1
}

/// Which of the scene's guides is under `Given`'s cursor, or -1. A guide line is drawn `half` metres each way.
#[no_mangle]
pub unsafe extern "C" fn snap_guide(half: f64) -> i32 {
    let g = *addr_of!(GIVEN);
    snap::guide_at(&view(&g), scene(g.origin).guides, half).map_or(-1, |i| i as i32)
}

/// Forget what the cursor rested on and the scene no longer has (`all`: everything).
#[no_mangle]
pub unsafe extern "C" fn snap_forget(all: u32) {
    let recent = &mut *addr_of_mut!(RECENT);
    if all != 0 {
        *recent = Recent::NONE;
    } else {
        recent.prune(&scene((*addr_of!(GIVEN)).origin));
    }
}
/// Whether anything is remembered.
#[no_mangle]
pub unsafe extern "C" fn snap_remembers() -> u32 {
    u32::from(!(*addr_of!(RECENT)).is_empty())
}

/// How far along (dx, dy, dz) from (x, y, z) the line comes closest to the ray from (ox, oy, oz) along (rx, ry, rz).
#[no_mangle]
pub extern "C" fn closest(ox: f64, oy: f64, oz: f64, rx: f64, ry: f64, rz: f64, x: f64, y: f64, z: f64, dx: f64, dy: f64, dz: f64) -> f64 {
    Ray { o: DVec3::new(ox, oy, oz), d: DVec3::new(rx, ry, rz) }.closest_at(DVec3::new(x, y, z), DVec3::new(dx, dy, dz))
}

// ---- lengths in words ----

/// A unit by its place in the window's list: meters, centimeters, millimeters, feet and inches, inches.
fn unit(n: u32) -> Unit {
    match n {
        1 => Unit::Cm,
        2 => Unit::Mm,
        3 => Unit::Ft,
        4 => Unit::In,
        _ => Unit::M,
    }
}

/// `m` meters as a label, at `out`, which has room for 64 letters: how many there are.
///
/// # Safety
/// `out` has that room.
#[no_mangle]
pub unsafe extern "C" fn length_label(m: f64, units: u32, out: *mut u8) -> usize {
    let text = units::format(m, unit(units));
    let mut n = 0;
    for (i, b) in text.bytes().iter().take(64).enumerate() {
        out.add(i).write(*b);
        n = i + 1;
    }
    n
}

/// The length typed in the `n` letters at `text`, in meters; not-a-number when it isn't one.
///
/// # Safety
/// `text` holds `n`.
#[no_mangle]
pub unsafe extern "C" fn length_typed(text: *const u8, n: usize, units: u32) -> f64 {
    units::parse(std::slice::from_raw_parts(text, n), unit(units)).unwrap_or(f64::NAN)
}

/// The lengths typed there, at `out`, which has room for `room`: how many there are.
///
/// # Safety
/// `text` holds `n` and `out` has that room, apart from each other.
#[no_mangle]
pub unsafe extern "C" fn lengths_typed(text: *const u8, n: usize, units: u32, out: *mut f64, room: usize) -> usize {
    let mut k = 0;
    units::parse_all(std::slice::from_raw_parts(text, n), unit(units), |v| {
        if k < room {
            out.add(k).write(v);
            k += 1;
        }
    });
    k
}

// ---- the selection rectangle ----

/// Go over `n` pieces at `xyz` (triangles when `corners` is 3, else lines; three f32 a corner) whose owners are at `owners`
/// (u32: places in `marks`, or none of them). `given`: the 16 numbers of the projection times the view matrix, then the
/// rectangle's left, right, bottom and top. `marks` has a byte for each thing: 0 not seen, 1 taken, 2 left.
///
/// # Safety
/// Each pointer holds as many as said, apart from each other, and each mark is one of the three.
#[no_mangle]
pub unsafe extern "C" fn marquee(given: *const [f64; 20], crossing: u32, xyz: *const f32, corners: u32, owners: *const u32, n: usize, marks: *mut Mark, n_marks: usize) {
    let &[a, b, c, d, e, f, g, h, i, j, k, l, m, o, p, q, left, right, bottom, top] = &*given;
    let view = DMat4::from_cols_array(&[a, b, c, d, e, f, g, h, i, j, k, l, m, o, p, q]);
    let it = Marquee::new(view, left, right, bottom, top, crossing != 0);
    let owners = std::slice::from_raw_parts(owners, n);
    let marks = std::slice::from_raw_parts_mut(marks, n_marks);
    if corners == 3 {
        it.look::<3>(std::slice::from_raw_parts(xyz.cast(), n), owners, marks);
    } else {
        it.look::<2>(std::slice::from_raw_parts(xyz.cast(), n), owners, marks);
    }
}

// ---- the Texture Paint brush ----

/// A texel a dab reaches: its place in the picture (row by row from the top) and the weight.
#[repr(C)]
pub struct Texel {
    at: u32,
    weight: f32,
}

/// How far the dabs have got, when there was no room for all of them: to call again with.
#[repr(C)]
pub struct Reached {
    tri: u32,
    dab: u32,
    /// the next row, or -1 to start at the dab's first
    row: i32,
    done: u32,
}

#[derive(Clone, Copy)]
enum Dab<'a> {
    Flat(Disc),
    Model(&'a Tri, DVec3),
}

/// The texels that `n_dabs` dabs at `dabs` reach on a `w` x `h` picture, into `out` (room for `room`, at least `w`). With
/// triangles: dabs on the model, three numbers each, and a radius in metres. With none (`n_tris` 0): straight on the
/// picture, two numbers each, and a radius in tiles. How many texels it wrote; `reached` says whether there are more.
///
/// # Safety
/// Each pointer holds as many as said, apart from each other.
#[no_mangle]
pub unsafe extern "C" fn dabs(tris: *const Tri, n_tris: usize, dabs: *const f64, n_dabs: usize, radius: f64, hardness: f64, w: u32, h: u32, out: *mut Texel, room: usize, reached: *mut Reached) -> usize {
    let out = std::slice::from_raw_parts_mut(out, room);
    let from = &mut *reached;
    let mut k = 0;
    // each row of a span; false: the next one may not fit
    let mut walk = |from: &mut Reached, s: brush::Span, dab: Dab| {
        let mut y = if from.row < 0 { s.y0 } else { from.row as i64 };
        while y <= s.y1 {
            if k + w as usize > room {
                from.row = y as i32;
                return false;
            }
            let put = |x: u32, weight: f64| {
                if let Some(o) = out.get_mut(k) {
                    *o = Texel { at: y as u32 * w + x, weight: weight as f32 };
                    k += 1;
                }
            };
            match dab {
                Dab::Flat(d) => d.row(&s, y, hardness, put),
                Dab::Model(t, q) => brush::dab_row(t, &s, y, q, radius, hardness, put),
            }
            y += 1;
        }
        from.row = -1;
        true
    };
    if n_tris == 0 {
        let dabs = std::slice::from_raw_parts(dabs as *const [f64; 2], n_dabs);
        while let Some(uv) = dabs.get(from.dab as usize) {
            let d = Disc::new(*uv, radius, w, h);
            let s = d.span(w, h);
            if !walk(from, s, Dab::Flat(d)) {
                return k;
            }
            from.dab += 1;
        }
    } else {
        let tris = std::slice::from_raw_parts(tris, n_tris);
        let dabs = std::slice::from_raw_parts(dabs as *const DVec3, n_dabs);
        while let Some(t) = tris.get(from.tri as usize) {
            let mut near = Painted::new(t);
            while let Some(&q) = dabs.get(from.dab as usize) {
                let span = near.dab(q, radius).and_then(|(lo, hi)| brush::span(&t.px, w, h, lo, hi, brush::BLEED));
                if let Some(s) = span {
                    if !walk(from, s, Dab::Model(t, q)) {
                        return k;
                    }
                }
                from.dab += 1;
            }
            from.dab = 0;
            from.tri += 1;
        }
    }
    from.done = 1;
    k
}

// ---- smoothing a cage ----

/// Memory handed out from one place on, a piece after the other.
struct Arena {
    at: usize,
}

impl Arena {
    /// Room for `n` of them, each a default.
    ///
    /// # Safety
    /// The memory from here on is free, and there is enough of it.
    unsafe fn take<'a, T: Copy + Default>(&mut self, n: usize) -> &'a mut [T] {
        let at = self.at;
        self.at = (at + n * size_of::<T>()).next_multiple_of(8);
        for i in 0..n {
            (at as *mut T).add(i).write(T::default());
        }
        std::slice::from_raw_parts_mut(at as *mut T, n)
    }
}

/// How many bytes `smooth` needs past its triangles, for a cage of `n` points, `f` faces and `c` corners.
#[no_mangle]
pub extern "C" fn smooth_room(mut n: usize, mut f: usize, mut c: usize, levels: u32) -> usize {
    let mut bytes = 0;
    for _ in 0..levels {
        let out = n + f + c;
        bytes += (out + f) * size_of::<DVec3>() + n * size_of::<smooth::Around>() + c * (size_of::<smooth::Edge>() + size_of::<smooth::Side>());
        bytes += (2 * c + n + 1 + 4 * c) * 4 + 4 * c + 9 * 8;
        (n, f, c) = (out, c, 4 * c);
    }
    bytes
}

/// A cage of `n` points, with `f` faces of `sizes` corners, `c` corners in all, smoothed `levels` times (one or more), as
/// triangles at `out`: two for each quad, three corners of three f32 each, in the order of the cage's faces. How many
/// quads, `c` times four for each level past the first; 0 when a corner isn't one of the points.
///
/// # Safety
/// Each pointer holds as many as said; `out` has room for the triangles and, past those, for `smooth_room`.
#[no_mangle]
pub unsafe extern "C" fn smooth(points: *const DVec3, n: usize, sizes: *const u32, f: usize, corners: *const u32, creased: *const u8, c: usize, levels: u32, out: *mut [[f32; 3]; 6]) -> usize {
    let mut mesh = smooth::Mesh {
        points: std::slice::from_raw_parts(points, n),
        sizes: Some(std::slice::from_raw_parts(sizes, f)),
        corners: std::slice::from_raw_parts(corners, c),
        creased: std::slice::from_raw_parts(creased, c),
    };
    let quads = c << (2 * levels.saturating_sub(1));
    let mut free = Arena { at: out.add(quads) as usize };
    let mut faces = f;
    for _ in 0..levels {
        let (n, c) = (mesh.points.len(), mesh.corners.len());
        let (points, corners, creased) = (free.take(n + c + faces), free.take(4 * c), free.take(4 * c));
        let work = smooth::Work { centres: free.take(faces), around: free.take(n), edges: free.take(c), sides: free.take(c), order: free.take(2 * c), starts: free.take(n + 1) };
        let Some(made) = smooth::step(&mesh, work, smooth::Out { points, corners, creased }) else { return 0 };
        mesh = smooth::Mesh { points: points.get(..made).unwrap_or_default(), sizes: None, corners, creased };
        faces = c;
    }
    for (quad, to) in mesh.corners.as_chunks::<4>().0.iter().zip(std::slice::from_raw_parts_mut(out, quads)) {
        let p = quad.map(|i| mesh.points.get(i as usize).copied().unwrap_or_default());
        let [a, b] = smooth::halves(&p).map(|half| half.map(|i| p.get(i).copied().unwrap_or_default().as_vec3().to_array()));
        *to = [a[0], a[1], a[2], b[0], b[1], b[2]];
    }
    quads
}

// ---- sheets of paper ----

/// The arc through the three points at `given` (start, on it, end) to `out`; 0 when there is none.
///
/// # Safety
/// `given` holds three points and `out` has room for an arc.
#[no_mangle]
pub unsafe extern "C" fn paper_arc(given: *const [paper::P; 3], out: *mut paper::Arc) -> u32 {
    let &[a, m, b] = &*given;
    let Some(arc) = paper::Arc::from_three(a, m, b) else { return 0 };
    *out = arc;
    1
}

fn way(n: u32) -> paper::Way {
    match n {
        0 => paper::Way::Horizontal,
        1 => paper::Way::Vertical,
        _ => paper::Way::Aligned,
    }
}

/// A dimension of the `n` points at `points`: the two ends of each span's line, to `out`. The spans go from point to
/// point, or in a baseline set all from the first, each on a line of its own.
///
/// # Safety
/// `points` holds `n` and `out` has room for twice as many.
#[no_mangle]
pub unsafe extern "C" fn paper_dim(points: *const paper::P, n: usize, along: u32, baseline: u32, offset: f64, out: *mut paper::P) {
    let points = std::slice::from_raw_parts(points, n);
    let line = paper::DimLine::new(points, way(along), offset);
    let spans = points.iter().zip(points.iter().skip(1));
    for (k, ((a, b), to)) in spans.zip(std::slice::from_raw_parts_mut(out as *mut [paper::P; 2], n)).enumerate() {
        let (from, row) = if baseline != 0 { (points.first().unwrap_or(a), k) } else { (a, 0) };
        *to = [line.on(*from, row), line.on(*b, row)];
    }
}

/// # Safety
/// `points` holds `n`.
#[no_mangle]
pub unsafe extern "C" fn paper_dim_offset(points: *const paper::P, n: usize, along: u32, x: f64, y: f64) -> f64 {
    paper::dim_offset(std::slice::from_raw_parts(points, n), way(along), [x, y])
}

/// # Safety
/// `out` has room for a title block: five numbers.
#[no_mangle]
pub unsafe extern "C" fn paper_title_block(w: f64, h: f64, out: *mut paper::TitleBlock) {
    *out = paper::title_block(w, h);
}

// ---- turns, and the animation's channels ----

/// The turn from `at[0]` to `at[1]` (degrees about X, Y, Z): its axis is put at `at[0]`, and it returns the degrees.
///
/// # Safety
/// `at` holds two points.
#[no_mangle]
pub unsafe extern "C" fn turn_between(at: *mut [DVec3; 2]) -> f64 {
    let (axis, by) = turn::between((*at)[0], (*at)[1]);
    (*at)[0] = axis;
    by
}

/// A transform (16 numbers, by columns) taken apart, to `out`.
///
/// # Safety
/// `matrix` holds 16 numbers and `out` has room for a pose: nine.
#[no_mangle]
pub unsafe extern "C" fn turn_split(matrix: *const [f64; 16], out: *mut turn::Pose) {
    let m = DMat4::from_cols_array(&*matrix);
    *out = turn::split(glam::DMat3::from_mat4(m), m.w_axis.truncate());
}

/// The pose at `pose`, in place, after an edit: 0 move by `given[1]`, 1 turn `by` degrees about the axis `given[2]` through
/// `given[1]`, 2 stretch by `given[2]` from `given[1]`. `given[0]` is the pivot.
///
/// # Safety
/// `pose` holds nine numbers and `given` three points.
#[no_mangle]
pub unsafe extern "C" fn turn_keyed(pose: *mut turn::Pose, given: *const [DVec3; 3], edit: u32, by: f64) {
    let &[pivot, a, b] = &*given;
    let edit = match edit {
        0 => turn::Edit::Move(a),
        1 => turn::Edit::Turn(a, b, by),
        _ => turn::Edit::Stretch(a, b),
    };
    *pose = turn::keyed(&*pose, pivot, edit);
}

fn face(n: f64) -> photo::Face {
    match n as i32 {
        0 => photo::Face::Front,
        1 => photo::Face::Side,
        _ => photo::Face::Flat,
    }
}

/// Match Photo and the sizes in it. `given`: the photo's width and height, the two red lines, the two green, the two blue (all 0:
/// none), the origin, the distance to use without a known size, and the known size: its line, face (0 front, 1 side, 2 flat) and length (0: none).
/// `lines`: `n` lines to measure, five numbers each (the line and its face), whose lengths go to `lengths` (0: not on the
/// face). `out` gets the distance. 0, or why not: 1 parallel, 2 no perspective, 3 the known size is off its face.
///
/// # Safety
/// `given` holds 35 numbers, `lines` five times `n`, and `lengths` has room for `n`.
#[no_mangle]
pub unsafe extern "C" fn photo_sizes(given: *const [f64; 35], lines: *const [f64; 5], n: usize, lengths: *mut f64, out: *mut f64) -> u32 {
    let &[w, h, r0, r1, r2, r3, r4, r5, r6, r7, g0, g1, g2, g3, g4, g5, g6, g7, b0, b1, b2, b3, b4, b5, b6, b7, ox, oy, distance, k0, k1, k2, k3, kf, known] = &*given;
    let blue = Some([[b0, b1, b2, b3], [b4, b5, b6, b7]]).filter(|b| b.iter().flatten().any(|n| *n != 0.0));
    let found = photo::solve(w, h, [[r0, r1, r2, r3], [r4, r5, r6, r7]], [[g0, g1, g2, g3], [g4, g5, g6, g7]], blue, [ox, oy]).and_then(|cam| {
        let d = if known > 0.0 { cam.distance_for([k0, k1, k2, k3], face(kf), known)? } else { distance };
        Ok((cam, d))
    });
    match found {
        Ok((cam, d)) => {
            *out = d;
            let lines = std::slice::from_raw_parts(lines, n);
            let lengths = std::slice::from_raw_parts_mut(lengths, n);
            for (&[a, b, c, e, f], l) in lines.iter().zip(lengths) {
                *l = cam.ends([a, b, c, e], face(f), d).map_or(0.0, |(p, q)| p.distance(q));
            }
            0
        }
        Err(photo::Wrong::Parallel) => 1,
        Err(photo::Wrong::NoPerspective) => 2,
        Err(photo::Wrong::OffFace) => 3,
    }
}

// ---- how a picture lies on a face ----

/// `m`, in place, after `first`.
///
/// # Safety
/// Each pointer holds one.
#[no_mangle]
pub unsafe extern "C" fn lay_after(m: *mut Affine, first: *const Affine) {
    *m = (*m).after(&*first);
}

/// The `n` points at `points`, in place, through `m`.
///
/// # Safety
/// `points` holds `n`, apart from `m`.
#[no_mangle]
pub unsafe extern "C" fn lay_apply(m: *const Affine, points: *mut lay::P, n: usize) {
    for p in std::slice::from_raw_parts_mut(points, n) {
        *p = (*m).apply(*p);
    }
}

/// The turn by `degrees` and scale by (sx, sy) about (x, y), to `out`.
///
/// # Safety
/// `out` has room for a map.
#[no_mangle]
pub unsafe extern "C" fn lay_turn(x: f64, y: f64, degrees: f64, sx: f64, sy: f64, out: *mut Affine) {
    *out = Affine::turn(degrees, [sx, sy]).around([x, y]);
}

/// Whether a map is no use as a change (1).
///
/// # Safety
/// `m` holds one.
#[no_mangle]
pub unsafe extern "C" fn lay_flat(m: *const Affine) -> u32 {
    u32::from((*m).is_flat())
}

/// Write what there is to `out`, and say whether there was any.
unsafe fn give<T>(it: Option<T>, out: *mut T) -> u32 {
    let Some(it) = it else { return 0 };
    *out = it;
    1
}

/// The plane of a face: its normal, the `n` points of its outline (used up) and their places in picture space. 0: none.
///
/// # Safety
/// `points` and `picture` hold `n`, `out` has room for a plane, apart from each other.
#[no_mangle]
pub unsafe extern "C" fn lay_plane(normal: *const DVec3, points: *mut DVec3, picture: *const lay::P, n: usize, out: *mut lay::Plane) -> u32 {
    give(lay::Plane::of(*normal, std::slice::from_raw_parts_mut(points, n), std::slice::from_raw_parts(picture, n)), out)
}

/// The pins of the `w` x `h` picture under the middle of the `n` corners at `picture`. 0: none.
///
/// # Safety
/// `picture` holds `n` and `out` has room for the four.
#[no_mangle]
pub unsafe extern "C" fn lay_pins(plane: *const lay::Plane, picture: *const lay::P, n: usize, w: f64, h: f64, out: *mut Pins) -> u32 {
    give((*plane).pins(std::slice::from_raw_parts(picture, n), [w, h]), out)
}

/// Where the ray `ray` (from, way) meets the plane. 0: nowhere.
///
/// # Safety
/// `ray` holds two points and `out` has room for a flat one.
#[no_mangle]
pub unsafe extern "C" fn lay_hit(plane: *const lay::Plane, ray: *const [DVec3; 2], out: *mut lay::P) -> u32 {
    let [from, way] = *ray;
    give((*plane).hit(from, way), out)
}

/// The point (x, y) of the face, in the model.
///
/// # Safety
/// `out` has room for a point.
#[no_mangle]
pub unsafe extern "C" fn lay_world(plane: *const lay::Plane, x: f64, y: f64, out: *mut DVec3) {
    *out = (*plane).to_world([x, y]);
}

/// The change a pin dragged by (dx, dy) makes. `pin`: 0 red, 1 green, 2 blue, 3 yellow.
///
/// # Safety
/// `out` has room for a map.
#[no_mangle]
pub unsafe extern "C" fn lay_drag(pins: *const Pins, pin: u32, dx: f64, dy: f64, out: *mut Affine) {
    let pin = match pin {
        0 => Pin::Red,
        1 => Pin::Green,
        2 => Pin::Blue,
        _ => Pin::Yellow,
    };
    *out = (*pins).drag(pin, [dx, dy]);
}

/// The change a flip (0 across, 1 up and down) or a turn (2, by `degrees`) makes. 0: the picture is flat.
///
/// # Safety
/// `out` has room for a map.
#[no_mangle]
pub unsafe extern "C" fn lay_op(pins: *const Pins, op: u32, degrees: f64, out: *mut Affine) -> u32 {
    let op = match op {
        0 => Op::FlipH,
        1 => Op::FlipV,
        _ => Op::Turn(degrees),
    };
    give((*pins).op(op), out)
}

/// The change `m` of the picture on the face, in place, as `texture_position` takes it. 0: it has none.
///
/// # Safety
/// `m` holds a map.
#[no_mangle]
pub unsafe extern "C" fn lay_picture(plane: *const lay::Plane, m: *mut Affine) -> u32 {
    give((*plane).in_picture(&*m), m)
}

/// The CSS `matrix3d` that puts a `w` x `h` box on the four screen points at `to`. 0: they are on a line.
///
/// # Safety
/// `out` has room for 16 numbers.
#[no_mangle]
pub unsafe extern "C" fn lay_perspective(w: f64, h: f64, to: *const [lay::P; 4], out: *mut [f64; 16]) -> u32 {
    give(lay::perspective(w, h, *to), out)
}

// ---- snapping on a sheet ----

/// What a snap gives: the frame (or the point, in the first two), and the lines it took (-1: none).
#[repr(C)]
pub struct Landed {
    at: papersnap::Rect,
    x: f64,
    y: f64,
}
fn landed(at: papersnap::Rect, took: Took) -> Landed {
    let place = |i: Option<usize>| i.map_or(-1.0, |i| i as f64);
    Landed { at, x: place(took.x), y: place(took.y) }
}

/// A frame at `r` snapped to the `nx` upright and then `ny` level lines at `lines`. `handle` 0 to 7: that handle is
/// dragged to (px, py); 8: the whole frame was moved there; 9: only the point (px, py).
///
/// # Safety
/// `lines` holds as many as said and `out` has room for a [`Landed`], apart from it.
#[no_mangle]
pub unsafe extern "C" fn paper_snap(r: *const papersnap::Rect, handle: u32, px: f64, py: f64, lines: *const f64, nx: usize, ny: usize, grid: f64, near: f64, out: *mut Landed) {
    let reach = Reach { grid, near };
    let lines = Lines { xs: std::slice::from_raw_parts(lines, nx), ys: std::slice::from_raw_parts(lines.add(nx), ny) };
    let (at, took) = match handle {
        0..=7 => reach.handle(*r, handle, [px, py], lines),
        8 => reach.frame(*r, lines),
        _ => {
            let ([x, y], took) = reach.free([px, py], lines);
            ([x, y, 0.0, 0.0], took)
        }
    };
    *out = landed(at, took);
}

/// Which of the `n` points at `points` is within `near` of (px, py), or -1.
///
/// # Safety
/// `points` holds `n`.
#[no_mangle]
pub unsafe extern "C" fn paper_snap_point(px: f64, py: f64, points: *const paper::P, n: usize, near: f64) -> i32 {
    Reach { grid: 0.0, near }.point([px, py], std::slice::from_raw_parts(points, n)).map_or(-1, |i| i as i32)
}

/// (px, py) on the nearest level, upright or 45 degree line from (ax, ay), to `out`.
///
/// # Safety
/// `out` has room for a flat point.
#[no_mangle]
pub unsafe extern "C" fn paper_straight(ax: f64, ay: f64, px: f64, py: f64, out: *mut paper::P) {
    *out = papersnap::straight([ax, ay], [px, py]);
}
