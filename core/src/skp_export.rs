//! Write a fresh VFF archive. Format references: our skp_vff reader, testup-2
//! fixtures and the public record tables in hew3d/skpwright, SKP_FORMAT §16.
//! No external converter, SDK, or template model is needed.
use crate::model::{Id, Material, Model};
use anyhow::{ensure, Context, Result};
use glam::{DMat4, DVec3};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Write};

const INCH: f64 = 0.0254;
type Bytes = Vec<u8>;

// Each nested record has a little-endian tag and a byte count.
#[derive(Default)]
struct Records(Bytes);
impl Records {
    fn put(&mut self, tag: u16, value: impl AsRef<[u8]>) {
        let b = value.as_ref();
        self.0.extend(tag.to_le_bytes());
        self.0.extend((b.len() as u32).to_le_bytes());
        self.0.extend(b);
    }
    fn id(&mut self, tag: u16, id: u32) {
        self.put(tag, compact(id));
    }
    fn numbers(&mut self, tag: u16, values: &[f64]) {
        self.put(tag, values.iter().flat_map(|v| v.to_le_bytes()).collect::<Bytes>());
    }
    fn wrap(mut self, tags: &[u16]) -> Self {
        for &tag in tags.iter().rev() {
            let mut outer = Records::default();
            outer.put(tag, self.0);
            self = outer;
        }
        self
    }
    fn append(&mut self, other: Self) {
        self.0.extend(other.0);
    }
}
fn compact(id: u32) -> Bytes {
    id.to_le_bytes()[..(32 - id.leading_zeros()).div_ceil(8).max(1) as usize].to_vec()
}
fn append_id(list: &mut Bytes, id: u32) {
    let bytes = compact(id);
    list.push(bytes.len() as u8);
    list.extend(bytes);
}
fn id_list(ids: impl Iterator<Item = u32>) -> Bytes {
    let mut list = Bytes::new();
    for id in ids {
        append_id(&mut list, id);
    }
    list
}
fn base(id: u32, attrs: Records) -> Records {
    let mut b = Records::default();
    if id != 0 {
        b.id(0x5de, id);
    }
    b.append(attrs);
    b.wrap(&[0x5dc])
}
fn drawing(id: u32, flags: u8, material: Option<u32>, layer: Option<u32>, attrs: Records) -> Records {
    let mut b = base(id, attrs);
    if let Some(m) = material {
        b.id(0x7d1, m);
    }
    if let Some(l) = layer {
        b.id(0x7d2, l);
    }
    b.put(0x7d3, [flags]);
    b.wrap(&[0x7d0])
}

#[derive(Default)]
struct Document<'a> {
    next: u32,
    scene_ids: HashMap<Id, u32>,
    seed: u128,
    files: Vec<(String, Bytes)>,
    layers: BTreeMap<String, u32>,
    paints: BTreeMap<String, u32>,
    textures: BTreeMap<String, &'a crate::model::Texture>,
    folders: HashSet<String>,
    materials: Records,
    definitions: Records,
}
impl Document<'_> {
    fn alloc(&mut self) -> u32 {
        self.next += 1;
        self.next
    }
    fn guid(&mut self) -> [u8; 16] {
        // Unique within this save, including definitions with identical names.
        self.seed = self.seed.wrapping_add(1);
        let mut g = self.seed.wrapping_mul(0x9e3779b97f4a7c15d1b54a32d192ed03).to_le_bytes();
        g[6] = (g[6] & 15) | 64;
        g[8] = (g[8] & 63) | 128;
        g
    }
    fn paint(&mut self, name: &str, m: &Material, owned: bool) -> Result<(u32, Records)> {
        let id = self.alloc();
        let mut folder: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || " -_".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .take(80)
            .collect();
        if folder.trim().is_empty() {
            folder = format!("Paint{id}");
        }
        while !self.folders.insert(folder.to_lowercase()) {
            folder.push_str(&format!("_{id}"));
        }
        let mut rec = base(id, Records::default());
        rec.put(0x32cc, &folder);
        rec.put(0x32ca, [owned as u8]);
        rec.put(0x32cb, []);
        let [r, g, b] = m.color.map(|v| (v * 255.).round() as u8);
        let opacity = m.solidity(name);
        let mut texture = String::new();
        if let Some(t) = &m.texture {
            let (ext, data) = crate::texmap::bytes(t)?;
            ensure!(
                t.width > 0. && t.height > 0. && !data.is_empty(),
                "Invalid texture size for {name}"
            );
            if ext == "jpg" {
                rec.put(0x32cd, 90u32.to_le_bytes());
            }
            self.files.push((format!("materials/{folder}/image.{ext}"), data));
            texture = format!(
                r#"<mat:texture textureFilename="image.{ext}" xScale="{}" yScale="{}" avgColor="{}"><mat:images><mat:image id="1" path="./image.{ext}" file_name="image.{ext}"/></mat:images></mat:texture>"#,
                t.width / INCH,
                t.height / INCH,
                u32::from_le_bytes([r, g, b, 255])
            );
        }
        let kind = u8::from(m.texture.is_some());
        let ns = "http://sketchup.google.com/schemas/sketchup/1.0/material";
        let name = quick_xml::escape::escape(name);
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><materialDocument xmlns="{ns}" xmlns:mat="{ns}"><mat:material name="{name}" type="{kind}" workflow="0" colorRed="{r}" colorGreen="{g}" colorBlue="{b}" colorizeType="0" trans="{opacity}" useTrans="{}" hasTexture="{kind}">{texture}</mat:material></materialDocument>"#,
            u8::from(opacity < 1.)
        );
        self.files
            .push((format!("materials/{folder}/material.xml"), xml.into_bytes()));
        Ok((id, rec.wrap(&[0x32c8])))
    }
    fn layers(&mut self, m: &Model) -> Result<Records> {
        let mut list = Records::default();
        for (name, visible) in std::iter::once(("Layer0", true)).chain(
            m.tags
                .iter()
                .filter(|(n, _)| n.as_str() != "Layer0")
                .map(|(n, &v)| (n.as_str(), v)),
        ) {
            let id = self.alloc();
            self.layers.insert(name.into(), id);
            let mut l = base(id, Records::default());
            l.put(0x3c8d, name);
            l.put(0x3c8e, [u8::from(!visible)]);
            let mat = Material {
                color: m.tag_colors.get(name).copied().unwrap_or([0.8; 3]),
                ..Default::default()
            };
            l.append(self.paint(&format!("Layer_{name}"), &mat, true)?.1.wrap(&[0x3c8f]));
            l.put(0x3c90, [0; 4]);
            list.append(l.wrap(&[0x3c8c]));
        }
        let mut table = list.wrap(&[0x3a99]);
        table.id(0x3a9a, self.layers["Layer0"]);
        let mut folder = Records::default();
        for tag in [0x3e81, 0x3e83, 0x3e84] {
            folder.put(tag, []);
        }
        for tag in [0x3e82, 0x3e85] {
            folder.put(tag, [0]);
        }
        table.append(folder.wrap(&[0x3a9b, 0x3e80]));
        Ok(table.wrap(&[0x1f8, 0x3a98]))
    }
}

// An entity collection owns its own topology, even where groups touch.
#[derive(Default)]
struct Entities {
    points: HashMap<Id, u32>,
    segments: HashMap<(Id, Id), (u32, Id)>,
    vertices: Records,
    edges: Records,
    faces: Records,
    groups: Records,
    components: Records,
    order: Bytes,
}
impl Entities {
    fn push_id(&mut self, id: u32) {
        append_id(&mut self.order, id);
    }
    fn point(&mut self, doc: &mut Document, m: &Model, key: Id) -> Result<u32> {
        if let Some(&id) = self.points.get(&key) {
            return Ok(id);
        }
        let p = m.vertices.get(&key).context("Missing SKP vertex")?.p / INCH;
        ensure!(p.is_finite(), "Non-finite vertex");
        let id = doc.alloc();
        let mut v = base(id, Records::default());
        v.numbers(0x9c5, &p.to_array());
        self.vertices.append(v.wrap(&[0x9c4]));
        self.points.insert(key, id);
        Ok(id)
    }
    fn segment(&mut self, doc: &mut Document, m: &Model, a: Id, b: Id, flags: u8) -> Result<(u32, bool)> {
        let key = (a.min(b), a.max(b));
        if let Some(&(id, start)) = self.segments.get(&key) {
            return Ok((id, start == a));
        }
        ensure!(a != b, "Zero length edge");
        let id = doc.alloc();
        let mut edge = drawing(id, flags, None, None, Records::default());
        edge.id(0xbb9, self.point(doc, m, a)?);
        edge.id(0xbba, self.point(doc, m, b)?);
        self.edges.append(edge.wrap(&[0xbb8]));
        self.segments.insert(key, (id, a));
        self.push_id(id);
        Ok((id, true))
    }
    fn face(&mut self, doc: &mut Document, m: &Model, key: Id) -> Result<u32> {
        let f = &m.faces[&key];
        ensure!(f.outer.len() >= 3, "Incomplete face {key}");
        let n = m.normal(key);
        ensure!(n.is_normalized(), "Degenerate face {key}");
        let mut attrs = Records::default();
        let mut paint = None;
        if let Some(name) = &f.material {
            paint = doc.paints.get(name).copied();
            if let Some(&tex) = doc.textures.get(name) {
                attrs = placement(mapping(m, f, n, tex)?);
            }
        }
        let id = doc.alloc();
        let mut face = drawing(id, 6 | u8::from(f.hidden), paint, None, attrs);
        face.numbers(0xdad, &[n.x, n.y, n.z, -n.dot(m.p(f.outer[0])) / INCH]);
        let mut loops = Records::default();
        for (i, ring) in std::iter::once(&f.outer).chain(&f.holes).enumerate() {
            ensure!(ring.len() >= 3, "Incomplete loop on face {key}");
            let mut indices = ring.clone();
            if i > 0 && crate::geom::newell(&m.pts(ring)).dot(n) > 0. {
                indices.reverse();
            }
            let mut uses = Records::default();
            // Each use ends at this corner. SKP's flag selects the start
            // vertex of the stored edge as that corner when set.
            let mut prev = *indices.last().unwrap();
            for &v in &indices {
                let (eid, forward) = self.segment(doc, m, v, prev, 6)?;
                let mut item = Records::default();
                item.id(0xfa1, eid);
                item.put(0xfa2, [u8::from(forward)]);
                uses.append(item.wrap(&[0xfa0]));
                prev = v;
            }
            loops.append(uses.wrap(&[0x1194, 0x1195]));
        }
        face.append(loops.wrap(&[0xdae]));
        self.faces.append(face.wrap(&[0xdac]));
        self.push_id(id);
        Ok(id)
    }
    fn place(
        &mut self,
        doc: &mut Document,
        def: u32,
        name: &str,
        t: DMat4,
        tag: Option<&str>,
        flags: u8,
        group: bool,
    ) -> Result<u32> {
        ensure!(t.is_finite(), "Invalid component transform");
        let id = doc.alloc();
        let layer = tag.and_then(|s| doc.layers.get(s).copied());
        let mut item = drawing(id, flags, None, layer, Records::default());
        item.put(0x1965, name);
        let mut values = Vec::with_capacity(13);
        for i in 0..3 {
            values.extend(t.row(i).truncate().to_array());
        }
        values.extend((t.w_axis.truncate() / INCH).to_array());
        values.push(1.);
        item.numbers(0x1966, &values);
        item.id(0x1967, def);
        item.put(0x1968, doc.guid());
        if group {
            self.groups.append(item.wrap(&[0x1d4c, 0x1964]));
        } else {
            self.components.append(item.wrap(&[0x1964]));
        }
        self.push_id(id);
        Ok(id)
    }
    fn finish(self, id: u32) -> Records {
        let mut body = drawing(id, 6, None, None, Records::default());
        for (tag, pool) in [
            (0x1389, self.vertices),
            (0x138a, self.edges),
            (0x138b, self.faces),
            (0x138c, self.components),
            (0x138d, self.groups),
        ] {
            if !pool.0.is_empty() {
                body.put(tag, pool.0);
            }
        }
        body.put(0x139e, []);
        body.put(0x138e, self.order);
        body.append(Records::default().wrap(&[0x139b, 0x639f, 0x63a0]));
        body.wrap(&[0x1388])
    }
}

// Fit an affine map from the face plane to image inches, then store its
// inverse. Non-affine corner UVs fall back to the material placement.
struct Mapping {
    matrix: Option<glam::DMat3>,
    fallback: bool,
}
fn mapping(m: &Model, f: &crate::model::Face, n: DVec3, t: &crate::model::Texture) -> Result<Mapping> {
    use glam::DMat3;
    let y = if n.z.abs() == 1. {
        DVec3::Y
    } else {
        (DVec3::Z - n * n.z).normalize()
    };
    let x = y.cross(n);
    let p = m.p(f.outer[0]);
    let origin = n * n.dot(p);
    let map = crate::texmap::Mapping::of_place(t, f.tex.as_ref(), n);
    let uv = |q: DVec3| {
        let [u, v] = map.uv(q);
        DVec3::new(u * t.width / INCH, v * t.height / INCH, 1.)
    };
    let o = uv(origin);
    let mut to_image = DMat3::from_cols(uv(origin + x * INCH) - o, uv(origin + y * INCH) - o, o);
    let mut fallback = f.uv.is_some();
    if let Some(coords) = f.uv.as_ref().filter(|c| c.fits(f)) {
        let local = |i: usize| {
            let q = m.p(f.outer[i]) / INCH;
            DVec3::new(x.dot(q), y.dot(q), 1.)
        };
        let image = |i: usize| {
            let [u, v] = coords.outer[i];
            DVec3::new(u as f64 * t.width / INCH, v as f64 * t.height / INCH, 1.)
        };
        for i in 2..f.outer.len() {
            let a = DMat3::from_cols(local(0), local(1), local(i));
            if a.determinant().abs() < 1e-10 {
                continue;
            }
            let fit = DMat3::from_cols(image(0), image(1), image(i)) * a.inverse();
            if fit.determinant().abs() > 1e-12
                && (0..f.outer.len()).all(|j| (fit * local(j) - image(j)).length() < 1e-4)
            {
                to_image = fit;
                fallback = f.holes.iter().zip(&coords.holes).any(|(ring, uvs)| {
                    ring.iter().zip(uvs).any(|(&v, &[u, w])| {
                        let q = m.p(v) / INCH;
                        let predicted = fit * DVec3::new(x.dot(q), y.dot(q), 1.);
                        (predicted - DVec3::new(u as f64 * t.width / INCH, w as f64 * t.height / INCH, 1.)).length()
                            >= 1e-4
                    })
                });
            }
            break;
        }
    }
    if to_image.determinant().abs() < 1e-12 {
        return Ok(Mapping {
            matrix: None,
            fallback: true,
        });
    }
    let matrix = to_image.inverse();
    ensure!(matrix.is_finite(), "Invalid face texture placement");
    Ok(Mapping {
        matrix: Some(matrix),
        fallback,
    })
}

fn placement(mapping: Mapping) -> Records {
    let Some(matrix) = mapping.matrix else {
        return Records::default();
    };
    let mut attrs = Records::default();
    attrs.put(0x2714, [0; 4]);
    attrs.numbers(0x2715, &matrix.to_cols_array());
    attrs.numbers(0x2716, &[0.; 3]);
    attrs.put(0x2717, []);
    attrs.wrap(&[0x5dd, 0x36b1, 0x36b2, 0x2710, 0x2711, 0x2713])
}

fn behavior() -> Records {
    let mut b = Records::default();
    for tag in [0x1b59, 0x1b5a] {
        b.put(tag, [0; 4]);
    }
    for tag in 0x1b5b..=0x1b5e {
        b.put(tag, [0]);
    }
    b.wrap(&[0x1b58])
}
impl Document<'_> {
    fn define(&mut self, body: Records, name: &str, group: bool) {
        let mut def = body;
        def.put(0x157d, self.guid());
        def.put(0x157e, name);
        def.put(0x157f, []);
        def.put(0x1580, []);
        def.put(0x1582, [0]);
        def.put(0x1583, u32::from(group).to_le_bytes());
        def.put(0x1581, [0; 4]);
        def.append(behavior());
        self.definitions.append(def.wrap(&[0x157c]));
    }

    // Groups have a unique definition per placement. Components, including
    // nested components, reference the same persistent definition id.
    fn scene(&mut self, m: &Model, id: u32, defs: &BTreeMap<Id, u32>) -> Result<Records> {
        let mut buckets: BTreeMap<Option<Id>, Entities> = BTreeMap::new();
        let mut groups = BTreeMap::new();
        for &key in m.groups.keys() {
            groups.insert(key, self.alloc());
        }
        let remember = id == 0 && m.views.iter().any(|v| v.hidden.is_some() || v.only.is_some());
        for (&key, e) in &m.edges {
            let flags = 6 | u8::from(e.hidden) | if e.soft { 24 } else { 0 };
            let (pid, _) = buckets.entry(e.group).or_default().segment(self, m, e.a, e.b, flags)?;
            if remember {
                self.scene_ids.insert(key, pid);
            }
        }
        for (&key, f) in &m.faces {
            let pid = buckets.entry(f.group).or_default().face(self, m, key)?;
            if remember {
                self.scene_ids.insert(key, pid);
            }
        }
        for (&key, i) in &m.instances {
            let def = *defs.get(&i.def).context("Missing component definition")?;
            let pid = buckets.entry(i.parent).or_default().place(
                self,
                def,
                &i.name,
                i.transform,
                i.tag.as_deref(),
                6 | u8::from(i.hidden),
                false,
            )?;
            if remember {
                self.scene_ids.insert(key, pid);
            }
        }
        for (&key, g) in &m.groups {
            let flags = 6 | u8::from(g.hidden) | if g.locked { 32 } else { 0 };
            let pid = buckets.entry(g.parent).or_default().place(
                self,
                groups[&key],
                &g.name,
                DMat4::IDENTITY,
                g.tag.as_deref(),
                flags,
                true,
            )?;
            if remember {
                self.scene_ids.insert(key, pid);
            }
        }
        for (key, gid) in groups {
            self.define(
                buckets.remove(&Some(key)).unwrap_or_default().finish(gid),
                &format!("Group#{gid}"),
                true,
            );
        }
        let scene = buckets.remove(&None).unwrap_or_default().finish(id);
        ensure!(buckets.is_empty(), "Missing group in SketchUp export");
        Ok(scene)
    }

    fn pages(&mut self, m: &Model) -> Result<Records> {
        let mut pages = Records::default();
        for v in &m.views {
            let Some((eye, target)) = scene_camera(v) else { continue };
            let mut info = base(self.alloc(), Records::default());
            info.put(0x6f55, &v.name);
            info.put(0x6f56, []);
            let mut page = info.wrap(&[0x6f54]);
            // A selection is a live rule in SketchCraft. Freeze it using the same
            // ancestor, descendant and face-edge rules as showing the scene.
            let only = v
                .only
                .as_ref()
                .filter(|ids| ids.iter().any(|id| self.scene_ids.contains_key(id)));
            let mut flags = 1u32; // camera
            if only.is_some() || v.hidden.is_some() {
                flags |= 16 | 128 | 256; // legacy visibility, geometry, objects
            }
            if v.tags.is_some() {
                flags |= 32;
            }
            page.put(0x7149, flags.to_le_bytes());
            let parallel = v
                .style
                .as_ref()
                .and_then(|s| s.get("parallel"))
                .and_then(|p| p.as_bool())
                .unwrap_or(false);
            page.append(camera_record(eye, target, v.fov, parallel).wrap(&[0x714a]));
            // An empty record restores visibility. An absent one leaves it alone.
            if let Some(ids) = only {
                let hidden = m
                    .only_visibility(ids)
                    .into_iter()
                    .flatten()
                    .filter_map(|(id, hide)| hide.then_some(id));
                page.put(
                    0x714b,
                    id_list(hidden.filter_map(|id| self.scene_ids.get(&id).copied())),
                );
            } else if let Some(ids) = &v.hidden {
                page.put(
                    0x714b,
                    id_list(ids.iter().filter_map(|id| self.scene_ids.get(id).copied())),
                );
            }
            if let Some(tags) = &v.tags {
                let hidden = m.tags.iter().filter_map(|(name, current)| {
                    (name != "Layer0" && !tags.get(name).unwrap_or(current)).then(|| self.layers[name])
                });
                page.put(0x7150, id_list(hidden));
                page.put(0x7159, []);
            }
            page.put(0x7152, [1]);
            page.put(0x7153, &v.name);
            page.numbers(0x7154, &[-1.]);
            page.numbers(0x7155, &[-1.]);
            page.put(0x715c, []);
            page.put(0x7157, [0]);
            ensure!(
                pages.0.len() + page.0.len() < 128 * 1024 * 1024,
                "SKP scene data exceeds 128 MiB"
            );
            pages.append(page.wrap(&[0x7148]));
        }
        Ok(if pages.0.is_empty() {
            pages
        } else {
            pages.wrap(&[0x207, 0x6d60, 0x6d61])
        })
    }

    fn archive(self, model: Records, meta: Records) -> Result<Bytes> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut checks = [Bytes::new(), Bytes::new()];
        for (i, (path, data)) in self
            .files
            .into_iter()
            .chain([("model.dat".into(), model.0), ("meta/meta.dat".into(), meta.0)])
            .enumerate()
        {
            ensure!(data.len() < u32::MAX as usize, "SKP entry too large");
            zip.start_file(path, opts)?;
            zip.write_all(&data)?;
            // VFF stores the CRC of a table of adjusted entry CRCs,
            // even-numbered entries first, followed by the odd ones.
            let crc = crc32fast::hash(&data);
            let word = if i % 2 == 0 { !crc } else { crc.wrapping_sub(42) };
            checks[i % 2].extend(word.to_le_bytes());
        }
        let mut file = Vec::new();
        for s in ["SketchUp Model", "{26.2.0}"] {
            file.extend([255, 254, 255, s.len() as u8]);
            file.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        }
        file.extend(b"VFF\x08\0\x01\0\x11\0");
        file.extend(crc32fast::hash(&checks.concat()).to_le_bytes());
        file.append(&mut zip.finish()?.into_inner());
        Ok(file)
    }
}

fn camera(m: &Model) -> Records {
    let (lo, hi) = m.world_bounds().unwrap_or((DVec3::ZERO, DVec3::ONE));
    let center = (lo + hi) * 0.5 / INCH;
    let direction = DVec3::new(1., -1., 0.8).normalize();
    let distance = (hi - lo).length().max(0.1) * 2. / INCH;
    camera_record(center + direction * distance, center, 35., false).wrap(&[0x1fa])
}

fn scene_camera(v: &crate::model::View) -> Option<(DVec3, DVec3)> {
    let eye = DVec3::from(v.eye) / INCH;
    let target = DVec3::from(v.target) / INCH;
    let sane = |p: DVec3| p.is_finite() && p.abs().max_element() < 1e7;
    (sane(eye) && sane(target) && eye.distance(target) > 1e-6 && (1.0..=170.0).contains(&v.fov))
        .then_some((eye, target))
}

fn camera_record(eye: DVec3, center: DVec3, fov: f64, parallel: bool) -> Records {
    let distance = eye.distance(center);
    let direction = (eye - center).normalize();
    let up = (DVec3::Z - direction * direction.z).try_normalize().unwrap_or(DVec3::Y);
    let height = if parallel {
        2. * distance * (0.5 * fov.to_radians()).tan()
    } else {
        distance
    };
    let mut c = Records::default();
    c.numbers(0x34bd, &eye.to_array());
    c.numbers(0x34be, &center.to_array());
    c.numbers(0x34bf, &up.to_array());
    c.put(0x34c2, [u8::from(!parallel)]);
    for (tag, value) in [
        (0x34c0, 1.),
        (0x34c1, 1000.),
        (0x34c3, height),
        (0x34c4, fov),
        (0x34c5, 0.),
    ] {
        c.numbers(tag, &[value]);
    }
    c.wrap(&[0x34bc])
}

pub(crate) fn encode(m: &Model) -> Result<Bytes> {
    validate(m)?;
    let now = crate::clock::system_now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let mut doc = Document {
        seed: now.as_nanos(),
        ..Default::default()
    };
    let layers = doc.layers(m)?;
    let mut defs = BTreeMap::new();
    let mut names = std::collections::BTreeSet::new();
    for (&key, d) in &m.definitions {
        defs.insert(key, doc.alloc());
        names.extend(d.model.faces.values().filter_map(|f| f.material.as_ref()));
    }
    names.extend(m.faces.values().filter_map(|f| f.material.as_ref()));
    for name in names {
        let mat = m.find_material(name).context("Missing face material")?;
        let (id, rec) = doc.paint(name, mat, false)?;
        doc.materials.append(rec);
        doc.paints.insert(name.clone(), id);
        if let Some(t) = &mat.texture {
            doc.textures.insert(name.clone(), t);
        }
    }
    for (&key, d) in &m.definitions {
        let body = doc.scene(&d.model, defs[&key], &defs)?;
        doc.define(body, &d.name, false);
    }
    let root = doc.scene(m, 0, &defs)?;
    let pages = doc.pages(m)?;
    let mut next = Records::default();
    next.id(0x3e9, doc.next + 1);
    let mut model = next.wrap(&[0x1f5, 0x3e8]);
    model.append(camera(m));
    model.append(std::mem::take(&mut doc.materials).wrap(&[0x1f7, 0x30d4, 0x30d5]));
    model.append(layers);
    model.append(std::mem::take(&mut doc.definitions).wrap(&[0x1f9, 0x1770, 0x1771]));
    model.append(root.wrap(&[0x1f6]));
    model.append(pages);
    model.append(behavior().wrap(&[0x20e]));
    model.put(0x20c, [1]);
    let mut meta = Records::default();
    meta.put(0x75, "26.2.0");
    for (tag, value) in [(0x76, 26u16), (0x77, 1), (0x73, 1), (0x74, 17)] {
        meta.put(tag, value.to_le_bytes());
    }
    meta.put(0x66, doc.guid());
    doc.archive(model.wrap(&[0x1f4]), meta.wrap(&[0x64]))
}

fn validate(m: &Model) -> Result<()> {
    m.check_sane()?;
    ensure!(
        !m.faces.is_empty() || !m.edges.is_empty() || !m.instances.is_empty(),
        "There is no geometry to export to SketchUp."
    );
    Ok(())
}

// Count stored objects once per definition, regardless of how many times
// it is placed. Only emit nonzero counts. No model text or plugin payloads
// cross the command boundary.
type Counts = BTreeMap<&'static str, usize>;
#[derive(Default, serde::Serialize)]
pub(crate) struct Report {
    geometry: Counts,
    changed: Counts,
    omitted: Counts,
}
fn count(bucket: &mut Counts, kind: &'static str, n: usize) {
    if n != 0 {
        *bucket.entry(kind).or_default() += n;
    }
}

pub(crate) fn report(root: &Model) -> Result<Report> {
    use crate::model::Annotation;
    validate(root)?;
    let mut report = Report::default();
    let Report {
        geometry,
        changed,
        omitted,
    } = &mut report;
    let mut used = HashSet::new();
    for m in std::iter::once(root).chain(root.definitions.values().map(|d| d.model.as_ref())) {
        for g in m.groups.values() {
            if let Some(r) = &g.recipe {
                count(geometry, r.part.kind(), 1);
            }
            count(omitted, "axes", g.axes.is_some() as usize);
            count(omitted, "cut", g.cut.is_some() as usize);
        }
        let curves: HashSet<_> = m.edges.values().filter_map(|e| e.curve).collect();
        count(geometry, "curves", curves.len());
        count(omitted, "seams", m.edges.values().filter(|e| e.seam).count());
        count(geometry, "subdivision", m.cages.len());
        count(omitted, "styles", (!m.drafting.is_empty()) as usize);
        count(
            omitted,
            "edgeStyles",
            m.edges.values().filter(|e| e.draft.is_some()).count(),
        );
        count(omitted, "cut", (!m.cut_stock.is_default()) as usize);
        for d in m.definitions.values() {
            count(omitted, "cut", d.cut.is_some() as usize);
            count(omitted, "options", (d.cuts || d.face_me) as usize);
            count(omitted, "attributes", d.attrs.len());
        }
        for i in m.instances.values() {
            count(omitted, "attributes", i.attrs.len());
        }
        for (&id, f) in &m.faces {
            count(omitted, "vertexColors", f.vcol.is_some() as usize);
            count(omitted, "lightmap", f.uv2.is_some() as usize);
            let Some(name) = &f.material else {
                count(omitted, "uv", f.uv.is_some() as usize);
                continue;
            };
            let mat = root.find_material(name).context("Missing face material")?;
            if used.insert(name) {
                let advanced = mat.maps.is_some()
                    || mat.roughness.is_some()
                    || mat.metalness.is_some()
                    || mat.emission.is_some()
                    || mat.glass.is_some();
                count(omitted, "finish", advanced as usize);
            }
            if let Some(t) = &mat.texture {
                if f.uv.is_some() || t.project.is_some() || f.tex.is_some() {
                    count(changed, "uv", mapping(m, f, m.normal(id), t)?.fallback as usize);
                }
            } else if f.uv.is_some() {
                count(omitted, "uv", 1);
            }
        }
        for a in &m.annotations {
            count(
                omitted,
                match a {
                    Annotation::Dimension { .. } => "dimensions",
                    Annotation::Text { .. } => "text",
                    Annotation::Swing { .. } => "swings",
                },
                1,
            );
        }
        for v in &m.views {
            if !std::ptr::eq(m, root) || scene_camera(v).is_none() {
                count(omitted, "scenes", 1);
                continue;
            }
            let style = v
                .style
                .as_ref()
                .is_some_and(|s| s.as_object().is_none_or(|o| o.keys().any(|k| k != "parallel")));
            count(omitted, "sceneStyles", style as usize);
            count(omitted, "scenePhotos", v.photo.is_some() as usize);
            count(omitted, "sceneCuts", v.section.is_some() as usize);
        }
        count(omitted, "guides", m.guides.len());
        count(omitted, "sections", m.sections.len());
        count(omitted, "animation", (!m.anim.is_empty()) as usize);
        count(omitted, "clips", m.timeline.clips.len());
        count(omitted, "clouds", m.clouds.len());
        count(omitted, "sheets", m.sheets.len());
        count(omitted, "plugins", m.plugin_data.len());
        count(omitted, "environment", m.environment.is_some() as usize);
        count(omitted, "hdri", m.hdri.is_some() as usize);
        count(omitted, "location", m.location.is_some() as usize);
        count(omitted, "axes", m.axes.is_some() as usize);
        count(omitted, "ifc", m.classes.len());
        count(omitted, "lockedTags", m.locked_tags.len());
        count(
            omitted,
            "photo",
            (!m.photo_points.is_empty() || !m.photo_edges.is_empty() || !m.photo_guides.is_empty()) as usize,
        );
    }
    count(
        omitted,
        "unused",
        root.materials.keys().filter(|name| !used.contains(*name)).count(),
    );
    count(omitted, "units", (!root.units.is_empty() && root.units != "m") as usize);
    Ok(report)
}
