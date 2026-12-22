//! Collada export (#38): normals, shading and transparency, and URI-safe texture paths.

use serde_json::{json, Value};
use sketchcraft::Engine;

fn run(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sc-dae-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn rect(e: &mut Engine, x: f64) -> u64 {
    run(e, json!({"cmd": "rect", "from": [x, 0, 0], "to": [x + 1.0, 1, 0]}))["face"].as_u64().unwrap()
}

fn export(e: &mut Engine, path: &std::path::Path) -> String {
    run(e, json!({"cmd": "export_dae", "path": path.to_string_lossy()}));
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn normals_ride_beside_positions() {
    let mut e = Engine::new();
    rect(&mut e, 0.0);
    let d = scratch("normals");
    let x = export(&mut e, &d.join("m.dae"));
    let doc = roxmltree_free_count(&x);
    assert!(x.contains("<source id=\"g0-n\">"), "{x}");
    assert!(x.contains("semantic=\"NORMAL\" source=\"#g0-n\" offset=\"0\""), "{x}");
    // as many normals as positions
    assert_eq!(doc.0, doc.1);
    assert!(x.contains("0.000000 0.000000 1.000000") || x.contains("-1.000000"), "a unit z normal: {x}");
    std::fs::remove_dir_all(d).ok();
}

/// (position float count, normal float count)
fn roxmltree_free_count(x: &str) -> (usize, usize) {
    let count = |id: &str| {
        let k = format!("<float_array id=\"{id}\" count=\"");
        let i = x.find(&k).unwrap() + k.len();
        x[i..x[i..].find('"').unwrap() + i].parse().unwrap()
    };
    (count("g0-pa"), count("g0-na"))
}

#[test]
fn glossy_metal_is_phong_matte_is_lambert_and_glass_is_transparent() {
    let mut e = Engine::new();
    let (a, b, c) = (rect(&mut e, 0.0), rect(&mut e, 3.0), rect(&mut e, 6.0));
    run(&mut e, json!({"cmd": "paint", "ids": [a], "color": [0.7, 0.7, 0.75]}));
    run(&mut e, json!({"cmd": "finish", "ids": [a], "label": "Metal", "roughness": 0.2, "metalness": 1}));
    run(&mut e, json!({"cmd": "paint", "ids": [b], "color": [0.8, 0.1, 0.1]}));
    run(&mut e, json!({"cmd": "material", "name": "Tint", "color": [0.2, 0.5, 0.9]}));
    run(&mut e, json!({"cmd": "opacity", "material": "Tint", "value": 0.4}));
    run(&mut e, json!({"cmd": "paint", "ids": [c], "material": "Tint"}));
    let d = scratch("shading");
    let x = export(&mut e, &d.join("m.dae"));
    assert!(x.contains("<phong>") && x.contains("<shininess>") && x.contains("<specular>"), "{x}");
    assert!(x.contains("<lambert>"), "the matte red stays lambert: {x}");
    assert!(x.contains("<transparency><float>0.4</float></transparency>"), "{x}");
    assert_eq!(x.matches("<transparency>").count(), 1, "only the translucent one");
    std::fs::remove_dir_all(d).ok();
}

#[test]
fn texture_paths_are_percent_encoded() {
    let mut e = Engine::new();
    let f = rect(&mut e, 0.0);
    run(&mut e, json!({"cmd": "texture_paint_new", "faces": [f], "size": 64, "unwrap": true}));
    let d = scratch("tex");
    let x = export(&mut e, &d.join("my model.dae"));
    assert!(x.contains("<init_from>my%20model_textures/"), "{x}");
    assert!(!x.contains("my model_textures"), "{x}");
    assert!(d.join("my model_textures").is_dir(), "the folder keeps its real name");
    std::fs::remove_dir_all(d).ok();
}
