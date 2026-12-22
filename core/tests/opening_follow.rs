//! A component that cuts (a door or window from the `opening` command) takes its hole with it (#608), in a wall drawn
//! by hand as in one the Wall tool made: moving it fills the old hole and cuts the new one, deleting it fills the hole,
//! and a copy cuts its own. Each is one Undo step, and the wall stays a closed solid.
//!
//! #608 was first fixed for the Wall tool's walls by 9e1c972d (0.3.18); this covers the walls the Wall tool did not make.

use glam::DVec3;
use serde_json::{json, Value};
use sketchcraft::Engine;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

/// A 6 m wall along x, 0.2 thick, 2.7 tall, drawn with the rectangle and Push/Pull in a group; and its face looking
/// toward -y (at y = 0).
fn wall(e: &mut Engine) -> (u32, u32) {
    let g = ok(e, json!({"cmd": "begin_group", "name": "Wall"}))["group"].as_u64().unwrap() as u32;
    let f = ok(e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [6, 0.2, 0]}))["face"].as_u64().unwrap();
    ok(e, json!({"cmd": "pushpull", "face": f, "distance": 2.7, "toward": [0, 0, 1]}));
    ok(e, json!({"cmd": "end_group"}));
    let front = *e.model.faces.iter().find(|(&k, f)| f.group == Some(g) && e.model.normal(k).y < -0.99).unwrap().0;
    (g, front)
}

fn faces(e: &Engine, g: u32) -> usize {
    e.model.faces.values().filter(|f| f.group == Some(g)).count()
}

fn solid(e: &mut Engine, g: u32) -> bool {
    ok(e, json!({"cmd": "volume", "id": g}))["solid"] == true
}

/// Is there wall at (x, z) on the front, or (`y` = 0.2) the back, face?
fn wall_at(e: &Engine, g: u32, x: f64, z: f64, y: f64) -> bool {
    e.model.faces.iter().any(|(&k, f)| f.group == Some(g) && e.model.contains(k, DVec3::new(x, y, z)))
}

/// Does the wall's bottom face lie under (x, 0.1)?
fn floor(e: &Engine, g: u32, x: f64) -> bool {
    e.model.faces.iter().any(|(&k, f)| f.group == Some(g) && e.model.normal(k).z < -0.99 && e.model.contains(k, DVec3::new(x, 0.1, 0.0)))
}

fn window(e: &mut Engine, front: u32, x: f64) -> u32 {
    ok(e, json!({"cmd": "opening", "kind": "window", "host": front, "at": [x, 0, 1.5], "width": 1.0, "height": 1.2, "sill": 0.9}))["instance"].as_u64().unwrap() as u32
}

fn door(e: &mut Engine, front: u32, x: f64) -> u32 {
    ok(e, json!({"cmd": "opening", "kind": "door", "host": front, "at": [x, 0, 1.0], "width": 0.9, "height": 2.1}))["instance"].as_u64().unwrap() as u32
}

/// The hole is open through both faces at (x, z).
fn open_at(e: &Engine, g: u32, x: f64, z: f64) -> bool {
    !wall_at(e, g, x, z, 0.0) && !wall_at(e, g, x, z, 0.2)
}

/// The wall is whole at (x, z) on both faces.
fn whole_at(e: &Engine, g: u32, x: f64, z: f64) -> bool {
    wall_at(e, g, x, z, 0.0) && wall_at(e, g, x, z, 0.2)
}

#[test]
fn a_window_moved_along_a_hand_drawn_wall_takes_its_hole() {
    let mut e = Engine::new();
    let (g, front) = wall(&mut e);
    let whole = faces(&e, g);
    let inst = window(&mut e, front, 2.0);
    let cut = faces(&e, g);
    assert!(open_at(&e, g, 2.0, 1.5));
    ok(&mut e, json!({"cmd": "move", "ids": [inst], "by": [1.5, 0, 0]}));
    assert!(whole_at(&e, g, 2.0, 1.5), "the old hole is filled, front and back");
    assert!(open_at(&e, g, 3.5, 1.5), "and the new one is cut");
    assert_eq!(faces(&e, g), cut, "as many faces as one hole has");
    assert!(solid(&mut e, g), "the wall is still a closed solid");
    ok(&mut e, json!({"cmd": "undo"}));
    assert!(open_at(&e, g, 2.0, 1.5) && whole_at(&e, g, 3.5, 1.5), "one Undo puts it all back");
    ok(&mut e, json!({"cmd": "delete", "ids": [inst]}));
    assert_eq!(faces(&e, g), whole, "deleting it later leaves the plain wall: no stray faces or seams");
}

#[test]
fn a_window_turned_along_a_wall_takes_its_hole() {
    // #846/#22: rotating a door or window re-cuts the wall, the same as moving it does.
    let mut e = Engine::new();
    let (g, front) = wall(&mut e);
    let inst = window(&mut e, front, 2.0);
    let cut = faces(&e, g);
    assert!(open_at(&e, g, 2.0, 1.5));
    // 180 deg about a point on the front plane at x = 3: the window swings to x = 4, still on the wall
    ok(&mut e, json!({"cmd": "rotate", "ids": [inst], "center": [3, 0, 1.35], "axis": [0, 0, 1], "angle": 180}));
    assert!(whole_at(&e, g, 2.0, 1.5), "the old hole is filled, front and back");
    assert!(open_at(&e, g, 4.0, 1.5), "and a new one is cut where it lands");
    assert_eq!(faces(&e, g), cut, "as many faces as one hole has");
    assert!(solid(&mut e, g), "the wall is still a closed solid");
    ok(&mut e, json!({"cmd": "undo"}));
    assert!(open_at(&e, g, 2.0, 1.5) && whole_at(&e, g, 4.0, 1.5), "one Undo puts it all back");
}

#[test]
fn a_window_scaled_along_a_wall_takes_its_hole() {
    // #846/#22: scaling a door or window re-cuts the wall, the same as moving it does.
    let mut e = Engine::new();
    let (g, front) = wall(&mut e);
    let inst = window(&mut e, front, 2.0);
    assert!(open_at(&e, g, 2.0, 1.5));
    // scale x by 2 about the origin: the window slides to x = 4 and widens
    ok(&mut e, json!({"cmd": "scale", "ids": [inst], "center": [0, 0, 0], "factor": [2, 1, 1]}));
    assert!(whole_at(&e, g, 2.0, 1.5), "the old hole is filled");
    assert!(open_at(&e, g, 4.0, 1.5), "and a new one is cut where it lands");
    assert!(solid(&mut e, g), "the wall is still a closed solid");
    ok(&mut e, json!({"cmd": "undo"}));
    assert!(open_at(&e, g, 2.0, 1.5), "one Undo puts it back");
}

#[test]
fn a_window_moved_off_the_wall_leaves_the_wall_whole() {
    let mut e = Engine::new();
    let (g, front) = wall(&mut e);
    let whole = faces(&e, g);
    let inst = window(&mut e, front, 2.0);
    ok(&mut e, json!({"cmd": "move", "ids": [inst], "by": [0, -1, 0]}));
    assert_eq!(faces(&e, g), whole, "the wall is the plain box again");
    assert!(whole_at(&e, g, 2.0, 1.5) && solid(&mut e, g));
    // and moved back onto it, it cuts again
    ok(&mut e, json!({"cmd": "move", "ids": [inst], "by": [0, 1, 0]}));
    assert!(open_at(&e, g, 2.0, 1.5) && solid(&mut e, g));
}

#[test]
fn deleting_a_window_fills_its_hole_and_one_undo_opens_it() {
    let mut e = Engine::new();
    let (g, front) = wall(&mut e);
    let whole = faces(&e, g);
    let a = window(&mut e, front, 1.5);
    let b = window(&mut e, front, 4.0);
    ok(&mut e, json!({"cmd": "delete", "ids": [a]}));
    assert!(whole_at(&e, g, 1.5, 1.5), "the window's hole is filled");
    assert!(open_at(&e, g, 4.0, 1.5), "the other window's is still open");
    assert!(solid(&mut e, g));
    ok(&mut e, json!({"cmd": "undo"}));
    assert!(open_at(&e, g, 1.5, 1.5), "one Undo brings the window and its hole back");
    assert!(e.model.instances.contains_key(&a));
    ok(&mut e, json!({"cmd": "delete", "ids": [a, b]}));
    assert_eq!(faces(&e, g), whole, "both gone: the plain wall");
    assert!(solid(&mut e, g));
}

#[test]
fn a_door_cut_at_the_floor_moves_and_goes_with_its_doorway() {
    let mut e = Engine::new();
    let (g, front) = wall(&mut e);
    let whole = faces(&e, g);
    let d = door(&mut e, front, 2.0);
    assert!(open_at(&e, g, 2.0, 0.05), "open down to the floor");
    ok(&mut e, json!({"cmd": "move", "ids": [d], "by": [2.0, 0, 0]}));
    assert!(whole_at(&e, g, 2.0, 0.05), "the old doorway is filled down to the floor");
    assert!(open_at(&e, g, 4.0, 0.05), "and the new one is cut");
    assert!(floor(&e, g, 2.0), "the wall's bottom face is whole under the old doorway");
    assert!(!floor(&e, g, 4.0), "and open under the new one");
    assert!(solid(&mut e, g));
    ok(&mut e, json!({"cmd": "delete", "ids": [d]}));
    assert_eq!(faces(&e, g), whole, "deleting the door leaves the plain wall");
    assert!(floor(&e, g, 4.0) && solid(&mut e, g));
}

#[test]
fn a_copy_of_a_window_cuts_its_own_hole() {
    let mut e = Engine::new();
    let (g, front) = wall(&mut e);
    let inst = window(&mut e, front, 1.5);
    let copies = ok(&mut e, json!({"cmd": "duplicate", "ids": [inst], "by": [2.5, 0, 0]}))["ids"].clone();
    let copy = copies[0].as_u64().unwrap() as u32;
    assert!(open_at(&e, g, 1.5, 1.5), "the first is still open");
    assert!(open_at(&e, g, 4.0, 1.5), "the copy has a hole of its own");
    assert!(solid(&mut e, g));
    ok(&mut e, json!({"cmd": "delete", "ids": [copy]}));
    assert!(whole_at(&e, g, 4.0, 1.5) && open_at(&e, g, 1.5, 1.5), "deleting the copy fills only its hole");
    // copied in the same place, nothing new to cut
    let same = ok(&mut e, json!({"cmd": "duplicate", "ids": [inst], "by": [0, 0, 0]}));
    assert_eq!(same["ok"], true);
    assert!(open_at(&e, g, 1.5, 1.5) && solid(&mut e, g));
}

#[test]
fn a_wall_and_its_window_moved_together_keep_the_hole() {
    let mut e = Engine::new();
    let (g, front) = wall(&mut e);
    let inst = window(&mut e, front, 2.0);
    let before = faces(&e, g);
    ok(&mut e, json!({"cmd": "move", "ids": [g, inst], "by": [0, 5, 0]}));
    assert_eq!(faces(&e, g), before, "the hole moved with the wall");
    assert!(solid(&mut e, g));
}

#[test]
fn a_hand_edited_wall_the_wall_tool_made_fills_the_hole_too() {
    let mut e = Engine::new();
    let g = ok(&mut e, json!({"cmd": "wall", "points": [[0, 0, 0], [6, 0, 0]], "thickness": 0.2, "height": 2.7}))["group"].as_u64().unwrap() as u32;
    let front = *e.model.faces.iter().find(|(&k, f)| f.group == Some(g) && e.model.normal(k).y < -0.99 && f.outer.len() == 4).unwrap().0;
    let inst = window(&mut e, front, 2.0);
    // pushing a bit of the wall's side in is a hand edit: the wall can't be rebuilt around its openings any more
    ok(&mut e, json!({"cmd": "pushpull", "face": front, "distance": -0.01}));
    assert_eq!(ok(&mut e, json!({"cmd": "part_info", "group": g}))["edited"], true);
    ok(&mut e, json!({"cmd": "delete", "ids": [inst]}));
    assert!(wall_at(&e, g, 2.0, 1.5, -0.1 + 0.01), "the hole is filled even though the wall can't be rebuilt");
}

#[test]
fn a_copy_in_a_wall_the_wall_tool_made_cuts_and_the_wall_stays_rebuildable() {
    let mut e = Engine::new();
    let g = ok(&mut e, json!({"cmd": "wall", "points": [[0, 0, 0], [6, 0, 0]], "thickness": 0.2, "height": 2.7}))["group"].as_u64().unwrap() as u32;
    let front = *e.model.faces.iter().find(|(&k, f)| f.group == Some(g) && e.model.normal(k).y < -0.99 && f.outer.len() == 4).unwrap().0;
    let inst = window(&mut e, front, 1.5);
    ok(&mut e, json!({"cmd": "duplicate", "ids": [inst], "by": [2.5, 0, 0]}));
    assert!(!wall_at(&e, g, 4.0, 1.5, -0.1), "the copy cuts its hole");
    assert_eq!(ok(&mut e, json!({"cmd": "part_info", "group": g}))["edited"], false, "and the wall is still the Wall tool's, as made");
    assert!(solid(&mut e, g));
}
