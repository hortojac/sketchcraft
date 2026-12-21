//! KMZ, 3DS and USDZ export (#857).

use serde_json::{json, Value};
use sketchcraft::Engine;
use std::io::Read;

fn run(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sc-857-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn face_ids(e: &mut Engine) -> Vec<u64> {
    let r = run(e, json!({"cmd": "faces"}));
    r["faces"].as_array().unwrap().iter().map(|f| f["id"].as_u64().unwrap_or_else(|| f.as_u64().unwrap())).collect()
}

/// A red 1 m cube: 6 faces, 12 triangles, 8 welded vertices.
fn cube() -> Engine {
    let mut e = Engine::new();
    run(&mut e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [1, 1, 0]}));
    let ids = face_ids(&mut e);
    run(&mut e, json!({"cmd": "push_pull", "face": ids[0], "distance": 1.0}));
    let ids = face_ids(&mut e);
    assert_eq!(ids.len(), 6);
    run(&mut e, json!({"cmd": "paint", "ids": ids, "color": [1.0, 0.0, 0.0]}));
    e
}

/// A chunk walk: (id, body) for the chunks laid end to end in `b`.
fn chunks(b: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let id = u16::from_le_bytes([b[i], b[i + 1]]);
        let len = u32::from_le_bytes([b[i + 2], b[i + 3], b[i + 4], b[i + 5]]) as usize;
        assert!(len >= 6 && i + len <= b.len(), "chunk {id:#x} overruns");
        out.push((id, &b[i + 6..i + len]));
        i += len;
    }
    out
}

fn find<'a>(c: &[(u16, &'a [u8])], id: u16) -> &'a [u8] {
    c.iter().find(|(i, _)| *i == id).unwrap_or_else(|| panic!("no chunk {id:#x}")).1
}

#[test]
fn kmz_is_a_zip_of_kml_and_a_dae() {
    let mut e = cube();
    let d = scratch("kmz");
    let p = d.join("m.kmz");
    run(&mut e, json!({"cmd": "set_location", "lat": 37.77, "lon": -122.42}));
    let r = run(&mut e, json!({"cmd": "export_kmz", "path": p.to_string_lossy()}));
    assert!(r["triangles"].as_u64().unwrap() >= 12);
    let mut z = zip::ZipArchive::new(std::fs::File::open(&p).unwrap()).unwrap();
    let mut kml = String::new();
    z.by_name("doc.kml").unwrap().read_to_string(&mut kml).unwrap();
    assert!(kml.contains("<href>models/model.dae</href>"), "{kml}");
    assert!(kml.contains("<latitude>37.77</latitude>") && kml.contains("<longitude>-122.42</longitude>"), "{kml}");
    let mut dae = String::new();
    z.by_name("models/model.dae").unwrap().read_to_string(&mut dae).unwrap();
    // 12 triangles, 3 positions each
    assert!(dae.contains("count=\"108\""), "{dae}");
    std::fs::remove_dir_all(d).ok();
}

#[test]
fn the_3ds_reads_back() {
    let mut e = cube();
    let d = scratch("3ds");
    let p = d.join("m.3ds");
    let r = run(&mut e, json!({"cmd": "export_3ds", "path": p.to_string_lossy()}));
    assert_eq!(r["triangles"], 12);
    let b = std::fs::read(&p).unwrap();
    let main = chunks(&b);
    assert_eq!(main.len(), 1);
    assert_eq!(main[0].0, 0x4D4D);
    assert_eq!(u32::from_le_bytes(b[2..6].try_into().unwrap()) as usize, b.len());
    let top = chunks(main[0].1);
    let editor = chunks(find(&top, 0x3D3D));
    // the material: name, then an RGB diffuse of pure red
    let mat = chunks(find(&editor, 0xAFFF));
    let diffuse = chunks(find(&mat, 0xA020));
    assert_eq!(find(&diffuse, 0x0011), &[255, 0, 0]);
    // the object: a zero-terminated name, then the trimesh
    let obj = find(&editor, 0x4000);
    let nul = obj.iter().position(|b| *b == 0).unwrap();
    let tri = chunks(&obj[nul + 1..]);
    let mesh = chunks(find(&tri, 0x4100));
    let verts = find(&mesh, 0x4110);
    assert_eq!(u16::from_le_bytes([verts[0], verts[1]]), 8);
    assert_eq!(verts.len(), 2 + 8 * 12);
    let faces = find(&mesh, 0x4120);
    let n = u16::from_le_bytes([faces[0], faces[1]]) as usize;
    assert_eq!(n, 12);
    for f in 0..n {
        for k in 0..3 {
            let o = 2 + f * 8 + k * 2;
            assert!(u16::from_le_bytes([faces[o], faces[o + 1]]) < 8);
        }
    }
    let fm = chunks(&faces[2 + n * 8..]);
    let body = find(&fm, 0x4130);
    let nul = body.iter().position(|b| *b == 0).unwrap();
    assert_eq!(u16::from_le_bytes([body[nul + 1], body[nul + 2]]) as usize, 12);
    assert_eq!(find(&mesh, 0x4160).len(), 48);
    std::fs::remove_dir_all(d).ok();
}

#[test]
fn a_mesh_past_the_index_limit_is_split_not_wrapped() {
    // the real limit is 65535; the same code path runs here with a limit of 8 vertices so the test is quick
    let e = cube();
    let d = scratch("split");
    let p = d.join("split.3ds");
    let (tris, meshes, notes) = sketchcraft::export3::write_3ds_limit(&e.model, &p.to_string_lossy(), 8).unwrap();
    assert_eq!(tris, 12);
    assert!(meshes >= 2, "{meshes}");
    assert!(!notes.is_empty());
    let b = std::fs::read(&p).unwrap();
    let top = chunks(chunks(&b)[0].1);
    let editor = chunks(find(&top, 0x3D3D));
    for (id, body) in &editor {
        if *id == 0x4000 {
            let nul = body.iter().position(|b| *b == 0).unwrap();
            let mesh = chunks(find(&chunks(&body[nul + 1..]), 0x4100));
            let v = find(&mesh, 0x4110);
            assert!(u16::from_le_bytes([v[0], v[1]]) <= 8);
        }
    }
    std::fs::remove_dir_all(d).ok();
}

#[test]
fn usdz_is_a_stored_aligned_zip_of_a_usda() {
    let mut e = cube();
    let d = scratch("usdz");
    let p = d.join("m.usdz");
    run(&mut e, json!({"cmd": "export_usdz", "path": p.to_string_lossy()}));
    let b = std::fs::read(&p).unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&b)).unwrap();
    assert_eq!(z.len(), 1);
    let f = z.by_index(0).unwrap();
    assert_eq!(f.compression(), zip::CompressionMethod::Stored);
    assert_eq!(f.data_start().unwrap() % 64, 0, "data must start on a 64-byte boundary");
    drop(f);
    let mut s = String::new();
    z.by_name("model.usda").unwrap().read_to_string(&mut s).unwrap();
    assert!(s.starts_with("#usda 1.0"));
    assert!(s.contains("UsdPreviewSurface") && s.contains("inputs:diffuseColor = (1, 0, 0)"), "{s}");
    let pts = s.split("point3f[] points = [").nth(1).unwrap().split(']').next().unwrap();
    assert_eq!(pts.matches('(').count(), 8);
    assert!(s.contains("faceVertexCounts = [3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3]"));
    std::fs::remove_dir_all(d).ok();
}
