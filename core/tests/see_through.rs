//! See-through materials (#797): what is picked gets its own material, and the view is told how solid each triangle is.
use serde_json::{json, Value};
use sketchcraft::Engine;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v}: {r}");
    r
}

#[test]
fn only_what_is_picked_turns_see_through() {
    let mut e = Engine::new();
    let a = ok(&mut e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [1, 1, 0]}))["face"].clone();
    let b = ok(&mut e, json!({"cmd": "rect", "from": [5, 0, 0], "to": [6, 1, 0]}))["face"].clone();
    ok(&mut e, json!({"cmd": "material", "name": "Oak", "color": [0.5, 0.4, 0.3]}));
    ok(&mut e, json!({"cmd": "paint", "ids": [a, b], "material": "Oak"}));
    let worn = |e: &Engine, f: &Value| e.model.faces[&serde_json::from_value(f.clone()).unwrap()].material.clone().unwrap();
    for (to, name, solid) in [(0.5, "Oak (50%)", 0.5), (0.25, "Oak (25%)", 0.25), (1.0, "Oak", 1.0)] {
        ok(&mut e, json!({"cmd": "finish", "ids": [a], "opacity": to}));
        assert_eq!((worn(&e, &a).as_str(), worn(&e, &b).as_str()), (name, "Oak"));
        assert_eq!(e.model.materials[name].solidity(name), solid);
        assert_eq!(e.model.materials[name].color, [0.5, 0.4, 0.3]);
    }
    // a finish stays, and so does its name
    ok(&mut e, json!({"cmd": "finish", "ids": [a], "label": "Glass", "roughness": 0.02, "glass": true}));
    assert!(e.model.materials["Oak (Glass)"].solidity("Oak (Glass)") < 0.5, "glass is clear without being told");
    ok(&mut e, json!({"cmd": "finish", "ids": [a], "opacity": 0.8}));
    assert_eq!(worn(&e, &a), "Oak (Glass, 80%)");
    assert_eq!(e.model.materials["Oak (Glass, 80%)"].glass, Some(true));
    // solid glass is solid
    ok(&mut e, json!({"cmd": "finish", "ids": [a], "opacity": 1}));
    assert_eq!(worn(&e, &a), "Oak (Glass, 100%)");
    assert_eq!(e.model.materials["Oak (Glass, 100%)"].solidity("Oak (Glass, 100%)"), 1.0);
    // a material of somebody's own with that name is not worn instead
    ok(&mut e, json!({"cmd": "material", "name": "Oak (30%)", "color": [1, 0, 0]}));
    ok(&mut e, json!({"cmd": "finish", "ids": [b], "opacity": 0.3}));
    assert_eq!(worn(&e, &b), "Oak 2 (30%)");
    // nothing on it yet; and it can't go away altogether
    let c = ok(&mut e, json!({"cmd": "rect", "from": [9, 0, 0], "to": [10, 1, 0]}))["face"].clone();
    ok(&mut e, json!({"cmd": "finish", "ids": [c], "opacity": -3}));
    assert_eq!((worn(&e, &c).as_str(), e.model.materials["Default (5%)"].opacity), ("Default (5%)", 0.05));
    ok(&mut e, json!({"cmd": "undo"}));
    assert!(e.model.faces[&serde_json::from_value(c).unwrap()].material.is_none());
}

#[test]
fn the_view_is_told_which_triangles_are_clear() {
    let mut e = Engine::new();
    let scene = |e: &Engine| sketchcraft::scene::build(&e.model, None);
    let a = ok(&mut e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [1, 1, 0]}))["face"].clone();
    ok(&mut e, json!({"cmd": "rect", "from": [5, 0, 0], "to": [6, 1, 0]}));
    assert_eq!(scene(&e)["solid"], json!([]), "nothing to say when all is solid");
    // a pane painted with a plain colour called Glass, as the app's windows are; a fibreglass tub isn't one
    for (name, clear) in [("Fiberglass", false), ("Glass", true)] {
        ok(&mut e, json!({"cmd": "material", "name": name, "color": [0.4, 0.6, 0.7]}));
        ok(&mut e, json!({"cmd": "paint", "ids": [a], "material": name}));
        let s = scene(&e);
        let solid: Vec<f64> = s["solid"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert_eq!(solid.len(), if clear { 4 } else { 0 }, "{name}");
        if clear {
            let owner = s["triFace"].as_array().unwrap();
            for (i, v) in solid.iter().enumerate() {
                assert_eq!(*v < 1.0, owner[i] == a, "only the pane");
            }
        }
    }
}

/// How solid each face is that a line straight through the middle of the window meets.
fn through(m: &sketchcraft::model::Model) -> Vec<f64> {
    let s = sketchcraft::scene::build(m, None);
    let n = |k: &str| s[k].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
    let (pos, solid) = (n("positions"), n("solid"));
    let mid = |a: usize| (0..pos.len() / 3).map(|i| pos[i * 3 + a]).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
    // (a little off the middle: not on the line two triangles share)
    let ((x0, x1), (z0, z1)) = (mid(0), mid(2));
    let (px, pz) = (x0 + (x1 - x0) * 0.47, z0 + (z1 - z0) * 0.56);
    let mut hit = Vec::new();
    for (t, p) in pos.chunks(9).enumerate() {
        let side = |i: usize, j: usize| (p[j * 3] - p[i * 3]) * (pz - p[i * 3 + 2]) - (p[j * 3 + 2] - p[i * 3 + 2]) * (px - p[i * 3]);
        let (a, b, c) = (side(0, 1), side(1, 2), side(2, 0));
        if (a > 0.0 && b > 0.0 && c > 0.0) || (a < 0.0 && b < 0.0 && c < 0.0) {
            hit.push(solid[t]);
        }
    }
    hit
}

#[test]
fn a_window_opens_right_through() {
    let mut e = Engine::new();
    let wall = ok(&mut e, json!({"cmd": "wall", "points": [[0, 0, 0], [4, 0, 0]]}))["group"].clone();
    let faces = ok(&mut e, json!({"cmd": "faces"}))["faces"].clone();
    let host = faces.as_array().unwrap().iter().find(|f| f["group"] == wall && f["normal"][1].as_f64().unwrap() < -0.9).unwrap()["id"].clone();
    ok(&mut e, json!({"cmd": "opening", "kind": "window", "host": host, "at": [2, 0, 1.5], "width": 1.2, "height": 1.2}));
    // the library's window, drawn by its own file
    ok(&mut e, json!({"cmd": "insert", "asset": "window", "at": [0, 9, 0]}));
    assert_eq!(e.model.definitions.len(), 2);
    for d in e.model.definitions.values() {
        let hit = through(&d.model);
        assert!(hit.len() == 1 && hit[0] < 0.5, "{}: one sheet of glass and nothing behind it, not {hit:?}", d.name);
    }
}

#[test]
fn many_faces_and_many_names_taken_are_quick() {
    let mut e = Engine::new();
    let g = ok(&mut e, json!({"cmd": "begin_group", "name": "Wall"}))["group"].clone();
    for i in 0..3000 {
        ok(&mut e, json!({"cmd": "rect", "from": [i * 2, 0, 0], "to": [i * 2 + 1, 1, 0]}));
    }
    ok(&mut e, json!({"cmd": "end_group"}));
    ok(&mut e, json!({"cmd": "material", "name": "Oak", "color": [0.5, 0.4, 0.3]}));
    ok(&mut e, json!({"cmd": "paint", "ids": [g], "material": "Oak"}));
    let red = sketchcraft::model::Material { color: [1.0, 0.0, 0.0], ..Default::default() };
    e.model.materials.insert("Oak (50%)".into(), red.clone());
    for i in 2..20_000 {
        e.model.materials.insert(format!("Oak {i} (50%)"), red.clone());
    }
    let start = std::time::Instant::now();
    let r = ok(&mut e, json!({"cmd": "finish", "ids": [g], "opacity": 0.5}));
    assert_eq!((r["faces"].as_u64(), &r["materials"]), (Some(3000), &json!(["Oak 20000 (50%)"])));
    assert!(start.elapsed().as_secs_f64() < 3.0, "{:?}", start.elapsed());
}
