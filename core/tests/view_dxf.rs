//! 2D DXF of the current view (#671): `export_view_dxf` writes one parallel view's visible lines, hidden lines
//! removed, flat in model millimeters, through the same hidden-line pass and DXF writer the drawing sheets use.

use serde_json::{json, Value};
use sketchcraft::policy::{permits, vet, Caller, Workspace};
use sketchcraft::Engine;
use std::path::PathBuf;

/// The box is 4 m wide (x), 3 m deep (y) and 2 m tall (z), its lower left corner at the origin.
const WIDTH_MM: f64 = 4000.0;
const DEPTH_MM: f64 = 3000.0;
const HEIGHT_MM: f64 = 2000.0;
/// Coordinates are written to this many mm.
const TOLERANCE_MM: f64 = 0.01;
/// DXF $INSUNITS for millimeters.
const INSUNITS_MM: &str = "4";

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sc-viewdxf-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn boxed() -> Engine {
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [4, 3, 0]}));
    let f = ok(&mut e, json!({"cmd": "faces"}))["faces"][0]["id"].clone();
    ok(&mut e, json!({"cmd": "pushpull", "face": f, "distance": 2.0}));
    e
}

/// Looking straight at the front (along +y), level with the middle of the box.
fn front() -> Value {
    json!({"eye": [2.0, -20.0, 1.0], "target": [2.0, 0.0, 1.0], "fov": 45})
}

/// Looking straight down at the top.
fn top() -> Value {
    json!({"eye": [2.0, 1.5, 20.0], "target": [2.0, 1.5, 0.0], "fov": 45})
}

/// A DXF as (group code, value) pairs.
fn pairs(text: &str) -> Vec<(i32, String)> {
    let l: Vec<&str> = text.lines().collect();
    assert_eq!(l.len() % 2, 0, "a DXF is pairs of lines");
    l.chunks(2).map(|c| (c[0].trim().parse().expect("a group code"), c[1].trim().to_string())).collect()
}

/// The LINE entities: (layer, [x0, y0], [x1, y1]).
fn lines(g: &[(i32, String)]) -> Vec<(String, [f64; 2], [f64; 2])> {
    let mut out = vec![];
    let mut i = 0;
    while i < g.len() {
        if g[i] == (0, "LINE".to_string()) {
            let (mut layer, mut v) = (String::new(), [f64::NAN; 4]);
            i += 1;
            while i < g.len() && g[i].0 != 0 {
                match g[i].0 {
                    8 => layer = g[i].1.clone(),
                    10 => v[0] = g[i].1.parse().unwrap(),
                    20 => v[1] = g[i].1.parse().unwrap(),
                    11 => v[2] = g[i].1.parse().unwrap(),
                    21 => v[3] = g[i].1.parse().unwrap(),
                    _ => {}
                }
                i += 1;
            }
            out.push((layer, [v[0], v[1]], [v[2], v[3]]));
        } else {
            i += 1;
        }
    }
    out
}

fn export(e: &mut Engine, dir: &std::path::Path, extra: Value) -> (Value, Vec<(i32, String)>) {
    let path = dir.join("view.dxf");
    let mut cmd = json!({"cmd": "export_view_dxf", "path": path});
    cmd.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let r = ok(e, cmd);
    (r, pairs(&std::fs::read_to_string(path).unwrap()))
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < TOLERANCE_MM
}

/// The section names, in order, and that each opens and closes (the file's structure is sound).
fn sections(g: &[(i32, String)]) -> Vec<String> {
    let (mut names, mut open) = (vec![], false);
    for (i, (c, v)) in g.iter().enumerate() {
        if *c == 0 && v == "SECTION" {
            assert!(!open, "a section inside a section");
            open = true;
            names.push(g[i + 1].1.clone());
        }
        if *c == 0 && v == "ENDSEC" {
            assert!(open, "ENDSEC with no SECTION");
            open = false;
        }
    }
    assert!(!open, "a section left open");
    assert_eq!(g.last().unwrap(), &(0, "EOF".to_string()));
    names
}

#[test]
fn a_front_view_is_the_boxes_outline_in_millimeters() {
    let dir = scratch("front");
    let mut e = boxed();
    let (r, g) = export(&mut e, &dir, json!({"camera": front()}));
    assert_eq!(r["projection"], "parallel");
    assert!(near(r["width_mm"].as_f64().unwrap(), WIDTH_MM) && near(r["height_mm"].as_f64().unwrap(), HEIGHT_MM), "{r}");
    assert_eq!(sections(&g), ["HEADER", "TABLES", "BLOCKS", "ENTITIES", "OBJECTS"]);
    assert!(g.windows(2).any(|w| w[0] == (9, "$INSUNITS".into()) && w[1] == (70, INSUNITS_MM.into())), "millimeters");
    let ls = lines(&g);
    // every line lies in the rectangle width x height with its lower left at the origin, and runs along its sides
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for (layer, a, b) in &ls {
        assert_eq!(layer, "0", "everything is visible: no hidden layer");
        assert!(near(a[0], b[0]) || near(a[1], b[1]), "a front elevation of a box is horizontals and verticals: {a:?} {b:?}");
        for p in [a, b] {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    assert!(near(lo[0], 0.0) && near(lo[1], 0.0) && near(hi[0], WIDTH_MM) && near(hi[1], HEIGHT_MM), "{lo:?} {hi:?}");
    // the four sides of the front face, once each: the back edges are hidden behind it
    let has = |a: [f64; 2], b: [f64; 2]| ls.iter().any(|(_, p, q)| (near(p[0], a[0]) && near(p[1], a[1]) && near(q[0], b[0]) && near(q[1], b[1])) || (near(p[0], b[0]) && near(p[1], b[1]) && near(q[0], a[0]) && near(q[1], a[1])));
    assert!(has([0.0, 0.0], [WIDTH_MM, 0.0]) && has([0.0, HEIGHT_MM], [WIDTH_MM, HEIGHT_MM]), "{ls:?}");
    assert!(has([0.0, 0.0], [0.0, HEIGHT_MM]) && has([WIDTH_MM, 0.0], [WIDTH_MM, HEIGHT_MM]), "{ls:?}");
    assert_eq!(ls.len(), 4, "hidden lines are removed: {ls:?}");
}

#[test]
fn a_top_view_has_the_plan_dimensions_with_y_up() {
    let dir = scratch("top");
    let mut e = boxed();
    let (r, g) = export(&mut e, &dir, json!({"camera": top()}));
    assert!(near(r["width_mm"].as_f64().unwrap(), WIDTH_MM) && near(r["height_mm"].as_f64().unwrap(), DEPTH_MM), "{r}");
    let ls = lines(&g);
    assert_eq!(ls.len(), 4, "{ls:?}");
    let ys: Vec<f64> = ls.iter().flat_map(|(_, a, b)| [a[1], b[1]]).collect();
    assert!(ys.iter().all(|y| near(*y, 0.0) || near(*y, DEPTH_MM)), "{ys:?}");
}

#[test]
fn an_active_section_cuts_the_exported_view() {
    // #811: a 2D DXF export is cut the way the model is cut on screen. With a section plane active, nothing past the
    // plane is drawn.
    let dir = scratch("cut");
    let mut e = boxed();
    let max_x = |g: &[(i32, String)]| lines(g).iter().flat_map(|(_, a, b)| [a[0], b[0]]).fold(f64::MIN, f64::max);
    // uncut, the plan runs the full 4 m width
    let (_, g0) = export(&mut e, &dir, json!({"camera": top()}));
    assert!(near(max_x(&g0), WIDTH_MM), "uncut width {}", max_x(&g0));
    // cut down the middle (x = 2 m), keeping the half toward smaller x
    ok(&mut e, json!({"cmd": "section_plane", "origin": [2, 1.5, 1], "normal": [-1, 0, 0]}));
    let (_, g1) = export(&mut e, &dir, json!({"camera": top()}));
    let xs: Vec<f64> = lines(&g1).iter().flat_map(|(_, a, b)| [a[0], b[0]]).collect();
    assert!(!xs.is_empty(), "the cut view still has geometry");
    assert!(xs.iter().all(|x| *x <= WIDTH_MM / 2.0 + TOLERANCE_MM), "nothing is drawn past the cut: {xs:?}");
}

#[test]
fn beyond_writes_what_is_hidden_dashed_on_its_own_layer() {
    let dir = scratch("beyond");
    let mut e = boxed();
    let (_, g) = export(&mut e, &dir, json!({"camera": front(), "beyond": true}));
    let ls = lines(&g);
    assert!(ls.iter().any(|(l, ..)| l == "0"), "visible lines stay on the base layer");
    assert!(ls.iter().any(|(l, ..)| l == "HIDDEN"), "{ls:?}");
    // the layer is in the layer table, and the entities name a linetype that is there
    assert!(g.contains(&(2, "HIDDEN".to_string())));
    assert_eq!(ls.iter().filter(|(l, ..)| l == "0").count(), 4);
}

#[test]
fn the_same_dxf_writer_is_used_by_sheets_so_sheets_keep_one_layer() {
    let dir = scratch("sheet");
    let mut e = boxed();
    let path = dir.join("s.dxf");
    ok(&mut e, json!({"cmd": "export_sheets", "path": path}));
    let g = pairs(&std::fs::read_to_string(path).unwrap());
    assert!(!g.contains(&(2, "HIDDEN".to_string())));
}

#[test]
fn a_standard_or_saved_view_is_named_and_a_bad_one_is_refused() {
    let dir = scratch("named");
    let mut e = boxed();
    let (_, g) = export(&mut e, &dir, json!({"view": "top"}));
    assert!(!lines(&g).is_empty());
    // an empty model has nothing to export
    let mut empty = Engine::new();
    let r = empty.exec_json(&json!({"cmd": "export_view_dxf", "path": dir.join("e.dxf")}).to_string());
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap().contains("empty"), "{r}");
    // a camera that looks at nothing
    let r = e.exec_json(&json!({"cmd": "export_view_dxf", "path": dir.join("z.dxf"), "camera": {"eye": [1, 1, 1], "target": [1, 1, 1]}}).to_string());
    assert_eq!(r["ok"], false, "{r}");
    assert!(!dir.join("z.dxf").exists());
    // a name that is neither a standard view nor a saved one is refused, not drawn as iso
    let r = e.exec_json(&json!({"cmd": "export_view_dxf", "path": dir.join("n.dxf"), "view": "no such view"}).to_string());
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap().contains("no such view"), "{r}");
    assert!(!dir.join("n.dxf").exists());
    // a saved view's name is a view
    ok(&mut e, json!({"cmd": "save_view", "name": "Kitchen", "eye": [5, -6, 3], "target": [0, 0, 0]}));
    let (_, g) = export(&mut e, &dir, json!({"view": "Kitchen"}));
    assert!(!lines(&g).is_empty());
}

#[test]
fn it_is_a_file_command_an_agent_may_only_write_a_dxf_inside_its_workspace() {
    let dir = scratch("policy");
    let agent = Caller::Mcp(Workspace::at(&dir));
    let vetted = |path: &str| vet(&agent, &mut json!({"cmd": "export_view_dxf", "path": path}));
    assert!(vetted(dir.join("v.dxf").to_str().unwrap()).is_ok());
    assert!(vetted("/etc/passwd.dxf").is_err());
    assert!(vetted(dir.join("v.txt").to_str().unwrap()).is_err());
    assert!(!permits(&Caller::Plugin, "export_view_dxf"), "a plugin never writes files");
}

/// A 6 x 4 x 3 m box with a gable ridge along y at x = 3, 1.5 m above the eaves: the front and back gable edges
/// coincide in a front elevation, which the hidden-line pass cuts into many short pieces.
fn gabled() -> Engine {
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [6, 4, 0]}));
    let f = ok(&mut e, json!({"cmd": "faces"}))["faces"][0]["id"].clone();
    ok(&mut e, json!({"cmd": "pushpull", "face": f, "distance": 3.0}));
    for (a, b) in [([0.0, 0.0, 3.0], [3.0, 0.0, 4.5]), ([3.0, 0.0, 4.5], [6.0, 0.0, 3.0]), ([0.0, 4.0, 3.0], [3.0, 4.0, 4.5]), ([3.0, 4.0, 4.5], [6.0, 4.0, 3.0]), ([3.0, 0.0, 4.5], [3.0, 4.0, 4.5])] {
        ok(&mut e, json!({"cmd": "line", "points": [a, b]}));
    }
    e
}

#[test]
fn coincident_and_cut_edges_come_out_as_one_line_each() {
    let dir = scratch("joined");
    let mut e = gabled();
    let (_, g) = export(&mut e, &dir, json!({"camera": {"eye": [3.0, -30.0, 1.5], "target": [3.0, 0.0, 1.5], "fov": 40}}));
    let ls = lines(&g);
    // the base, the eaves, the two walls and the two roof slopes
    let (w, eave, ridge) = (6000.0, 3000.0, 4500.0);
    let want: [([f64; 2], [f64; 2]); 6] = [([0.0, 0.0], [w, 0.0]), ([0.0, eave], [w, eave]), ([0.0, 0.0], [0.0, eave]), ([w, 0.0], [w, eave]), ([0.0, eave], [w / 2.0, ridge]), ([w / 2.0, ridge], [w, eave])];
    assert_eq!(ls.len(), want.len(), "{ls:?}");
    for (a, b) in want {
        assert!(
            ls.iter().any(|(_, p, q)| (near(p[0], a[0]) && near(p[1], a[1]) && near(q[0], b[0]) && near(q[1], b[1])) || (near(p[0], b[0]) && near(p[1], b[1]) && near(q[0], a[0]) && near(q[1], a[1]))),
            "no line from {a:?} to {b:?} in {ls:?}"
        );
    }
}

/// The sheet scale of the drawing sheet below (1:50) and the gabled box's width on that paper.
const SHEET_SCALE: u32 = 50;
const SHEET_WIDTH_MM: f64 = 6000.0 / SHEET_SCALE as f64;

/// Where the elevation's lower left corner lands on the A3 page (y up), and the box around the drawing.
const SHEET_ORIGIN_MM: [f64; 2] = [110.0, 132.0];
const DRAWING_X_MM: (f64, f64) = (100.0, 240.0);
const DRAWING_Y_MM: (f64, f64) = (125.0, 230.0);

/// A sheet with the gabled box's front elevation.
fn elevation_sheet(e: &mut Engine) -> u64 {
    let s = ok(e, json!({"cmd": "sheet_add", "name": "Front", "paper": "a3"}))["sheet"].as_u64().unwrap();
    ok(e, json!({"cmd": "viewport_add", "sheet": s, "view": {"type": "elevation", "dir": [0, -1, 0]}, "scale": format!("1:{SHEET_SCALE}"), "rect_mm": [20, 20, 300, 200]}));
    s
}

/// The sheet written as `name`, read back.
fn export_sheet(e: &mut Engine, s: u64, dir: &std::path::Path, name: &str) -> String {
    let p = dir.join(name);
    ok(e, json!({"cmd": "export_sheets", "path": p, "pages": [s]}));
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn a_sheets_dxf_joins_an_edges_pieces_but_its_svg_keeps_them() {
    let dir = scratch("sheet");
    let mut e = gabled();
    let s = elevation_sheet(&mut e);
    let dxf = export_sheet(&mut e, s, &dir, "front.dxf");
    let all = lines(&pairs(&dxf));
    // the drawing's lines: the sheet's frame and notes are elsewhere on the page
    let ls: Vec<_> = all.iter().filter(|(_, a, b)| [a, b].iter().all(|p| (DRAWING_X_MM.0..=DRAWING_X_MM.1).contains(&p[0]) && (DRAWING_Y_MM.0..=DRAWING_Y_MM.1).contains(&p[1]))).collect();
    // the six edges of the elevation, in paper millimeters: the base, the eaves, the two walls and the two roof slopes
    let [x0, y0] = SHEET_ORIGIN_MM;
    let (w, eave, ridge) = (SHEET_WIDTH_MM, 3000.0 / f64::from(SHEET_SCALE), 4500.0 / f64::from(SHEET_SCALE));
    let want: [([f64; 2], [f64; 2]); 6] = [
        ([x0, y0], [x0 + w, y0]),
        ([x0, y0 + eave], [x0 + w, y0 + eave]),
        ([x0, y0], [x0, y0 + eave]),
        ([x0 + w, y0], [x0 + w, y0 + eave]),
        ([x0, y0 + eave], [x0 + w / 2.0, y0 + ridge]),
        ([x0 + w / 2.0, y0 + ridge], [x0 + w, y0 + eave]),
    ];
    assert_eq!(ls.len(), want.len(), "{ls:?}");
    for (a, b) in want {
        assert!(
            ls.iter().any(|(_, p, q)| (near(p[0], a[0]) && near(p[1], a[1]) && near(q[0], b[0]) && near(q[1], b[1])) || (near(p[0], b[0]) && near(p[1], b[1]) && near(q[0], a[0]) && near(q[1], a[1]))),
            "no line from {a:?} to {b:?} in {ls:?}"
        );
    }
    // the vector pieces stay separate for the other writers: more paths than the DXF has lines
    let svg = export_sheet(&mut e, s, &dir, "front.svg");
    assert!(svg.matches("<path").count() > all.len(), "the SVG keeps the hidden-line pass's pieces");
}
