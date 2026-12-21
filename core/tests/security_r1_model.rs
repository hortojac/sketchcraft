//! 0.3.24 security round 1, model and commands: size accounting, the active section cap, scene axes, shadow-flag
//! locks, the clearance lint's clock. (F4, F5, F6, M1, M2, M3, M4, L1, L2.)
use serde_json::{json, Value};
use sketchcraft::deadline;
use sketchcraft::policy::{Caller, Workspace};
use sketchcraft::Engine;
use std::time::Duration;

fn agent() -> Caller {
    Caller::Mcp(Workspace::anywhere())
}
fn go(e: &mut Engine, v: Value) -> Value {
    e.exec_json_as(&agent(), &v.to_string())
}
fn rect(e: &mut Engine, x: f64) -> u64 {
    e.exec_json(&json!({"cmd":"rect","from":[x,0,0],"to":[x + 1.0,1,0]}).to_string())["face"].as_u64().unwrap()
}

#[test]
fn back_paint_is_counted_in_the_estimate() {
    let mut e = Engine::new();
    let name = "m".repeat(60_000);
    assert_eq!(go(&mut e, json!({"cmd":"material","name":name,"color":[1,0,0]}))["ok"], true);
    let ids: Vec<u64> = (0..300).map(|i| rect(&mut e, i as f64 * 2.0)).collect();
    let before = e.model.size_estimate();
    let r = go(&mut e, json!({"cmd":"paint","ids":ids,"material":name,"back":true}));
    // 300 x 60 KB = 18 MB of names: either the growth cap refuses it or the estimate shows it
    if r["ok"] == true {
        assert!(e.model.size_estimate() - before > 17_000_000, "estimate grew {}", e.model.size_estimate() - before);
    } else {
        assert!(r["error"].as_str().unwrap().contains("limit"), "{r}");
    }
}

#[test]
fn shadows_active_sections_and_scene_extras_are_counted() {
    let mut e = Engine::new();
    let base = e.model.size_estimate();
    for i in 0..1000u32 {
        e.model.shadows.insert(i + 1, sketchcraft::model::ShadowFlags { cast: false, receive: true });
    }
    assert!(e.model.size_estimate() - base >= 40_000);
    e.model.shadows.clear();
    let base = e.model.size_estimate();
    e.model.active_tag = Some("t".repeat(1000));
    assert!(e.model.size_estimate() - base >= 1000);
    e.model.active_tag = None;
    let base = e.model.size_estimate();
    e.model.views.push(sketchcraft::model::View {
        name: "a".into(),
        eye: [1.0; 3],
        target: [0.0; 3],
        fov: 45.0,
        photo: None,
        style: None,
        tags: None,
        hidden: None,
        section: None,
        only: None,
        axes: None,
        sun: Some(sketchcraft::model::SunWhen { date: "d".repeat(500), time: "t".repeat(500) }),
        active_tag: Some("x".repeat(500)),
    });
    assert!(e.model.size_estimate() - base >= 1500);
    assert!(e.model.text_bytes() >= 1500);
}

#[test]
fn save_view_refuses_junk_sun_and_tag_text() {
    let mut e = Engine::new();
    let junk = "z".repeat(60_000);
    for c in [
        json!({"cmd":"save_view","name":"a","eye":[5,5,5],"target":[0,0,0],"sun_date":format!("2026-06-21-{junk}"),"sun_time":"15:00"}),
        json!({"cmd":"save_view","name":"a","eye":[5,5,5],"target":[0,0,0],"sun_date":"2026-06-21","sun_time":format!("15:00:{junk}")}),
        json!({"cmd":"save_view","name":"a","eye":[5,5,5],"target":[0,0,0],"active_tag":junk}),
        json!({"cmd":"scene_state","sun_date":format!("2026-06-21-{junk}"),"sun_time":"15:00"}),
    ] {
        assert_eq!(go(&mut e, c.clone())["ok"], false, "{}", c.to_string().len());
    }
    assert!(e.model.views.is_empty());
    let ok = go(&mut e, json!({"cmd":"save_view","name":"a","eye":[5,5,5],"target":[0,0,0],"sun_date":"2026-06-21","sun_time":"15:30","active_tag":"Walls"}));
    assert_eq!(ok["ok"], true, "{ok}");
}

#[test]
fn deleting_an_entity_drops_its_shadow_flags() {
    let mut e = Engine::new();
    let f = rect(&mut e, 0.0);
    assert_eq!(go(&mut e, json!({"cmd":"shadow_flags","ids":[f],"cast":false}))["ok"], true);
    assert_eq!(e.model.shadows.len(), 1);
    assert_eq!(go(&mut e, json!({"cmd":"delete","ids":[f]}))["ok"], true);
    assert!(e.model.shadows.is_empty(), "{:?}", e.model.shadows);
}

#[test]
fn shadow_flags_honour_locks() {
    let mut e = Engine::new();
    let g = go(&mut e, json!({"cmd":"begin_group","name":"Wall"}))["group"].as_u64().unwrap();
    rect(&mut e, 0.0);
    go(&mut e, json!({"cmd":"end_group"}));
    let face = *e.model.faces.iter().find(|(_, f)| f.group == Some(g as u32)).unwrap().0 as u64;
    go(&mut e, json!({"cmd":"lock","ids":[g],"locked":true}));
    for id in [g, face] {
        let r = go(&mut e, json!({"cmd":"shadow_flags","ids":[id],"cast":false}));
        assert_eq!(r["ok"], false, "{r}");
    }
    assert!(e.model.shadows.is_empty());
    go(&mut e, json!({"cmd":"lock","ids":[g],"locked":false}));
    assert_eq!(go(&mut e, json!({"cmd":"shadow_flags","ids":[g],"cast":false}))["ok"], true);
}

#[test]
fn active_section_planes_are_capped() {
    let mut e = Engine::new();
    let cap = sketchcraft::model::MAX_ACTIVE_SECTIONS;
    for i in 0..cap {
        let r = go(&mut e, json!({"cmd":"section_plane","origin":[0,0,i as f64],"normal":[0,0,-1],"add":true}));
        assert_eq!(r["ok"], true, "{r}");
    }
    let r = go(&mut e, json!({"cmd":"section_plane","origin":[0,0,99],"normal":[0,0,-1],"add":true}));
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(e.model.active_sections.len(), cap);
    assert_eq!(e.model.sections.len(), cap, "a refused plane isn't kept");
    // activating one more existing plane is refused too; a replacing plane (add false) and an exclusive one still work
    let extra = e.model.sections[0].id;
    go(&mut e, json!({"cmd":"section_edit","id":extra,"active":false}));
    let spare = go(&mut e, json!({"cmd":"section_plane","origin":[0,0,50],"normal":[0,0,-1],"add":true}))["section"].as_u64().unwrap();
    assert_eq!(go(&mut e, json!({"cmd":"section_edit","id":extra,"active":true}))["ok"], false);
    assert_eq!(go(&mut e, json!({"cmd":"section_edit","id":extra,"active":true,"exclusive":true}))["ok"], true);
    assert_eq!(e.model.active_sections, vec![extra as u32]);
    let _ = spare;
    assert_eq!(go(&mut e, json!({"cmd":"section_plane","origin":[0,0,7],"normal":[0,0,-1]}))["ok"], true);
    assert_eq!(e.model.active_sections.len(), 1);
}

#[test]
fn opened_active_sections_are_deduped_checked_and_capped() {
    let mut e = Engine::new();
    let mut doc = serde_json::to_value(&e.model).unwrap();
    let planes: Vec<Value> = (1..=40).map(|i| json!({"id": i, "name": format!("S{i}"), "origin": [0.0, 0.0, i as f64], "normal": [0.0, 0.0, 1.0]})).collect();
    doc["sections"] = json!(planes);
    doc["next_id"] = json!(5000);
    let mut ids: Vec<u64> = (1..=40).collect();
    ids.extend([1, 2, 3, 900_000, 900_001]);
    ids.extend(1_000_000..1_300_000u64);
    doc["active_section"] = json!(ids);
    let mut m: sketchcraft::model::Model = serde_json::from_value(doc).unwrap();
    m.vet_scene_state();
    let cap = sketchcraft::model::MAX_ACTIVE_SECTIONS;
    assert_eq!(m.active_sections, (1..=cap as u32).collect::<Vec<_>>());
    e.model = m;
    assert_eq!(e.model.active_sections.len(), cap);
}

#[test]
fn scene_axes_are_checked_when_saved_and_when_shown() {
    let mut e = Engine::new();
    for axes in [json!([[0, 0, 0], [0, 0, 0], [0, 0, 0]]), json!([[0, 0, 0], [1, 0, 0], [2, 0, 0]]), json!([[0, 0, 0], [1e-300, 0, 0], [0, 1e-300, 0]])] {
        let set = go(&mut e, json!({"cmd":"set_axes","origin":axes[0],"x":axes[1],"y":axes[2]}));
        let r = go(&mut e, json!({"cmd":"save_view","name":"bad","eye":[5,5,5],"target":[0,0,0],"axes":axes}));
        assert_eq!(set["ok"], false, "{set}");
        assert_eq!(r["ok"], false, "save_view took axes set_axes refuses: {r}");
    }
    assert!(e.model.views.is_empty());
    // a scene that came in a file with bad axes: showing it leaves the model's axes alone
    e.model.views.push(sketchcraft::model::View {
        name: "file".into(),
        eye: [5.0; 3],
        target: [0.0; 3],
        fov: 45.0,
        photo: None,
        style: None,
        tags: None,
        hidden: None,
        section: None,
        only: None,
        axes: Some([[0.0; 3]; 3]),
        sun: None,
        active_tag: None,
    });
    assert_eq!(go(&mut e, json!({"cmd":"show_view","name":"file"}))["ok"], true);
    assert!(e.model.axes.is_none());
    // good axes round-trip
    let ok = go(&mut e, json!({"cmd":"save_view","name":"good","eye":[5,5,5],"target":[0,0,0],"axes":[[1,2,0],[0,1,0],[-1,0,0]]}));
    assert_eq!(ok["ok"], true, "{ok}");
    assert_eq!(go(&mut e, json!({"cmd":"show_view","name":"good"}))["ok"], true);
    assert!(e.model.axes.is_some());
}

#[test]
fn clearance_lint_stops_at_the_agents_clock() {
    let mut e = Engine::new();
    let l = 0.8 / 2f64.sqrt();
    for k in 0..2 {
        go(&mut e, json!({"cmd":"begin_group","name":format!("plate{k}")}));
        let dz = k as f64 * 0.3 * 2f64.sqrt();
        let w = 1e-4;
        let items: Vec<Value> = (0..1500).map(|i| {
            let y = i as f64 * w;
            json!([[0.0, y, dz], [l, y, l + dz], [l, y + w, l + dz], [0.0, y + w, dz]])
        }).collect();
        assert_eq!(go(&mut e, json!({"cmd":"polygons","items":items}))["ok"], true);
        go(&mut e, json!({"cmd":"end_group"}));
    }
    deadline::set_limits_for_tests(Some(Duration::from_millis(50)), None);
    let t = std::time::Instant::now();
    let r = go(&mut e, json!({"cmd":"lint_clearance","min_clearance":5000}));
    deadline::set_limits_for_tests(None, None);
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["timed_out"], true, "{r}");
}
