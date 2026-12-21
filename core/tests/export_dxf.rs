//! 3D DXF export (#39): hidden triangulation diagonals, colours, and unique layers.

use serde_json::{json, Value};
use sketchcraft::Engine;

fn run(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

/// (group code, value) pairs of a DXF text.
fn pairs(x: &str) -> Vec<(u32, String)> {
    let l: Vec<&str> = x.lines().collect();
    assert_eq!(l.len() % 2, 0, "pairs");
    l.chunks(2).map(|c| (c[0].trim().parse().unwrap(), c[1].to_string())).collect()
}

/// each 3DFACE entity as its pairs
fn faces(x: &str) -> Vec<Vec<(u32, String)>> {
    let mut out: Vec<Vec<(u32, String)>> = vec![];
    for (c, v) in pairs(x) {
        if c == 0 {
            out.push(vec![]);
        }
        if let Some(l) = out.last_mut() {
            l.push((c, v));
        }
    }
    out.retain(|e| e[0].1 == "3DFACE");
    out
}

fn get(e: &[(u32, String)], code: u32) -> Option<&str> {
    e.iter().find(|p| p.0 == code).map(|p| p.1.as_str())
}

fn export(e: &mut Engine, name: &str) -> String {
    let d = std::env::temp_dir().join(format!("sc-dxf-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("m.dxf");
    run(e, json!({"cmd": "export_dxf", "path": path.to_string_lossy()}));
    let t = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_dir_all(d).ok();
    t
}

#[test]
fn quad_diagonal_is_hidden() {
    let mut e = Engine::new();
    run(&mut e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [1, 1, 0]}));
    let x = export(&mut e, "quad");
    let fs = faces(&x);
    assert_eq!(fs.len(), 2, "a quad is two triangles");
    let mut hidden = 0;
    for f in &fs {
        let flags: u32 = get(f, 70).expect("flags").parse().unwrap();
        assert_eq!(flags & 4, 4, "degenerate 3rd edge hidden");
        // edges 1, 2 and 4 of the triangle: exactly one of them is the diagonal
        hidden += [1, 2, 8].iter().filter(|b| flags & **b != 0).count();
    }
    assert_eq!(hidden, 2, "one diagonal per triangle, seen from both: {x}");
    assert!(x.trim_end().ends_with("EOF"));
}

#[test]
fn triangle_has_no_hidden_edges() {
    let mut e = Engine::new();
    run(&mut e, json!({"cmd": "polygon", "points": [[0, 0, 0], [1, 0, 0], [0, 1, 0]]}));
    let fs = faces(&export(&mut e, "tri"));
    assert_eq!(fs.len(), 1);
    assert_eq!(get(&fs[0], 70), Some("4"));
}

#[test]
fn painted_face_has_colour() {
    let mut e = Engine::new();
    let f = run(&mut e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [1, 1, 0]}))["face"].as_u64().unwrap();
    run(&mut e, json!({"cmd": "paint", "ids": [f], "color": [1.0, 0.0, 0.0]}));
    let fs = faces(&export(&mut e, "color"));
    for f in &fs {
        assert_eq!(get(f, 420), Some("16711680"));
        assert_eq!(get(f, 62), Some("1"));
        // entity-level codes come before the AcDbFace subclass marker
        let i = f.iter().position(|p| p.0 == 420).unwrap();
        let j = f.iter().position(|p| p.1 == "AcDbFace").unwrap();
        assert!(i < j);
    }
}

#[test]
fn colliding_layer_names_stay_distinct() {
    let mut e = Engine::new();
    let mut ids = vec![];
    for (k, name) in ["A b", "A_b"].iter().enumerate() {
        let f = run(&mut e, json!({"cmd": "rect", "from": [k as f64 * 3.0, 0, 0], "to": [k as f64 * 3.0 + 1.0, 1, 0]}))["face"].as_u64().unwrap();
        ids.push(run(&mut e, json!({"cmd": "group", "ids": [f], "name": name}))["group"].as_u64().unwrap());
    }
    let x = export(&mut e, "layers");
    let ps = pairs(&x);
    // layer table records
    let mut table = vec![];
    for (i, p) in ps.iter().enumerate() {
        if *p == (0, "LAYER".to_string()) {
            table.push(ps[i..].iter().find(|q| q.0 == 2).unwrap().1.clone());
        }
    }
    let mut up: Vec<String> = table.iter().map(|n| n.to_uppercase()).collect();
    up.sort();
    up.dedup();
    assert_eq!(up.len(), table.len(), "unique: {table:?}");
    assert_eq!(table.len(), 3, "0 plus two objects: {table:?}");
    let tcount = ps.iter().position(|p| p.1 == "LAYER" && p.0 == 2).map(|i| ps[i..].iter().find(|q| q.0 == 70).unwrap().1.clone());
    assert_eq!(tcount.as_deref(), Some("3"));
    // each face sits on one of them, and both layers are used
    let used: std::collections::BTreeSet<String> = faces(&x).iter().map(|f| get(f, 8).unwrap().to_string()).collect();
    assert_eq!(used.len(), 2, "{used:?}");
    for u in &used {
        assert!(table.contains(u));
    }
}
