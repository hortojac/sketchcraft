//! STL and 3MF import (#883): binary and ASCII STL, 3MF with transforms and colors, the round trip, coplanar merge.
use serde_json::{json, Value};
use sketchcraft::Engine;
use std::io::Write as _;
use std::path::PathBuf;

fn run(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn scratch(name: &str) -> PathBuf {
    // Unique per call: several tests share a `name` (e.g. "box.stl") and run in
    // parallel in one binary, so keying only on (name, pid) let one test's
    // remove_dir_all wipe another's file mid-read (ENOENT). A per-call counter
    // gives each its own directory.
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("sketchcraft-stl3mf-{name}-{}-{seq}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A 10 x 20 x 30 box in mm: eight points, twelve outward triangles.
fn box_tris() -> Vec<[[f32; 3]; 3]> {
    let (x, y, z) = (10.0f32, 20.0f32, 30.0f32);
    let p = |i: usize| [if i & 1 == 1 { x } else { 0.0 }, if i & 2 == 2 { y } else { 0.0 }, if i & 4 == 4 { z } else { 0.0 }];
    // quads (counter-clockwise from outside), split in two
    let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    quads.iter().flat_map(|q| [[p(q[0]), p(q[1]), p(q[2])], [p(q[0]), p(q[2]), p(q[3])]]).collect()
}

fn normal(t: &[[f32; 3]; 3]) -> [f32; 3] {
    let u = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
    let v = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    [n[0] / l, n[1] / l, n[2] / l]
}

fn binary_stl(header: &[u8]) -> Vec<u8> {
    let t = box_tris();
    let mut out = vec![0u8; 80];
    out[..header.len()].copy_from_slice(header);
    out.extend((t.len() as u32).to_le_bytes());
    for tri in &t {
        for v in normal(tri).iter().chain(tri.iter().flatten()) {
            out.extend(v.to_le_bytes());
        }
        out.extend(0u16.to_le_bytes());
    }
    out
}

fn ascii_stl() -> String {
    let mut s = String::from("solid box\n");
    for t in box_tris() {
        let n = normal(&t);
        s += &format!("  facet normal {} {} {}\n    outer loop\n", n[0], n[1], n[2]);
        for v in t {
            s += &format!("      vertex {} {} {}\n", v[0], v[1], v[2]);
        }
        s += "    endloop\n  endfacet\n";
    }
    s + "endsolid box\n"
}

fn bounds(e: &Engine) -> ([f64; 3], [f64; 3]) {
    let (lo, hi) = e.model.world_bounds().unwrap();
    ([lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z])
}

fn near(a: [f64; 3], b: [f64; 3]) {
    for i in 0..3 {
        assert!((a[i] - b[i]).abs() < 1e-6, "{a:?} vs {b:?}");
    }
}

fn import_file(bytes: &[u8], file: &str, extra: Value) -> (Engine, Value) {
    let dir = scratch(file);
    let path = dir.join(file);
    std::fs::write(&path, bytes).unwrap();
    let mut e = Engine::new();
    let cmd = if file.ends_with("3mf") { "import_3mf" } else { "import_stl" };
    let mut v = json!({"cmd": cmd, "path": path.to_str().unwrap()});
    for (k, x) in extra.as_object().into_iter().flatten() {
        v[k] = x.clone();
    }
    let r = run(&mut e, v);
    (e, r)
}

#[test]
fn binary_stl_imports_a_box_in_millimetres() {
    let (e, r) = import_file(&binary_stl(b"binary box"), "box.stl", json!({"merge_coplanar": false}));
    assert_eq!(r["faces"], 12);
    assert_eq!(e.model.definitions.values().next().unwrap().model.vertices.len(), 8);
    let (lo, hi) = bounds(&e);
    near(lo, [0.0, 0.0, 0.0]);
    near(hi, [0.01, 0.02, 0.03]);
}

#[test]
fn a_binary_stl_whose_header_says_solid_is_still_binary() {
    let bytes = binary_stl(b"solid made by a careless exporter");
    assert!(sketchcraft::importmesh::stl_is_binary(&bytes));
    let (_, r) = import_file(&bytes, "careless.stl", json!({"merge_coplanar": false}));
    assert_eq!(r["faces"], 12);
}

#[test]
fn ascii_stl_imports_the_same_box() {
    let text = ascii_stl();
    assert!(!sketchcraft::importmesh::stl_is_binary(text.as_bytes()));
    let (e, r) = import_file(text.as_bytes(), "box.stl", json!({"merge_coplanar": false, "units": "millimeter"}));
    assert_eq!(r["faces"], 12);
    let (lo, hi) = bounds(&e);
    near(lo, [0.0, 0.0, 0.0]);
    near(hi, [0.01, 0.02, 0.03]);
}

#[test]
fn units_and_placement_apply_to_an_stl() {
    let (e, _) = import_file(&binary_stl(b"x"), "box.stl", json!({"units": "centimeter", "at": [1.0, 0.0, 0.0]}));
    let (lo, hi) = bounds(&e);
    near(lo, [1.0, 0.0, 0.0]);
    near(hi, [1.1, 0.2, 0.3]);
}

#[test]
fn merging_coplanar_triangles_turns_twelve_into_six_faces() {
    let (e, r) = import_file(&binary_stl(b"x"), "box.stl", json!({}));
    assert_eq!(r["faces"], 6, "merge is on by default");
    let def = e.model.definitions.values().next().unwrap();
    assert_eq!(def.model.faces.len(), 6);
    assert!(def.model.faces.values().all(|f| f.outer.len() == 4));
}

#[test]
fn truncated_and_empty_stl_files_are_refused() {
    let mut e = Engine::new();
    let mut b = binary_stl(b"x");
    b.truncate(b.len() - 20);
    use base64::Engine as _;
    let r = e.exec_json(&json!({"cmd":"import_stl","data": base64::engine::general_purpose::STANDARD.encode(&b)}).to_string());
    assert_eq!(r["ok"], false);
    let r = e.exec_json(&json!({"cmd":"import_stl","data": base64::engine::general_purpose::STANDARD.encode(b"solid x\nendsolid x\n")}).to_string());
    assert_eq!(r["ok"], false);
}

fn zip3mf(model: &str) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("3D/3dmodel.model", o).unwrap();
        z.write_all(model.as_bytes()).unwrap();
        z.finish().unwrap();
    }
    buf.into_inner()
}

#[test]
fn a_3mf_with_a_component_transform_and_colors_imports() {
    // a 1 cm cube (cm unit) in object 1 with a red base material; object 2 places it twice-removed, moved 5 cm in x and turned a quarter about z
    let cube = "<vertices><vertex x=\"0\" y=\"0\" z=\"0\"/><vertex x=\"1\" y=\"0\" z=\"0\"/><vertex x=\"1\" y=\"1\" z=\"0\"/><vertex x=\"0\" y=\"1\" z=\"0\"/><vertex x=\"0\" y=\"0\" z=\"1\"/><vertex x=\"1\" y=\"0\" z=\"1\"/><vertex x=\"1\" y=\"1\" z=\"1\"/><vertex x=\"0\" y=\"1\" z=\"1\"/></vertices><triangles><triangle v1=\"0\" v2=\"2\" v3=\"1\"/><triangle v1=\"0\" v2=\"3\" v3=\"2\"/><triangle v1=\"4\" v2=\"5\" v3=\"6\"/><triangle v1=\"4\" v2=\"6\" v3=\"7\"/><triangle v1=\"0\" v2=\"1\" v3=\"5\"/><triangle v1=\"0\" v2=\"5\" v3=\"4\"/><triangle v1=\"3\" v2=\"6\" v3=\"2\"/><triangle v1=\"3\" v2=\"7\" v3=\"6\"/><triangle v1=\"0\" v2=\"4\" v3=\"7\"/><triangle v1=\"0\" v2=\"7\" v3=\"3\"/><triangle v1=\"1\" v2=\"2\" v3=\"6\"/><triangle v1=\"1\" v2=\"6\" v3=\"5\"/></triangles>";
    let model = format!(
        "<?xml version=\"1.0\"?><model unit=\"centimeter\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\"><resources><basematerials id=\"9\"><base name=\"red\" displaycolor=\"#FF0000FF\"/></basematerials><object id=\"1\" type=\"model\" name=\"Cube\" pid=\"9\" pindex=\"0\"><mesh>{cube}</mesh></object><object id=\"2\" type=\"model\"><components><component objectid=\"1\" transform=\"0 1 0 -1 0 0 0 0 1 5 0 0\"/></components></object></resources><build><item objectid=\"2\"/></build></model>"
    );
    let (e, r) = import_file(&zip3mf(&model), "part.3mf", json!({}));
    assert_eq!(r["faces"], 6);
    // the cube turned a quarter about z lies in x -1..0 then moved 5: 4..5 cm, y 0..1 cm
    let (lo, hi) = bounds(&e);
    near(lo, [0.04, 0.0, 0.0]);
    near(hi, [0.05, 0.01, 0.01]);
    assert!(e.model.materials.contains_key("mesh:ff0000"));
    let def = e.model.definitions.values().next().unwrap();
    assert!(def.model.faces.values().all(|f| f.material.as_deref() == Some("mesh:ff0000")));
}

#[test]
fn a_3mf_made_by_our_export_comes_back() {
    let mut a = Engine::new();
    let f = run(&mut a, json!({"cmd":"rect","from":[0,0,0],"to":[2,3,0]}))["face"].as_u64().unwrap();
    run(&mut a, json!({"cmd":"pushpull","face":f,"distance":1.0}));
    let dir = scratch("rt3mf");
    let p = dir.join("m.3mf");
    run(&mut a, json!({"cmd":"export_3mf","path":p.to_str().unwrap(),"units":"millimeter"}));
    let mut b = Engine::new();
    let r = run(&mut b, json!({"cmd":"import_3mf","path":p.to_str().unwrap()}));
    assert_eq!(r["faces"], 6);
    near(bounds(&b).0, bounds(&a).0);
    near(bounds(&b).1, bounds(&a).1);
}

#[test]
fn stl_round_trip_matches_the_exported_model() {
    let mut a = Engine::new();
    let f = run(&mut a, json!({"cmd":"rect","from":[0,0,0],"to":[2,3,0]}))["face"].as_u64().unwrap();
    run(&mut a, json!({"cmd":"pushpull","face":f,"distance":1.0}));
    let dir = scratch("rtstl");
    let p = dir.join("m.stl");
    let out = run(&mut a, json!({"cmd":"export_stl","path":p.to_str().unwrap(),"scale":1000}));
    assert_eq!(out["triangles"], 12);
    let mut b = Engine::new();
    let r = run(&mut b, json!({"cmd":"import_stl","path":p.to_str().unwrap(),"merge_coplanar":false}));
    assert_eq!(r["faces"], 12);
    near(bounds(&b).0, bounds(&a).0);
    near(bounds(&b).1, bounds(&a).1);
    let mut c = Engine::new();
    let r = run(&mut c, json!({"cmd":"import_stl","path":p.to_str().unwrap()}));
    assert_eq!(r["faces"], 6);
}

// ---- hostile 3MF files (security round 1, 0.3.24): expansion is budgeted before anything is allocated ----

fn import_3mf_data(model: &str) -> (Value, f64) {
    use base64::Engine as _;
    let t = std::time::Instant::now();
    let mut e = Engine::new();
    let r = e.exec_json(&json!({"cmd":"import_3mf","data": base64::engine::general_purpose::STANDARD.encode(zip3mf(model))}).to_string());
    (r, t.elapsed().as_secs_f64())
}

fn refused(r: &Value) -> String {
    assert_eq!(r["ok"], false, "{r}");
    r.to_string()
}

/// `depth` objects of `fan` components each, then a leaf (with or without a triangle).
fn fan_model(depth: usize, fan: usize, leaf_tri: bool) -> String {
    let mut s = String::from(r#"<model unit="millimeter"><resources>"#);
    if leaf_tri {
        s += &format!(r#"<object id="{}"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>"#, depth + 1);
    } else {
        s += &format!(r#"<object id="{}"><mesh><vertices/><triangles/></mesh></object>"#, depth + 1);
    }
    for k in (1..=depth).rev() {
        s += &format!(r#"<object id="{k}"><components>"#);
        s += &format!(r#"<component objectid="{}"/>"#, k + 1).repeat(fan);
        s += "</components></object>";
    }
    s + r#"</resources><build><item objectid="1"/></build></model>"#
}

/// Security round 2: a few KB of components that copy a many-pointed object until it would hold millions of points
/// is refused quickly, before the points are made (20 M of them took 4.6 GB and 20 s).
#[test]
fn a_3mf_whose_components_copy_millions_of_points_is_refused_quickly() {
    let mut s = String::from(r#"<model unit="millimeter"><resources><object id="3"><mesh><vertices>"#);
    for i in 0..1000 {
        s += &format!(r#"<vertex x="{i}" y="0" z="0"/>"#);
    }
    s += r#"</vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>"#;
    s += &format!(r#"<object id="2"><components>{}</components></object>"#, r#"<component objectid="3"/>"#.repeat(100));
    s += &format!(r#"<object id="1"><components>{}</components></object>"#, r#"<component objectid="2"/>"#.repeat(100));
    s += r#"</resources><build><item objectid="1"/></build></model>"#;
    let (r, secs) = import_3mf_data(&s);
    assert!(refused(&r).contains("points"), "{r}");
    assert!(secs < 5.0, "took {secs}s");
}

/// Security round 3: a file with a few hundred thousand colours, one per triangle, imports in a moment (each colour
/// was looked up in a list for every triangle: 200k colours took 16 s, a million minutes)
#[test]
fn a_3mf_with_very_many_colours_imports_quickly() {
    let n = 300_000;
    let mut s = String::from(r#"<model unit="millimeter"><resources><basematerials id="9">"#);
    for i in 0..n {
        s += &format!(r##"<base name="a" displaycolor="#{:06X}"/>"##, i);
    }
    s += r#"</basematerials><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/><vertex x="0" y="0" z="1"/></vertices><triangles>"#;
    for i in 0..n {
        s += &format!(r#"<triangle v1="0" v2="1" v3="{}" pid="9" p1="{i}"/>"#, 2 + (i % 2));
    }
    s += r#"</triangles></mesh></object></resources><build><item objectid="1"/></build></model>"#;
    let (r, secs) = import_3mf_data(&s);
    assert_eq!(r["ok"], true, "{r}");
    assert!(secs < 20.0, "took {secs}s");
}

#[test]
fn a_3mf_with_a_huge_build_list_is_refused() {
    let mut s = String::from(r#"<model><resources><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="0" v3="1"/></triangles></mesh></object></resources><build>"#);
    s += &r#"<item objectid="1"/>"#.repeat(250_000);
    s += "</build></model>";
    let (r, secs) = import_3mf_data(&s);
    assert!(refused(&r).contains("build items"), "{r}");
    assert!(secs < 20.0, "took {secs}s");
}

#[test]
fn component_fan_out_with_no_triangles_is_refused_fast() {
    // 10^15 visits, nothing counted as a triangle: the visit budget stops it
    let (r, secs) = import_3mf_data(&fan_model(15, 10, false));
    assert!(refused(&r).contains("reaches more than"), "{r}");
    assert!(secs < 20.0, "took {secs}s");
}

#[test]
fn component_fan_out_with_a_triangle_leaf_is_refused_fast() {
    let (r, secs) = import_3mf_data(&fan_model(15, 10, true));
    refused(&r);
    assert!(secs < 20.0, "took {secs}s");
}

#[test]
fn points_copied_by_components_are_budgeted_even_when_no_triangle_survives() {
    // 1000 points x 20,000 uses = 20 M points held for one out-of-range triangle
    let mut s = String::from(r#"<model><resources><object id="3"><mesh><vertices>"#);
    for i in 0..1000 {
        s += &format!(r#"<vertex x="{i}" y="0" z="0"/>"#);
    }
    s += r#"</vertices><triangles><triangle v1="0" v2="1" v3="9999999"/></triangles></mesh></object><object id="2"><components>"#;
    s += &r#"<component objectid="3"/>"#.repeat(200);
    s += r#"</components></object><object id="1"><components>"#;
    s += &r#"<component objectid="2"/>"#.repeat(200);
    s += r#"</components></object></resources><build><item objectid="1"/></build></model>"#;
    let (r, _) = import_3mf_data(&s);
    assert!(refused(&r).contains("points"), "{r}");
}

#[test]
fn a_3mf_model_part_that_inflates_past_the_cap_is_refused() {
    let big = format!("<model>{}</model>", " ".repeat(130 << 20));
    let (r, _) = import_3mf_data(&big);
    assert!(refused(&r).contains("more than 128 MB"), "{r}");
}

#[test]
fn a_modest_fan_out_still_imports() {
    // 3 levels of 10 = 1000 triangles, well inside the budget
    let (r, _) = import_3mf_data(&fan_model(3, 10, true));
    assert_eq!(r["ok"], true, "{r}");
}
