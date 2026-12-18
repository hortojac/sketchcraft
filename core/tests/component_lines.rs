//! Making a component keeps the loose lines and the placed components of the groups it is made from (they were deleted).
use serde_json::{json, Value};
use sketchcraft::Engine;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v}: {r}");
    r
}

#[test]
fn a_groups_loose_lines_go_into_the_component() {
    let mut e = Engine::new();
    let g = ok(&mut e, json!({"cmd": "begin_group", "name": "Sign"}))["group"].clone();
    ok(&mut e, json!({"cmd": "rect", "from": [2, 2, 0], "to": [3, 3, 0]}));
    ok(&mut e, json!({"cmd": "line", "points": [[2, 2, 0], [0, 0, 0]]}));
    ok(&mut e, json!({"cmd": "spline", "points": [[3, 3, 0], [4, 5, 0], [5, 3, 0]]}));
    ok(&mut e, json!({"cmd": "end_group"}));
    let sub = ok(&mut e, json!({"cmd": "begin_group", "name": "Inner"}))["group"].clone();
    ok(&mut e, json!({"cmd": "line", "points": [[2, 3, 0], [2, 9, 0]]}));
    ok(&mut e, json!({"cmd": "end_group"}));
    ok(&mut e, json!({"cmd": "set_parent", "ids": [sub], "parent": g}));
    // a line of nobody's that only touches it stays where it is
    ok(&mut e, json!({"cmd": "line", "points": [[3, 2, 0], [9, 2, 0]]}));
    let c = ok(&mut e, json!({"cmd": "make_component", "ids": [g], "name": "Sign"}));
    let def = &e.model.definitions[&(c["component"].as_u64().unwrap() as _)].model;
    assert_eq!((def.edges.len(), def.faces.len()), (4 + 1 + 24 + 1, 1));
    assert_eq!(def.edges.values().filter(|x| x.curve.is_some()).count(), 24);
    assert_eq!(e.model.edges.len(), 1);
    // all of it is where it was
    let at = e.model.instances[&(c["instance"].as_u64().unwrap() as _)].transform;
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for v in def.vertices.values() {
        let p = at.transform_point3(v.p);
        lo = [lo[0].min(p.x), lo[1].min(p.y)];
        hi = [hi[0].max(p.x), hi[1].max(p.y)];
    }
    assert!((lo[0], lo[1]) == (0., 0.) && (hi[1] - 9.).abs() < 1e-9, "{lo:?} {hi:?}");
    ok(&mut e, json!({"cmd": "undo"}));
    assert_eq!(e.model.edges.len(), 31);
}

#[test]
fn a_component_placed_in_the_group_goes_in_with_it() {
    let mut e = Engine::new();
    let f = ok(&mut e, json!({"cmd": "rect", "from": [20, 2, 0], "to": [23, 3, 0]}))["face"].clone();
    let p = ok(&mut e, json!({"cmd": "make_component", "ids": [f], "name": "Part"}));
    let g = ok(&mut e, json!({"cmd": "begin_group", "name": "Sign"}))["group"].clone();
    ok(&mut e, json!({"cmd": "rect", "from": [2, 2, 0], "to": [3, 3, 0]}));
    ok(&mut e, json!({"cmd": "end_group"}));
    ok(&mut e, json!({"cmd": "set_parent", "ids": [p["instance"]], "parent": g}));
    let before = ok(&mut e, json!({"cmd": "info"}))["bounds"].clone();
    let c = ok(&mut e, json!({"cmd": "make_component", "ids": [g], "name": "Sign"}));
    let def = &e.model.definitions[&(c["component"].as_u64().unwrap() as _)].model;
    assert_eq!(def.instances.values().map(|i| (i.name.as_str(), i.def as u64, i.parent)).collect::<Vec<_>>(), [("Part", p["component"].as_u64().unwrap(), None)]);
    assert_eq!(e.model.instances.len(), 1);
    assert_eq!(ok(&mut e, json!({"cmd": "info"}))["bounds"], before, "and it is where it was");
}
