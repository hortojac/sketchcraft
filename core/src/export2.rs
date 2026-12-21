//! More ways out: Collada (.dae, what SketchUp itself writes for other 3D
//! apps), 3D DXF (3DFACEs, millimeters, one layer per object) and PDF (a
//! rendered view on a landscape A4 sheet with a title line).

use crate::components::WFace;
use crate::geom;
use crate::model::Model;
use anyhow::Result;
use glam::DVec3;
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub(crate) const DEFAULT: [f32; 3] = [0.95, 0.94, 0.91];

/// Faces by object (group name, component placement, or "Ungrouped").
pub(crate) fn objects(m: &Model) -> BTreeMap<String, Vec<WFace>> {
    let mut out: BTreeMap<String, Vec<WFace>> = BTreeMap::new();
    for f in m.world_faces() {
        let name = if let Some(i) = m.instances.get(&f.owner) {
            format!("{} {}", i.name, f.owner)
        } else {
            f.group.and_then(|g| m.groups.get(&g)).map(|g| format!("{} {}", g.name, f.group.unwrap())).unwrap_or_else(|| "Ungrouped".into())
        };
        out.entry(name).or_default().push(f);
    }
    out
}

pub(crate) fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Percent-encode one path segment for a URI (RFC 3986 unreserved bytes stay; a space becomes %20).
fn uri_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// What a material looks like to Collada: base colour, roughness, metalness and how solid it is.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Look {
    pub(crate) color: [f32; 3],
    pub(crate) rough: f32,
    pub(crate) metal: f32,
    pub(crate) alpha: f32,
}

impl Look {
    /// A face's look: its material's finish and solidity (glass included); matte and solid with none.
    pub(crate) fn of(m: &Model, f: &WFace, color: [f32; 3]) -> Look {
        let mat = f.material.as_deref().and_then(|n| m.find_material(n).map(|mm| (n, mm)));
        let (rough, metal) = mat.map(|(n, mm)| mm.pbr(n)).unwrap_or((0.85, 0.0));
        let alpha = mat.map(|(n, mm)| mm.solidity(n)).unwrap_or(1.0);
        Look { color, rough, metal, alpha }
    }

    /// The shading element: `<lambert>` for matte, `<phong>` (shininess from roughness, specular tinted by metalness)
    /// for glossy or metal, with `<transparency>` when it is see-through. `diffuse` is the diffuse child's inner XML.
    fn shading(&self, diffuse: &str) -> String {
        let phong = self.metal > 0.0 || self.rough < 0.5;
        let tail = if self.alpha < 1.0 {
            format!("<transparent opaque=\"A_ONE\"><color>1 1 1 1</color></transparent><transparency><float>{}</float></transparency>", self.alpha)
        } else {
            String::new()
        };
        if !phong {
            return format!("<lambert><diffuse>{diffuse}</diffuse>{tail}</lambert>");
        }
        let (c, m) = (self.color, self.metal);
        let spec = [0, 1, 2].map(|k| 0.04 * (1.0 - m) + c[k] * m);
        let shine = ((1.0 - self.rough).powi(2) * 128.0).max(1.0);
        format!("<phong><diffuse>{diffuse}</diffuse><specular><color>{} {} {} 1</color></specular><shininess><float>{shine}</float></shininess>{tail}</phong>", spec[0], spec[1], spec[2])
    }
}

pub(crate) fn write_to(path: &str, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(dir).ok();
    }
    crate::safety::write_output_atomic(path, bytes)?;
    Ok(())
}

/// Collada 1.4.1, Z up, meters: one geometry per object, one material per color.
pub fn write_dae(m: &Model, path: &str) -> Result<usize> {
    let objs = objects(m);
    let mut colors: Vec<Look> = vec![Look { color: DEFAULT, rough: 0.85, metal: 0.0, alpha: 1.0 }];
    let look_of = |f: &WFace| Look::of(m, f, f.color.unwrap_or(DEFAULT));
    // textured materials come after the colors: (material name, image file)
    let mut texs: Vec<(String, String)> = vec![];
    let mut tex_looks: Vec<Look> = vec![];
    let mut tex_files = crate::texmap::FileNames::default();
    let p = std::path::Path::new(path);
    let tex_dir = format!("{}_textures", p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "model".into()));
    for fs in objs.values() {
        for f in fs {
            if let Some((name, t)) = crate::texmap::of_face(m, f) {
                if !texs.iter().any(|(n, _)| n == name) {
                    if let Ok((ext, data)) = crate::texmap::bytes(t) {
                        let file = tex_files.name(name, ext);
                        let dir = p.with_file_name(&tex_dir);
                        std::fs::create_dir_all(&dir)?;
                        crate::safety::write_output(dir.join(&file), data)?;
                        texs.push((name.to_string(), file));
                        tex_looks.push(Look::of(m, f, [1.0; 3]));
                    }
                }
                continue;
            }
            let c = look_of(f);
            if !colors.contains(&c) {
                colors.push(c);
            }
        }
    }
    let tex_index = |f: &WFace| crate::texmap::of_face(m, f).and_then(|(n, _)| texs.iter().position(|(x, _)| x == n)).map(|i| colors.len() + i);
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<COLLADA xmlns=\"http://www.collada.org/2005/11/COLLADASchema\" version=\"1.4.1\">\n");
    s += "<asset><contributor><authoring_tool>SketchCraft</authoring_tool></contributor><unit name=\"meter\" meter=\"1\"/><up_axis>Z_UP</up_axis></asset>\n";
    if !texs.is_empty() {
        s += "<library_images>\n";
        for (i, (_, file)) in texs.iter().enumerate() {
            writeln!(s, "<image id=\"img{i}\"><init_from>{}/{}</init_from></image>", xml(&uri_segment(&tex_dir)), xml(&uri_segment(file)))?;
        }
        s += "</library_images>\n";
    }
    s += "<library_effects>\n";
    for (i, c) in colors.iter().enumerate() {
        writeln!(s, "<effect id=\"e{i}\"><profile_COMMON><technique sid=\"common\">{}</technique></profile_COMMON></effect>", c.shading(&format!("<color>{} {} {} 1</color>", c.color[0], c.color[1], c.color[2])))?;
    }
    for i in 0..texs.len() {
        let k = colors.len() + i;
        writeln!(s, "<effect id=\"e{k}\"><profile_COMMON><newparam sid=\"s{i}\"><surface type=\"2D\"><init_from>img{i}</init_from></surface></newparam><newparam sid=\"p{i}\"><sampler2D><source>s{i}</source></sampler2D></newparam><technique sid=\"common\">{}</technique></profile_COMMON></effect>", tex_looks[i].shading(&format!("<texture texture=\"p{i}\" texcoord=\"UVSET0\"/>")))?;
    }
    s += "</library_effects>\n<library_materials>\n";
    for i in 0..colors.len() {
        writeln!(s, "<material id=\"m{i}\" name=\"{}\"><instance_effect url=\"#e{i}\"/></material>", crate::export::color_id(colors[i].color))?;
    }
    for (i, (name, _)) in texs.iter().enumerate() {
        let k = colors.len() + i;
        writeln!(s, "<material id=\"m{k}\" name=\"{}\"><instance_effect url=\"#e{k}\"/></material>", xml(name))?;
    }
    s += "</library_materials>\n<library_geometries>\n";
    let mut tris = 0;
    let mut nodes = String::new();
    for (gi, (name, faces)) in objs.iter().enumerate() {
        let mut pos: Vec<f64> = Vec::new();
        let mut uvs: Vec<f64> = Vec::new();
        let mut nor: Vec<f64> = Vec::new();
        let mut by_mat: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for f in faces {
            let ti = tex_index(f);
            let mi = ti.unwrap_or_else(|| colors.iter().position(|c| *c == look_of(f)).unwrap_or(0));
            let map = crate::texmap::of_face(m, f).map(|(_, t)| crate::texmap::FaceMap::of(t, f));
            for t in geom::triangulate(&f.outer, &f.holes, f.normal) {
                let base = pos.len() / 3;
                for p in t {
                    pos.extend([p.x, p.y, p.z]);
                    nor.extend([f.normal.x, f.normal.y, f.normal.z]);
                    uvs.extend(map.as_ref().map(|mp| mp.uv(p)).unwrap_or([0.0, 0.0]));
                }
                by_mat.entry(mi).or_default().extend([base, base + 1, base + 2]);
                tris += 1;
            }
        }
        let n = pos.len();
        writeln!(s, "<geometry id=\"g{gi}\" name=\"{}\"><mesh>", xml(name))?;
        writeln!(
            s,
            "<source id=\"g{gi}-p\"><float_array id=\"g{gi}-pa\" count=\"{n}\">{}</float_array><technique_common><accessor source=\"#g{gi}-pa\" count=\"{}\" stride=\"3\"><param name=\"X\" type=\"float\"/><param name=\"Y\" type=\"float\"/><param name=\"Z\" type=\"float\"/></accessor></technique_common></source>",
            pos.iter().map(|v| format!("{v:.6}")).collect::<Vec<_>>().join(" "),
            n / 3
        )?;
        // one normal per vertex, parallel to the positions (so the same index serves both)
        writeln!(
            s,
            "<source id=\"g{gi}-n\"><float_array id=\"g{gi}-na\" count=\"{n}\">{}</float_array><technique_common><accessor source=\"#g{gi}-na\" count=\"{}\" stride=\"3\"><param name=\"X\" type=\"float\"/><param name=\"Y\" type=\"float\"/><param name=\"Z\" type=\"float\"/></accessor></technique_common></source>",
            nor.iter().map(|v| format!("{v:.6}")).collect::<Vec<_>>().join(" "),
            n / 3
        )?;
        let textured = by_mat.keys().any(|k| *k >= colors.len());
        if textured {
            writeln!(
                s,
                "<source id=\"g{gi}-t\"><float_array id=\"g{gi}-ta\" count=\"{}\">{}</float_array><technique_common><accessor source=\"#g{gi}-ta\" count=\"{}\" stride=\"2\"><param name=\"S\" type=\"float\"/><param name=\"T\" type=\"float\"/></accessor></technique_common></source>",
                uvs.len(),
                uvs.iter().map(|v| format!("{v:.6}")).collect::<Vec<_>>().join(" "),
                uvs.len() / 2
            )?;
        }
        writeln!(s, "<vertices id=\"g{gi}-v\"><input semantic=\"POSITION\" source=\"#g{gi}-p\"/></vertices>")?;
        for (mi, idx) in &by_mat {
            let tc = if *mi >= colors.len() { format!("<input semantic=\"TEXCOORD\" source=\"#g{gi}-t\" offset=\"0\" set=\"0\"/>") } else { String::new() };
            writeln!(
                s,
                "<triangles material=\"m{mi}\" count=\"{}\"><input semantic=\"VERTEX\" source=\"#g{gi}-v\" offset=\"0\"/><input semantic=\"NORMAL\" source=\"#g{gi}-n\" offset=\"0\"/>{tc}<p>{}</p></triangles>",
                idx.len() / 3,
                idx.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(" ")
            )?;
        }
        s += "</mesh></geometry>\n";
        let binds: String = by_mat
            .keys()
            .map(|mi| {
                if *mi >= colors.len() {
                    format!("<instance_material symbol=\"m{mi}\" target=\"#m{mi}\"><bind_vertex_input semantic=\"UVSET0\" input_semantic=\"TEXCOORD\" input_set=\"0\"/></instance_material>")
                } else {
                    format!("<instance_material symbol=\"m{mi}\" target=\"#m{mi}\"/>")
                }
            })
            .collect();
        writeln!(nodes, "<node id=\"n{gi}\" name=\"{}\"><instance_geometry url=\"#g{gi}\"><bind_material><technique_common>{binds}</technique_common></bind_material></instance_geometry></node>", xml(name))?;
    }
    s += "</library_geometries>\n<library_visual_scenes><visual_scene id=\"scene\" name=\"SketchCraft\">\n";
    s += &nodes;
    s += "</visual_scene></library_visual_scenes>\n<scene><instance_visual_scene url=\"#scene\"/></scene>\n</COLLADA>\n";
    write_to(path, s.as_bytes())?;
    Ok(tris)
}

/// One DXF layer per object. DXF layer names ignore case and allow few characters, so two objects can sanitize to the
/// same name; later ones get a `_2`, `_3`... suffix. Returns the table (starting with "0") and each object's layer.
fn dxf_layers<'a>(names: impl Iterator<Item = &'a String>) -> (Vec<String>, BTreeMap<String, String>) {
    let mut layers: Vec<String> = vec!["0".into()];
    let mut taken: std::collections::BTreeSet<String> = ["0".to_string()].into();
    let mut by_object = BTreeMap::new();
    for name in names {
        let base: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
        let mut layer = base.clone();
        let mut n = 1;
        while taken.contains(&layer.to_ascii_uppercase()) {
            n += 1;
            layer = format!("{base}_{n}");
        }
        taken.insert(layer.to_ascii_uppercase());
        layers.push(layer.clone());
        by_object.insert(name.clone(), layer);
    }
    (layers, by_object)
}

/// The nearest AutoCAD colour index (the nine basic hues and the grey ramp) to an RGB colour.
fn aci_of(c: [f32; 3]) -> u32 {
    const BASIC: [(u32, [f32; 3]); 15] = [
        (1, [1.0, 0.0, 0.0]),
        (2, [1.0, 1.0, 0.0]),
        (3, [0.0, 1.0, 0.0]),
        (4, [0.0, 1.0, 1.0]),
        (5, [0.0, 0.0, 1.0]),
        (6, [1.0, 0.0, 1.0]),
        (7, [1.0, 1.0, 1.0]),
        (8, [0.5, 0.5, 0.5]),
        (9, [0.75, 0.75, 0.75]),
        (250, [0.2, 0.2, 0.2]),
        (251, [0.36, 0.36, 0.36]),
        (252, [0.5, 0.5, 0.5]),
        (253, [0.65, 0.65, 0.65]),
        (254, [0.8, 0.8, 0.8]),
        (255, [1.0, 1.0, 1.0]),
    ];
    let d = |a: [f32; 3]| (0..3).map(|k| (a[k] - c[k]).powi(2)).sum::<f32>();
    BASIC.iter().min_by(|a, b| d(a.1).total_cmp(&d(b.1))).map(|x| x.0).unwrap_or(7)
}

/// A face's outline segments (outer ring and holes), to tell real edges from triangulation diagonals.
struct RingEdges(Vec<(DVec3, DVec3)>);

impl RingEdges {
    fn of(f: &WFace) -> RingEdges {
        let mut v = Vec::new();
        for ring in std::iter::once(&f.outer).chain(f.holes.iter()) {
            for i in 0..ring.len() {
                v.push((ring[i], ring[(i + 1) % ring.len()]));
            }
        }
        RingEdges(v)
    }

    /// Does the segment a-b lie along the outline (it may span several collinear outline segments)?
    fn is_outline(&self, a: DVec3, b: DVec3) -> bool {
        const EPS: f64 = 1e-7;
        let on_outline = |p: DVec3| {
            self.0.iter().any(|(s, e)| {
                let d = *e - *s;
                let l2 = d.length_squared();
                let t = if l2 > 0.0 { ((p - *s).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
                (p - (*s + d * t)).length() < EPS
            })
        };
        on_outline(a) && on_outline(b) && on_outline((a + b) * 0.5)
    }
}

/// 3D DXF (AutoCAD 2000): every face as 3DFACE triangles, in millimeters,
/// one layer per object. Written with the tables, block records, handles and
/// owners a full drawing has, so DWG converters (LibreDWG, ODA) keep the faces.
pub fn write_dxf(m: &Model, path: &str) -> Result<usize> {
    // fixed handles for the tables and model/paper space; the rest count up
    const BLOCK_RECORDS: &str = "1";
    const LAYERS: &str = "2";
    const STYLES: &str = "3";
    const LTYPES: &str = "5";
    const VIEWS: &str = "6";
    const UCSS: &str = "7";
    const VPORTS: &str = "8";
    const APPIDS: &str = "9";
    const DIMSTYLES: &str = "A";
    const ROOT: &str = "C";
    const GROUPS: &str = "D";
    const MODEL: [&str; 3] = ["1F", "20", "21"]; // record, BLOCK, ENDBLK
    const PAPER: [&str; 3] = ["1B", "1C", "1D"];
    let mut next = 0x30u32;
    let mut handle = || {
        next += 1;
        format!("{next:X}")
    };
    let mut s = String::new();
    let g = |s: &mut String, code: u32, v: &str| {
        let _ = writeln!(s, "{code}\n{v}");
    };
    let objs = objects(m);
    let (layers, layer_for) = dxf_layers(objs.keys());

    for (c, v) in [(0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1015"), (9, "$INSUNITS"), (70, "4"), (9, "$HANDSEED"), (5, "FFFFF"), (0, "ENDSEC")] {
        g(&mut s, c, v);
    }
    g(&mut s, 0, "SECTION");
    g(&mut s, 2, "TABLES");
    let table = |s: &mut String, name: &str, h: &str, n: usize| {
        for (c, v) in [(0, "TABLE"), (2, name), (5, h), (330, "0"), (100, "AcDbSymbolTable")] {
            let _ = writeln!(s, "{c}\n{v}");
        }
        let _ = writeln!(s, "70\n{n}");
    };
    let record = |s: &mut String, kind: &str, h: &str, owner: &str, class: &str, name: &str| {
        for (c, v) in [(0, kind), (5, h), (330, owner), (100, "AcDbSymbolTableRecord"), (100, class), (2, name), (70, "0")] {
            let _ = writeln!(s, "{c}\n{v}");
        }
    };
    table(&mut s, "VPORT", VPORTS, 0);
    g(&mut s, 0, "ENDTAB");
    table(&mut s, "LTYPE", LTYPES, 3);
    for name in ["ByBlock", "ByLayer", "Continuous"] {
        let h = handle();
        record(&mut s, "LTYPE", &h, LTYPES, "AcDbLinetypeTableRecord", name);
        for (c, v) in [(3, if name == "Continuous" { "Solid line" } else { "" }), (72, "65"), (73, "0"), (40, "0.0")] {
            g(&mut s, c, v);
        }
    }
    g(&mut s, 0, "ENDTAB");
    table(&mut s, "LAYER", LAYERS, layers.len());
    for name in &layers {
        let h = handle();
        record(&mut s, "LAYER", &h, LAYERS, "AcDbLayerTableRecord", name);
        g(&mut s, 62, "7");
        g(&mut s, 6, "Continuous");
    }
    g(&mut s, 0, "ENDTAB");
    table(&mut s, "STYLE", STYLES, 1);
    let h = handle();
    record(&mut s, "STYLE", &h, STYLES, "AcDbTextStyleTableRecord", "Standard");
    for (c, v) in [(40, "0.0"), (41, "1.0"), (50, "0.0"), (71, "0"), (42, "2.5"), (3, "txt"), (4, "")] {
        g(&mut s, c, v);
    }
    g(&mut s, 0, "ENDTAB");
    for (name, h) in [("VIEW", VIEWS), ("UCS", UCSS)] {
        table(&mut s, name, h, 0);
        g(&mut s, 0, "ENDTAB");
    }
    table(&mut s, "APPID", APPIDS, 1);
    let h = handle();
    record(&mut s, "APPID", &h, APPIDS, "AcDbRegAppTableRecord", "ACAD");
    g(&mut s, 0, "ENDTAB");
    table(&mut s, "DIMSTYLE", DIMSTYLES, 0);
    g(&mut s, 100, "AcDbDimStyleTable");
    g(&mut s, 0, "ENDTAB");
    table(&mut s, "BLOCK_RECORD", BLOCK_RECORDS, 2);
    for (h, name) in [(MODEL[0], "*Model_Space"), (PAPER[0], "*Paper_Space")] {
        for (c, v) in [(0, "BLOCK_RECORD"), (5, h), (330, BLOCK_RECORDS), (100, "AcDbSymbolTableRecord"), (100, "AcDbBlockTableRecord"), (2, name)] {
            g(&mut s, c, v);
        }
    }
    g(&mut s, 0, "ENDTAB");
    g(&mut s, 0, "ENDSEC");

    g(&mut s, 0, "SECTION");
    g(&mut s, 2, "BLOCKS");
    for (hs, name) in [(MODEL, "*Model_Space"), (PAPER, "*Paper_Space")] {
        for (c, v) in [(0, "BLOCK"), (5, hs[1]), (330, hs[0]), (100, "AcDbEntity"), (8, "0"), (100, "AcDbBlockBegin"), (2, name), (70, "0"), (10, "0.0"), (20, "0.0"), (30, "0.0"), (3, name), (1, "")] {
            g(&mut s, c, v);
        }
        for (c, v) in [(0, "ENDBLK"), (5, hs[2]), (330, hs[0]), (100, "AcDbEntity"), (8, "0"), (100, "AcDbBlockEnd")] {
            g(&mut s, c, v);
        }
    }
    g(&mut s, 0, "ENDSEC");

    g(&mut s, 0, "SECTION");
    g(&mut s, 2, "ENTITIES");
    let mut tris = 0;
    for (name, faces) in &objs {
        let layer = layer_for[name].as_str();
        for f in faces {
            let edges = RingEdges::of(f);
            let color = f.color.map(|c| {
                let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u32;
                ((b(c[0]) << 16) | (b(c[1]) << 8) | b(c[2]), aci_of(c))
            });
            for t in geom::triangulate(&f.outer, &f.holes, f.normal) {
                let h = handle();
                for (c, v) in [(0, "3DFACE"), (5, h.as_str()), (330, MODEL[0]), (100, "AcDbEntity"), (8, layer)] {
                    g(&mut s, c, v);
                }
                if let Some((rgb, aci)) = color {
                    g(&mut s, 62, &aci.to_string());
                    g(&mut s, 420, &rgb.to_string());
                }
                g(&mut s, 100, "AcDbFace");
                for (k, p) in [t[0], t[1], t[2], t[2]].iter().enumerate() {
                    write!(s, "1{k}\n{:.3}\n2{k}\n{:.3}\n3{k}\n{:.3}\n", p.x * 1000.0, p.y * 1000.0, p.z * 1000.0)?;
                }
                // code 70: bit 1/2/4/8 hide edges 1-4 (p0p1, p1p2, p2p3, p3p0); the 4th corner repeats the 3rd, so edge 3 is a point.
                // An edge that is not part of the face's own outline is a triangulation diagonal: hidden.
                let mut flags = 4;
                for (bit, a, b) in [(1, t[0], t[1]), (2, t[1], t[2]), (8, t[2], t[0])] {
                    if !edges.is_outline(a, b) {
                        flags |= bit;
                    }
                }
                g(&mut s, 70, &flags.to_string());
                tris += 1;
            }
        }
    }
    g(&mut s, 0, "ENDSEC");

    g(&mut s, 0, "SECTION");
    g(&mut s, 2, "OBJECTS");
    for (c, v) in [(0, "DICTIONARY"), (5, ROOT), (330, "0"), (100, "AcDbDictionary"), (281, "1"), (3, "ACAD_GROUP"), (350, GROUPS)] {
        g(&mut s, c, v);
    }
    for (c, v) in [(0, "DICTIONARY"), (5, GROUPS), (330, ROOT), (100, "AcDbDictionary"), (281, "1")] {
        g(&mut s, c, v);
    }
    g(&mut s, 0, "ENDSEC");
    g(&mut s, 0, "EOF");
    write_to(path, s.as_bytes())?;
    Ok(tris)
}

/// A one-page PDF: the image fitted on landscape A4, a title line below.
pub fn write_pdf(img: &image::RgbImage, title: &str, path: &str) -> Result<()> {
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;
    let (w, h) = (img.width(), img.height());
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(img.as_raw())?;
    let data = enc.finish()?;
    // landscape A4 in points, 36 pt margins, 24 pt for the title
    let (pw, ph, margin, foot) = (842.0f64, 595.0f64, 36.0f64, 24.0f64);
    let (aw, ah) = (pw - 2.0 * margin, ph - 2.0 * margin - foot);
    let k = (aw / w as f64).min(ah / h as f64);
    let (iw, ih) = (w as f64 * k, h as f64 * k);
    let (ix, iy) = (margin + (aw - iw) / 2.0, margin + foot + (ah - ih) / 2.0);
    let safe: String = title.chars().filter(|c| c.is_ascii() && !matches!(c, '(' | ')' | '\\')).collect();
    let content = format!("q {iw:.2} 0 0 {ih:.2} {ix:.2} {iy:.2} cm /Im1 Do Q\nBT /F1 10 Tf {margin} {:.2} Td ({safe}) Tj ET\n", margin + 6.0);

    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    let mut obj = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    };
    obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    obj(&mut out, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    obj(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw} {ph}] /Resources << /XObject << /Im1 4 0 R >> /Font << /F1 6 0 R >> >> /Contents 5 0 R >>").as_bytes());
    let mut im = format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n", data.len()).into_bytes();
    im.extend(&data);
    im.extend(b"\nendstream");
    obj(&mut out, &im);
    let mut c = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    c.extend(content.as_bytes());
    c.extend(b"endstream");
    obj(&mut out, &c);
    obj(&mut out, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes());
    write_to(path, &out)
}
