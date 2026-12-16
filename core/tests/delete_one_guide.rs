//! #732: one construction guide can be deleted by id (undoable), the others stay; "clear_guides" still clears all.

use serde_json::{json, Value};
use sketchcraft::Engine;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn guide_ids(e: &Engine) -> Vec<u64> {
    sketchcraft::scene::build(&e.model, e.ctx)["guides"].as_array().unwrap().iter().map(|g| g["id"].as_u64().unwrap()).collect()
}

fn three_guides(e: &mut Engine) -> [u64; 3] {
    let a = ok(e, json!({"cmd": "guide", "point": [3, 0, 0], "direction": [0, 1, 0]}))["guide"].as_u64().unwrap();
    let b = ok(e, json!({"cmd": "guide", "point": [0, 4, 0], "direction": [1, 0, 0]}))["guide"].as_u64().unwrap();
    let c = ok(e, json!({"cmd": "guide", "point": [1, 1, 0]}))["guide"].as_u64().unwrap();
    [a, b, c]
}

#[test]
fn delete_removes_only_the_named_guide_and_undo_brings_it_back() {
    let mut e = Engine::new();
    let [a, b, c] = three_guides(&mut e);
    ok(&mut e, json!({"cmd": "delete", "ids": [b]}));
    assert_eq!(guide_ids(&e), vec![a, c]);
    ok(&mut e, json!({"cmd": "undo"}));
    assert_eq!(guide_ids(&e), vec![a, b, c]);
    ok(&mut e, json!({"cmd": "redo"}));
    assert_eq!(guide_ids(&e), vec![a, c]);
}

#[test]
fn several_guides_go_in_one_step_and_clear_guides_still_clears_the_rest() {
    let mut e = Engine::new();
    let [a, b, c] = three_guides(&mut e);
    ok(&mut e, json!({"cmd": "delete", "ids": [a, c]}));
    assert_eq!(guide_ids(&e), vec![b]);
    ok(&mut e, json!({"cmd": "undo"}));
    assert_eq!(guide_ids(&e).len(), 3, "one undo for both");
    ok(&mut e, json!({"cmd": "clear_guides"}));
    assert!(guide_ids(&e).is_empty());
}

#[test]
fn an_id_that_is_not_there_is_refused_and_nothing_changes() {
    let mut e = Engine::new();
    let [a, b, c] = three_guides(&mut e);
    let r = e.exec_json(&json!({"cmd": "delete", "ids": [a, 9999]}).to_string());
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(guide_ids(&e), vec![a, b, c], "a refused delete leaves every guide");
}
