//! A Layout viewport that follows a scene (#769) is drawn as that scene shows the model: its hidden things, what it
//! shows alone and its section cut, whatever the 3D view shows now. And a view picked for a viewport is pinned on
//! that view, not where the old one was.

use serde_json::{json, Value};
use sketchcraft::draft::ir::Prim;
use sketchcraft::Engine;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

/// A 2 x 2 x 2 m box from `x`, made a group: its id.
fn block(e: &mut Engine, x: f64) -> u64 {
    let before: Vec<u32> = e.model.faces.keys().copied().collect();
    let f = ok(e, json!({"cmd": "rect", "from": [x, 0, 0], "to": [x + 2.0, 2, 0]}))["face"].clone();
    ok(e, json!({"cmd": "pushpull", "face": f, "distance": 2}));
    let ids: Vec<u32> = e.model.faces.keys().copied().filter(|k| !before.contains(k)).collect();
    ok(e, json!({"cmd": "group", "ids": ids}))["group"].as_u64().unwrap()
}

/// Two boxes side by side, an A3 sheet, and the scenes: "both", "left" (the right box hidden) and "cut" (both, cut
/// down the middle of the left box, keeping +x). All three look from the same place.
fn model() -> (Engine, u64, u64, u64) {
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "units", "units": "m"}));
    let a = block(&mut e, 0.0);
    let b = block(&mut e, 4.0);
    let cam = json!({"eye": [-8, -12, 9], "target": [3, 1, 1], "fov": 40});
    let scene = |name: &str| {
        let mut c = cam.clone();
        c["cmd"] = json!("save_view");
        c["name"] = json!(name);
        c
    };
    ok(&mut e, scene("both"));
    ok(&mut e, json!({"cmd": "hide", "ids": [b]}));
    ok(&mut e, scene("left"));
    ok(&mut e, json!({"cmd": "unhide"}));
    let mut cut = scene("cut");
    cut["section"] = json!([1, 0, 0, 1, 0, 0]);
    ok(&mut e, cut);
    let s = ok(&mut e, json!({"cmd": "sheet_add", "paper": "a3"}))["sheet"].as_u64().unwrap();
    (e, s, a, b)
}

/// One viewport on its own sheet following `scene`, to scale (drawn as lines), or as a picture.
fn viewport(e: &mut Engine, s: u64, scene: &str, picture: bool) -> u64 {
    let mut c = json!({"cmd": "viewport_add", "sheet": s, "rect_mm": [40, 40, 300, 200], "from_view": scene});
    if !picture {
        c["scale"] = json!(50);
    }
    ok(e, c)["viewport"].as_u64().unwrap()
}

/// Every line end on the page, in paper mm, rounded (what is drawn, in an order that doesn't matter).
fn ink(e: &Engine, s: u64) -> Vec<[i64; 4]> {
    fn walk(p: &Prim, out: &mut Vec<[i64; 4]>) {
        let r = |x: f64| (x * 100.0).round() as i64;
        match p {
            Prim::Lines(l) => out.extend(l.ends.iter().map(|[a, b]| [r(a[0]), r(a[1]), r(b[0]), r(b[1])])),
            Prim::Group(g) => g.children.iter().for_each(|c| walk(c, out)),
            _ => {}
        }
    }
    let page = e.sheet_page_fresh(s as u32).unwrap();
    let mut out = Vec::new();
    page.items.iter().for_each(|p| walk(p, &mut out));
    out.sort_unstable();
    out
}

/// How many filled paths (the solid faces of a section cut) the page draws.
fn caps(e: &Engine, s: u64) -> usize {
    fn walk(p: &Prim, n: &mut usize) {
        match p {
            Prim::Path(path) if path.fill.is_some() => *n += 1,
            Prim::Group(g) => g.children.iter().for_each(|c| walk(c, n)),
            _ => {}
        }
    }
    let page = e.sheet_page_fresh(s as u32).unwrap();
    let mut n = 0;
    page.items.iter().for_each(|p| walk(p, &mut n));
    n
}

#[test]
fn a_section_scene_viewport_fills_the_cut_faces() {
    // #811: a scene carrying a section cut reads like a section in Layout — its sliced faces are filled solid, not
    // left as an open hole. A scene with no cut fills nothing.
    let (mut e, s, ..) = model();
    viewport(&mut e, s, "cut", false);
    assert!(caps(&e, s) >= 1, "the section scene fills its cut faces");
    let s2 = ok(&mut e, json!({"cmd": "sheet_add", "paper": "a3"}))["sheet"].as_u64().unwrap();
    viewport(&mut e, s2, "both", false);
    assert_eq!(caps(&e, s2), 0, "a scene with no section fills nothing");
}

/// The picture's pixels (a raster viewport).
fn picture(e: &Engine, s: u64) -> Vec<u8> {
    fn walk(p: &Prim, out: &mut Vec<u8>) {
        match p {
            Prim::Image(i) => out.extend_from_slice(i.rgb.as_raw()),
            Prim::Group(g) => g.children.iter().for_each(|c| walk(c, out)),
            _ => {}
        }
    }
    let page = e.sheet_page_fresh(s as u32).unwrap();
    let mut out = Vec::new();
    page.items.iter().for_each(|p| walk(p, &mut out));
    assert!(!out.is_empty(), "the viewport is a picture");
    out
}

#[test]
fn a_viewport_draws_what_its_scene_hides_not_what_the_3d_view_shows_now() {
    let (mut e, s, a, b) = model();
    viewport(&mut e, s, "left", false);
    let left = ink(&e, s);
    assert!(!left.is_empty());
    // the scene hides the right box: the same as a sheet of the same view with the right box gone from the model
    let mut gone = model().0;
    let gs = gone.model.sheets.keys().copied().next().unwrap() as u64;
    ok(&mut gone, json!({"cmd": "delete", "ids": [b]}));
    viewport(&mut gone, gs, "left", false);
    assert_eq!(left, ink(&gone, gs), "the scene's hidden box is not drawn");
    // what the 3D view shows now doesn't reach it: the right box shown, the left one hidden, another scene gone to
    ok(&mut e, json!({"cmd": "show_view", "name": "both"}));
    assert_eq!(left, ink(&e, s), "showing another scene changes nothing on the sheet");
    ok(&mut e, json!({"cmd": "hide", "ids": [a]}));
    assert_eq!(left, ink(&e, s), "hiding something in the 3D view changes nothing on the sheet");
    // and the scene that shows both draws both
    let s2 = ok(&mut e, json!({"cmd": "sheet_add", "paper": "a3"}))["sheet"].as_u64().unwrap();
    viewport(&mut e, s2, "both", false);
    assert!(ink(&e, s2).len() > left.len(), "the scene that shows both boxes draws more");
}

#[test]
fn a_viewport_keeps_its_scenes_section_cut() {
    let (mut e, s, ..) = model();
    viewport(&mut e, s, "cut", false);
    let cut = ink(&e, s);
    let s2 = ok(&mut e, json!({"cmd": "sheet_add", "paper": "a3"}))["sheet"].as_u64().unwrap();
    viewport(&mut e, s2, "both", false);
    let whole = ink(&e, s2);
    assert!(!cut.is_empty() && cut != whole, "the cut scene's drawing is cut");
    // the same cut as a picture
    let (mut p, ps, ..) = model();
    viewport(&mut p, ps, "cut", true);
    let cut_px = picture(&p, ps);
    let ps2 = ok(&mut p, json!({"cmd": "sheet_add", "paper": "a3"}))["sheet"].as_u64().unwrap();
    viewport(&mut p, ps2, "both", true);
    assert_ne!(cut_px, picture(&p, ps2), "the cut scene's picture is cut");
}

#[test]
fn a_kept_drawing_is_redrawn_when_its_scene_is_saved_again() {
    let (mut e, s, _, b) = model();
    viewport(&mut e, s, "left", false);
    let before = e.sheet_page(s as u32).unwrap().items;
    // the scene saved again with both boxes showing
    ok(&mut e, json!({"cmd": "unhide"}));
    ok(&mut e, json!({"cmd": "save_view", "name": "left", "eye": [-8, -12, 9], "target": [3, 1, 1], "fov": 40}));
    let after = e.sheet_page(s as u32).unwrap().items;
    assert!(after != before, "the page follows the scene as it is saved now");
    assert!(after == e.sheet_page_fresh(s as u32).unwrap().items, "kept equals fresh");
    let _ = b;
}

#[test]
fn a_view_picked_for_a_viewport_is_pinned_on_that_view() {
    let (mut e, s, ..) = model();
    let v = ok(&mut e, json!({"cmd": "viewport_add", "sheet": s, "rect_mm": [40, 40, 300, 200], "view": {"type": "plan", "cut_z": 1.2, "floor_z": 0}, "scale": 50, "anchor": [40, 40, 1.2]}))["viewport"].as_u64().unwrap();
    ok(&mut e, json!({"cmd": "viewport_edit", "id": v, "from_view": "left"}));
    let item = serde_json::to_value(&*e.model.sheet_items[&(v as u32)]).unwrap();
    assert_eq!(item["anchor"], json!([3.0, 1.0, 1.0]), "pinned on the scene's target, not the plan's old anchor: {item}");
    assert_eq!(item["scene"], json!("left"));
    // a plan picked again follows no scene, and is pinned on the model
    ok(&mut e, json!({"cmd": "viewport_edit", "id": v, "view": {"type": "plan", "cut_z": 1.2, "floor_z": 0}}));
    let item = serde_json::to_value(&*e.model.sheet_items[&(v as u32)]).unwrap();
    assert!(item.get("scene").is_none_or(|s| s.is_null()), "{item}");
    assert_eq!(item["anchor"], json!([3.0, 1.0, 1.2]), "{item}");
}

/// Look inside a viewport (a preview, which keeps the scene's copy of the model but no drawing).
fn preview(e: &mut Engine, v: u64) {
    ok(e, json!({"cmd": "viewport_look", "id": v, "pan_mm": [1, 0], "preview": true}));
}

#[test]
fn a_scene_copy_kept_by_a_preview_does_not_outlive_a_change() {
    let (mut e, s, a, _) = model();
    let v = viewport(&mut e, s, "left", false);
    e.drawings.clear();
    preview(&mut e, v);
    ok(&mut e, json!({"cmd": "delete", "ids": [a]}));
    let kept = e.sheet_page(s as u32).unwrap().items;
    assert!(kept == e.sheet_page_fresh(s as u32).unwrap().items, "a deleted box must not come back from a kept scene copy");
}

#[test]
fn a_scene_copy_never_reaches_another_document() {
    let dir = std::env::temp_dir().join(format!("sc-vpscene-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // document B: one box, a scene "left" from the same place
    let mut b = Engine::new();
    ok(&mut b, json!({"cmd": "units", "units": "m"}));
    block(&mut b, 10.0);
    ok(&mut b, json!({"cmd": "save_view", "name": "left", "eye": [-8, -12, 9], "target": [3, 1, 1], "fov": 40}));
    let bs = ok(&mut b, json!({"cmd": "sheet_add", "paper": "a3"}))["sheet"].as_u64().unwrap();
    viewport(&mut b, bs, "left", false);
    let path = dir.join("b.sketchcraft");
    ok(&mut b, json!({"cmd": "save", "path": path}));
    // document A previewed, then B opened in the same engine
    let (mut e, s, ..) = model();
    let v = viewport(&mut e, s, "left", false);
    e.drawings.clear();
    preview(&mut e, v);
    ok(&mut e, json!({"cmd": "open", "path": path}));
    let s = e.model.sheets.keys().copied().next().unwrap();
    let kept = e.sheet_page(s).unwrap().items;
    assert!(kept == e.sheet_page_fresh(s).unwrap().items, "document A's scene must not be drawn on document B");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn only_a_few_scene_copies_are_kept() {
    let (mut e, s, ..) = model();
    for name in ["both", "left", "cut"] {
        viewport(&mut e, s, name, false);
    }
    e.sheet_page(s as u32).unwrap();
    assert!(e.drawings.scenes_kept() <= sketchcraft::draft::cache::SCENES_KEPT);
}
