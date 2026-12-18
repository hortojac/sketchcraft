//! Editing curves by their points (#770).
use serde_json::{json, Value};
use sketchcraft::Engine;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v}: {r}");
    r
}
fn no(e: &mut Engine, v: Value) -> String {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], false, "{v}: {r}");
    r["error"].as_str().unwrap().to_string()
}
fn near(a: &Value, b: &Value) -> bool {
    let f = |v: &Value| v.as_array().unwrap().iter().flat_map(|p| p.as_array().unwrap().iter().map(|x| x.as_f64().unwrap())).collect::<Vec<_>>();
    let (a, b) = (f(a), f(b));
    a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-6)
}
fn count(e: &Engine) -> (usize, usize, usize) {
    (e.model.vertices.len(), e.model.edges.len(), e.model.faces.len())
}
/// every edge and face names corners that exist, and no corner is left over
fn sound(e: &Engine) {
    let m = &e.model;
    let mut used = std::collections::BTreeSet::new();
    for x in m.edges.values() {
        used.extend([x.a, x.b]);
    }
    for f in m.faces.values() {
        used.extend(f.loops().flatten());
    }
    assert_eq!(used, m.vertices.keys().copied().collect());
}
const WAVE: [[f64; 3]; 4] = [[0., 0., 0.], [1., 1., 0.], [2., 0., 0.], [3., 1., 0.]];

#[test]
fn a_curve_gives_back_the_points_it_was_drawn_with_wherever_it_goes() {
    let mut e = Engine::new();
    let edge = ok(&mut e, json!({"cmd": "spline", "points": WAVE}))["edges"][5].clone();
    let p = ok(&mut e, json!({"cmd": "curve_points", "edge": edge}));
    assert!(near(&p["points"], &json!(WAVE)), "{p}");
    assert_eq!((&p["closed"], &p["segments"], &p["drawn"]), (&json!(false), &json!(12), &json!(true)));
    // reading is not a change
    assert_eq!(ok(&mut e, json!({"cmd": "undo"}))["ok"], true);
    assert_eq!(count(&e), (0, 0, 0));
    ok(&mut e, json!({"cmd": "redo"}));
    // moved and turned, then saved and opened
    let ids: Vec<u64> = e.model.edges.keys().map(|k| *k as u64).collect();
    ok(&mut e, json!({"cmd": "move", "ids": ids, "by": [10, 0, 2]}));
    let text = serde_json::to_string(&e.model).unwrap();
    e.model = serde_json::from_str(&text).unwrap();
    let p = ok(&mut e, json!({"cmd": "curve_points", "edge": edge}));
    assert!(near(&p["points"], &json!(WAVE.map(|[x, y, z]| [x + 10., y, z + 2.]))), "{p}");
}

#[test]
fn points_move_come_and_go_and_undo_takes_each_back() {
    let mut e = Engine::new();
    let edge = ok(&mut e, json!({"cmd": "spline", "points": WAVE}))["edges"][0].clone();
    let was = count(&e);
    let moved = json!([[0, 0, 0], [1, 3, 0], [2, 0, 0], [3, 1, 0]]);
    let r = ok(&mut e, json!({"cmd": "curve_edit", "edge": edge, "points": moved}));
    assert_eq!(count(&e), was);
    assert!(near(&ok(&mut e, json!({"cmd": "curve_points", "edge": edge}))["points"], &moved));
    // the same edges as drawing it that way
    let mut other = Engine::new();
    ok(&mut other, json!({"cmd": "spline", "points": moved}));
    let at = |e: &Engine| { let mut v: Vec<_> = e.model.vertices.values().map(|v| v.p.to_array().map(|x| (x * 1e6).round() as i64)).collect(); v.sort(); v };
    assert_eq!(at(&e), at(&other));
    // one more, then two fewer
    let more = json!([[0, 0, 0], [1, 3, 0], [1.5, 1, 0], [2, 0, 0], [3, 1, 0]]);
    let r2 = ok(&mut e, json!({"cmd": "curve_edit", "edge": r["edges"][3], "points": more}));
    assert_eq!((&r2["curve"], r2["edges"].as_array().unwrap().len()), (&r["curve"], 48));
    let p = ok(&mut e, json!({"cmd": "curve_points", "edge": r2["edges"][0]}));
    assert!(near(&p["points"], &more), "{p}");
    sound(&e);
    let few = json!([[0, 0, 0], [1, 3, 0], [3, 1, 0]]);
    let r3 = ok(&mut e, json!({"cmd": "curve_edit", "edge": r2["edges"][0], "points": few, "segments": 5}));
    assert_eq!(count(&e), (11, 10, 0));
    assert!(near(&ok(&mut e, json!({"cmd": "curve_points", "edge": r3["edges"][9]}))["points"], &few));
    for _ in 0..3 {
        ok(&mut e, json!({"cmd": "undo"}));
    }
    assert!(near(&ok(&mut e, json!({"cmd": "curve_points", "edge": edge}))["points"], &json!(WAVE)));
    assert!(no(&mut e, json!({"cmd": "curve_edit", "edge": edge, "points": [[0, 0, 0]]})).contains("at least 2"));
}

#[test]
fn a_closed_curve_keeps_its_face_and_its_paint() {
    let mut e = Engine::new();
    let ring = [[0., 0., 0.], [4., 0., 0.], [4., 4., 0.], [0., 4., 0.]];
    let r = ok(&mut e, json!({"cmd": "spline", "points": ring, "closed": true}));
    let face = r["face"].clone();
    ok(&mut e, json!({"cmd": "paint", "ids": [face], "color": [1, 0, 0]}));
    let p = ok(&mut e, json!({"cmd": "curve_points", "edge": r["edges"][7]}));
    assert!(p["closed"] == true && near(&p["points"], &json!(ring)), "{p}");
    for points in [json!([[0, 0, 0], [4, 0, 0], [6, 6, 0], [0, 4, 0]]), json!([[0, 0, 0], [4, 0, 0], [6, 3, 0], [6, 6, 0], [0, 4, 0]]), json!([[0, 0, 0], [4, 0, 0], [6, 6, 0]])] {
        let edge = *e.model.edges.keys().next().unwrap();
        ok(&mut e, json!({"cmd": "curve_edit", "edge": edge, "points": points}));
        let edge = *e.model.edges.keys().next().unwrap();
        assert!(near(&ok(&mut e, json!({"cmd": "curve_points", "edge": edge}))["points"], &points));
        assert_eq!(e.model.faces.len(), 1);
        let f = &e.model.faces[&(face.as_u64().unwrap() as _)];
        assert!(f.material.is_some() && f.outer.len() == e.model.edges.len());
        sound(&e);
    }
    let edge = *e.model.edges.keys().next().unwrap();
    let why = no(&mut e, json!({"cmd": "curve_edit", "edge": edge, "points": [[0, 0, 0], [4, 4, 0], [4, 0, 0], [0, 4, 0]]}));
    assert!(why.contains("cross"), "{why}");
}

#[test]
fn a_curve_that_is_part_of_an_outline_reshapes_the_face() {
    let mut e = Engine::new();
    let r = ok(&mut e, json!({"cmd": "spline", "points": [[0, 0, 0], [2, 2, 0], [4, 0, 0]]}));
    ok(&mut e, json!({"cmd": "line", "points": [[4, 0, 0], [4, -3, 0]]}));
    ok(&mut e, json!({"cmd": "line", "points": [[4, -3, 0], [0, -3, 0]]}));
    ok(&mut e, json!({"cmd": "line", "points": [[0, -3, 0], [0, 0, 0]]}));
    if e.model.faces.is_empty() {
        ok(&mut e, json!({"cmd": "make_faces"}));
    }
    assert_eq!(e.model.faces.len(), 1);
    let area = |e: &Engine| { let f = e.model.faces.values().next().unwrap(); let p = e.model.pts(&f.outer); (0..p.len()).map(|i| p[i].x * p[(i + 1) % p.len()].y - p[i].y * p[(i + 1) % p.len()].x).sum::<f64>().abs() / 2. };
    let was = area(&e);
    ok(&mut e, json!({"cmd": "curve_edit", "edge": r["edges"][0], "points": [[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0]]}));
    assert!(e.model.faces.len() == 1 && area(&e) > was + 0.5, "{was} {}", area(&e));
    sound(&e);
}

#[test]
fn a_solid_made_from_a_curve_follows_a_moved_point_but_takes_no_new_ones() {
    let mut e = Engine::new();
    let ring = json!([[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]]);
    let r = ok(&mut e, json!({"cmd": "spline", "points": ring, "closed": true, "segments": 6}));
    ok(&mut e, json!({"cmd": "pushpull", "face": r["face"], "distance": 2}));
    let edge = r["edges"][0].clone();
    let was = count(&e);
    let points = ok(&mut e, json!({"cmd": "curve_points", "edge": edge}))["points"].clone();
    let mut to = points.clone();
    to[0] = json!([-1, -1, points[0][2]]);
    ok(&mut e, json!({"cmd": "curve_edit", "edge": edge, "points": to}));
    assert_eq!(count(&e).0, was.0);
    sound(&e);
    to.as_array_mut().unwrap().push(json!([-1, 2, points[0][2]]));
    let before = serde_json::to_string(&e.model).unwrap();
    assert!(no(&mut e, json!({"cmd": "curve_edit", "edge": edge, "points": to})).contains("joined to the middle"));
    assert_eq!(before, serde_json::to_string(&e.model).unwrap());
}

#[test]
fn arcs_circles_and_welded_lines_get_points_that_keep_their_shape() {
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "arc", "start": [0, 0, 0], "end": [4, 0, 0], "bulge": 1.5, "normal": [0, 0, 1], "segments": 24}));
    let edge = *e.model.edges.keys().next().unwrap();
    let old: Vec<_> = e.model.vertices.values().map(|v| v.p).collect();
    let p = ok(&mut e, json!({"cmd": "curve_points", "edge": edge}));
    let n = p["points"].as_array().unwrap().len();
    assert!(p["drawn"] == false && (3..=8).contains(&n), "{p}");
    ok(&mut e, json!({"cmd": "curve_edit", "edge": edge, "points": p["points"]}));
    let m = &e.model;
    let far = old.iter().map(|&q| m.edges.values().map(|x| { let (a, b) = (m.p(x.a), m.p(x.b)); let t = ((q - a).dot(b - a) / (b - a).length_squared()).clamp(0., 1.); q.distance(a + (b - a) * t) }).fold(f64::MAX, f64::min)).fold(0., f64::max);
    assert!(far < 0.05, "{far}");
    let edge = *e.model.edges.keys().next().unwrap();
    assert_eq!(ok(&mut e, json!({"cmd": "curve_points", "edge": edge}))["drawn"], true);

    // a coarse arc gets few points, and no fewer edges
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "arc", "start": [0, 0, 0], "end": [6, 0, 0], "bulge": 2, "normal": [0, 0, 1], "segments": 12}));
    let edge = *e.model.edges.keys().next().unwrap();
    let p = ok(&mut e, json!({"cmd": "curve_points", "edge": edge}));
    let n = p["points"].as_array().unwrap().len();
    assert!(n <= 7 && p["segments"] == 2, "{p}");

    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "circle", "center": [0, 0, 0], "radius": 2}));
    let edge = *e.model.edges.keys().next().unwrap();
    let p = ok(&mut e, json!({"cmd": "curve_points", "edge": edge}));
    assert!(p["closed"] == true && p["points"].as_array().unwrap().len() <= 12, "{p}");

    let mut e = Engine::new();
    let a = ok(&mut e, json!({"cmd": "line", "points": [[0, 0, 0], [1, 0, 0]]}))["edges"][0].clone();
    assert!(no(&mut e, json!({"cmd": "curve_points", "edge": a})).contains("isn't part of a curve"));
    let b = ok(&mut e, json!({"cmd": "line", "points": [[1, 0, 0], [1, 1, 0]]}))["edges"][0].clone();
    ok(&mut e, json!({"cmd": "weld", "edges": [a, b]}));
    assert!(near(&ok(&mut e, json!({"cmd": "curve_points", "edge": a}))["points"], &json!([[0, 0, 0], [1, 0, 0], [1, 1, 0]])));
}

#[test]
fn a_copied_groups_curve_has_its_own_points() {
    let mut e = Engine::new();
    let g = ok(&mut e, json!({"cmd": "begin_group", "name": "g"}))["group"].clone();
    ok(&mut e, json!({"cmd": "spline", "points": WAVE}));
    ok(&mut e, json!({"cmd": "end_group"}));
    ok(&mut e, json!({"cmd": "copy", "group": g, "by": [0, 10, 0]}));
    let mut seen = vec![];
    for group in e.model.groups.keys().copied().collect::<Vec<_>>() {
        let edge = *e.model.edges.iter().find(|(_, x)| x.group == Some(group)).unwrap().0;
        let p = ok(&mut e, json!({"cmd": "curve_points", "edge": edge}));
        assert_eq!((p["points"].as_array().unwrap().len(), &p["drawn"]), (4, &json!(true)));
        seen.push(p["curve"].clone());
    }
    assert!(seen.len() == 2 && seen[0] != seen[1]);
}

#[test]
fn a_curve_made_into_a_component_can_still_be_edited_there() {
    let mut e = Engine::new();
    let ring = [[10., 0., 0.], [14., 0., 0.], [14., 4., 0.], [10., 4., 0.]];
    let r = ok(&mut e, json!({"cmd": "spline", "points": ring, "closed": true}));
    let c = ok(&mut e, json!({"cmd": "make_component", "ids": [r["face"]], "name": "Leaf"}));
    ok(&mut e, json!({"cmd": "edit", "id": c["instance"]}));
    let def = &e.model.definitions[&(c["component"].as_u64().unwrap() as _)].model;
    let edge = *def.edges.keys().next().unwrap();
    let p = ok(&mut e, json!({"cmd": "curve_points", "edge": edge}));
    assert!(p["drawn"] == true && p["closed"] == true && p["points"].as_array().unwrap().len() == 4, "{p}");
    let mut to = p["points"].clone();
    to.as_array_mut().unwrap().pop();
    ok(&mut e, json!({"cmd": "curve_edit", "edge": edge, "points": to}));
}
