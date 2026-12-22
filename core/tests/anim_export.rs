//! Object animation (#412), part 3: nested poses, the graph's curves, the animation as a GIF, and as glTF animation tracks.

use serde_json::{json, Value};
use sketchcraft::policy::Caller;
use sketchcraft::Engine;

fn run(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn cube(e: &mut Engine, name: &str, at: [f64; 3], size: f64) -> u32 {
    let g = run(e, json!({"cmd":"begin_group","name":name}));
    let f = run(e, json!({"cmd":"rect","from":at,"to":[at[0] + size, at[1] + size, at[2]]}));
    run(e, json!({"cmd":"pushpull","face":f["face"],"distance":size}));
    run(e, json!({"cmd":"end_group"}));
    g["group"].as_u64().unwrap() as u32
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5
}

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sketchcraft-animx-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The JSON and the binary chunk of a .glb
fn glb(path: &std::path::Path) -> (Value, Vec<u8>) {
    let b = std::fs::read(path).unwrap();
    assert_eq!(&b[0..4], b"glTF");
    let jl = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let js: Value = serde_json::from_slice(&b[20..20 + jl]).unwrap();
    let bl = u32::from_le_bytes(b[20 + jl..24 + jl].try_into().unwrap()) as usize;
    (js, b[28 + jl..28 + jl + bl].to_vec())
}

/// Floats of an accessor (any type), from the binary chunk
fn floats(js: &Value, bin: &[u8], acc: usize) -> Vec<f32> {
    let a = &js["accessors"][acc];
    let view = &js["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
    let off = view["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
    let width = match a["type"].as_str().unwrap() {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        t => panic!("{t}"),
    };
    let n = a["count"].as_u64().unwrap() as usize * width;
    (0..n).map(|i| f32::from_le_bytes(bin[off + i * 4..off + i * 4 + 4].try_into().unwrap())).collect()
}

#[test]
fn what_is_animated_inside_an_animated_group_moves_first_and_is_carried() {
    let mut e = Engine::new();
    // a big box, and a small one beside it that is put inside it
    let outer = cube(&mut e, "Outer", [0.0, 0.0, 0.0], 2.0);
    let inner = cube(&mut e, "Inner", [4.0, 0.0, 0.0], 1.0);
    run(&mut e, json!({"cmd":"set_parent","ids":[inner],"parent":outer}));
    // the small one slides 1 m along red, the big one turns a quarter about its own centre (which includes the small one)
    run(&mut e, json!({"cmd":"anim_key","ids":[inner],"time":0,"position":[0, 0, 0],"interp":"linear"}));
    run(&mut e, json!({"cmd":"anim_key","ids":[inner],"time":1,"position":[1, 0, 0],"interp":"linear"}));
    run(&mut e, json!({"cmd":"anim_key","ids":[outer],"time":0,"rotation":[0, 0, 0],"interp":"linear"}));
    run(&mut e, json!({"cmd":"anim_key","ids":[outer],"time":1,"rotation":[0, 0, 90],"interp":"linear"}));
    let at1 = sketchcraft::anim::posed(&e.model, 1.0);
    // the inner box's corners: slid first (x 5 to 6), then everything turned 90 degrees about the centre of x 0..5, y 0..2
    let centre = (2.5, 1.0);
    let rot = |x: f64, y: f64| (centre.0 - (y - centre.1), centre.1 + (x - centre.0));
    let moved: Vec<_> = at1.vertices.values().filter(|v| v.group == Some(inner)).map(|v| (v.p.x, v.p.y)).collect();
    assert!(!moved.is_empty());
    let want: Vec<_> = e.model.vertices.values().filter(|v| v.group == Some(inner)).map(|v| rot(v.p.x + 1.0, v.p.y)).collect();
    for ((x, y), (wx, wy)) in moved.iter().zip(&want) {
        assert!(near(*x, *wx) && near(*y, *wy), "({x}, {y}) vs ({wx}, {wy})");
    }
}

#[test]
fn curves_come_back_as_values_over_time() {
    let mut e = Engine::new();
    let g = cube(&mut e, "Box", [0.0, 0.0, 0.0], 1.0);
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0,"values":{"px":0},"interp":"linear"}));
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":2,"values":{"px":10},"interp":"linear"}));
    let r = run(&mut e, json!({"cmd":"anim_curve","id":g,"samples":5}));
    let v: Vec<f64> = r["curves"]["px"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    assert_eq!(v, vec![0.0, 2.5, 5.0, 7.5, 10.0]);
    assert!(r["curves"].get("py").is_none(), "only the channels with keys");
    let r = run(&mut e, json!({"cmd":"anim_curve","id":g,"channels":["px"],"from":1,"to":2,"samples":2}));
    assert_eq!((r["from"].clone(), r["curves"]["px"].clone()), (json!(1.0), json!([5.0, 10.0])));
    let bad = e.exec_json(&json!({"cmd":"anim_curve","id":99999}).to_string());
    assert_eq!(bad["ok"], false);
    // plugins and agents may read curves
    let r = e.exec_json_as(&Caller::Plugin, &json!({"cmd":"anim_curve","id":g}).to_string());
    assert_eq!(r["ok"], true, "{r}");
}

#[test]
fn the_animation_goes_to_a_gif_frame_by_frame_and_the_model_is_untouched() {
    let dir = scratch("gif");
    let mut e = Engine::new();
    let g = cube(&mut e, "Box", [0.0, 0.0, 0.0], 1.0);
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0,"position":[0, 0, 0],"interp":"linear"}));
    run(&mut e, json!({"cmd":"anim_key","ids":[g],"time":0.5,"position":[3, 0, 0],"interp":"linear"}));
    run(&mut e, json!({"cmd":"anim_range","fps":6}));
    let before = serde_json::to_value(&e.model.vertices).unwrap();
    let path = dir.join("a.gif").to_string_lossy().to_string();
    let r = run(&mut e, json!({"cmd":"anim_export","path":path,"width":96,"height":72}));
    // half a second at 6 fps: frames at 0, 1/6, 2/6, 3/6 s
    assert_eq!(r["frames"], 4);
    let (w, h, frames) = sketchcraft::flipbook::gif_frames(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!((w, h, frames.len()), (96, 72, 4));
    assert!(frames[0].png != frames[3].png, "the box moved between the first frame and the last");
    assert_eq!(serde_json::to_value(&e.model.vertices).unwrap(), before);
    // refused: no extension to write, nothing animated, and for a plugin
    let r = e.exec_json(&json!({"cmd":"anim_export","path":dir.join("a.png").to_string_lossy()}).to_string());
    assert_eq!(r["ok"], false);
    let r = e.exec_json_as(&Caller::Plugin, &json!({"cmd":"anim_export","path":path}).to_string());
    assert_eq!(r["ok"], false, "{r}");
    let mut empty = Engine::new();
    cube(&mut empty, "Box", [0.0, 0.0, 0.0], 1.0);
    let r = empty.exec_json(&json!({"cmd":"anim_export","path":path}).to_string());
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("nothing animated"), "{r}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_model_without_keys_exports_a_node_per_group_and_no_animation() {
    let dir = scratch("glb-plain");
    let mut e = Engine::new();
    cube(&mut e, "Box", [0.0, 0.0, 0.0], 1.0);
    let path = dir.join("a.glb");
    run(&mut e, json!({"cmd":"export_glb","path":path.to_string_lossy()}));
    let (js, _) = glb(&path);
    assert_eq!(js["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(js["nodes"][0]["name"], "Box", "one node for the one group");
    assert!(js.get("animations").is_none());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn glb_carries_animation_tracks_as_nodes_that_turn_about_themselves() {
    let dir = scratch("glb");
    let mut e = Engine::new();
    // a still box, an animated box (a 2 m cube from x 10), and a small box inside it that also moves
    cube(&mut e, "Still", [0.0, 0.0, 0.0], 1.0);
    let spin = cube(&mut e, "Spinner", [10.0, 0.0, 0.0], 2.0);
    let kid = cube(&mut e, "Kid", [20.0, 0.0, 0.0], 1.0);
    run(&mut e, json!({"cmd":"set_parent","ids":[kid],"parent":spin}));
    run(&mut e, json!({"cmd":"anim_key","ids":[spin],"time":0,"position":[0, 0, 0],"rotation":[0, 0, 0],"scale":1,"interp":"linear"}));
    run(&mut e, json!({"cmd":"anim_key","ids":[spin],"time":1,"position":[0, 5, 0],"rotation":[0, 0, 90],"scale":2,"interp":"linear"}));
    run(&mut e, json!({"cmd":"anim_key","ids":[kid],"time":0,"visible":true}));
    run(&mut e, json!({"cmd":"anim_key","ids":[kid],"time":1,"visible":false}));
    run(&mut e, json!({"cmd":"anim_range","fps":4}));
    let path = dir.join("anim.glb");
    run(&mut e, json!({"cmd":"export_glb","path":path.to_string_lossy()}));
    let (js, bin) = glb(&path);
    // nodes: the still one, the spinner, and the kid inside the spinner
    let nodes = js["nodes"].as_array().unwrap();
    let names: Vec<&str> = nodes.iter().map(|n| n["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["SketchCraft model", "Spinner", "Kid"], "{names:?}");
    assert_eq!(js["scenes"][0]["nodes"], json!([0, 1]), "the kid hangs from the spinner");
    assert_eq!(nodes[1]["children"], json!([2]));
    assert!(nodes.iter().all(|n| n.get("mesh").is_some()));
    // three channels each for the two animated nodes
    let anim = &js["animations"][0];
    let ch = anim["channels"].as_array().unwrap();
    assert_eq!(ch.len(), 6);
    let paths: Vec<(u64, &str)> = ch.iter().map(|c| (c["target"]["node"].as_u64().unwrap(), c["target"]["path"].as_str().unwrap())).collect();
    assert_eq!(paths, vec![(1, "translation"), (1, "rotation"), (1, "scale"), (2, "translation"), (2, "rotation"), (2, "scale")]);
    // 1 s at 4 fps: five samples, 0 to 1 s
    let time_acc = anim["samplers"][0]["input"].as_u64().unwrap() as usize;
    let times = floats(&js, &bin, time_acc);
    assert_eq!(times, vec![0.0, 0.25, 0.5, 0.75, 1.0]);
    assert_eq!(js["accessors"][time_acc]["max"], json!([1.0]));
    // the spinner: its mesh is made around its own centre (x 11, y 1, z 1), so it turns about itself
    let spin_mesh = nodes[1]["mesh"].as_u64().unwrap() as usize;
    let pos_acc = js["meshes"][spin_mesh]["primitives"][0]["attributes"]["POSITION"].as_u64().unwrap() as usize;
    let (lo, hi) = (js["accessors"][pos_acc]["min"].clone(), js["accessors"][pos_acc]["max"].clone());
    assert_eq!((lo.clone(), hi.clone()), (json!([-5.5, -1.0, -1.0]), json!([-3.5, 1.0, 1.0])), "made around the group centre (it takes in the kid): x 10..12 less 15.5");
    // its rest translation is that centre in glTF axes (x, z, -y)
    assert_eq!(nodes[1]["translation"], json!([15.5, 1.0, -1.0]));
    // last sample of its translation: centre + (0, 5, 0) -> (11, 1, -6); rotation a quarter turn about up; scale 2
    let tr = floats(&js, &bin, js["animations"][0]["samplers"][ch[0]["sampler"].as_u64().unwrap() as usize]["output"].as_u64().unwrap() as usize);
    assert_eq!(tr.len(), 15);
    assert!((tr[12] - 15.5).abs() < 1e-5 && (tr[13] - 1.0).abs() < 1e-5 && (tr[14] + 6.0).abs() < 1e-5, "{:?}", &tr[12..]);
    let rot = floats(&js, &bin, js["animations"][0]["samplers"][ch[1]["sampler"].as_u64().unwrap() as usize]["output"].as_u64().unwrap() as usize);
    let q = &rot[16..20];
    // a quarter turn about glTF's up (y), either way round: |y| = sin 45, w = cos 45 (and the model's blue is glTF's up)
    assert!((q[1].abs() - 0.70710678).abs() < 1e-5 && (q[3].abs() - 0.70710678).abs() < 1e-5 && q[0].abs() < 1e-6 && q[2].abs() < 1e-6, "{q:?}");
    let sc = floats(&js, &bin, js["animations"][0]["samplers"][ch[2]["sampler"].as_u64().unwrap() as usize]["output"].as_u64().unwrap() as usize);
    assert_eq!(&sc[12..15], &[2.0, 2.0, 2.0]);
    // the kid is hidden at the end: a scale of zero; shown at the start
    let ksc = floats(&js, &bin, js["animations"][0]["samplers"][ch[5]["sampler"].as_u64().unwrap() as usize]["output"].as_u64().unwrap() as usize);
    assert_eq!(&ksc[0..3], &[1.0, 1.0, 1.0]);
    assert_eq!(&ksc[12..15], &[0.0, 0.0, 0.0]);
    // the kid hangs off the spinner: its rest translation is its centre less the spinner's (x 20.5 - 11, y 0.5 - 1, z 0.5 - 1)
    assert_eq!(nodes[2]["translation"], json!([5.0, -0.5, 0.5]));
    std::fs::remove_dir_all(dir).ok();
}

/// Many animated objects over a long span: the samples of all of them together stay under a budget, so the file stays small.
/// Hardening for 0.3.17.
#[test]
fn a_glb_of_many_animated_groups_over_a_long_span_stays_small() {
    let dir = scratch("glb-many");
    let mut e = Engine::new();
    let g = cube(&mut e, "Box", [0.0, 0.0, 0.0], 1.0);
    let r = run(&mut e, json!({"cmd":"array","ids":[g],"by":[2,0,0],"count":600}));
    let mut ids: Vec<u64> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    ids.push(g as u64);
    run(&mut e, json!({"cmd":"anim_key","ids":ids,"time":0,"position":[0,0,0]}));
    run(&mut e, json!({"cmd":"anim_key","ids":ids,"time":3600,"position":[0,5,0]}));
    let path = dir.join("many.glb");
    run(&mut e, json!({"cmd":"export_glb","path":path.to_string_lossy()}));
    let size = std::fs::metadata(&path).unwrap().len();
    assert!(size < 60_000_000, "{size} bytes");
    let (js, bin) = glb(&path);
    let anim = &js["animations"][0];
    let time_acc = anim["samplers"][0]["input"].as_u64().unwrap() as usize;
    let times = floats(&js, &bin, time_acc);
    assert!(times.len() as usize * ids.len() <= sketchcraft::anim::MAX_GLB_SAMPLES + ids.len() * 2, "{} samples each", times.len());
    // thinned, but still the whole span
    assert!((times[times.len() - 1] - 3600.0).abs() < 1.0, "{:?}", times.last());
    std::fs::remove_dir_all(dir).ok();
}
