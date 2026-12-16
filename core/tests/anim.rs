//! Object animation (#412): keys on groups and components, evaluating them, saving them. Playing never edits the model.

use serde_json::{json, Value};
use sketchcraft::policy::Caller;
use sketchcraft::Engine;

fn run(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn fails(e: &mut Engine, v: Value) -> String {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], false, "{v} -> {r}");
    r["error"].as_str().unwrap_or_default().to_string()
}

/// A 2 m cube group at the origin; its id.
fn cube(e: &mut Engine, name: &str, at: [f64; 3]) -> u32 {
    let g = run(e, json!({"cmd":"begin_group","name":name}));
    let f = run(e, json!({"cmd":"rect","from":at,"to":[at[0] + 2.0, at[1] + 2.0, at[2]]}));
    run(e, json!({"cmd":"pushpull","face":f["face"],"distance":2}));
    run(e, json!({"cmd":"end_group"}));
    g["group"].as_u64().unwrap() as u32
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn pose(e: &mut Engine, time: f64, id: u32) -> Value {
    let r = run(e, json!({"cmd":"anim_eval","time":time,"ids":[id]}));
    r["poses"][0].clone()
}

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sketchcraft-anim-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn keys_give_the_in_between_poses() {
    let mut e = Engine::new();
    let g = cube(&mut e, "Box", [0.0, 0.0, 0.0]);
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0,"values":{"px":0},"interp":"linear"}));
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"frame":48,"position":[10, 0, 0],"interp":"linear"}));
    // 24 fps by default: frame 48 is 2 s
    let info = run(&mut e, json!({"cmd":"anim_info"}));
    assert_eq!(info["fps"], 24.0);
    assert_eq!(info["end"], 2.0);
    assert_eq!(info["tracks"][0]["channels"]["px"].as_array().unwrap().len(), 2);
    assert!(near(pose(&mut e, 1.0, g)["position"][0].as_f64().unwrap(), 5.0));
    assert!(near(pose(&mut e, 0.5, g)["position"][0].as_f64().unwrap(), 2.5));
    // held after the last key and before the first
    assert!(near(pose(&mut e, 9.0, g)["position"][0].as_f64().unwrap(), 10.0));
    // a channel with no keys stays at rest
    let p = pose(&mut e, 1.0, g);
    assert_eq!(p["scale"], json!([1.0, 1.0, 1.0]));
    assert_eq!(p["visible"], true);
    // the matrix moves a point by the in-between position
    let m: Vec<f64> = p["transform"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!(near(m[12], 5.0) && near(m[13], 0.0));
}

#[test]
fn no_values_keys_the_object_as_it_is_and_a_key_at_the_same_time_replaces_it() {
    let mut e = Engine::new();
    let g = cube(&mut e, "Box", [0.0, 0.0, 0.0]);
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0,"position":[0, 0, 0]}));
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":1,"position":[4, 0, 0],"interp":"linear"}));
    // Set Key at 0.5 s: everything as the animation has it there
    let r = run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0.5}));
    assert_eq!(r["keys"], 10);
    let info = run(&mut e, json!({"cmd":"anim_info","ids":[g]}));
    let px = info["tracks"][0]["channels"]["px"].as_array().unwrap();
    assert_eq!(px.len(), 3);
    // the first key is auto (level at its ends), so halfway to 4 m is 2 m
    assert!(near(px[1]["v"].as_f64().unwrap(), 2.0), "got {px:?}");
    // a key set again at the same time changes it and keeps its curve unless told otherwise
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":1,"values":{"px":8}}));
    let info = run(&mut e, json!({"cmd":"anim_info","ids":[g]}));
    let px = info["tracks"][0]["channels"]["px"].as_array().unwrap();
    assert_eq!(px.len(), 3);
    assert_eq!((px[2]["v"].as_f64().unwrap(), px[2]["interp"].as_str().unwrap()), (8.0, "linear"));
}

#[test]
fn evaluating_and_posing_never_edit_the_model() {
    let mut e = Engine::new();
    let g = cube(&mut e, "Box", [0.0, 0.0, 0.0]);
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0,"position":[0, 0, 0],"rotation":[0, 0, 0]}));
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":2,"position":[10, 0, 0],"rotation":[0, 0, 90],"visible":false}));
    let before = serde_json::to_value(&e.model.vertices).unwrap();
    let depth = e.undo_depth();
    let r = run(&mut e, json!({"cmd":"anim_eval","time":2}));
    assert_eq!(r["poses"][0]["visible"], false);
    assert_eq!(e.undo_depth(), depth, "reading a pose fills no undo");
    let posed = sketchcraft::anim::posed(&e.model, 2.0);
    // the copy moved 10 m, a quarter-turn about its own centre keeps the cube's footprint, and it is hidden
    let (lo, hi) = posed.bounds().unwrap();
    assert!(near(lo.x, 10.0) && near(hi.x, 12.0) && near(lo.y, 0.0) && near(hi.y, 2.0), "{lo:?} {hi:?}");
    assert!(posed.groups[&g].hidden);
    // the model is as it was
    assert_eq!(serde_json::to_value(&e.model.vertices).unwrap(), before);
    assert!(!e.model.groups[&g].hidden);
    assert_eq!(e.undo_depth(), depth);
}

#[test]
fn components_move_by_their_transform() {
    let mut e = Engine::new();
    let g = cube(&mut e, "Post", [0.0, 0.0, 0.0]);
    let inst = run(&mut e, json!({"cmd":"make_component","ids":[g],"name":"Post"}))["instance"].as_u64().unwrap() as u32;
    run(&mut e, json!({"cmd":"anim_key","ids":[inst],"time":0,"position":[0, 0, 0],"scale":1,"interp":"linear"}));
    run(&mut e, json!({"cmd":"anim_key","ids":[inst],"time":1,"position":[0, 3, 0],"scale":2,"interp":"linear"}));
    let own = e.model.instances[&inst].transform;
    let posed = sketchcraft::anim::posed(&e.model, 1.0);
    // scaled 2x about its own origin, then moved 3 m along green
    let t = posed.instances[&inst].transform;
    let o = own.w_axis.truncate();
    assert!(near(t.w_axis.y, o.y + 3.0), "{t:?}");
    assert!(near(t.x_axis.x, own.x_axis.x * 2.0));
    assert_eq!(e.model.instances[&inst].transform, own);
}

#[test]
fn keys_are_saved_in_the_file_and_old_files_still_open() {
    let dir = scratch("save");
    let path = dir.join("a.sketchcraft").to_string_lossy().to_string();
    let mut e = Engine::new();
    let g = cube(&mut e, "Box", [0.0, 0.0, 0.0]);
    run(&mut e, json!({"cmd":"save","path":path}));
    let v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(v.get("anim").is_none(), "no animation: nothing written, so the file is the one old builds wrote");
    let old = std::fs::read(&path).unwrap();
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0.25,"position":[1, 2, 3],"interp":"stepped","ease":"in_out"}));
    run(&mut e, json!({"cmd":"anim_range","fps":30,"start":0,"end":4}));
    run(&mut e, json!({"cmd":"save","path":path}));
    let v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(v.get("anim").is_some());
    assert!(sketchcraft::format::check(&std::fs::read(&path).unwrap()).is_none(), "this build reads it");
    let mut back = Engine::new();
    run(&mut back, json!({"cmd":"open","path":path}));
    let info = run(&mut back, json!({"cmd":"anim_info"}));
    assert_eq!((info["fps"].clone(), info["start"].clone(), info["end"].clone()), (json!(30.0), json!(0.0), json!(4.0)));
    let k = &info["tracks"][0]["channels"]["pz"][0];
    assert_eq!((k["t"].clone(), k["v"].clone(), k["interp"].clone(), k["ease"].clone()), (json!(0.25), json!(3.0), json!("stepped"), json!("in_out")));
    assert_eq!(back.model.anim, e.model.anim);
    // a file from before this existed opens with no animation
    std::fs::write(&path, old).unwrap();
    let mut older = Engine::new();
    run(&mut older, json!({"cmd":"open","path":path}));
    let info = run(&mut older, json!({"cmd":"anim_info"}));
    assert_eq!(info["has_keys"], false);
    assert_eq!(info["tracks"].as_array().unwrap().len(), 0);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn keys_undo_and_redo() {
    let mut e = Engine::new();
    let g = cube(&mut e, "Box", [0.0, 0.0, 0.0]);
    let d = e.undo_depth();
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0,"position":[1, 0, 0]}));
    assert_eq!(e.undo_depth(), d + 1);
    assert!(e.model.anim.has_keys());
    run(&mut e, json!({"cmd":"undo"}));
    assert!(!e.model.anim.has_keys());
    run(&mut e, json!({"cmd":"redo"}));
    assert!(e.model.anim.has_keys());
}

#[test]
fn clearing_and_the_range() {
    let mut e = Engine::new();
    let a = cube(&mut e, "A", [0.0, 0.0, 0.0]);
    let b = cube(&mut e, "B", [5.0, 0.0, 0.0]);
    for id in [a, b] {
        run(&mut e, json!({"cmd":"anim_key","ids":[id],"time":0,"position":[0, 0, 0]}));
        run(&mut e, json!({"cmd":"anim_key","ids":[id],"time":2,"position":[1, 0, 0]}));
    }
    let r = run(&mut e, json!({"cmd":"anim_clear","ids":[a],"channels":["px"],"time":2}));
    assert_eq!(r["removed"], 1);
    let r = run(&mut e, json!({"cmd":"anim_clear","ids":[b]}));
    assert_eq!(r["removed"], 6);
    assert_eq!(r["objects"], 1);
    assert!(fails(&mut e, json!({"cmd":"anim_clear"})).contains("all: true"));
    let r = run(&mut e, json!({"cmd":"anim_range","end":10}));
    assert_eq!(r["end"], 10.0);
    // null puts a bound back to the keys' own
    let r = run(&mut e, json!({"cmd":"anim_range","end":null}));
    assert_eq!(r["end"], 2.0);
    assert!(fails(&mut e, json!({"cmd":"anim_range","fps":0})).contains("fps"));
    run(&mut e, json!({"cmd":"anim_clear","all":true}));
    assert!(e.model.anim.is_empty() || !e.model.anim.has_keys());
}

#[test]
fn bad_input_is_refused_and_changes_nothing() {
    let mut e = Engine::new();
    let g = cube(&mut e, "Box", [0.0, 0.0, 0.0]);
    assert!(fails(&mut e, json!({"cmd":"anim_key","ids":[99999],"time":0})).contains("isn't a group or a component"));
    assert!(fails(&mut e, json!({"cmd":"anim_key","ids":[],"time":0})).contains("ids"));
    assert!(fails(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0,"values":{"wobble":1}})).contains("channel"));
    assert!(fails(&mut e, json!({"cmd":"anim_key","ids":[g],"time":-1,"position":[0, 0, 0]})).contains("time"));
    assert!(fails(&mut e, json!({"cmd":"anim_key","ids":[g],"time":1,"frame":24})).contains("not both"));
    assert!(fails(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0,"interp":"bouncy"})).len() > 0);
    assert!(!e.model.anim.has_keys());
}

#[test]
fn plugins_and_agents_may_use_the_animation_commands() {
    let mut e = Engine::new();
    let g = cube(&mut e, "Box", [0.0, 0.0, 0.0]);
    let r = e.exec_json_as(&Caller::Plugin, &json!({"cmd":"anim_key","ids":[g],"time":0,"position":[1, 0, 0]}).to_string());
    assert_eq!(r["ok"], true, "{r}");
    for c in [json!({"cmd":"anim_info"}), json!({"cmd":"anim_eval","time":0}), json!({"cmd":"anim_range","fps":12}), json!({"cmd":"anim_clear","all":true})] {
        let r = e.exec_json_as(&Caller::Plugin, &c.to_string());
        assert_eq!(r["ok"], true, "{c} -> {r}");
    }
}

#[test]
fn showing_a_pose_changes_what_is_drawn_and_never_the_model() {
    let mut e = Engine::new();
    let g = cube(&mut e, "Box", [0.0, 0.0, 0.0]);
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0,"position":[0, 0, 0],"interp":"linear"}));
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":2,"position":[10, 0, 0],"interp":"linear"}));
    let before = serde_json::to_value(&e.model.vertices).unwrap();
    let depth = e.undo_depth();
    let r = run(&mut e, json!({"cmd":"anim_show","time":1}));
    assert_eq!(r["anim_at"], 1.0);
    assert_eq!(e.undo_depth(), depth, "showing a pose is not a step");
    let shown = e.shown_model();
    let (lo, _) = shown.bounds().unwrap();
    assert!(near(lo.x, 5.0), "{lo:?}");
    drop(shown);
    assert_eq!(serde_json::to_value(&e.model.vertices).unwrap(), before, "the model is where it was");
    // the posed time is where a key goes when none is given, and eval's too
    assert!(near(run(&mut e, json!({"cmd":"anim_eval"}))["time"].as_f64().unwrap(), 1.0));
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"values":{"py":3}}));
    assert_eq!(e.model.anim.tracks[&g].channels[&sketchcraft::anim::Channel::Py].iter().find(|k| k.v == 3.0).unwrap().t, 1.0);
    assert_eq!(e.anim_at, Some(1.0), "keys keep the view");
    // any other change ends it, so the edit lands on the model as it is
    run(&mut e, json!({"cmd":"rect","from":[20,0,0],"to":[21,1,0]}));
    assert_eq!(e.anim_at, None);
    // and no time puts it back
    run(&mut e, json!({"cmd":"anim_show","time":2}));
    run(&mut e, json!({"cmd":"anim_show"}));
    assert_eq!(e.anim_at, None);
}

#[test]
fn the_scene_draws_the_pose_and_lists_the_keys() {
    let mut live = sketchcraft::live::Live::memory(Engine::new());
    let mut go = |v: Value| {
        let r = live.engine.exec_json(&v.to_string());
        assert_eq!(r["ok"], true, "{v} -> {r}");
        r
    };
    let b = go(json!({"cmd":"begin_group","name":"Box"}));
    let f = go(json!({"cmd":"rect","from":[0,0,0],"to":[2,2,0]}));
    go(json!({"cmd":"pushpull","face":f["face"],"distance":2}));
    go(json!({"cmd":"end_group"}));
    let g = b["group"].as_u64().unwrap();
    assert!(live.scene()["anim"].is_null(), "no keys: nothing in the scene");
    let mut go = |v: Value| {
        let r = live.engine.exec_json(&v.to_string());
        assert_eq!(r["ok"], true, "{v} -> {r}");
    };
    go(json!({"cmd":"anim_key","ids":[g],"time":0,"position":[0, 0, 0],"interp":"linear"}));
    go(json!({"cmd":"anim_key","ids":[g],"time":2,"position":[10, 0, 0],"interp":"linear"}));
    let s = live.scene();
    assert!(s["anim"]["tracks"][g.to_string()]["channels"]["px"].is_array(), "{}", s["anim"]);
    assert!(s["anim_at"].is_null());
    let max_x = |s: &Value| s["positions"].as_array().unwrap().chunks(3).map(|p| p[0].as_f64().unwrap()).fold(f64::MIN, f64::max);
    let rest = max_x(&s);
    live.engine.exec_json(&json!({"cmd":"anim_show","time":2}).to_string());
    let s = live.scene();
    assert_eq!(s["anim_at"], 2.0);
    assert!(near(max_x(&s) - rest, 10.0), "{} vs {rest}", max_x(&s));
    live.engine.exec_json(&json!({"cmd":"anim_show"}).to_string());
    assert!(near(max_x(&live.scene()), rest));
}

/// A deleted object's keys used to stay, so the animation (and its video) ran on as long as they did.
#[test]
fn deleting_an_object_takes_its_keys_and_undo_brings_them_back() {
    let mut e = Engine::default();
    let (short, long) = (cube(&mut e, "Short", [0.0; 3]), cube(&mut e, "Long", [5.0, 0.0, 0.0]));
    for (id, end) in [(short, 2), (long, 30)] {
        run(&mut e, json!({"cmd":"anim_key","ids":[id],"time":0,"position":[0, 0, 0]}));
        run(&mut e, json!({"cmd":"anim_key","ids":[id],"time":end,"position":[1, 0, 0]}));
    }
    assert!(near(e.model.anim.range().1, 30.0));
    run(&mut e, json!({"cmd":"delete","ids":[long]}));
    assert!(near(e.model.anim.range().1, 2.0), "{:?}", e.model.anim.range());
    run(&mut e, json!({"cmd":"undo"}));
    assert!(near(e.model.anim.range().1, 30.0), "{:?}", e.model.anim.range());
    assert!(near(pose(&mut e, 30.0, long)["position"][0].as_f64().unwrap(), 1.0));
    run(&mut e, json!({"cmd":"redo"}));
    assert!(near(e.model.anim.range().1, 2.0));
}
