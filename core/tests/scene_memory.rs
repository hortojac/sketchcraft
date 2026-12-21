//! Scenes keep their own view memory (#600): hidden things, tag visibility, style and section come back when a
//! scene is picked, for scenes made here.

use serde_json::{json, Value};
use sketchcraft::Engine;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn boxed(e: &mut Engine, x: f64, name: &str) -> u32 {
    let before: std::collections::BTreeSet<u32> = e.model.faces.keys().copied().collect();
    let f = ok(e, json!({"cmd": "rect", "from": [x, 0, 0], "to": [x + 1.0, 1, 0]}))["face"].clone();
    ok(e, json!({"cmd": "pushpull", "face": f, "distance": 1}));
    let new: Vec<u32> = e.model.faces.keys().copied().filter(|k| !before.contains(k)).collect();
    ok(e, json!({"cmd": "group", "ids": new, "name": name}))["group"].as_u64().unwrap() as u32
}

fn save(e: &mut Engine, name: &str, extra: Value) {
    let mut c = json!({"cmd": "save_view", "name": name, "eye": [5.0, -8.0, 4.0], "target": [0, 0, 0]});
    for (k, v) in extra.as_object().unwrap() {
        c[k] = v.clone();
    }
    ok(e, c);
}

#[test]
fn a_scene_restores_what_was_hidden_the_tags_the_style_and_the_section() {
    let mut e = Engine::new();
    let a = boxed(&mut e, 0.0, "A");
    let b = boxed(&mut e, 3.0, "B");
    ok(&mut e, json!({"cmd": "tag", "ids": [b], "tag": "Roof"}));

    // scene one: A hidden, the Roof tag off, a wireframe style, a section cut
    ok(&mut e, json!({"cmd": "hide", "ids": [a]}));
    ok(&mut e, json!({"cmd": "tag_visible", "tag": "Roof", "visible": false}));
    save(&mut e, "One", json!({"style": {"face": "wireframe"}, "section": [0, 0, 1, 0, 0, 1]}));

    // scene two: everything shown
    ok(&mut e, json!({"cmd": "unhide", "ids": [a]}));
    ok(&mut e, json!({"cmd": "tag_visible", "tag": "Roof", "visible": true}));
    save(&mut e, "Two", json!({"style": {"face": "shaded"}, "section": null}));

    let r = ok(&mut e, json!({"cmd": "show_view", "name": "One"}));
    assert!(e.model.groups[&a].hidden, "scene one hides A again");
    assert!(!e.model.groups[&b].hidden);
    assert_eq!(e.model.tags["Roof"], false, "and the Roof tag is off again");
    assert_eq!(r["style"]["face"], "wireframe");
    assert_eq!(r["section"], json!([0.0, 0.0, 1.0, 0.0, 0.0, 1.0]));
    assert!(!e.model.active_sections.is_empty(), "scene one cuts the model (#811)");

    let r = ok(&mut e, json!({"cmd": "show_view", "name": "Two"}));
    assert!(!e.model.groups[&a].hidden, "scene two shows A");
    assert_eq!(e.model.tags["Roof"], true);
    assert_eq!(r["style"]["face"], "shaded");
    assert!(r["section"].is_null());
    assert!(e.model.active_sections.is_empty(), "scene two turns the cut off (#811)");
}

#[test]
fn a_scene_remembers_the_active_cut_and_brings_it_back() {
    // #811: saving a scene while a section plane is active remembers the cut without being told, and showing the scene
    // reuses that same plane (not a duplicate) to cut again.
    let mut e = Engine::new();
    boxed(&mut e, 0.0, "A");
    let id = ok(&mut e, json!({"cmd": "section_plane", "origin": [0.5, 0.5, 0.5], "normal": [0, 0, 1]}))["section"].as_u64().unwrap() as u32;
    assert_eq!(e.model.active_sections, vec![id]);
    save(&mut e, "Cut", json!({})); // no section given: it captures the active one
    ok(&mut e, json!({"cmd": "section_off"}));
    save(&mut e, "Flat", json!({}));
    assert_eq!(e.model.active_sections, Vec::<u32>::new());

    ok(&mut e, json!({"cmd": "show_view", "name": "Cut"}));
    assert_eq!(e.model.active_sections, vec![id], "the Cut scene brings the cut back on the same plane");
    assert_eq!(e.model.sections.len(), 1, "no duplicate section plane is made");

    ok(&mut e, json!({"cmd": "show_view", "name": "Flat"}));
    assert_eq!(e.model.active_sections, Vec::<u32>::new(), "the Flat scene turns the cut off");
}

#[test]
fn a_scene_remembers_the_custom_axes_and_none_leaves_them_alone() {
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "set_axes", "origin": [1, 2, 0], "x": [1, 1, 0], "y": [-1, 1, 0]}));
    let moved = e.model.axes.expect("axes moved");
    save(&mut e, "Turned", json!({})); // no axes given: captures the model's
    assert_eq!(e.model.views[0].axes, Some(moved));
    save(&mut e, "Cam", json!({"camera_only": true}));
    assert_eq!(e.model.views[1].axes, None);

    ok(&mut e, json!({"cmd": "set_axes", "origin": [5, 5, 0], "x": [1, 0, 0], "y": [0, 1, 0]}));
    let other = e.model.axes;
    assert_ne!(other, Some(moved));
    ok(&mut e, json!({"cmd": "show_view", "name": "Cam"}));
    assert_eq!(e.model.axes, other, "a camera-only scene leaves the axes");
    ok(&mut e, json!({"cmd": "show_view", "name": "Turned"}));
    assert_eq!(e.model.axes, Some(moved), "the axes come back");

    // given by the caller, and the file round trip
    let mine = [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]];
    save(&mut e, "Given", json!({"axes": mine}));
    let v: sketchcraft::model::View = serde_json::from_value(serde_json::to_value(&e.model.views[2]).unwrap()).unwrap();
    assert_eq!(v.axes, Some(mine));
    // an old scene (no axes key) is byte-identical
    let plain = serde_json::to_value(&e.model.views[1]).unwrap();
    assert!(plain.get("axes").is_none());
}
