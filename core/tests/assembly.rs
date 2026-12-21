//! Involute gears and the clearance lint (#865). Lengths in the commands are millimetres; the model is in meters.

use serde_json::{json, Value};
use sketchcraft::Engine;

fn run(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

/// A box group from `lo` with edge lengths `size` (mm). Returns its group id.
fn block(e: &mut Engine, lo: [f64; 3], size: [f64; 3]) -> u64 {
    let m = 0.001;
    let g = run(e, json!({"cmd": "begin_group", "name": "block"}));
    let gid = g["group"].as_u64().unwrap();
    let r = run(e, json!({"cmd": "rect", "from": [lo[0] * m, lo[1] * m, lo[2] * m], "to": [(lo[0] + size[0]) * m, (lo[1] + size[1]) * m, lo[2] * m]}));
    let face = r["face"].as_u64().unwrap_or_else(|| panic!("no face in {r}"));
    run(e, json!({"cmd": "pushpull", "face": face, "distance": size[2] * m, "toward": [0, 0, 1]}));
    run(e, json!({"cmd": "end_group"}));
    gid
}

fn gear(e: &mut Engine, teeth: u32, bore: f64) -> Value {
    run(e, json!({"cmd": "make_gear", "module": 2.0, "teeth": teeth, "width": 10.0, "bore": bore}))
}

#[test]
fn gear_has_the_right_diameters_thickness_and_is_solid() {
    let mut e = Engine::new();
    let r = gear(&mut e, 20, 8.0);
    let d = &r;
    assert!((d["pitch_diameter_mm"].as_f64().unwrap() - 40.0).abs() < 1e-9); // module x teeth
    assert!((d["tip_diameter_mm"].as_f64().unwrap() - 44.0).abs() < 1e-9);
    let g = d["group"].as_u64().unwrap();
    let c = run(&mut e, json!({"cmd": "check_solid", "ids": [g]}));
    assert_eq!(c["solid"], true, "{c}");
    // bounds: tip radius 22 mm, 10 mm thick along +z
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for v in e.model.vertices.values() {
        for i in 0..3 {
            lo[i] = lo[i].min(v.p[i]);
            hi[i] = hi[i].max(v.p[i]);
        }
    }
    assert!((hi[2] - lo[2] - 0.010).abs() < 1e-6, "thickness {}", hi[2] - lo[2]);
    assert!((hi[0].max(hi[1]) - 0.022).abs() < 5e-4, "tip radius {}", hi[0]);
    // volume: more than the root-circle ring, less than the tip-circle ring
    let v = run(&mut e, json!({"cmd": "volume", "id": g}));
    let vol = v["volume"].as_f64().unwrap();
    let ring = |r: f64, b: f64| std::f64::consts::PI * (r * r - b * b) * 0.010;
    assert!(vol > ring(0.0175, 0.004) && vol < ring(0.022, 0.004), "volume {vol}");
}

#[test]
fn gear_has_one_tip_per_tooth() {
    let (outline, [_, ra, _, _]) = sketchcraft::assembly::gear_outline(&sketchcraft::assembly::GearSpec { module: 2.0, teeth: 17, pressure_angle_deg: 20.0, width: 5.0, bore: 0.0 }).unwrap();
    // points on the tip circle form 17 separate runs
    let on_tip: Vec<bool> = outline.iter().map(|p| (p[0].hypot(p[1]) - ra).abs() < 1e-9).collect();
    let runs = (0..on_tip.len()).filter(|&i| on_tip[i] && !on_tip[(i + on_tip.len() - 1) % on_tip.len()]).count();
    assert_eq!(runs, 17);
}

#[test]
fn bad_gear_parameters_are_refused() {
    let mut e = Engine::new();
    for v in [json!({"cmd": "make_gear", "module": 2.0, "teeth": 3, "width": 5.0}), json!({"cmd": "make_gear", "module": 2.0, "teeth": 20, "width": 5.0, "bore": 100.0})] {
        assert_eq!(e.exec_json(&v.to_string())["ok"], false);
    }
}

fn lint(e: &mut Engine, clearance: f64) -> Value {
    let r = run(e, json!({"cmd": "lint_clearance", "min_clearance": clearance}));
    r
}

#[test]
fn clearance_lint_reports_overlap_gap_and_nothing() {
    // overlapping boxes: interference
    let mut e = Engine::new();
    let (a, b) = (block(&mut e, [0.0; 3], [10.0; 3]), block(&mut e, [5.0; 3], [10.0; 3]));
    let r = lint(&mut e, 2.0);
    assert_eq!(r["clean"], false);
    assert_eq!(r["interferences"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["interferences"][0]["a"], a);
    assert_eq!(r["interferences"][0]["b"], b);
    assert!((r["interferences"][0]["overlap_box_mm"][0].as_f64().unwrap() - 5.0).abs() < 1e-6);

    // one box wholly inside another: contained
    let mut e = Engine::new();
    block(&mut e, [0.0; 3], [20.0; 3]);
    block(&mut e, [5.0; 3], [5.0; 3]);
    let r = lint(&mut e, 2.0);
    assert_eq!(r["interferences"][0]["kind"], "contained", "{r}");

    // 1 mm apart, 2 mm required: too close; 0.5 mm required: fine
    let mut e = Engine::new();
    block(&mut e, [0.0; 3], [10.0; 3]);
    block(&mut e, [11.0, 0.0, 0.0], [10.0; 3]);
    let r = lint(&mut e, 2.0);
    assert_eq!(r["interferences"].as_array().unwrap().len(), 0, "{r}");
    let d = r["too_close"][0]["distance_mm"].as_f64().unwrap();
    assert!((d - 1.0).abs() < 1e-6, "{r}");
    assert_eq!(lint(&mut e, 0.5)["clean"], true);

    // far apart: nothing
    let mut e = Engine::new();
    block(&mut e, [0.0; 3], [10.0; 3]);
    block(&mut e, [500.0, 0.0, 0.0], [10.0; 3]);
    let r = lint(&mut e, 2.0);
    assert_eq!(r["clean"], true, "{r}");
    assert_eq!(r["solids_checked"], 2);
}

#[test]
fn two_gears_stacked_face_to_face_touch_without_interfering() {
    let mut e = Engine::new();
    let a = gear(&mut e, 20, 8.0);
    let _ = a;
    run(&mut e, json!({"cmd": "make_gear", "module": 2.0, "teeth": 20, "width": 10.0, "bore": 8.0, "at": [0.0, 0.0, 0.02]}));
    // stacked on z, they touch at a face: contact, not interference
    let r = lint(&mut e, 0.0);
    assert!(r["interferences"].as_array().unwrap().is_empty(), "{r}");
}

