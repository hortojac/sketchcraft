//! More than one section plane cutting at once (#62, #858): the model keeps what every plane keeps.

use glam::DVec3;
use serde_json::{json, Value};
use sketchcraft::Engine;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn two_planes(e: &mut Engine) -> (u32, u32) {
    // x >= 1 is kept by the first, z <= 2 (normal -z) by the second
    let a = ok(e, json!({"cmd": "section_plane", "origin": [1, 0, 0], "normal": [1, 0, 0]}))["section"].as_u64().unwrap() as u32;
    let b = ok(e, json!({"cmd": "section_plane", "origin": [0, 0, 2], "normal": [0, 0, -1], "add": true}))["section"].as_u64().unwrap() as u32;
    (a, b)
}

#[test]
fn two_planes_cut_together() {
    let mut e = Engine::new();
    let (a, b) = two_planes(&mut e);
    assert_eq!(e.model.active_sections, vec![a, b]);
    assert!(e.model.section_keeps(DVec3::new(5.0, 0.0, 1.0)), "in front of both");
    assert!(!e.model.section_keeps(DVec3::new(0.0, 0.0, 1.0)), "behind the first plane is cut");
    assert!(!e.model.section_keeps(DVec3::new(5.0, 0.0, 3.0)), "behind the second plane is cut");
    // a plain new plane still replaces, and an exclusive edit picks one
    let c = ok(&mut e, json!({"cmd": "section_plane", "origin": [0, 3, 0], "normal": [0, 1, 0]}))["section"].as_u64().unwrap() as u32;
    assert_eq!(e.model.active_sections, vec![c]);
    ok(&mut e, json!({"cmd": "section_edit", "id": a, "active": true}));
    assert_eq!(e.model.active_sections, vec![c, a], "active adds");
    ok(&mut e, json!({"cmd": "section_edit", "id": b, "active": true, "exclusive": true}));
    assert_eq!(e.model.active_sections, vec![b]);
    ok(&mut e, json!({"cmd": "section_edit", "id": b, "active": false}));
    assert!(e.model.active_sections.is_empty());
}

#[test]
fn an_old_file_with_one_active_section_loads_and_writes_back_the_same() {
    let mut e = Engine::new();
    let a = ok(&mut e, json!({"cmd": "section_plane", "origin": [1, 0, 0], "normal": [1, 0, 0]}))["section"].as_u64().unwrap();
    let v = serde_json::to_value(&e.model).unwrap();
    assert_eq!(v["active_section"], json!(a), "one plane is written exactly as before");
    let mut old = v.clone();
    old["active_section"] = json!(a);
    let m: sketchcraft::model::Model = serde_json::from_value(old).unwrap();
    assert_eq!(m.active_sections, vec![a as u32]);
    let mut none = v.clone();
    none["active_section"] = Value::Null;
    let m: sketchcraft::model::Model = serde_json::from_value(none).unwrap();
    assert!(m.active_sections.is_empty());
    let mut gone = v;
    gone.as_object_mut().unwrap().remove("active_section");
    let m: sketchcraft::model::Model = serde_json::from_value(gone).unwrap();
    assert!(m.active_sections.is_empty());
}

#[test]
fn clearing_removes_all_and_a_scene_round_trips() {
    let mut e = Engine::new();
    let (a, b) = two_planes(&mut e);
    let v = serde_json::to_value(&e.model).unwrap();
    assert_eq!(v["active_section"], json!([a, b]));
    let back: sketchcraft::model::Model = serde_json::from_value(v).unwrap();
    assert_eq!(back.active_sections, vec![a, b], "saved and read back");
    let s = sketchcraft::scene::build(&e.model, None);
    assert_eq!(s["activeSections"], json!([a, b]));
    assert_eq!(s["activeSection"], json!(a), "the primary stays for older readers");
    ok(&mut e, json!({"cmd": "section_off"}));
    assert!(e.model.active_sections.is_empty());
    let s = sketchcraft::scene::build(&e.model, None);
    assert_eq!(s["activeSections"], json!([]));
    assert!(s["activeSection"].is_null());
}

#[test]
fn deleting_a_plane_and_the_2d_views_cope_with_several() {
    let mut e = Engine::new();
    let (a, b) = two_planes(&mut e);
    ok(&mut e, json!({"cmd": "section_edit", "id": a, "delete": true}));
    assert_eq!(e.model.active_sections, vec![b]);
    two_planes(&mut e);
    ok(&mut e, json!({"cmd": "save_view", "name": "Both", "eye": [5, -8, 4], "target": [0, 0, 0]}));
    ok(&mut e, json!({"cmd": "show_view", "name": "Both"}));
}
