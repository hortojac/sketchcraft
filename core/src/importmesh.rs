//! STL and 3MF import (#883): the two formats 3D printing runs on. Both are triangle soup, so each file is read into
//! plain triangles first (`Soup`), then built into the model the way an OBJ is: one component named after the file,
//! one group per object, points welded, and (when asked) neighbouring triangles in one plane joined back into the
//! polygon faces they were cut from, so a printed-part cube is six faces to edit and not twelve triangles.
//!
//! STL has no units (slicers write millimetres), 3MF names its unit; both are Z-up like SketchCraft.

use crate::decimate::{merge_coplanar, TriMesh};
use crate::import::ImportResult;
use crate::mesh::Mesh;
use crate::model::{Definition, Instance, Material, Model};
use anyhow::{bail, Context, Result};
use glam::{DMat4, DVec3};
use quick_xml::{events::{BytesStart, Event}, Reader, XmlVersion};
use std::collections::HashMap;
use std::io::Read;

const DEFAULT: &str = "mesh:Imported";
/// Deepest nesting of 3MF components followed (a loop of components refers to itself).
const MAX_DEPTH: usize = 16;
/// Most triangles one import builds from a file (the model has its own, larger, limit; this keeps a hostile count from reserving memory).
const MAX_TRIANGLES: usize = 20_000_000;
/// Most the model part of a 3MF may inflate to (about 1.5 M triangles with their points; a zip can say 1000:1, and the
/// whole part is held in memory and then parsed).
const MAX_MODEL_BYTES: u64 = 128 << 20;
/// Most build items one 3MF may list. Each makes its own group, so this bounds the groups too (and building many
/// groups gets slower than linear: 10,000 took half a minute).
const MAX_ITEMS: usize = 2_000;
/// Most object visits (the build items and every component reached from them) one 3MF import makes. A leaf with no
/// triangles counts nothing else, so without this a few hundred bytes of nested components run for hours.
const MAX_VISITS: usize = 1_000_000;
/// Most points all the flattened objects may hold together (components copy their object's points per use). A few
/// KB of components can reach this, so it is what bounds a hostile file: 20 M took 4.6 GB and 20 s, 4 M is under 1 GB
/// and still far more than the 128 MB model part holds without reuse.
const MAX_EMITTED_POINTS: usize = 4_000_000;
/// Most triangles all the flattened objects may hold together, for the same reason.
const MAX_EMITTED_TRIANGLES: usize = 8_000_000;

/// One object's triangles, points in metres. `class` per triangle: 0 is unpainted, k is `palette[k - 1]`.
#[derive(Default)]
pub struct Soup {
    pub name: String,
    pub pos: Vec<DVec3>,
    pub tris: Vec<[u32; 3]>,
    pub class: Vec<u32>,
}

/// What a file held: its objects and the colors they use.
#[derive(Default)]
pub struct Parsed {
    pub soups: Vec<Soup>,
    pub palette: Vec<[f32; 3]>,
}

// ---------------------------------------------------------------------------------------------------------------
// STL

/// Binary or ASCII. A binary file's size is exactly 84 + 50 per triangle, which an ASCII file all but never matches, so
/// the size decides first; "solid" at the start alone proves nothing (some binary exporters write it in the header).
pub fn stl_is_binary(b: &[u8]) -> bool {
    if b.len() >= 84 {
        let n = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as u64;
        if 84 + 50 * n == b.len() as u64 {
            return true;
        }
    }
    let head = &b[..b.len().min(1024)];
    let looks_ascii = b.trim_ascii_start().starts_with(b"solid") && head.windows(5).any(|w| w == b"facet" || w == b"endso" || w == b"verte") && !head.contains(&0);
    // not text: a binary file with padding after its triangles
    !looks_ascii && b.len() >= 84
}

fn finite(p: DVec3) -> Result<DVec3> {
    if p.is_finite() {
        Ok(p)
    } else {
        bail!("this STL file has a point that is not a number")
    }
}

/// Triangles from an STL file's bytes (`scale`: metres per file unit). The stored normal decides which way a triangle faces
/// when it disagrees with the winding (some exporters wind carelessly but write the normal right).
pub fn parse_stl(b: &[u8], scale: f64) -> Result<Parsed> {
    let mut soup = Soup::default();
    let mut tri = |n: DVec3, v: [DVec3; 3]| {
        let mut v = v;
        let wound = (v[1] - v[0]).cross(v[2] - v[0]);
        if n.is_finite() && n.length_squared() > 0.5 && wound.dot(n) < 0.0 {
            v.swap(1, 2);
        }
        let base = soup.pos.len() as u32;
        soup.pos.extend(v.iter().map(|p| *p * scale));
        soup.tris.push([base, base + 1, base + 2]);
        soup.class.push(0);
    };
    if stl_is_binary(b) {
        if b.len() < 84 {
            bail!("this STL file is too short to be one");
        }
        let n = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize;
        let have = (b.len() - 84) / 50;
        if n > have {
            bail!("this STL file says it holds {n} triangles but is only long enough for {have}");
        }
        if n > MAX_TRIANGLES {
            bail!("this STL file has more than {MAX_TRIANGLES} triangles");
        }
        let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as f64;
        for t in 0..n {
            crate::deadline::poll();
            let o = 84 + t * 50;
            let p = |k: usize| DVec3::new(f(o + 12 + k * 12), f(o + 16 + k * 12), f(o + 20 + k * 12));
            let nrm = DVec3::new(f(o), f(o + 4), f(o + 8));
            let v = [finite(p(0))?, finite(p(1))?, finite(p(2))?];
            tri(nrm, v);
        }
    } else {
        let text = String::from_utf8_lossy(b);
        let mut normal = DVec3::ZERO;
        let mut count = 0usize;
        let mut corners: Vec<DVec3> = Vec::with_capacity(3);
        let num = |s: Option<&str>| -> Result<f64> { s.and_then(|s| s.parse::<f64>().ok()).context("a number is missing or unreadable in this ASCII STL file") };
        for line in text.lines() {
            crate::deadline::poll();
            let mut it = line.split_whitespace();
            match it.next().map(|w| w.to_ascii_lowercase()).as_deref() {
                Some("facet") => {
                    corners.clear();
                    normal = if it.next().is_some_and(|w| w.eq_ignore_ascii_case("normal")) {
                        DVec3::new(num(it.next())?, num(it.next())?, num(it.next())?)
                    } else {
                        DVec3::ZERO
                    };
                }
                Some("vertex") => {
                    corners.push(finite(DVec3::new(num(it.next())?, num(it.next())?, num(it.next())?))?);
                }
                Some("endfacet") => {
                    if corners.len() == 3 {
                        count += 1;
                        if count > MAX_TRIANGLES {
                            bail!("this STL file has more than {MAX_TRIANGLES} triangles");
                        }
                        tri(normal, [corners[0], corners[1], corners[2]]);
                    }
                    corners.clear();
                }
                _ => {}
            }
        }
    }
    if soup.tris.is_empty() {
        bail!("no triangles in this STL file");
    }
    Ok(Parsed { soups: vec![soup], palette: vec![] })
}

// ---------------------------------------------------------------------------------------------------------------
// 3MF

#[derive(Default)]
struct Obj {
    name: String,
    /// a 3MF model that makes up a support or other non-printed part is left out
    skip: bool,
    pid: Option<u32>,
    pindex: usize,
    verts: Vec<DVec3>,
    tris: Vec<([u32; 3], Option<(u32, usize)>)>,
    comps: Vec<(u32, DMat4)>,
}

/// 3MF's `transform`: twelve numbers, a 4x3 matrix applied to a row vector (the last three are the move).
fn parse_transform(s: &str) -> DMat4 {
    let v: Vec<f64> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if v.len() != 12 || v.iter().any(|x| !x.is_finite()) {
        return DMat4::IDENTITY;
    }
    DMat4::from_cols_array(&[v[0], v[1], v[2], 0.0, v[3], v[4], v[5], 0.0, v[6], v[7], v[8], 0.0, v[9], v[10], v[11], 1.0])
}

/// `#RRGGBB` or `#RRGGBBAA` (also without the #).
fn parse_color(s: &str) -> Option<[f32; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 && h.len() != 8 || !h.is_ascii() {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| v as f32 / 255.0);
    Some([c(0)?, c(2)?, c(4)?])
}

fn attrs(e: &BytesStart) -> Result<HashMap<String, String>> {
    let mut out = HashMap::new();
    for a in e.attributes().with_checks(false) {
        let a = a.context("reading an attribute of the 3MF model")?;
        let key = a.key.local_name().as_ref().to_string();
        let val = a.normalized_value(XmlVersion::Implicit1_0).context("reading an attribute of the 3MF model")?.into_owned();
        out.insert(key, val);
    }
    Ok(out)
}

/// The unit's metres: 3MF's default is the millimetre.
fn unit_to_metres(u: &str) -> f64 {
    match u {
        "micron" => 1e-6,
        "centimeter" => 0.01,
        "inch" => 0.0254,
        "foot" => 0.3048,
        "meter" => 1.0,
        _ => 0.001,
    }
}

/// The objects of a 3MF file (a zip), each build item flattened with its transform and its components'.
pub fn parse_3mf(bytes: &[u8]) -> Result<Parsed> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("that isn't a 3MF file (it isn't a ZIP package)")?;
    // the model part: the one the relationships name is nearly always this one
    let name = if zip.by_name("3D/3dmodel.model").is_ok() {
        "3D/3dmodel.model".to_string()
    } else {
        zip.file_names().filter_map(|n| n.ok()).map(|n| n.into_owned()).find(|n| n.to_ascii_lowercase().ends_with(".model")).context("this 3MF file has no 3D model in it")?
    };
    let mut xml = Vec::new();
    zip.by_name(&name)?.take(MAX_MODEL_BYTES + 1).read_to_end(&mut xml)?;
    if xml.len() as u64 > MAX_MODEL_BYTES {
        bail!("the model inside this 3MF file is more than {} MB", MAX_MODEL_BYTES >> 20);
    }

    let mut reader = Reader::from_reader(&xml[..]);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut unit = 0.001;
    let mut objects: HashMap<u32, Obj> = HashMap::new();
    let mut order: Vec<u32> = Vec::new();
    // color lists by resource id: basematerials and colorgroups
    let mut colors: HashMap<u32, Vec<Option<[f32; 3]>>> = HashMap::new();
    let mut cur_obj: Option<u32> = None;
    let mut cur_group: Option<u32> = None;
    let mut build: Vec<(u32, DMat4)> = Vec::new();
    let mut n_events = 0u32;
    loop {
        n_events = n_events.wrapping_add(1);
        if n_events % 4096 == 0 {
            crate::deadline::poll();
        }
        let ev = reader.read_event_into(&mut buf).context("reading the 3MF model")?;
        let (e, opens) = match &ev {
            Event::Start(e) => (e, true),
            Event::Empty(e) => (e, false),
            Event::End(e) => {
                match e.local_name().as_ref() {
                    "object" => cur_obj = None,
                    "basematerials" | "colorgroup" => cur_group = None,
                    _ => {}
                }
                buf.clear();
                continue;
            }
            Event::Eof => break,
            _ => {
                buf.clear();
                continue;
            }
        };
        let a = attrs(e)?;
        let id = |k: &str| a.get(k).and_then(|v| v.parse::<u32>().ok());
        match e.local_name().as_ref() {
            "model" => unit = unit_to_metres(a.get("unit").map(String::as_str).unwrap_or("millimeter")),
            "basematerials" | "colorgroup" => {
                if let Some(i) = id("id") {
                    colors.entry(i).or_default();
                    if opens {
                        cur_group = Some(i);
                    }
                }
            }
            "base" | "color" => {
                if let (Some(g), Some(list)) = (cur_group, cur_group.and_then(|g| colors.get_mut(&g))) {
                    let _ = g;
                    list.push(a.get("displaycolor").or_else(|| a.get("color")).and_then(|c| parse_color(c)));
                }
            }
            "object" => {
                if let Some(i) = id("id") {
                    let ty = a.get("type").map(String::as_str).unwrap_or("model");
                    let o = Obj { name: a.get("name").cloned().unwrap_or_default(), skip: matches!(ty, "support" | "solidsupport" | "surface"), pid: id("pid"), pindex: id("pindex").unwrap_or(0) as usize, ..Default::default() };
                    objects.insert(i, o);
                    order.push(i);
                    if opens {
                        cur_obj = Some(i);
                    }
                }
            }
            "vertex" => {
                if let Some(o) = cur_obj.and_then(|i| objects.get_mut(&i)) {
                    if o.verts.len() >= MAX_TRIANGLES {
                        bail!("this 3MF file has too many points");
                    }
                    let n = |k: &str| a.get(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
                    let (Some(x), Some(y), Some(z)) = (n("x"), n("y"), n("z")) else { bail!("a point in this 3MF file has no readable x, y, z") };
                    o.verts.push(DVec3::new(x, y, z));
                }
            }
            "triangle" => {
                if let Some(o) = cur_obj.and_then(|i| objects.get_mut(&i)) {
                    if o.tris.len() >= MAX_TRIANGLES {
                        bail!("this 3MF file has more than {MAX_TRIANGLES} triangles");
                    }
                    let (Some(x), Some(y), Some(z)) = (id("v1"), id("v2"), id("v3")) else { bail!("a triangle in this 3MF file has no readable v1, v2, v3") };
                    let paint = id("pid").zip(id("p1")).map(|(p, i)| (p, i as usize));
                    o.tris.push(([x, y, z], paint));
                }
            }
            "component" => {
                if let (Some(o), Some(child)) = (cur_obj.and_then(|i| objects.get_mut(&i)), id("objectid")) {
                    o.comps.push((child, a.get("transform").map(|t| parse_transform(t)).unwrap_or(DMat4::IDENTITY)));
                }
            }
            "item" => {
                if let Some(i) = id("objectid") {
                    build.push((i, a.get("transform").map(|t| parse_transform(t)).unwrap_or(DMat4::IDENTITY)));
                }
            }
            _ => {}
        }
        buf.clear();
    }

    if build.is_empty() {
        // no build list: every object that is not only a parent of components
        build = order.iter().filter(|i| objects[i].comps.is_empty()).map(|&i| (i, DMat4::IDENTITY)).collect();
    }
    let mut palette: Vec<[f32; 3]> = Vec::new();
    let mut soups: Vec<Soup> = Vec::new();
    if build.len() > MAX_ITEMS {
        bail!("this 3MF file lists {} build items; at most {MAX_ITEMS} are read", build.len());
    }
    let mut budget = Budget::default();
    for (id, m) in build {
        let Some(root) = objects.get(&id) else { continue };
        if root.skip {
            continue;
        }
        let mut soup = Soup { name: root.name.clone(), ..Default::default() };
        flatten(&objects, &colors, id, DMat4::from_scale(DVec3::splat(unit)) * m, 0, &mut soup, &mut palette, &mut budget)?;
        if !soup.tris.is_empty() {
            soups.push(soup);
        }
    }
    if soups.is_empty() {
        bail!("no triangles in this 3MF file");
    }
    Ok(Parsed { soups, palette })
}

/// What one 3MF's flatten has used so far (counted before anything is allocated, across all build items).
#[derive(Default)]
struct Budget {
    triangles: usize,
    points: usize,
    visits: usize,
    /// where each colour already is in the palette: a file with many colours looked each one up in a list for
    /// every triangle (100k colours took seconds, a million minutes)
    palette_at: HashMap<[u32; 3], u32>,
}

/// Add object `id`'s triangles (and its components') to `soup`, moved by `m`.
#[allow(clippy::too_many_arguments)]
fn flatten(objects: &HashMap<u32, Obj>, colors: &HashMap<u32, Vec<Option<[f32; 3]>>>, id: u32, m: DMat4, depth: usize, soup: &mut Soup, palette: &mut Vec<[f32; 3]>, budget: &mut Budget) -> Result<()> {
    if depth > MAX_DEPTH {
        bail!("the components in this 3MF file are nested too deeply");
    }
    crate::deadline::poll();
    budget.visits += 1;
    if budget.visits > MAX_VISITS {
        bail!("this 3MF file reaches more than {MAX_VISITS} objects through its build items and components");
    }
    let Some(o) = objects.get(&id) else { return Ok(()) };
    if !o.verts.is_empty() {
        budget.points += o.verts.len();
        if budget.points > MAX_EMITTED_POINTS {
            bail!("this 3MF file expands to more than {MAX_EMITTED_POINTS} points");
        }
        budget.triangles += o.tris.len();
        if budget.triangles > MAX_EMITTED_TRIANGLES {
            bail!("this 3MF file expands to more than {MAX_EMITTED_TRIANGLES} triangles");
        }
        let base = soup.pos.len() as u32;
        for (k, v) in o.verts.iter().enumerate() {
            if k % 4096 == 0 {
                crate::deadline::poll();
            }
            soup.pos.push(m.transform_point3(*v));
        }
        // a mirrored placement turns every triangle inside out: wind them back
        let flip = m.determinant() < 0.0;
        for (k, (t, paint)) in o.tris.iter().enumerate() {
            if k % 4096 == 0 {
                crate::deadline::poll();
            }
            if t.iter().any(|&i| i as usize >= o.verts.len()) {
                continue;
            }
            let (pid, idx) = paint.map(|(p, i)| (Some(p), i)).unwrap_or((o.pid, o.pindex));
            let col = pid.and_then(|p| colors.get(&p)).and_then(|l| l.get(idx).copied().flatten());
            let class = col.map_or(0, |c| {
                *budget.palette_at.entry(c.map(f32::to_bits)).or_insert_with(|| {
                    palette.push(c);
                    palette.len() as u32
                })
            });
            let [a, b, c] = *t;
            soup.tris.push(if flip { [base + a, base + c, base + b] } else { [base + a, base + b, base + c] });
            soup.class.push(class);
        }
    }
    for (child, t) in &o.comps {
        flatten(objects, colors, *child, m * *t, depth + 1, soup, palette, budget)?;
    }
    if soup.name.is_empty() {
        soup.name = o.name.clone();
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// building the model

fn material_key(c: [f32; 3]) -> String {
    let b = |v: f32| (v * 255.0).round() as u8;
    format!("mesh:{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

/// Put parsed triangles into `m` as one component named `name`, placed at `at`. `merge`: join coplanar neighbours into polygons.
pub fn build(m: &mut Model, parsed: Parsed, name: &str, at: DVec3, merge: bool) -> Result<ImportResult> {
    let mut def = Model::default();
    let (mut faces, mut skipped) = (0, 0);
    let objects = parsed.soups.len();
    for (n, soup) in parsed.soups.iter().enumerate() {
        crate::deadline::poll();
        // weld the soup's points, and drop triangles that collapse
        let cell = 1e-5;
        let mut index: HashMap<(i64, i64, i64), u32> = HashMap::new();
        let mut tm = TriMesh::default();
        let mut remap: Vec<u32> = Vec::with_capacity(soup.pos.len());
        for p in &soup.pos {
            crate::deadline::poll();
            let key = ((p.x / cell).round() as i64, (p.y / cell).round() as i64, (p.z / cell).round() as i64);
            let id = *index.entry(key).or_insert_with(|| {
                tm.pos.push(*p);
                tm.pos.len() as u32 - 1
            });
            remap.push(id);
        }
        for (t, &class) in soup.tris.iter().zip(&soup.class) {
            crate::deadline::poll();
            let r = [remap[t[0] as usize], remap[t[1] as usize], remap[t[2] as usize]];
            if r[0] == r[1] || r[1] == r[2] || r[0] == r[2] {
                skipped += 1;
                continue;
            }
            tm.tris.push(r);
            tm.class.push(class);
            tm.src.push(tm.tris.len() as u32 - 1);
        }
        tm.pinned = vec![false; tm.pos.len()];
        let key_of = |class: u32| -> String {
            match class {
                0 => DEFAULT.to_string(),
                k => material_key(parsed.palette[k as usize - 1]),
            }
        };
        let label = if soup.name.is_empty() { if objects > 1 { format!("{name} {}", n + 1) } else { name.to_string() } } else { soup.name.clone() };
        let g = def.begin_group(label);
        let mut mesh = Mesh::new(&mut def, Some(g));
        if merge {
            let diag = {
                let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
                for p in &tm.pos {
                    lo = lo.min(*p);
                    hi = hi.max(*p);
                }
                if tm.pos.is_empty() { 0.0 } else { (hi - lo).length() }
            };
            for poly in merge_coplanar(&tm, (diag * 1e-6).min(5e-6)) {
                let pts: Vec<DVec3> = poly.loop_.iter().map(|&i| tm.pos[i as usize]).collect();
                mesh.face(&pts, &[], Some(key_of(tm.class[poly.tri as usize])));
                mesh.check_size()?;
            }
        } else {
            for (t, &class) in tm.tris.iter().zip(&tm.class) {
                mesh.face(&[tm.pos[t[0] as usize], tm.pos[t[1] as usize], tm.pos[t[2] as usize]], &[], Some(key_of(class)));
                mesh.check_size()?;
            }
        }
        let (f, s) = mesh.finish();
        faces += f;
        skipped += s;
        def.active_group = None;
    }
    let mut colors: Vec<(String, [f32; 3])> = parsed.palette.iter().map(|c| (material_key(*c), *c)).collect();
    colors.push((DEFAULT.to_string(), [0.9, 0.9, 0.88]));
    for (key, c) in colors {
        let mat = Material { color: c, texture: None, opacity: 1.0, ..Default::default() };
        def.materials.insert(key.clone(), mat.clone());
        m.materials.entry(key).or_insert(mat);
    }
    let component = m.new_id();
    m.definitions.insert(component, Definition { name: name.to_string(), model: std::sync::Arc::new(def), attrs: Default::default(), source: None, cuts: false, face_me: false, cut: None });
    let instance = m.new_id();
    m.instances.insert(instance, Instance { parent: None, def: component, name: name.to_string(), transform: DMat4::from_translation(at), tag: None, hidden: false, attrs: Default::default() });
    Ok(ImportResult { instance, component, groups: objects, faces, skipped })
}

/// Import an STL file's bytes (binary or ASCII). `scale`: metres per file unit (0.001 for millimetres).
pub fn import_stl(m: &mut Model, bytes: &[u8], name: &str, scale: f64, at: DVec3, merge: bool) -> Result<ImportResult> {
    build(m, parse_stl(bytes, scale)?, name, at, merge)
}

/// Import a 3MF file's bytes; the file names its own unit.
pub fn import_3mf(m: &mut Model, bytes: &[u8], name: &str, at: DVec3, merge: bool) -> Result<ImportResult> {
    build(m, parse_3mf(bytes)?, name, at, merge)
}
