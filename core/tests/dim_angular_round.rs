//! Angular, radial and diameter dimensions (#859): the value each measures from the live model, which side an
//! angle is taken on, how a circle's radius is recovered, and that each draws into the sheet's PDF.

use serde_json::{json, Value};
use sketchcraft::Engine;

#[path = "pdftext/mod.rs"]
mod pdftext;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn sheet(e: &mut Engine) -> u32 {
    // something for the plan to cut, so the sheet exports
    let f = ok(e, json!({"cmd": "rect", "from": [7, 5, 0], "to": [8, 6, 0]}))["face"].clone();
    ok(e, json!({"cmd": "pushpull", "face": f, "distance": 2.5}));
    let s = ok(e, json!({"cmd": "sheet_add", "name": "Plan", "paper": "a3"}))["sheet"].as_u64().unwrap() as u32;
    ok(e, json!({"cmd": "viewport_add", "sheet": s, "view": {"type": "plan", "cut_z": 1.2, "floor_z": 0.0}, "scale": "1:50", "anchor": [4.0, 1.5, 1.2], "rect_mm": [15, 15, 380, 200], "crop": [[0, 0], [380, 0], [380, 200]]}));
    s
}

/// The text of what `sheets_info` says dimension `id` measures.
fn read(e: &mut Engine, s: u32, id: u32) -> (String, Option<f64>) {
    let info = ok(e, json!({"cmd": "sheets_info", "sheet": s}));
    let it = info["sheets"][0]["items"].as_array().unwrap().iter().find(|i| i["id"] == id).unwrap().clone();
    let sp = &it["measured"]["spans"][0];
    (sp["text"].as_str().unwrap().to_string(), sp["value_m"].as_f64())
}

/// An angular dimension at the origin between a ray along +x and one `deg` degrees counter-clockwise from it.
fn angle(deg: f64, offset: f64) -> (String, Option<f64>, Engine, u32) {
    let mut e = Engine::new();
    let t = deg.to_radians();
    ok(&mut e, json!({"cmd": "line", "points": [[2, 0, 0], [0, 0, 0], [2.0 * t.cos(), 2.0 * t.sin(), 0]]}));
    let s = sheet(&mut e);
    let d = ok(&mut e, json!({"cmd": "sheet_dim", "sheet": s, "mode": "angular", "offset_mm": offset, "anchors": [{"point": [0, 0, 0]}, {"point": [2, 0, 0]}, {"point": [2.0 * t.cos(), 2.0 * t.sin(), 0]}]}))["dimension"].as_u64().unwrap() as u32;
    let (text, v) = read(&mut e, s, d);
    (text, v, e, s)
}

static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn pdf_text(e: &mut Engine, s: u32) -> String {
    let dir = std::env::temp_dir().join(format!("sc-dimround-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("s.pdf");
    ok(e, json!({"cmd": "export_sheets", "path": p, "pages": [s]}));
    let pdf = pdftext::parse(&std::fs::read(&p).unwrap());
    let t = pdf.pages().iter().flat_map(|pg| pdf.text(*pg)).collect::<Vec<_>>().join("\n");
    std::fs::remove_dir_all(&dir).ok();
    t
}

#[test]
fn an_angular_dimension_measures_the_angle_between_two_edges() {
    for (deg, text) in [(90.0, "90.0\u{b0}"), (45.0, "45.0\u{b0}"), (120.0, "120.0\u{b0}")] {
        let (t, v, mut e, s) = angle(deg, 12.0);
        assert_eq!(t, text);
        assert!((v.unwrap() - deg).abs() < 1e-6, "{deg}: {v:?}");
        // it draws, and says the degrees
        let pt = pdf_text(&mut e, s);
        assert!(pt.contains(text), "{deg}: {pt:?}");
    }
}

#[test]
fn a_negative_offset_takes_the_other_side_of_the_angle() {
    let (_, v, mut e, s) = angle(60.0, -12.0);
    assert!((v.unwrap() - 300.0).abs() < 1e-6, "{v:?}");
    assert!(pdf_text(&mut e, s).contains("300.0\u{b0}"));
}

#[test]
fn an_angular_dimension_needs_three_anchors() {
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "line", "points": [[2, 0, 0], [0, 0, 0], [0, 2, 0]]}));
    let s = sheet(&mut e);
    let r = e.exec_json(&json!({"cmd": "sheet_dim", "sheet": s, "mode": "angular", "anchors": [{"point": [0, 0, 0]}, {"point": [2, 0, 0]}]}).to_string());
    assert_eq!(r["ok"], false);
}

fn round(mode: &str, anchors_extra: Option<Value>) -> (String, Option<f64>, Engine, u32) {
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "circle", "center": [4.0, 1.5, 0.0], "normal": [0, 0, 1], "radius": 1.25, "segments": 48}));
    let curve = e.model.edges.values().find_map(|x| x.curve).expect("a circle's edges name their curve");
    let s = sheet(&mut e);
    let mut anchors = vec![json!({"curve": curve})];
    anchors.extend(anchors_extra);
    let d = ok(&mut e, json!({"cmd": "sheet_dim", "sheet": s, "mode": mode, "anchors": anchors}))["dimension"].as_u64().unwrap() as u32;
    let (text, v) = read(&mut e, s, d);
    (text, v, e, s)
}

#[test]
fn a_radial_dimension_reads_the_circles_radius() {
    let (text, v, mut e, s) = round("radial", None);
    assert!((v.unwrap() - 1.25).abs() < 1e-9, "{v:?}");
    assert_eq!(text, "R1.25 m");
    assert!(pdf_text(&mut e, s).contains("R1.25 m"));
}

#[test]
fn a_diameter_dimension_reads_the_circles_diameter() {
    let (text, v, mut e, s) = round("diameter", Some(json!({"point": [5.25, 1.5, 0.0]})));
    assert!((v.unwrap() - 2.5).abs() < 1e-9, "{v:?}");
    assert!(text.ends_with("2.50 m"), "{text}");
    let pt = pdf_text(&mut e, s);
    assert!(pt.contains("2.50"), "{pt:?}");
}

#[test]
fn a_radius_follows_an_arc_too() {
    let mut e = Engine::new();
    // a half circle of radius 2: chord 4, bulge 2
    ok(&mut e, json!({"cmd": "arc", "start": [2, 0, 0], "end": [6, 0, 0], "bulge": 2, "normal": [0, 0, 1], "segments": 32}));
    let curve = e.model.edges.values().find_map(|x| x.curve).unwrap();
    let s = sheet(&mut e);
    let d = ok(&mut e, json!({"cmd": "sheet_dim", "sheet": s, "mode": "radial", "anchors": [{"curve": curve}]}))["dimension"].as_u64().unwrap() as u32;
    let (_, v) = read(&mut e, s, d);
    assert!((v.unwrap() - 2.0).abs() < 1e-6, "{v:?}");
}

#[test]
fn radial_and_diameter_refuse_a_point_for_the_curve() {
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "line", "points": [[0, 0, 0], [1, 0, 0]]}));
    let s = sheet(&mut e);
    let r = e.exec_json(&json!({"cmd": "sheet_dim", "sheet": s, "mode": "radial", "anchors": [{"point": [0, 0, 0]}]}).to_string());
    assert_eq!(r["ok"], false);
}
