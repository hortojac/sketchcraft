//! A face's back can wear its own material (`Face::back_material`, #61): saved, painted, kept by purge, rewritten by
//! delete, carried by copies and shown by the scene's back colours.

use serde_json::{json, Value};
use sketchcraft::model::{Face, Id};
use sketchcraft::Engine;

fn run(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn face(e: &mut Engine) -> Id {
    run(e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [1, 1, 0]}))["face"].as_u64().unwrap() as Id
}

#[test]
fn a_back_material_round_trips_and_a_plain_face_saves_none() {
    let f = Face { back_material: Some("#ff0000".into()), ..Default::default() };
    let json = serde_json::to_string(&f).unwrap();
    assert!(json.contains("back_material"));
    assert_eq!(serde_json::from_str::<Face>(&json).unwrap().back_material.as_deref(), Some("#ff0000"));
    assert!(!serde_json::to_string(&Face::default()).unwrap().contains("back_material"), "old files stay byte-identical");
    assert_eq!(serde_json::from_str::<Face>("{\"outer\":[]}").unwrap().back_material, None);
}

#[test]
fn paint_back_sets_only_the_back_and_clears_with_nothing() {
    let mut e = Engine::new();
    let f = face(&mut e);
    run(&mut e, json!({"cmd": "paint", "ids": [f], "color": [0, 0, 1]}));
    let r = run(&mut e, json!({"cmd": "paint", "ids": [f], "color": [1, 0, 0], "back": true}));
    assert_eq!(r["back_material"], "#ff0000");
    assert_eq!(e.model.faces[&f].material.as_deref(), Some("#0000ff"), "the front is untouched");
    assert_eq!(e.model.faces[&f].back_material.as_deref(), Some("#ff0000"));
    run(&mut e, json!({"cmd": "paint", "ids": [f], "back": true}));
    assert_eq!(e.model.faces[&f].back_material, None);
    // a scope that spreads is refused for the back
    let r = e.exec_json(&json!({"cmd": "paint", "ids": [f], "color": [1, 0, 0], "back": true, "scope": "all"}).to_string());
    assert_eq!(r["ok"], false);
}

#[test]
fn purge_keeps_a_material_only_a_back_uses() {
    let mut e = Engine::new();
    let f = face(&mut e);
    run(&mut e, json!({"cmd": "paint", "ids": [f], "color": [1, 0, 0], "back": true}));
    // a colour painted then painted over is left in the list, used by nothing
    run(&mut e, json!({"cmd": "paint", "ids": [f], "color": [0, 1, 0]}));
    run(&mut e, json!({"cmd": "paint", "ids": [f], "color": [0, 0, 1]}));
    let r = run(&mut e, json!({"cmd": "purge_materials"}));
    assert_eq!(r["materials"], json!(["#00ff00"]), "{r}");
    assert!(e.model.materials.contains_key("#ff0000"));
}

#[test]
fn delete_material_rewrites_the_back_too() {
    let mut e = Engine::new();
    let f = face(&mut e);
    run(&mut e, json!({"cmd": "paint", "ids": [f], "color": [1, 0, 0], "back": true}));
    run(&mut e, json!({"cmd": "paint", "ids": [f], "color": [0, 1, 0]}));
    let g = run(&mut e, json!({"cmd": "paint", "ids": [f], "color": [0, 0, 1], "back": true}));
    assert_eq!(g["back_material"], "#0000ff");
    run(&mut e, json!({"cmd": "delete_material", "name": "#0000ff", "replace_with": "#00ff00"}));
    assert_eq!(e.model.faces[&f].back_material.as_deref(), Some("#00ff00"));
    run(&mut e, json!({"cmd": "delete_material", "name": "#00ff00"}));
    assert_eq!(e.model.faces[&f].material, None);
    assert_eq!(e.model.faces[&f].back_material, None);
}

#[test]
fn the_scene_shows_the_back_material_colour_on_the_back_and_nothing_changes_without_one() {
    let mut e = Engine::new();
    let f = face(&mut e);
    let back = |e: &Engine| -> Vec<f64> { sketchcraft::scene::build(&e.model, None)["backColors"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect() };
    let before = back(&e);
    run(&mut e, json!({"cmd": "paint", "ids": [f], "color": [1, 0, 0], "back": true}));
    let after = back(&e);
    assert_ne!(before, after);
    assert!((after[0] - 0.85).abs() < 1e-3 && after[1].abs() < 1e-6, "{after:?}");
}
