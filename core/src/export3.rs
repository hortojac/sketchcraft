//! Three more ways out (#857): Google Earth (.kmz), Autodesk 3D Studio (.3ds) and Apple USDZ (.usdz).
//! KMZ reuses the Collada writer; 3DS and USDZ are written by hand from the same per-object triangles.

use crate::components::WFace;
use crate::export2::{objects, write_to, xml, Look, DEFAULT};
use crate::geom;
use crate::model::Model;
use anyhow::{bail, Result};
use glam::DVec3;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::{Cursor, Write};

/// One welded mesh: positions, triangles (indices into positions) and the material of each triangle.
#[derive(Default)]
struct Mesh {
    pts: Vec<[f32; 3]>,
    tris: Vec<[usize; 3]>,
    mat: Vec<usize>,
}

/// The look of a face, as a colour plus see-through-ness; looks are numbered in first-seen order in `looks`.
fn look_index(m: &Model, f: &WFace, looks: &mut Vec<Look>) -> usize {
    let l = Look::of(m, f, f.color.unwrap_or(DEFAULT));
    looks.iter().position(|x| *x == l).unwrap_or_else(|| {
        looks.push(l);
        looks.len() - 1
    })
}

/// The triangles of a face list, each with its look index.
fn triangles(m: &Model, faces: &[WFace], looks: &mut Vec<Look>) -> Vec<([DVec3; 3], usize)> {
    let mut out = vec![];
    for f in faces {
        let li = look_index(m, f, looks);
        out.extend(geom::triangulate(&f.outer, &f.holes, f.normal).into_iter().map(|t| (t, li)));
    }
    out
}

/// Weld triangles into meshes of at most `max` vertices and `max` faces each (a part is started when the next triangle would not fit).
fn weld(tris: &[([DVec3; 3], usize)], max: usize) -> Vec<Mesh> {
    let mut parts: Vec<Mesh> = vec![];
    let mut seen: HashMap<[u32; 3], usize> = HashMap::new();
    for (t, li) in tris {
        let p: Vec<[f32; 3]> = t.iter().map(|v| [v.x as f32, v.y as f32, v.z as f32]).collect();
        let key = |q: &[f32; 3]| [q[0].to_bits(), q[1].to_bits(), q[2].to_bits()];
        let cur = parts.last();
        let new_verts = cur.map_or(3, |_| p.iter().filter(|q| !seen.contains_key(&key(q))).count());
        if cur.is_none_or(|c| c.pts.len() + new_verts > max || c.tris.len() + 1 > max) {
            parts.push(Mesh::default());
            seen.clear();
        }
        let c = parts.last_mut().unwrap();
        let mut idx = [0usize; 3];
        for (k, q) in p.iter().enumerate() {
            idx[k] = *seen.entry(key(q)).or_insert_with(|| {
                c.pts.push(*q);
                c.pts.len() - 1
            });
        }
        // a triangle squashed to a line or point has nothing to show
        if idx[0] != idx[1] && idx[1] != idx[2] && idx[0] != idx[2] {
            c.tris.push(idx);
            c.mat.push(*li);
        }
    }
    parts.retain(|p| !p.tris.is_empty());
    parts
}

/// Google Earth: a zip of `doc.kml` and `models/model.dae` (its pictures in `models/model_textures/`).
/// The model sits at its location (longitude, latitude, elevation, turned to true north); with none it sits at 0, 0.
pub fn write_kmz(m: &Model, path: &str) -> Result<usize> {
    let dir = std::env::temp_dir().join(format!("sc-kmz-{}-{:x}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())));
    std::fs::create_dir_all(&dir)?;
    let r = kmz_in(m, path, &dir);
    std::fs::remove_dir_all(&dir).ok();
    r
}

fn kmz_in(m: &Model, path: &str, dir: &std::path::Path) -> Result<usize> {
    let dae = dir.join("model.dae");
    let tris = crate::export2::write_dae(m, &dae.to_string_lossy())?;
    let (lon, lat, alt, heading, mode) = match &m.location {
        Some(l) => (l.lon, l.lat, l.elevation, (360.0 - l.north.rem_euclid(360.0)) % 360.0, "absolute"),
        None => (0.0, 0.0, 0.0, 0.0, "clampToGround"),
    };
    let name = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "SketchCraft".into());
    let kml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<kml xmlns=\"http://www.opengis.net/kml/2.2\"><Document><name>{n}</name><Placemark><name>{n}</name><Model id=\"model_1\"><altitudeMode>{mode}</altitudeMode><Location><longitude>{lon}</longitude><latitude>{lat}</latitude><altitude>{alt}</altitude></Location><Orientation><heading>{heading}</heading><tilt>0</tilt><roll>0</roll></Orientation><Scale><x>1</x><y>1</y><z>1</z></Scale><Link><href>models/model.dae</href></Link></Model></Placemark></Document></kml>\n",
        n = xml(&name)
    );
    let mut buf = Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file("doc.kml", opts)?;
        z.write_all(kml.as_bytes())?;
        z.start_file("models/model.dae", opts)?;
        z.write_all(&std::fs::read(&dae)?)?;
        let tex = dir.join("model_textures");
        if tex.is_dir() {
            let mut files: Vec<_> = std::fs::read_dir(&tex)?.filter_map(|e| e.ok()).collect();
            files.sort_by_key(|e| e.file_name());
            for e in files {
                z.start_file(format!("models/model_textures/{}", e.file_name().to_string_lossy()), opts)?;
                z.write_all(&std::fs::read(e.path())?)?;
            }
        }
        z.finish()?;
    }
    write_to(path, &buf.into_inner())?;
    Ok(tris)
}

// ---- 3D Studio ------------------------------------------------------------------------------------------------

/// The 3DS index limit: counts are u16.
const MAX_3DS: usize = 0xFFFF;

/// A 3DS chunk: u16 id, u32 length (header included), then the body.
fn chunk(id: u16, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 6);
    v.extend(id.to_le_bytes());
    v.extend(((body.len() + 6) as u32).to_le_bytes());
    v.extend(body);
    v
}

fn cstr(s: &str) -> Vec<u8> {
    let mut v: Vec<u8> = s.chars().map(|c| if c.is_ascii_graphic() { c as u8 } else { b'_' }).take(60).collect();
    v.push(0);
    v
}

fn rgb_chunk(id: u16, c: [f32; 3]) -> Vec<u8> {
    let b: Vec<u8> = c.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    chunk(id, &chunk(0x0011, &b))
}

/// Autodesk 3D Studio (.3ds), Z up, meters. Returns (triangles, meshes written, notes).
/// Chunks: 0x4D4D main { 0x0002 version, 0x3D3D editor { 0x3D3E mesh version, 0x0100 scale, 0xAFFF materials
/// { 0xA000 name, 0xA010 ambient, 0xA020 diffuse, 0xA030 specular, 0xA050 transparency }, 0x4000 object { name, 0x4100 trimesh
/// { 0x4110 vertices, 0x4120 faces { 0x4130 face materials }, 0x4160 local matrix } } } }. Counts are u16, so a mesh past
/// 65535 vertices or faces is split into several objects (`name`, `name_2`...); colors only, no pictures.
pub fn write_3ds(m: &Model, path: &str) -> Result<(usize, usize, Vec<String>)> {
    write_3ds_limit(m, path, MAX_3DS)
}

/// `write_3ds` with the split limit as a parameter (a test uses a small one).
pub fn write_3ds_limit(m: &Model, path: &str, limit: usize) -> Result<(usize, usize, Vec<String>)> {
    let mut looks: Vec<Look> = vec![];
    let mut meshes: Vec<(String, Mesh)> = vec![];
    let mut notes = vec![];
    let mut used: BTreeMap<String, usize> = BTreeMap::new();
    for (name, faces) in objects(m) {
        let tris = triangles(m, &faces, &mut looks);
        let parts = weld(&tris, limit);
        if parts.len() > 1 {
            notes.push(format!("\"{name}\" has more than {limit} vertices or faces, which 3DS cannot count: it went out as {} meshes", parts.len()));
        }
        let base: String = cstr(&name).iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
        for (i, p) in parts.into_iter().enumerate() {
            let n = used.entry(base.clone()).or_insert(0);
            *n += 1;
            meshes.push((if *n == 1 && i == 0 { base.clone() } else { format!("{base}_{n}") }, p));
        }
    }
    let mat_name = |i: usize| format!("{}_{}", crate::export::color_id(looks[i].color), i);
    let mut editor = chunk(0x3D3E, &3u32.to_le_bytes());
    editor.extend(chunk(0x0100, &1.0f32.to_le_bytes()));
    for (i, l) in looks.iter().enumerate() {
        let mut b = chunk(0xA000, &cstr(&mat_name(i)));
        b.extend(rgb_chunk(0xA010, [l.color[0] * 0.3, l.color[1] * 0.3, l.color[2] * 0.3]));
        b.extend(rgb_chunk(0xA020, l.color));
        b.extend(rgb_chunk(0xA030, [0.5; 3]));
        if l.alpha < 1.0 {
            b.extend(chunk(0xA050, &chunk(0x0030, &(((1.0 - l.alpha) * 100.0).round() as u16).to_le_bytes())));
        }
        editor.extend(chunk(0xAFFF, &b));
    }
    let mut tris = 0;
    for (name, mesh) in &meshes {
        let mut verts = (mesh.pts.len() as u16).to_le_bytes().to_vec();
        for p in &mesh.pts {
            for c in p {
                verts.extend(c.to_le_bytes());
            }
        }
        let mut faces = (mesh.tris.len() as u16).to_le_bytes().to_vec();
        for t in &mesh.tris {
            for i in t {
                faces.extend((*i as u16).to_le_bytes());
            }
            faces.extend(0x0007u16.to_le_bytes()); // edge visibility flags
        }
        let mut by_mat: BTreeMap<usize, Vec<u16>> = BTreeMap::new();
        for (fi, mi) in mesh.mat.iter().enumerate() {
            by_mat.entry(*mi).or_default().push(fi as u16);
        }
        for (mi, fs) in &by_mat {
            let mut b = cstr(&mat_name(*mi));
            b.extend((fs.len() as u16).to_le_bytes());
            for f in fs {
                b.extend(f.to_le_bytes());
            }
            faces.extend(chunk(0x4130, &b));
        }
        // identity local axes with the origin at 0: x, y, z axes then the origin
        let mut matrix = vec![];
        for v in [1.0f32, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0] {
            matrix.extend(v.to_le_bytes());
        }
        let mut tri = chunk(0x4110, &verts);
        tri.extend(chunk(0x4120, &faces));
        tri.extend(chunk(0x4160, &matrix));
        let mut obj = cstr(name);
        obj.extend(chunk(0x4100, &tri));
        editor.extend(chunk(0x4000, &obj));
        tris += mesh.tris.len();
    }
    let mut main = chunk(0x0002, &3u32.to_le_bytes());
    main.extend(chunk(0x3D3D, &editor));
    let out = chunk(0x4D4D, &main);
    if out.len() > u32::MAX as usize {
        bail!("The model is too big for a 3DS file (4 GB).");
    }
    write_to(path, &out)?;
    Ok((tris, meshes.len(), notes))
}

// ---- USDZ -----------------------------------------------------------------------------------------------------

/// A USD prim name: letters, digits and underscores, not starting with a digit.
fn usd_name(s: &str) -> String {
    let mut o: String = s.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if o.is_empty() || o.as_bytes()[0].is_ascii_digit() {
        o.insert(0, '_');
    }
    o
}

/// The ASCII USD text: one Mesh per object and look, and one UsdPreviewSurface material per look. Z up, meters.
fn usda(m: &Model) -> Result<(String, usize)> {
    let mut looks: Vec<Look> = vec![];
    let mut body = String::new();
    let mut tri_count = 0;
    for (oi, (name, faces)) in objects(m).into_iter().enumerate() {
        let tris = triangles(m, &faces, &mut looks);
        let mut by_look: BTreeMap<usize, Vec<([DVec3; 3], usize)>> = BTreeMap::new();
        for t in tris {
            by_look.entry(t.1).or_default().push(t);
        }
        for (li, ts) in by_look {
            for (pi, p) in weld(&ts, usize::MAX).iter().enumerate() {
                let pts: Vec<String> = p.pts.iter().map(|q| format!("({}, {}, {})", q[0], q[1], q[2])).collect();
                let idx: Vec<String> = p.tris.iter().flat_map(|t| t.iter().map(|i| i.to_string())).collect();
                writeln!(
                    body,
                    "        def Mesh \"{}_{li}_{pi}\" (prepend apiSchemas = [\"MaterialBindingAPI\"])\n        {{\n            int[] faceVertexCounts = [{}]\n            int[] faceVertexIndices = [{}]\n            point3f[] points = [{}]\n            uniform token subdivisionScheme = \"none\"\n            uniform bool doubleSided = true\n            rel material:binding = </Root/Materials/M{li}>\n        }}",
                    usd_name(&format!("o{oi}_{name}")),
                    vec!["3"; p.tris.len()].join(", "),
                    idx.join(", "),
                    pts.join(", ")
                )?;
                tri_count += p.tris.len();
            }
        }
    }
    let mut s = String::from("#usda 1.0\n(\n    defaultPrim = \"Root\"\n    metersPerUnit = 1\n    upAxis = \"Z\"\n    doc = \"SketchCraft\"\n)\n\ndef Xform \"Root\"\n{\n    def Xform \"Geometry\"\n    {\n");
    s += &body;
    s += "    }\n\n    def Scope \"Materials\"\n    {\n";
    for (i, l) in looks.iter().enumerate() {
        writeln!(
            s,
            "        def Material \"M{i}\"\n        {{\n            token outputs:surface.connect = </Root/Materials/M{i}/Surface.outputs:surface>\n            def Shader \"Surface\"\n            {{\n                uniform token info:id = \"UsdPreviewSurface\"\n                color3f inputs:diffuseColor = ({}, {}, {})\n                float inputs:roughness = {}\n                float inputs:metallic = {}\n                float inputs:opacity = {}\n                token outputs:surface\n            }}\n        }}",
            l.color[0], l.color[1], l.color[2], l.rough, l.metal, l.alpha
        )?;
    }
    s += "    }\n}\n";
    Ok((s, tri_count))
}

/// USDZ: a zip with nothing compressed and every file's data starting on a 64-byte boundary, holding `model.usda`
/// (colors and finishes; no pictures).
pub fn write_usdz(m: &Model, path: &str) -> Result<usize> {
    let (text, tris) = usda(m)?;
    let mut buf = Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).with_alignment(64);
        z.start_file("model.usda", opts)?;
        z.write_all(text.as_bytes())?;
        z.finish()?;
    }
    write_to(path, &buf.into_inner())?;
    Ok(tris)
}
