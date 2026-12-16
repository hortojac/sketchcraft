//! `viewport_look` (#628): orbit, pan and zoom the model inside a viewport on a sheet.

use serde_json::{json, Value};
use sketchcraft::policy::{permits, Caller, Workspace};
use sketchcraft::Engine;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn refused(e: &mut Engine, v: Value) -> String {
    let (depth, before) = (e.undo_depth(), serde_json::to_value(&e.model.sheet_items).unwrap());
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], false, "{v} should be refused -> {r}");
    assert_eq!((e.undo_depth(), serde_json::to_value(&e.model.sheet_items).unwrap()), (depth, before), "a refused command changes nothing");
    r["error"].as_str().unwrap().to_string()
}

/// A 6 x 4 x 3 m box on an A3 sheet, with one viewport (its rect [50, 40, 200, 150]) showing `view`.
fn page(view: Value) -> (Engine, u64, u64) {
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "units", "units": "m"}));
    let f = ok(&mut e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [6, 4, 0]}))["face"].clone();
    ok(&mut e, json!({"cmd": "pushpull", "face": f, "distance": 3}));
    let s = ok(&mut e, json!({"cmd": "sheet_add", "paper": "a3"}))["sheet"].as_u64().unwrap();
    let mut c = json!({"cmd": "viewport_add", "sheet": s, "rect_mm": [50, 40, 200, 150], "label": "Here"});
    c.as_object_mut().unwrap().extend(view.as_object().unwrap().clone());
    let v = ok(&mut e, c)["viewport"].as_u64().unwrap();
    (e, s, v)
}

fn plan() -> Value {
    json!({"view": {"type": "plan", "cut_z": 1.2, "floor_z": 0}, "scale": 50})
}

fn item(e: &Engine, id: u64) -> Value {
    serde_json::to_value(&*e.model.sheet_items[&(id as u32)]).unwrap()
}

/// Where the model's corner `w` is on the paper, if the drawing shows it.
fn on_paper(e: &mut Engine, v: u64, w: [f64; 3]) -> [f64; 2] {
    let r = ok(e, json!({"cmd": "viewport_points", "viewport": v, "limit": 5000}));
    let near = |p: &Value| (0..3).all(|i| (p["world"][i].as_f64().unwrap() - w[i]).abs() < 1e-6);
    let p = r["points"].as_array().unwrap().iter().find(|p| near(p)).unwrap_or_else(|| panic!("{w:?} is not in {r}")).clone();
    [p["mm"][0].as_f64().unwrap(), p["mm"][1].as_f64().unwrap()]
}

fn close(a: [f64; 2], b: [f64; 2]) {
    assert!((a[0] - b[0]).abs() < 0.02 && (a[1] - b[1]).abs() < 0.02, "{a:?} is not {b:?}");
}

#[test]
fn a_pan_moves_the_drawing_on_the_paper_and_keeps_its_scale() {
    for view in [plan(), json!({"view": {"type": "elevation", "dir": [0, -1, 0]}, "scale": 50}), json!({"from_view": "iso", "scale": 50})] {
        let (mut e, _, v) = page(view);
        let corner = if item(&e, v)["view"]["type"] == "plan" { [6.0, 0.0, 0.0] } else { [6.0, 0.0, 3.0] };
        let was = on_paper(&mut e, v, corner);
        let depth = e.undo_depth();
        ok(&mut e, json!({"cmd": "viewport_look", "id": v, "pan_mm": [12, -7]}));
        assert_eq!(e.undo_depth(), depth + 1, "one undo step");
        close(on_paper(&mut e, v, corner), [was[0] + 12.0, was[1] - 7.0]);
        assert_eq!(item(&e, v)["scale"], 50.0);
        assert_eq!(item(&e, v)["rect_mm"], json!([50.0, 40.0, 200.0, 150.0]), "the frame stays");
        ok(&mut e, json!({"cmd": "undo"}));
        close(on_paper(&mut e, v, corner), was);
    }
}

#[test]
fn a_zoom_changes_the_scale_about_the_point_given() {
    let (mut e, _, v) = page(plan());
    let a = on_paper(&mut e, v, [6.0, 0.0, 0.0]);
    let b = on_paper(&mut e, v, [0.0, 0.0, 0.0]);
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "zoom": 1.25, "at_mm": a}));
    assert!((item(&e, v)["scale"].as_f64().unwrap() - 40.0).abs() < 1e-9);
    close(on_paper(&mut e, v, [6.0, 0.0, 0.0]), a);
    close(on_paper(&mut e, v, [0.0, 0.0, 0.0]), [a[0] + (b[0] - a[0]) * 1.25, a[1] + (b[1] - a[1]) * 1.25]);
}

/// Where a perspective viewport puts a world point on the paper.
fn perspective(it: &Value, w: [f64; 3]) -> [f64; 2] {
    use glam::DVec3;
    let p = |k: &str| DVec3::new(it["view"][k][0].as_f64().unwrap(), it["view"][k][1].as_f64().unwrap(), it["view"][k][2].as_f64().unwrap());
    let (eye, target) = (p("eye"), p("target"));
    let f = (target - eye).normalize();
    let right = f.cross(DVec3::Z).normalize();
    let up = right.cross(f);
    let d = DVec3::from(w) - eye;
    let k = 75.0 / ((it["view"]["fov"].as_f64().unwrap().to_radians() / 2.0).tan() * d.dot(f));
    [150.0 + d.dot(right) * k, 115.0 - d.dot(up) * k]
}

#[test]
fn a_perspective_view_moves_its_camera() {
    let (mut e, _, v) = page(json!({"from_view": "iso"}));
    let target = |it: &Value| [0, 1, 2].map(|i| it["view"]["target"][i].as_f64().unwrap());
    let t = target(&item(&e, v));
    close(perspective(&item(&e, v), t), [150.0, 115.0]);
    // what is at the target's depth follows the mouse exactly
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "pan_mm": [10, 20]}));
    close(perspective(&item(&e, v), t), [160.0, 135.0]);
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "zoom": 2, "at_mm": [160, 135]}));
    close(perspective(&item(&e, v), t), [160.0, 135.0]);
    // an orbit goes around what the view looks at, at the same distance
    let far = |it: &Value| {
        let t = target(it);
        (0..3).map(|i| (it["view"]["eye"][i].as_f64().unwrap() - t[i]).powi(2)).sum::<f64>().sqrt()
    };
    let before = item(&e, v);
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "orbit": [70, -15]}));
    let after = item(&e, v);
    assert!((far(&before) - far(&after)).abs() < 1e-9 && (0..3).all(|i| (target(&before)[i] - target(&after)[i]).abs() < 1e-9));
    assert_eq!(after["view"]["parallel"], json!(false));
    assert_ne!(before["view"]["eye"], after["view"]["eye"]);
}

#[test]
fn an_orbited_plan_is_a_3d_view_to_the_same_scale_and_reset_brings_the_plan_back() {
    let (mut e, _, v) = page(plan());
    let saved = item(&e, v);
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "orbit": [0, -30]}));
    let it = item(&e, v);
    assert_eq!((&it["view"]["type"], &it["view"]["parallel"], &it["scale"], &it["anchor"]), (&json!("view3d"), &json!(true), &json!(50.0), &saved["anchor"]));
    // tipped from straight above, still seen from the south
    let eye = |i: usize| it["view"]["eye"][i].as_f64().unwrap() - it["view"]["target"][i].as_f64().unwrap();
    assert!(eye(0).abs() < 1e-9 && eye(1) < 0.0 && (eye(2) / eye(1).abs() - 60f64.to_radians().tan()).abs() < 1e-9);
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "orbit": [25, 5], "pan_mm": [3, 3], "zoom": 1.5}));
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "reset": true}));
    assert_eq!(item(&e, v), saved, "exactly as it was given");
    assert!(refused(&mut e, json!({"cmd": "viewport_look", "id": v, "reset": true})).contains("already"));
}

#[test]
fn an_orbit_stops_at_the_top_and_comes_round_to_where_it_began() {
    let (mut e, _, v) = page(json!({"from_view": "iso", "scale": 50}));
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "orbit": [0, 500]}));
    let p = on_paper(&mut e, v, [6.0, 4.0, 3.0]);
    for _ in 0..8 {
        ok(&mut e, json!({"cmd": "viewport_look", "id": v, "orbit": [45, 0]}));
    }
    close(on_paper(&mut e, v, [6.0, 4.0, 3.0]), p);
    let it = item(&e, v);
    assert!(it["view"]["eye"][2].as_f64() > it["view"]["target"][2].as_f64());
}

#[test]
fn a_preview_changes_nothing_and_is_what_the_page_will_show() {
    for view in [plan(), json!({"from_view": "iso", "scale": 50}), json!({"from_view": "iso"})] {
        let (mut e, s, v) = page(view);
        let (depth, before) = (e.undo_depth(), item(&e, v));
        // a drag: each step starts from the look the last one answered
        let mut look = Value::Null;
        let mut last = Value::Null;
        for step in [json!({"orbit": [10, 4]}), json!({"pan_mm": [5, 5]}), json!({"zoom": 1.2, "at_mm": [100, 80]})] {
            let mut c = json!({"cmd": "viewport_look", "id": v, "preview": true});
            c.as_object_mut().unwrap().extend(step.as_object().unwrap().clone());
            if !look.is_null() {
                c["from"] = look;
            }
            last = ok(&mut e, c);
            look = last["look"].clone();
        }
        assert_eq!((e.undo_depth(), item(&e, v)), (depth, before));
        ok(&mut e, json!({"cmd": "viewport_look", "id": v, "from": look}));
        assert_eq!(e.undo_depth(), depth + 1, "the whole visit is one undo step");
        let page = ok(&mut e, json!({"cmd": "sheet_ir", "sheet": s}));
        let shown = page["items"].as_array().unwrap();
        let drawn = last["items"].as_array().unwrap();
        assert!(!drawn.is_empty());
        for i in drawn {
            assert!(shown.contains(i), "the page has the previewed {}", i["k"]);
        }
    }
}

#[test]
fn a_given_view_or_scale_settles_what_reset_means() {
    let (mut e, _, v) = page(plan());
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "orbit": [20, -40]}));
    ok(&mut e, json!({"cmd": "viewport_edit", "id": v, "scale": 25}));
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "reset": true}));
    assert_eq!((&item(&e, v)["view"]["type"], &item(&e, v)["scale"]), (&json!("plan"), &json!(25.0)), "a typed scale stays");
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "orbit": [20, -40]}));
    ok(&mut e, json!({"cmd": "viewport_edit", "id": v, "from_view": "front"}));
    assert!(item(&e, v).get("home").is_none(), "a picked view has nothing to go back to");
}

#[test]
fn a_panned_plan_keeps_its_callouts() {
    let (mut e, _, _) = page(plan());
    let s = ok(&mut e, json!({"cmd": "sheets", "pages": [{"title": "P", "viewports": [{"view": "top", "cut": 1.2, "floor": 0, "scale": "1:50", "callouts": true}]}]}));
    let id = *e.model.sheet_items.iter().next_back().unwrap().0 as u64;
    let legacy = item(&e, id)["legacy"].clone();
    assert_eq!(legacy["callouts"], json!(true), "{s}");
    ok(&mut e, json!({"cmd": "viewport_look", "id": id, "pan_mm": [4, 0]}));
    assert_eq!(item(&e, id)["legacy"], legacy);
    ok(&mut e, json!({"cmd": "viewport_look", "id": id, "orbit": [0, -20]}));
    assert!(item(&e, id).get("legacy").is_none());
    ok(&mut e, json!({"cmd": "viewport_look", "id": id, "reset": true}));
    assert_eq!(item(&e, id)["legacy"], legacy);
}

#[test]
fn it_is_saved_and_opened_again() {
    let (mut e, _, v) = page(plan());
    ok(&mut e, json!({"cmd": "viewport_look", "id": v, "orbit": [20, -40]}));
    let path = std::env::temp_dir().join(format!("sc-viewport-look-{}.sketchcraft", std::process::id()));
    ok(&mut e, json!({"cmd": "save", "path": path}));
    let mut again = Engine::new();
    ok(&mut again, json!({"cmd": "open", "path": path}));
    std::fs::remove_file(&path).ok();
    assert_eq!(item(&again, v), item(&e, v));
    ok(&mut again, json!({"cmd": "viewport_look", "id": v, "reset": true}));
    assert_eq!(item(&again, v)["view"]["type"], "plan");
}

#[test]
fn what_makes_no_sense_is_refused() {
    let (mut e, s, v) = page(plan());
    for bad in [json!({"zoom": 0}), json!({"zoom": -2}), json!({"pan_mm": [1e300, 0]}), json!({"from": {"view": {"type": "plan", "cut_z": 1, "floor_z": 0}, "anchor": [0, 0, 0], "scale": -1}})] {
        let mut c = json!({"cmd": "viewport_look", "id": v});
        c.as_object_mut().unwrap().extend(bad.as_object().unwrap().clone());
        refused(&mut e, c);
    }
    refused(&mut e, json!({"cmd": "viewport_look", "id": 9999, "pan_mm": [1, 1]}));
    let t = ok(&mut e, json!({"cmd": "sheet_text", "sheet": s, "at_mm": [20, 20], "text": "hi"}))["item"].clone();
    assert!(refused(&mut e, json!({"cmd": "viewport_look", "id": t, "pan_mm": [1, 1]})).contains("not a viewport"));
    assert!(permits(&Caller::Plugin, "viewport_look") && permits(&Caller::Mcp(Workspace::anywhere()), "viewport_look"));
}
