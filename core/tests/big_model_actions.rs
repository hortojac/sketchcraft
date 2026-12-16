//! #559: on a big model, opening or closing a group sends the page almost nothing (the drawing is the same), and a big
//! model's change is written to its file a moment after the command, not inside it.

use serde_json::{json, Value};
use sketchcraft::live::Live;
use std::path::PathBuf;
use std::time::Duration;

/// the scene's small head (JSON) of the bytes the viewport gets
fn head(buf: &[u8]) -> Value {
    assert_eq!(&buf[..4], b"SCN1");
    let hlen = u32::from_le_bytes(buf[4..8].try_into().unwrap()) as usize;
    let h: Value = serde_json::from_slice(&buf[8..8 + hlen]).unwrap();
    h["scene"].clone()
}

fn run(live: &mut Live, cmd: Value) -> Value {
    let r = live.exec(&cmd);
    assert_eq!(r["ok"], true, "{cmd} -> {r}");
    r
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sc-bigact-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// a model with a group in a group, and a few loose faces
fn with_groups() -> (Live, u64, u64) {
    let mut live = Live::memory(sketchcraft::Engine::new());
    let outer = run(&mut live, json!({"cmd": "begin_group", "name": "Room"}))["group"].as_u64().unwrap();
    run(&mut live, json!({"cmd": "rect", "from": [0, 0, 0], "to": [4, 4, 0]}));
    let inner = run(&mut live, json!({"cmd": "begin_group", "name": "Chair"}))["group"].as_u64().unwrap();
    run(&mut live, json!({"cmd": "rect", "from": [1, 1, 0], "to": [2, 2, 0]}));
    run(&mut live, json!({"cmd": "end_group"}));
    run(&mut live, json!({"cmd": "end_group"}));
    run(&mut live, json!({"cmd": "close"}));
    (live, outer, inner)
}

#[test]
fn opening_and_closing_a_group_sends_no_drawing() {
    let (mut live, outer, _) = with_groups();
    let whole = live.scene_binary_since(None);
    let first = head(&whole);
    let seq = first["srev"].as_u64().unwrap();
    assert!(first.get("same").is_none(), "the first scene is whole");

    run(&mut live, json!({"cmd": "edit", "id": outer}));
    let b = live.scene_binary_since(Some(seq));
    let s = head(&b);
    assert_eq!(s["same"], true, "opening a group draws the same model: only the head is sent");
    assert_eq!(s["base"].as_u64(), Some(seq));
    assert_eq!(s["activeGroup"].as_u64(), Some(outer), "and says which group is open");
    assert!(b.len() < whole.len().min(20_000), "a few hundred bytes, not the model again ({} vs {})", b.len(), whole.len());
    let seq2 = s["srev"].as_u64().unwrap();
    assert!(seq2 > seq);

    // a second Edit and a Close, each from the scene before it
    run(&mut live, json!({"cmd": "close"}));
    let s = head(&live.scene_binary_since(Some(seq2)));
    assert_eq!(s["same"], true, "closing it too");
    assert!(s["activeGroup"].is_null());

    // anything that changes the drawing is not 'same': the rect adds a face
    let seq3 = s["srev"].as_u64().unwrap();
    run(&mut live, json!({"cmd": "rect", "from": [10, 10, 0], "to": [12, 12, 0]}));
    let s = head(&live.scene_binary_since(Some(seq3)));
    assert!(s.get("same").is_none(), "a new face is a change of the drawing");
}

#[test]
fn a_change_between_edit_and_the_next_scene_is_never_taken_for_the_same_drawing() {
    let (mut live, outer, inner) = with_groups();
    let seq = head(&live.scene_binary_since(None))["srev"].as_u64().unwrap();
    run(&mut live, json!({"cmd": "edit", "id": outer}));
    // (the page asked for no scene after the Edit; then a real change)
    run(&mut live, json!({"cmd": "move", "ids": [inner], "by": [3.0, 0.0, 0.0]}));
    let s = head(&live.scene_binary_since(Some(seq)));
    assert!(s.get("same").is_none(), "Edit then a move: the move must show");
    // a scene asked for from a number that is not the last one sent is whole too
    let s = head(&live.scene_binary_since(Some(seq)));
    assert!(s.get("same").is_none());
    // undo takes the move back, and that shows as well
    let seq = head(&live.scene_binary_since(None))["srev"].as_u64().unwrap();
    run(&mut live, json!({"cmd": "undo"}));
    let s = head(&live.scene_binary_since(Some(seq)));
    assert!(s.get("same").is_none(), "undo is a change of the drawing");
}

/// the model saved as the faces in it
fn faces_in_file(doc: &PathBuf) -> usize {
    let v: Value = serde_json::from_slice(&std::fs::read(doc).unwrap()).unwrap();
    v["faces"].as_object().map_or(0, |f| f.len())
}

#[test]
fn a_big_models_change_is_written_a_moment_later_and_a_small_ones_at_once() {
    // small: at once, as ever
    let dir = scratch("small");
    let doc = dir.join("m.sketchcraft");
    let mut live = Live::open(doc.clone());
    run(&mut live, json!({"cmd": "rect", "from": [0, 0, 0], "to": [1, 1, 0]}));
    assert_eq!(faces_in_file(&doc), 1, "a small model is saved inside the command");
    std::fs::remove_dir_all(&dir).ok();

    // big (over 30,000 faces): the file follows after the wait, by the poll or the next command
    let dir = scratch("big");
    let doc = dir.join("m.sketchcraft");
    let mut e = sketchcraft::Engine::new();
    e.model = sketchcraft::bigfix::by_name("flat-150k", 1).unwrap();
    let n = e.model.faces.len();
    std::fs::write(&doc, sketchcraft::format::to_vec(&e.model).unwrap()).unwrap();
    let mut live = Live::open(doc.clone());
    assert_eq!(live.engine.model.faces.len(), n);
    run(&mut live, json!({"cmd": "rect", "from": [-50, -50, 0], "to": [-48, -48, 0]}));
    assert_eq!(faces_in_file(&doc), n, "the file has not been written yet");
    live.housekeeping();
    assert_eq!(faces_in_file(&doc), n, "and not before the wait is over");
    std::thread::sleep(Duration::from_millis(1700));
    live.housekeeping();
    assert_eq!(faces_in_file(&doc), n + 1, "the poll writes it once the wait is over");

    // a command that deletes things is saved after the earlier one is, never ahead of it
    run(&mut live, json!({"cmd": "rect", "from": [-40, -40, 0], "to": [-38, -38, 0]}));
    assert_eq!(faces_in_file(&doc), n + 1);
    let face = *live.engine.model.faces.keys().next_back().unwrap();
    run(&mut live, json!({"cmd": "delete", "ids": [face]}));
    assert_eq!(faces_in_file(&doc), n + 1, "the delete took the earlier change into the file with it");
    live.flush_deferred();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_waiting_big_model_change_is_written_when_the_document_goes_away() {
    let dir = scratch("exit");
    let doc = dir.join("m.sketchcraft");
    let mut e = sketchcraft::Engine::new();
    e.model = sketchcraft::bigfix::by_name("flat-150k", 1).unwrap();
    let n = e.model.faces.len();
    std::fs::write(&doc, sketchcraft::format::to_vec(&e.model).unwrap()).unwrap();
    // flushed on purpose (what the app's quit and the bridge's stop do)
    let mut live = Live::open(doc.clone());
    run(&mut live, json!({"cmd": "rect", "from": [-50, -50, 0], "to": [-48, -48, 0]}));
    assert_eq!(faces_in_file(&doc), n, "not written yet");
    live.flush_on_exit();
    assert_eq!(faces_in_file(&doc), n + 1);
    // and dropped with a change waiting
    run(&mut live, json!({"cmd": "rect", "from": [-40, -40, 0], "to": [-38, -38, 0]}));
    assert_eq!(faces_in_file(&doc), n + 1);
    drop(live);
    assert_eq!(faces_in_file(&doc), n + 2, "dropping the document writes the waiting change");
    std::fs::remove_dir_all(&dir).ok();
}

/// #732: deleting or clearing a guide changes no id and no count of the model's geometry, but the viewport must draw it
/// gone: that scene is never taken for the same drawing, and it carries the guides left.
#[test]
fn deleting_or_clearing_a_guide_is_a_change_of_the_drawing() {
    let (mut live, _, _) = with_groups();
    let a = run(&mut live, json!({"cmd": "guide", "point": [3, 0, 0], "direction": [0, 1, 0]}))["guide"].as_u64().unwrap();
    run(&mut live, json!({"cmd": "guide", "point": [0, 4, 0], "direction": [1, 0, 0]}));
    let seq = head(&live.scene_binary_since(None))["srev"].as_u64().unwrap();

    run(&mut live, json!({"cmd": "delete", "ids": [a]}));
    let s = head(&live.scene_binary_since(Some(seq)));
    assert!(s.get("same").is_none(), "a guide gone is a change of the drawing");
    assert_eq!(s["guides"].as_array().unwrap().len(), 1);
    let seq = s["srev"].as_u64().unwrap();

    run(&mut live, json!({"cmd": "clear_guides"}));
    let s = head(&live.scene_binary_since(Some(seq)));
    assert!(s.get("same").is_none(), "so is clearing them all");
    assert!(s["guides"].as_array().unwrap().is_empty());
}
