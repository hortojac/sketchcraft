//! Export to Wavefront OBJ + MTL, which Blender, SketchUp-likes and most
//! renderers open. Faces are triangulated (OBJ can't express holes).
//! Textured faces carry UVs; their images go in `<name>_textures/`.

use crate::geom;
use crate::model::Model;
use anyhow::{Context as _, Result};
use std::fmt::Write as _;
use std::path::Path;

/// What an OBJ export wrote: the triangles, and the pictures that go with them.
#[derive(Debug, Default)]
pub struct ObjReport {
    pub triangles: usize,
    /// the `.mtl` file's name (beside the `.obj`)
    pub mtl: String,
    /// the folder of pictures (beside the `.obj`), when there are any
    pub textures_dir: Option<String>,
    /// how many picture files were written
    pub images: usize,
    /// materials whose picture couldn't be read, so their faces went out in the plain color
    pub skipped: Vec<String>,
}

pub fn write_obj(m: &Model, path: &str) -> Result<usize> {
    Ok(write_obj_report(m, path)?.triangles)
}

pub fn write_obj_report(m: &Model, path: &str) -> Result<ObjReport> {
    let p = Path::new(path);
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    let (mtl_path, tex_dir) = obj_siblings(p);
    let mtl_name = mtl_path.file_name().unwrap().to_string_lossy().to_string();
    let tex_dir_name = tex_dir.file_name().unwrap().to_string_lossy().to_string();

    // Materials are told apart by name, never by their rounded colour. Every model material gets an entry (plain at
    // first); the pictures of one are written when a face first uses it.
    let mut mats = Mtls { m, order: vec![], text: Default::default(), ids: Default::default(), taken: Default::default(), full: Default::default(), files: Default::default(), tex_dir, tex_dir_name: tex_dir_name.clone(), images: 0, skipped: vec![] };
    mats.add_raw("default", "newmtl default\nKd 0.95 0.94 0.91\n".into());
    for name in m.materials.keys() {
        mats.entry(name, false)?;
    }

    // one object per group / component placement, so Blender gets one object per house
    let mut objects: std::collections::BTreeMap<String, Vec<crate::components::WFace>> = Default::default();
    for f in m.world_faces() {
        let name = if let Some(i) = m.instances.get(&f.owner) {
            format!("{}_{}", i.name, f.owner)
        } else {
            f.group.and_then(|g| m.groups.get(&g)).map(|g| g.name.clone()).unwrap_or_else(|| "Ungrouped".into())
        };
        objects.entry(name).or_default().push(f);
    }
    // Two steps, so every core can have its share and the file is the same as one thread would write (#31):
    // 1. in order, each face's material (and picture) is found; files and material lines are written here;
    // 2. in chunks on every core, each face is triangulated; then the shared vertices are numbered in order.
    struct Item<'a> {
        object: usize,
        face: &'a crate::components::WFace,
        mtl: String,
        tex: Option<&'a crate::model::Texture>,
    }
    let names: Vec<&String> = objects.keys().collect();
    let mut items: Vec<Item> = Vec::new();
    for (oi, (_, faces)) in objects.iter().enumerate() {
        for f in faces {
            let known = f.material.as_deref().filter(|n| m.find_material(n).is_some());
            let (mtl, tex) = match known {
                Some(n) => {
                    let id = mats.entry(n, true)?;
                    (id, if mats.has_picture(n) { m.find_material(n).and_then(|x| x.texture.as_ref()) } else { None })
                }
                None => match f.color {
                    Some(c) => (mats.color_entry(c), None),
                    None => ("default".to_string(), None),
                },
            };
            items.push(Item { object: oi, face: f, mtl, tex });
        }
    }
    const OBJ_CHUNK: usize = 512;
    let tri_lists: Vec<Vec<Vec<[glam::DVec3; 3]>>> = crate::par::map_chunks(&items, OBJ_CHUNK, |_, its| its.iter().map(|it| geom::triangulate(&it.face.outer, &it.face.holes, it.face.normal)).collect());

    // vertices, texture corners and normals are numbered once each and reused across faces
    let (mut vs, mut vts, mut vns, mut body) = (String::new(), String::new(), String::new(), String::new());
    let mut vi: std::collections::HashMap<([i64; 3], [i32; 3]), usize> = Default::default();
    let mut ti: std::collections::HashMap<[i64; 2], usize> = Default::default();
    let mut ni: std::collections::HashMap<[i64; 3], usize> = Default::default();
    let quant = |p: glam::DVec3| [(p.x * WELD).round() as i64, (p.y * WELD).round() as i64, (p.z * WELD).round() as i64];
    let mut count = 0usize;
    let mut prev: Option<(usize, &str)> = None;
    for (gi, it) in items.iter().enumerate() {
        let tris = &tri_lists[gi / OBJ_CHUNK][gi % OBJ_CHUNK];
        if prev.map(|(o, _)| o) != Some(it.object) {
            writeln!(body, "o {}", obj_token(names[it.object]))?;
            prev = Some((it.object, ""));
        }
        if prev.map(|(_, u)| u) != Some(it.mtl.as_str()) {
            writeln!(body, "usemtl {}", it.mtl)?;
            prev = Some((it.object, it.mtl.as_str()));
        }
        let (f, n) = (it.face, it.face.normal);
        let nk = [(n.x * WELD).round() as i64, (n.y * WELD).round() as i64, (n.z * WELD).round() as i64];
        let next = ni.len() + 1;
        let n_idx = *ni.entry(nk).or_insert_with(|| {
            writeln!(vns, "vn {:.6} {:.6} {:.6}", n.x, n.y, n.z).ok();
            next
        });
        // vertex colours by corner position (a face with none writes plain vertices)
        let vcol: std::collections::HashMap<[i64; 3], [f32; 3]> = match &f.vcol {
            Some((o, h)) => f.outer.iter().zip(o).chain(f.holes.iter().zip(h).flat_map(|(r, c)| r.iter().zip(c))).map(|(p, c)| (quant(*p), [c[0], c[1], c[2]])).collect(),
            None => Default::default(),
        };
        let map = it.tex.map(|t| crate::texmap::FaceMap::of(t, f));
        for t in tris {
            let mut corner = [(0usize, 0usize); 3];
            for (k, p) in t.iter().enumerate() {
                let pk = quant(*p);
                let col = vcol.get(&pk).copied();
                let ck = col.map(|c| [(c[0] * 255.0).round() as i32, (c[1] * 255.0).round() as i32, (c[2] * 255.0).round() as i32]).unwrap_or([-1; 3]);
                let next = vi.len() + 1;
                let v_idx = *vi.entry((pk, ck)).or_insert_with(|| {
                    match col {
                        Some(c) => writeln!(vs, "v {:.6} {:.6} {:.6} {:.4} {:.4} {:.4}", p.x, p.y, p.z, c[0], c[1], c[2]).ok(),
                        None => writeln!(vs, "v {:.6} {:.6} {:.6}", p.x, p.y, p.z).ok(),
                    };
                    next
                });
                let t_idx = map.as_ref().map(|mp| {
                    let [u, v] = mp.uv(*p);
                    let next = ti.len() + 1;
                    *ti.entry([(u * 1e6).round() as i64, (v * 1e6).round() as i64]).or_insert_with(|| {
                        writeln!(vts, "vt {u:.6} {v:.6}").ok();
                        next
                    })
                });
                corner[k] = (v_idx, t_idx.unwrap_or(0));
            }
            count += 1;
            let c = |k: usize| if map.is_some() { format!("{}/{}/{n_idx}", corner[k].0, corner[k].1) } else { format!("{}//{n_idx}", corner[k].0) };
            writeln!(body, "f {} {} {}", c(0), c(1), c(2))?;
        }
    }
    let obj = format!("# SketchCraft export\nmtllib {mtl_name}\n{vs}{vts}{vns}{body}");
    crate::safety::write_output_atomic(p, obj)?;
    let images = mats.images;
    let (mtl, skipped) = mats.finish();
    crate::safety::write_output_atomic(&mtl_path, mtl)?;
    Ok(ObjReport { triangles: count, mtl: mtl_name, textures_dir: (images > 0).then_some(tex_dir_name), images, skipped })
}

/// Vertices closer than 1/WELD of a unit are one vertex in the OBJ.
const WELD: f64 = 1e5;

/// The `.mtl` being built: one entry per material by name, its pictures written beside the `.obj` the first time a face uses it.
struct Mtls<'a> {
    m: &'a Model,
    /// entry ids in the order they were first made
    order: Vec<String>,
    text: std::collections::HashMap<String, String>,
    /// material name (or `#rrggbb` colour id) -> entry id
    ids: std::collections::HashMap<String, String>,
    taken: std::collections::HashSet<String>,
    /// entries already written with their pictures
    full: std::collections::HashSet<String>,
    files: crate::texmap::FileNames,
    tex_dir: std::path::PathBuf,
    tex_dir_name: String,
    images: usize,
    skipped: Vec<String>,
}

impl Mtls<'_> {
    fn add_raw(&mut self, id: &str, text: String) {
        self.taken.insert(id.to_string());
        self.order.push(id.to_string());
        self.text.insert(id.to_string(), text);
    }

    /// A material of that colour and nothing else (a face painted without a named material).
    fn color_entry(&mut self, c: [f32; 3]) -> String {
        let key = format!("#{}", color_id(c));
        if let Some(id) = self.ids.get(&key) {
            return id.clone();
        }
        let id = self.unique(&color_id(c));
        self.ids.insert(key, id.clone());
        self.add_raw(&id, format!("newmtl {id}\nKd {} {} {}\n", c[0], c[1], c[2]));
        id
    }

    fn unique(&self, base: &str) -> String {
        let mut id = base.to_string();
        let mut k = 2;
        while self.taken.contains(&id) {
            id = format!("{base}_{k}");
            k += 1;
        }
        id
    }

    /// Whether this material's diffuse picture went out (a picture that can't be read leaves its faces plain).
    fn has_picture(&self, name: &str) -> bool {
        self.m.find_material(name).is_some_and(|x| x.texture.is_some()) && !self.skipped.iter().any(|s| s == name)
    }

    /// The entry id of a model material, made on first ask; `full` writes its pictures too.
    fn entry(&mut self, name: &str, full: bool) -> Result<String> {
        let id = match self.ids.get(name) {
            Some(id) => id.clone(),
            None => {
                let id = self.unique(&mat_id(name));
                self.ids.insert(name.to_string(), id.clone());
                self.add_raw(&id, String::new());
                id
            }
        };
        if self.full.contains(&id) || (!full && !self.text[&id].is_empty()) {
            return Ok(id);
        }
        let Some(mat) = self.m.find_material(name) else { return Ok(id) };
        let mut t = format!("newmtl {id}\nKd {} {} {}\n", mat.color[0], mat.color[1], mat.color[2]);
        // OBJ's `d` is opacity (1 solid); clear glass reads as mostly see-through even when its opacity is left at 1
        let d = if mat.glass == Some(true) { mat.opacity.min(0.25) } else { mat.opacity };
        if d < 1.0 {
            writeln!(t, "d {d}")?;
        }
        if mat.glass == Some(true) {
            writeln!(t, "Ni 1.5")?;
        }
        if let Some(r) = mat.roughness {
            writeln!(t, "Pr {r}")?;
        }
        if let Some(k) = mat.metalness {
            writeln!(t, "Pm {k}")?;
        }
        if full {
            self.full.insert(id.clone());
            let dir = self.tex_dir.clone();
            let dir_name = self.tex_dir_name.clone();
            let write = |this: &mut Self, label: &str, data: &str| -> Result<Option<String>> {
                let Ok((ext, bytes)) = crate::texmap::data_url_bytes(data) else { return Ok(None) };
                let file = this.files.name(label, ext);
                // a picture that can't be written fails the export: an .obj naming missing images is the "purple" model
                std::fs::create_dir_all(&dir).with_context(|| format!("can't make the textures folder {}", dir.display()))?;
                crate::safety::write_output(dir.join(&file), bytes).with_context(|| format!("can't write the picture {}", dir.join(&file).display()))?;
                this.images += 1;
                Ok(Some(format!("{dir_name}/{file}")))
            };
            if let Some(tex) = &mat.texture {
                match crate::texmap::bytes(tex) {
                    // a picture that can't be read: its faces go out in the plain color, and the reply says so
                    Err(_) => self.skipped.push(name.to_string()),
                    Ok(_) => {
                        if let Some(f) = write(self, name, &tex.data)? {
                            writeln!(t, "map_Kd {f}")?;
                        }
                    }
                }
            }
            if let Some(maps) = &mat.maps {
                if let Some(f) = maps.roughness.as_deref() {
                    if let Some(f) = write(self, &format!("{name} roughness"), f)? {
                        writeln!(t, "map_Pr {f}")?;
                    }
                }
                if let Some(f) = maps.metalness.as_deref() {
                    if let Some(f) = write(self, &format!("{name} metalness"), f)? {
                        writeln!(t, "map_Pm {f}")?;
                    }
                }
                if let Some(f) = maps.normal.as_deref() {
                    if let Some(f) = write(self, &format!("{name} normal"), f)? {
                        if maps.normal_strength == 1.0 {
                            writeln!(t, "norm {f}")?;
                        } else {
                            writeln!(t, "norm -bm {} {f}", maps.normal_strength)?;
                        }
                    }
                }
            }
        }
        self.text.insert(id.clone(), t);
        Ok(id)
    }

    fn finish(self) -> (String, Vec<String>) {
        let mut out = String::new();
        for id in &self.order {
            out.push_str(&self.text[id]);
            out.push('\n');
        }
        (out, self.skipped)
    }
}

/// The material file and the textures folder an OBJ export writes beside `path`.
/// Named after it, but with no spaces: `mtllib` and `map_Kd` take space-separated
/// arguments (`mtllib a.mtl b.mtl`), so "My House.mtl" reads as two files in
/// Blender's and other importers, and the model comes in untextured (#222).
pub fn obj_siblings(path: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "model".into());
    let safe: String = stem.chars().map(|c| if c.is_whitespace() || c.is_control() { '_' } else { c }).collect();
    (path.with_file_name(format!("{safe}.mtl")), path.with_file_name(format!("{safe}_textures")))
}

/// One OBJ token: no spaces or control characters, so a name from the model
/// can't start a new line (and a new directive) in the file.
fn obj_token(name: &str) -> String {
    name.chars().map(|c| if c.is_whitespace() || c.is_control() { '_' } else { c }).collect()
}

fn mat_id(name: &str) -> String {
    obj_token(&name.replace('#', "c_"))
}

/// Materials are named by color, so the same color from a component and
/// the main model share one material.
pub fn color_id(c: [f32; 3]) -> String {
    format!("c_{:02x}{:02x}{:02x}", (c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8)
}

/// What a glTF export is limited to: the named faces, the faces of the named groups (and groups inside them), and the
/// named placed components and those placed inside the named groups.
struct Keep {
    all: bool,
    faces: std::collections::BTreeSet<crate::model::Id>,
    groups: std::collections::BTreeSet<crate::model::Id>,
    instances: std::collections::BTreeSet<crate::model::Id>,
}

impl Keep {
    fn of(m: &Model, only: &[crate::model::Id]) -> Result<Keep> {
        let mut k = Keep { all: only.is_empty(), faces: Default::default(), groups: Default::default(), instances: Default::default() };
        if k.all {
            return Ok(k);
        }
        let kids = m.group_children();
        for id in only {
            if m.faces.contains_key(id) {
                k.faces.insert(*id);
            } else if m.groups.contains_key(id) {
                k.groups.extend(Model::subtree_in(&kids, *id));
            } else if m.instances.contains_key(id) {
                k.instances.insert(*id);
            } else {
                anyhow::bail!("{id} is not a face, a group or a component");
            }
        }
        for (id, i) in &m.instances {
            if i.parent.is_some_and(|p| k.groups.contains(&p)) {
                k.instances.insert(*id);
            }
        }
        Ok(k)
    }

    fn has(&self, f: &crate::components::WFace) -> bool {
        self.all || f.face.is_some_and(|x| self.faces.contains(&x)) || f.group.is_some_and(|g| self.groups.contains(&g)) || (f.face.is_none() && self.instances.contains(&f.owner))
    }
}

/// Binary glTF (.glb): one mesh, one primitive per color. Z-up model is
/// turned to glTF's Y-up. Opens in Blender, three.js, Unity, Unreal, macOS Quick Look.
pub fn write_glb(m: &Model, path: &str) -> Result<usize> {
    write_glb_only(m, path, &[])
}

/// `write_glb` for only what `only` names (groups, placed components and faces, and what is inside them); empty: all.
/// Something that isn't a face, a group or a component is refused.
pub fn write_glb_only(m: &Model, path: &str, only: &[crate::model::Id]) -> Result<usize> {
    write_gltf_only(m, path, only, false)
}

pub fn write_gltf_only(m: &Model, path: &str, only: &[crate::model::Id], embedded_json: bool) -> Result<usize> {
    use serde_json::json;
    let keep = Keep::of(m, only)?;
    // one primitive per color, or per textured material (with UVs)
    struct Prim<'a> {
        color: [f32; 3],
        tex: Option<(&'a str, &'a crate::model::Texture)>,
        /// the PBR set's roughness, metalness and normal pictures (they ride on the picture's UVs)
        maps: Option<&'a crate::model::PbrMaps>,
        /// the material's name (its PBR pictures are found by it)
        name: Option<&'a str>,
        /// 1 solid .. 0 clear (the material's opacity; glass is left to transmission)
        alpha: f32,
        /// roughness, metalness
        pbr: (f32, f32),
        /// clear glass, and how strongly it glows (0: not), as renders see it
        glass: bool,
        glow: f32,
        pos: Vec<[f32; 3]>,
        nor: Vec<[f32; 3]>,
        uv: Vec<[f32; 2]>,
        /// vertex colours (COLOR_0), one per position; written only when some face of the primitive has them
        vcol: Vec<[f32; 4]>,
        any_vcol: bool,
        /// the lightmap channel (TEXCOORD_1), one per position; written only when some face of the primitive has one
        uv2: Vec<[f32; 2]>,
        any_uv2: bool,
    }
    // The faces are turned into vertex arrays in chunks on every core (each chunk keeps its own primitives), and the
    // chunks are joined in order: a primitive's arrays come out in the order the faces are in, as one thread would write them (#31).
    let faces: Vec<crate::components::WFace> = m.world_faces().into_iter().filter(|f| keep.has(f)).collect();
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut mats) = (vec![], vec![], vec![]);
    let (mut images, mut textures) = (vec![], vec![]);
    let mut used: std::collections::BTreeSet<&str> = Default::default();
    let mut tris = 0usize;
    // pictures and materials already written, so a part of the model that looks the same shares them
    let mut picture_cache: std::collections::BTreeMap<String, usize> = Default::default();
    let mut mat_cache: std::collections::BTreeMap<String, usize> = Default::default();
    // The geometry of one part of the model as glTF primitives, made around `shift` (the origin, or an animated object's
    // centre, so that it turns and scales about itself); what it writes goes into the one shared buffer.
    let mut add_mesh = |faces: &[crate::components::WFace], shift: glam::DVec3| -> Vec<serde_json::Value> {
    let chunks = crate::par::map_chunks(faces, 256, |_, fs| {
        let mut by_key: std::collections::BTreeMap<String, Prim> = Default::default();
        let mut tris = 0usize;
        let unit_tile = crate::model::Texture { data: String::new(), width: 1.0, height: 1.0, project: None, origin: None };
        for f in fs {
            let c = f.color.unwrap_or([0.95, 0.94, 0.91]);
            let tex = crate::texmap::of_face(m, f);
            // the name as the model keeps it (the face's own copy doesn't live as long as the model)
            let mat = f.material.as_deref().and_then(|n| m.find_material(n).and_then(|mm| m.materials.get_key_value(n).or_else(|| m.definitions.values().find_map(|d| d.model.materials.get_key_value(n))).map(|(k, _)| (k.as_str(), mm))));
            // a PBR set counts with or without a base-colour picture
            let maps = mat.and_then(|(_, mm)| mm.maps.as_ref()).filter(|k| !k.is_empty());
            let pbr = mat.map(|(n, mm)| mm.pbr(n)).unwrap_or((0.85, 0.0));
            let (glass, glow) = f.material.as_deref().map(|n| crate::pt::looks(m, n)).unwrap_or((false, 0.0));
            // glass and lights are their own primitives (other models export exactly as before)
            let alpha = if glass { 1.0 } else { mat.map(|(_, mm)| mm.opacity).unwrap_or(1.0).clamp(0.0, 1.0) };
            let look = if glass { "|glass".to_string() } else if glow > 0.0 { format!("|glow{glow:.2}") } else if alpha < 1.0 { format!("|a{alpha:.3}") } else { String::new() };
            let key = match (tex, maps, mat) {
                (Some((name, _)), _, _) => format!("t:{name}|{:.2},{:.2}{look}", pbr.0, pbr.1),
                (None, Some(_), Some((name, _))) => format!("p:{name}|{:.2},{:.2}{look}", pbr.0, pbr.1),
                _ => format!("{}|{:.2},{:.2}{look}", color_id(c), pbr.0, pbr.1),
            };
            let e = by_key.entry(key).or_insert(Prim { color: c, tex, maps, name: mat.map(|(n, _)| n), alpha, pbr, glass, glow, pos: vec![], nor: vec![], uv: vec![], vcol: vec![], any_vcol: false, uv2: vec![], any_uv2: false });
            let n = f.normal;
            let ny = [n.x as f32, n.z as f32, -n.y as f32];
            // pictures with no base-colour picture are laid out as a one-metre tile
            let map = match tex {
                Some((_, t)) => Some(crate::texmap::FaceMap::of(t, f)),
                None if maps.is_some() => Some(crate::texmap::FaceMap::of(&unit_tile, f)),
                None => None,
            };
            let vc = crate::vertex_paint::CornerColors::of(f);
            e.any_vcol |= vc.any();
            let lm = crate::texmap::Lightmap::of(f);
            e.any_uv2 |= lm.any();
            for t in geom::triangulate(&f.outer, &f.holes, n) {
                for p in t {
                    // glTF images start at the top
                    let [lu, lv] = lm.at(p);
                    e.uv2.push([lu, 1.0 - lv]);
                    let q = p - shift;
                    e.pos.push([q.x as f32, q.z as f32, -q.y as f32]);
                    e.nor.push(ny);
                    e.vcol.push(vc.at(p));
                    if let Some(mp) = &map {
                        // glTF images start at the top
                        let [u, v] = mp.uv(p);
                        e.uv.push([u as f32, (1.0 - v) as f32]);
                    }
                }
                tris += 1;
            }
        }
        (by_key, tris)
    });
    let mut by_key: std::collections::BTreeMap<String, Prim> = Default::default();
    let mut part_tris = 0;
    for (chunk, n) in chunks {
        part_tris += n;
        for (key, mut p) in chunk {
            match by_key.entry(key) {
                std::collections::btree_map::Entry::Vacant(v) => {
                    v.insert(p);
                }
                std::collections::btree_map::Entry::Occupied(mut o) => {
                    let e = o.get_mut();
                    e.pos.append(&mut p.pos);
                    e.nor.append(&mut p.nor);
                    e.uv.append(&mut p.uv);
                    e.vcol.append(&mut p.vcol);
                    e.uv2.append(&mut p.uv2);
                    e.any_vcol |= p.any_vcol;
                    e.any_uv2 |= p.any_uv2;
                }
            }
        }
    }
    let mut prims = vec![];
    for (_, pr) in by_key.iter() {
        let c = &pr.color;
        // Weld identical vertices (same position, normal, picture and vertex colours, bit for bit): the triangles keep their
        // order, so winding and normals are as they were; the first of each kind in face order is the one kept (#31).
        let mut seen: std::collections::HashMap<[u32; 14], u32> = Default::default();
        let mut first: Vec<usize> = Vec::new();
        let mut index: Vec<u32> = Vec::with_capacity(pr.pos.len());
        for i in 0..pr.pos.len() {
            let mut k = [0u32; 14];
            for j in 0..3 {
                k[j] = pr.pos[i][j].to_bits();
                k[3 + j] = pr.nor[i][j].to_bits();
            }
            if let Some(t) = pr.uv.get(i) {
                k[6] = t[0].to_bits();
                k[7] = t[1].to_bits();
            }
            for j in 0..4 {
                k[8 + j] = pr.vcol[i][j].to_bits();
            }
            k[12] = pr.uv2[i][0].to_bits();
            k[13] = pr.uv2[i][1].to_bits();
            let next = first.len() as u32;
            let id = *seen.entry(k).or_insert_with(|| {
                first.push(i);
                next
            });
            index.push(id);
        }
        let pos: Vec<[f32; 3]> = first.iter().map(|&i| pr.pos[i]).collect();
        let nor: Vec<[f32; 3]> = first.iter().map(|&i| pr.nor[i]).collect();
        let uv: Vec<[f32; 2]> = if pr.uv.is_empty() { vec![] } else { first.iter().map(|&i| pr.uv[i]).collect() };
        let vcol: Vec<[f32; 4]> = first.iter().map(|&i| pr.vcol[i]).collect();
        let uv2: Vec<[f32; 2]> = first.iter().map(|&i| pr.uv2[i]).collect();
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        for (arr, is_pos) in [(&pos, true), (&nor, false)] {
            let off = bin.len();
            for v in arr {
                for x in v {
                    bin.extend_from_slice(&x.to_le_bytes());
                }
            }
            views.push(json!({"buffer": 0, "byteOffset": off, "byteLength": arr.len() * 12, "target": 34962}));
            let mut acc = json!({"bufferView": views.len() - 1, "componentType": 5126, "count": arr.len(), "type": "VEC3"});
            if is_pos {
                acc["min"] = json!(lo);
                acc["max"] = json!(hi);
            }
            accessors.push(acc);
        }
        let mut attrs = json!({"POSITION": accessors.len() - 2, "NORMAL": accessors.len() - 1});
        let alpha = pr.alpha;
        let mut mat = json!({"pbrMetallicRoughness": {"baseColorFactor": [c[0], c[1], c[2], alpha], "metallicFactor": pr.pbr.1, "roughnessFactor": pr.pbr.0}, "doubleSided": false});
        if alpha < 1.0 {
            mat["alphaMode"] = json!("BLEND");
            mat["doubleSided"] = json!(true);
        }
        if pr.glass {
            // clear glass: Blender, three.js and other glTF readers see through it
            mat["pbrMetallicRoughness"]["roughnessFactor"] = json!(0.02);
            mat["pbrMetallicRoughness"]["metallicFactor"] = json!(0.0);
            mat["extensions"] = json!({"KHR_materials_transmission": {"transmissionFactor": 1.0}, "KHR_materials_ior": {"ior": 1.5}});
            mat["doubleSided"] = json!(true);
            used.insert("KHR_materials_transmission");
            used.insert("KHR_materials_ior");
        } else if pr.glow > 0.0 {
            mat["emissiveFactor"] = json!([c[0], c[1], c[2]]);
            mat["extensions"] = json!({"KHR_materials_emissive_strength": {"emissiveStrength": pr.glow}});
            used.insert("KHR_materials_emissive_strength");
        }
        if pr.any_vcol {
            // vertex colours: glTF multiplies COLOR_0 with the material's base colour (and its picture)
            let off = bin.len();
            for v in &vcol {
                for x in v {
                    bin.extend_from_slice(&x.to_le_bytes());
                }
            }
            views.push(json!({"buffer": 0, "byteOffset": off, "byteLength": vcol.len() * 16, "target": 34962}));
            accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5126, "count": vcol.len(), "type": "VEC4"}));
            attrs["COLOR_0"] = json!(accessors.len() - 1);
            if vcol.iter().any(|c| c[3] < 1.0) {
                mat["alphaMode"] = json!("BLEND");
            }
        }
        if pr.any_uv2 {
            let off = bin.len();
            for v in &uv2 {
                for x in v {
                    bin.extend_from_slice(&x.to_le_bytes());
                }
            }
            views.push(json!({"buffer": 0, "byteOffset": off, "byteLength": uv2.len() * 8, "target": 34962}));
            accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5126, "count": uv2.len(), "type": "VEC2"}));
            attrs["TEXCOORD_1"] = json!(accessors.len() - 1);
        }
        if !uv.is_empty() {
            let off = bin.len();
            for v in &uv {
                for x in v {
                    bin.extend_from_slice(&x.to_le_bytes());
                }
            }
            views.push(json!({"buffer": 0, "byteOffset": off, "byteLength": uv.len() * 8, "target": 34962}));
            accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5126, "count": uv.len(), "type": "VEC2"}));
            attrs["TEXCOORD_0"] = json!(accessors.len() - 1);
        }
        // the triangles: every three indices
        let off = bin.len();
        for i in &index {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        views.push(json!({"buffer": 0, "byteOffset": off, "byteLength": index.len() * 4, "target": 34963}));
        accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5125, "count": index.len(), "type": "SCALAR"}));
        let indices = accessors.len() - 1;
        // the pictures follow (each is written once, however many parts of the model use it)
        let mut add_picture = |bin: &mut Vec<u8>, bytes: Vec<u8>, mime: &str, what: String| -> usize {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            bytes.hash(&mut h);
            let key = format!("{what}|{}|{:x}", bytes.len(), h.finish());
            if let Some(&t) = picture_cache.get(&key) {
                return t;
            }
            while bin.len() % 4 != 0 {
                bin.push(0);
            }
            let off = bin.len();
            bin.extend_from_slice(&bytes);
            views.push(json!({"buffer": 0, "byteOffset": off, "byteLength": bytes.len()}));
            images.push(json!({"bufferView": views.len() - 1, "mimeType": mime, "name": what}));
            textures.push(json!({"source": images.len() - 1, "sampler": 0}));
            picture_cache.insert(key, textures.len() - 1);
            textures.len() - 1
        };
        if let Some((name, t)) = pr.tex {
            if let Ok((ext, data)) = crate::texmap::bytes(t) {
                let ti = add_picture(&mut bin, data, if ext == "jpg" { "image/jpeg" } else { "image/png" }, name.to_string());
                // the image shows as it is (not tinted by the material color)
                mat["pbrMetallicRoughness"]["baseColorFactor"] = json!([1.0, 1.0, 1.0, alpha]);
                mat["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": ti});
                mat["name"] = json!(name);
            }
        }
        // the PBR set rides on the UVs, with or without a base-colour picture
        if let (Some(maps), Some(name)) = (pr.maps, pr.name) {
            // a roughness or metalness picture is multiplied by the material's own number (none: 1)
            let own = m.find_material(name);
            if maps.roughness.is_some() || maps.metalness.is_some() {
                if let Ok(png) = crate::texmap::pack_metal_rough(maps) {
                    let ti = add_picture(&mut bin, png, "image/png", format!("{name} roughness-metalness"));
                    mat["pbrMetallicRoughness"]["metallicRoughnessTexture"] = json!({"index": ti});
                    if maps.roughness.is_some() {
                        mat["pbrMetallicRoughness"]["roughnessFactor"] = json!(own.and_then(|x| x.roughness).unwrap_or(1.0));
                    }
                    if maps.metalness.is_some() {
                        mat["pbrMetallicRoughness"]["metallicFactor"] = json!(own.and_then(|x| x.metalness).unwrap_or(1.0));
                    }
                }
            }
            if let Some(n) = maps.normal.as_deref() {
                if let Ok(img) = crate::texmap::decode_capped(n) {
                    let mut png = Vec::new();
                    if img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_ok() {
                        let ti = add_picture(&mut bin, png, "image/png", format!("{name} normal"));
                        mat["normalTexture"] = json!({"index": ti, "scale": maps.normal_strength});
                    }
                }
            }
            if mat.get("name").is_none() {
                mat["name"] = json!(name);
            }
        }
        // the same look on another part of the model is one material
        let mkey = mat.to_string();
        let mi = *mat_cache.entry(mkey).or_insert_with(|| {
            mats.push(mat);
            mats.len() - 1
        });
        prims.push(json!({"attributes": attrs, "indices": indices, "mode": 4, "material": mi}));
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
    }
    tris += part_tris;
    prims
    };
    // no animation: one node per group and per placed component (as the OBJ export's objects are), each with its own mesh
    let plan = crate::anim::glb_plan(m).filter(|_| !m.anim.tracks.is_empty());
    let mut nodes_json: Vec<serde_json::Value> = vec![];
    let mut meshes_json: Vec<serde_json::Value> = vec![];
    let mut scene_nodes: Vec<usize> = vec![];
    let mut animations_json: Vec<serde_json::Value> = vec![];
    let mut node_index: std::collections::BTreeMap<crate::model::Id, usize> = Default::default();
    let mut imported = Vec::new();
    match &plan {
        None => {
            let mut objects: std::collections::BTreeMap<(String, crate::model::Id), Vec<crate::components::WFace>> = Default::default();
            for f in faces {
                let (name, id) = if let Some(i) = m.instances.get(&f.owner) {
                    (format!("{}_{}", i.name, f.owner), f.owner)
                } else {
                    match f.group.and_then(|g| m.groups.get(&g).map(|x| (x.name.clone(), g))) {
                        Some(x) => x,
                        None => ("Ungrouped".to_string(), 0),
                    }
                };
                objects.entry((name, id)).or_default().push(f);
            }
            for ((name, id), part) in objects {
                if let Some(i) = m.instances.get(&id) {
                    if let Some(d) = m.definitions.get(&i.def) {
                        if let Some(motion) = &d.model.gltf_motion {
                            imported.push(motion.place(&d.model, i, &mut nodes_json, &mut scene_nodes, &mut meshes_json,
                                |fs| {
                                    // Imported colors are sRGB in the editor, linear in glTF.
                                    for f in fs.iter_mut() {
                                        f.color = f.color.map(|c| c.map(crate::pt::srgb_to_linear));
                                    }
                                    add_mesh(fs, glam::DVec3::ZERO)
                                })?);
                            continue;
                        }
                    }
                }
                let prims = add_mesh(&part, glam::DVec3::ZERO);
                if prims.is_empty() {
                    continue;
                }
                meshes_json.push(json!({"primitives": prims}));
                nodes_json.push(json!({"mesh": meshes_json.len() - 1, "name": name}));
                scene_nodes.push(nodes_json.len() - 1);
            }
        }
        Some(plan) => {
            if faces.iter().any(|f| m.instances.get(&f.owner).and_then(|i| m.definitions.get(&i.def)).is_some_and(|d| d.model.gltf_motion.is_some())) {
                anyhow::bail!("Exporting SketchCraft object tracks together with imported glTF clips would lose animation. Export them separately.");
            }
            let animated: std::collections::BTreeSet<crate::model::Id> = plan.nodes.iter().map(|n| n.id).collect();
            // the faces of each animated object, less what is inside the animated objects within it; the rest stay put
            let mut mine: std::collections::BTreeMap<Option<crate::model::Id>, Vec<crate::components::WFace>> = Default::default();
            for f in faces {
                let owner = if f.face.is_none() { Some(f.owner) } else { f.group };
                let mut at = owner;
                let mut found = None;
                for _ in 0..64 {
                    let Some(x) = at else { break };
                    if animated.contains(&x) {
                        found = Some(x);
                        break;
                    }
                    at = if m.groups.contains_key(&x) { m.groups[&x].parent } else { m.instances.get(&x).and_then(|i| i.parent) };
                }
                mine.entry(found).or_default().push(f);
            }
            // the still part: node 0, as before
            let still = mine.remove(&None).unwrap_or_default();
            if !still.is_empty() {
                let prims = add_mesh(&still, glam::DVec3::ZERO);
                meshes_json.push(json!({"primitives": prims}));
                nodes_json.push(json!({"mesh": meshes_json.len() - 1, "name": "SketchCraft model"}));
                scene_nodes.push(nodes_json.len() - 1);
            }
            for n in &plan.nodes {
                let part = mine.remove(&Some(n.id)).unwrap_or_default();
                let mut node = json!({"name": if n.name.is_empty() { format!("Animated {}", n.id) } else { n.name.clone() }, "translation": n.rest});
                if !part.is_empty() {
                    let prims = add_mesh(&part, n.pivot);
                    meshes_json.push(json!({"primitives": prims}));
                    node["mesh"] = json!(meshes_json.len() - 1);
                }
                nodes_json.push(node);
                let at = nodes_json.len() - 1;
                node_index.insert(n.id, at);
                match n.parent.and_then(|p| node_index.get(&p)) {
                    Some(&pi) => {
                        let list = nodes_json[pi].as_object_mut().unwrap().entry("children").or_insert_with(|| json!([]));
                        list.as_array_mut().unwrap().push(json!(at));
                    }
                    None => scene_nodes.push(at),
                }
            }
            // the animation is written once the mesh data is (below), after the last of it has gone into the buffer
        }
    }
    // Each sampler gets a float accessor, with bounds for its time input.
    let f32s = |bin: &mut Vec<u8>, views: &mut Vec<serde_json::Value>, accessors: &mut Vec<serde_json::Value>, data: &[f32], kind: &str, width: usize, bounds: Option<(Vec<f32>, Vec<f32>)>| -> usize {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let off = bin.len();
        for x in data {
            bin.extend_from_slice(&x.to_le_bytes());
        }
        views.push(json!({"buffer": 0, "byteOffset": off, "byteLength": data.len() * 4}));
        let mut acc = json!({"bufferView": views.len() - 1, "componentType": 5126, "count": data.len() / width, "type": kind});
        if let Some((lo, hi)) = bounds {
            acc["min"] = json!(lo);
            acc["max"] = json!(hi);
        }
        accessors.push(acc);
        accessors.len() - 1
    };
    let mut remaining = crate::anim::MAX_GLB_SAMPLES;
    for placement in imported {
        placement.write(&mut animations_json, &mut remaining, |data, kind, width, bounds|
            f32s(&mut bin, &mut views, &mut accessors, data, kind, width, bounds))?;
    }
    if let Some(plan) = &plan {
        let last = *plan.times.last().unwrap_or(&0.0);
        let input = f32s(&mut bin, &mut views, &mut accessors, &plan.times, "SCALAR", 1, Some((vec![0.0], vec![last])));
        let (mut samplers, mut channels) = (vec![], vec![]);
        for n in &plan.nodes {
            let target = node_index[&n.id];
            let t: Vec<f32> = n.samples.iter().flat_map(|s| s.0).collect();
            let r: Vec<f32> = n.samples.iter().flat_map(|s| s.1).collect();
            let sc: Vec<f32> = n.samples.iter().flat_map(|s| s.2).collect();
            for (path, data, kind, width) in [("translation", t, "VEC3", 3), ("rotation", r, "VEC4", 4), ("scale", sc, "VEC3", 3)] {
                let out = f32s(&mut bin, &mut views, &mut accessors, &data, kind, width, None);
                samplers.push(json!({"input": input, "output": out, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": target, "path": path}}));
            }
        }
        animations_json.push(json!({"name": "SketchCraft animation", "samplers": samplers, "channels": channels}));
    }
    // the saved views (scenes) as cameras, each on its own node; Z-up turned to Y-up like the geometry
    let mut cameras_json: Vec<serde_json::Value> = vec![];
    if keep.all {
        for v in &m.views {
            let y = |p: [f64; 3]| glam::DVec3::new(p[0], p[2], -p[1]);
            let (eye, target) = (y(v.eye), y(v.target));
            let fwd = target - eye;
            if !(fwd.length() > 1e-9) || !eye.is_finite() || !v.fov.is_finite() || v.fov <= 0.0 || v.fov >= 179.0 {
                continue;
            }
            let fwd = fwd.normalize();
            // a camera looks down -Z with +Y up; straight up or down needs another "up" to turn about
            let up = if fwd.y.abs() > 0.999 { glam::DVec3::NEG_Z } else { glam::DVec3::Y };
            let right = fwd.cross(up).normalize();
            let top = right.cross(fwd);
            let q = glam::DQuat::from_mat3(&glam::DMat3::from_cols(right, top, -fwd)).normalize();
            cameras_json.push(json!({"type": "perspective", "name": v.name, "perspective": {"yfov": v.fov.to_radians(), "znear": 0.01}}));
            nodes_json.push(json!({"camera": cameras_json.len() - 1, "name": v.name, "translation": [eye.x, eye.y, eye.z], "rotation": [q.x, q.y, q.z, q.w]}));
            scene_nodes.push(nodes_json.len() - 1);
        }
    }
    let doc = json!({
        "asset": {"version": "2.0", "generator": "SketchCraft"},
        "scene": 0,
        "scenes": [{"nodes": scene_nodes}],
        "nodes": nodes_json,
        "meshes": meshes_json,
        "materials": mats,
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}],
    });
    let mut doc = doc;
    // glTF wants no empty lists (an empty model has no meshes, materials or buffer)
    for key in ["nodes", "meshes", "materials", "accessors", "bufferViews"] {
        if doc[key].as_array().is_some_and(|a| a.is_empty()) {
            doc.as_object_mut().unwrap().remove(key);
        }
    }
    if bin.is_empty() {
        doc.as_object_mut().unwrap().remove("buffers");
    }
    if !cameras_json.is_empty() {
        doc["cameras"] = json!(cameras_json);
    }
    if !animations_json.is_empty() {
        doc["animations"] = json!(animations_json);
    }
    if !used.is_empty() {
        doc["extensionsUsed"] = json!(used);
    }
    if !images.is_empty() {
        doc["images"] = json!(images);
        doc["textures"] = json!(textures);
        // repeat, smooth
        doc["samplers"] = json!([{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}]);
    }
    if embedded_json {
        use base64::Engine as _;
        if !bin.is_empty() {
            doc["buffers"][0]["uri"] = json!(format!("data:application/octet-stream;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bin)));
        }
        if let Some(dir) = Path::new(path).parent() { std::fs::create_dir_all(dir).ok(); }
        crate::safety::write_output_atomic(path, serde_json::to_vec(&doc)?)?;
        return Ok(tris);
    }
    let mut js = serde_json::to_vec(&doc)?;
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + js.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    if let Some(dir) = Path::new(path).parent() {
        std::fs::create_dir_all(dir).ok();
    }
    crate::safety::write_output_atomic(path, out)?;
    Ok(tris)
}

/// Binary STL for 3D printing (meters; most slicers want mm, so pass scale 1000).
pub fn write_stl(m: &Model, path: &str, scale: f64) -> Result<usize> {
    // each chunk of faces becomes its own run of 50-byte records on any core; the runs are joined in order (#31)
    let faces = m.world_faces();
    let parts: Vec<(usize, Vec<u8>)> = crate::par::map_chunks(&faces, 1024, |_, fs| {
        let mut bytes = Vec::new();
        let mut n_tris = 0usize;
        for f in fs {
            let n = f.normal;
            for t in geom::triangulate(&f.outer, &f.holes, n) {
                let v = t.map(|p| [(p.x * scale) as f32, (p.y * scale) as f32, (p.z * scale) as f32]);
                let nn = [n.x as f32, n.y as f32, n.z as f32];
                for x in nn.iter().chain(v.iter().flatten()) {
                    bytes.extend_from_slice(&x.to_le_bytes());
                }
                bytes.extend_from_slice(&0u16.to_le_bytes());
                n_tris += 1;
            }
        }
        (n_tris, bytes)
    });
    let total: usize = parts.iter().map(|p| p.0).sum();
    let mut out = vec![0u8; 80];
    let header = b"SketchCraft binary STL";
    out[..header.len()].copy_from_slice(header);
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.reserve(total * 50);
    for (_, bytes) in &parts {
        out.extend_from_slice(bytes);
    }
    if let Some(dir) = Path::new(path).parent() {
        std::fs::create_dir_all(dir).ok();
    }
    crate::safety::write_output_atomic(path, out)?;
    Ok(total)
}
