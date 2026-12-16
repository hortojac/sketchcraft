//! Camera keys (#615): the camera keyed on the animation's timeline, and the videos seen through it.

use serde_json::{json, Value};
use sketchcraft::Engine;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn refused(e: &mut Engine, v: Value) -> String {
    let depth = e.undo_depth();
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], false, "{v} should be refused -> {r}");
    assert_eq!(e.undo_depth(), depth);
    r["error"].as_str().unwrap().to_string()
}

/// A box in a group, and the camera keyed at 0, 1 and 2 s: from the south, the east and above.
fn flight() -> (Engine, u64) {
    let mut e = Engine::new();
    let g = ok(&mut e, json!({"cmd": "begin_group", "name": "Box"}))["group"].as_u64().unwrap();
    let f = ok(&mut e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [2, 2, 0]}))["face"].clone();
    ok(&mut e, json!({"cmd": "pushpull", "face": f, "distance": 2}));
    ok(&mut e, json!({"cmd": "end_group"}));
    for (t, eye, fov) in [(0, [1.0, -9.0, 2.0], 40.0), (1, [11.0, 1.0, 2.0], 50.0), (2, [1.0, 0.5, 12.0], 30.0)] {
        ok(&mut e, json!({"cmd": "anim_key", "camera": true, "time": t, "eye": eye, "target": [1, 1, 1], "fov": fov}));
    }
    (e, g)
}

fn camera(e: &mut Engine, t: f64) -> Value {
    ok(e, json!({"cmd": "anim_eval", "time": t}))["camera"].clone()
}

#[test]
fn the_camera_passes_through_its_keys_and_glides_between() {
    let (mut e, _) = flight();
    assert_eq!(camera(&mut e, 0.0), json!({"eye": [1.0, -9.0, 2.0], "target": [1.0, 1.0, 1.0], "fov": 40.0}));
    assert_eq!(camera(&mut e, 1.0)["eye"], json!([11.0, 1.0, 2.0]));
    assert_eq!(camera(&mut e, 2.0)["fov"], 30.0);
    let mid = camera(&mut e, 0.5);
    assert!(mid["eye"][0].as_f64().unwrap() > 1.0 && mid["eye"][0].as_f64().unwrap() < 11.0 && mid["fov"].as_f64().unwrap() > 40.0);
    // held before the first and after the last
    assert_eq!(camera(&mut e, 99.0), camera(&mut e, 2.0));
    let info = ok(&mut e, json!({"cmd": "anim_info"}));
    assert_eq!((&info["has_keys"], &info["start"], &info["end"]), (&json!(true), &json!(0.0), &json!(2.0)));
    assert_eq!(info["camera"]["ex"].as_array().unwrap().len(), 3);
    assert_eq!(info["tracks"], json!([]), "it is not one of the objects");
}

#[test]
fn a_key_with_nothing_given_keeps_the_camera_where_it_is_then() {
    let (mut e, _) = flight();
    let was = camera(&mut e, 0.5);
    ok(&mut e, json!({"cmd": "anim_key", "camera": true, "time": 0.5}));
    assert_eq!(camera(&mut e, 0.5), was);
    // one value changes one channel; the rest stay
    ok(&mut e, json!({"cmd": "anim_key", "ids": [0], "time": 0.5, "values": {"fov": 70}}));
    let now = camera(&mut e, 0.5);
    assert_eq!((&now["fov"], &now["eye"]), (&json!(70.0), &was["eye"]));
    // the first key of all says everything, from what it is given and the view that frames the model
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "anim_key", "camera": true, "time": 0, "fov": 500}));
    let info = ok(&mut e, json!({"cmd": "anim_info"}));
    assert_eq!(info["camera"].as_object().unwrap().len(), 7);
    assert_eq!(info["camera"]["fov"][0]["v"], 150.0, "a lens has limits");
}

#[test]
fn it_is_cleared_undone_saved_and_shown() {
    let (mut e, g) = flight();
    let shown = ok(&mut e, json!({"cmd": "anim_show", "time": 1}));
    assert_eq!(shown["camera"]["eye"], json!([11.0, 1.0, 2.0]));
    assert!(e.posed_view().is_none(), "camera keys pose nothing in the model");
    ok(&mut e, json!({"cmd": "anim_show"}));
    assert_eq!(ok(&mut e, json!({"cmd": "anim_curve", "id": 0, "channels": ["fov"], "samples": 3}))["curves"]["fov"][0], 40.0);

    let path = std::env::temp_dir().join(format!("sc-anim-camera-{}.sketchcraft", std::process::id()));
    ok(&mut e, json!({"cmd": "save", "path": path}));
    let mut again = Engine::new();
    ok(&mut again, json!({"cmd": "open", "path": path}));
    std::fs::remove_file(&path).ok();
    assert_eq!(again.model.anim, e.model.anim);

    assert_eq!(ok(&mut e, json!({"cmd": "anim_clear", "camera": true, "time": 1}))["removed"], 7);
    ok(&mut e, json!({"cmd": "undo"}));
    assert_eq!(camera(&mut e, 1.0)["eye"], json!([11.0, 1.0, 2.0]));
    ok(&mut e, json!({"cmd": "anim_key", "ids": [g], "time": 1, "position": [1, 0, 0]}));
    ok(&mut e, json!({"cmd": "anim_clear", "camera": true}));
    assert_eq!(camera(&mut e, 1.0), Value::Null);
    assert_eq!(ok(&mut e, json!({"cmd": "anim_info"}))["has_keys"], true, "the box's keys stay");
    // the windows find the camera's track with the others
    let (e, _) = flight();
    let w = e.model.anim.for_window();
    assert_eq!(w["tracks"]["0"]["channels"]["ex"].as_array().unwrap().len(), 3);
    assert!(w.get("camera").is_none());
}

#[test]
fn a_camera_is_not_an_object() {
    let (mut e, g) = flight();
    assert!(refused(&mut e, json!({"cmd": "anim_key", "ids": [g], "time": 0, "fov": 40})).contains("camera"));
    assert!(refused(&mut e, json!({"cmd": "anim_key", "ids": [g], "time": 0, "values": {"ex": 1}})).contains("camera's"));
    assert!(refused(&mut e, json!({"cmd": "anim_key", "camera": true, "time": 0, "position": [1, 1, 1]})).contains("object's"));
    assert!(refused(&mut e, json!({"cmd": "anim_key", "camera": true, "ids": [g], "time": 0})).contains("on its own"));
}

/// How many pixels of two pictures differ clearly.
fn differ(a: &image::RgbImage, b: &image::RgbImage) -> usize {
    a.pixels().zip(b.pixels()).filter(|(p, q)| p.0.iter().zip(q.0).any(|(x, y)| x.abs_diff(y) > 24)).count()
}

#[test]
fn a_gif_is_seen_through_the_camera_unless_it_is_told_to_stay() {
    let (mut e, _) = flight();
    let dir = std::env::temp_dir().join(format!("sc-anim-camera-gif-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let frames = |p: &std::path::Path| -> Vec<image::RgbImage> {
        use image::AnimationDecoder;
        let d = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(std::fs::File::open(p).unwrap())).unwrap();
        d.into_frames().map(|f| image::DynamicImage::ImageRgba8(f.unwrap().into_buffer()).to_rgb8()).collect()
    };
    let (moving, still) = (dir.join("moving.gif"), dir.join("still.gif"));
    ok(&mut e, json!({"cmd": "anim_export", "path": moving, "fps": 2, "width": 160, "height": 120}));
    ok(&mut e, json!({"cmd": "anim_export", "path": still, "fps": 2, "width": 160, "height": 120, "fixed_camera": true}));
    let (m, s) = (frames(&moving), frames(&still));
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!((m.len(), s.len()), (5, 5));
    assert!(m.windows(2).all(|w| differ(&w[0], &w[1]) > 400), "every frame is from somewhere else");
    assert!(s.windows(2).all(|w| differ(&w[0], &w[1]) == 0), "one camera, and nothing moves");
}

fn have(program: &str) -> bool {
    std::process::Command::new(program).arg("-version").output().is_ok_and(|o| o.status.success())
}

/// The first, middle and last frames of a video `n` frames long.
fn video_frames(mp4: &std::path::Path, dir: &std::path::Path, n: usize) -> Vec<image::RgbImage> {
    let out = std::process::Command::new("ffmpeg").args(["-y", "-loglevel", "error", "-i"]).arg(mp4).arg(dir.join("f%03d.png")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    [1, n / 2 + 1, n].iter().map(|k| image::open(dir.join(format!("f{k:03}.png"))).unwrap_or_else(|e| panic!("frame {k}: {e}")).to_rgb8()).collect()
}

/// Start a video with `cmd`, wait for it, and look at three of its frames.
fn film(e: &mut Engine, name: &str, cmd: Value, status: &str) -> Option<Vec<image::RgbImage>> {
    let dir = std::env::temp_dir().join(format!("sc-anim-camera-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mp4 = dir.join("v.mp4");
    let mut cmd = cmd;
    cmd[if status == "blender_status" { "video" } else { "path" }] = json!(mp4);
    ok(e, cmd);
    let t = std::time::Instant::now();
    loop {
        let r = ok(e, json!({"cmd": status}));
        if r["running"] == false {
            assert!(r.get("error").is_none_or(Value::is_null), "{r}");
            break;
        }
        assert!(t.elapsed().as_secs() < 280, "took too long: {r}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let got = video_frames(&mp4, &dir, 5);
    if let Ok(keep) = std::env::var("SC_KEEP_FRAMES") {
        for (i, f) in got.iter().enumerate() {
            f.save(std::path::Path::new(&keep).join(format!("{name}-{i}.png"))).unwrap();
        }
    }
    std::fs::remove_dir_all(&dir).ok();
    Some(got)
}

#[test]
fn the_path_traced_video_moves_between_three_views() {
    if !have("ffmpeg") {
        eprintln!("skipped: no ffmpeg here");
        return;
    }
    let (mut e, _) = flight();
    let f = film(&mut e, "pt", json!({"cmd": "anim_render", "fps": 2, "samples": 8, "width": 200, "height": 150}), "anim_render_status").unwrap();
    assert!(differ(&f[0], &f[1]) > 1500 && differ(&f[1], &f[2]) > 1500);
    // its first frame is the still picture from the first key
    let (mut e, _) = flight();
    let s = film(&mut e, "pt-fixed", json!({"cmd": "anim_render", "fps": 2, "samples": 8, "width": 200, "height": 150, "fixed_camera": true, "camera": {"eye": [1, -9, 2], "target": [1, 1, 1], "fov": 40}}), "anim_render_status").unwrap();
    assert!(differ(&f[0], &s[0]) < 600, "{}", differ(&f[0], &s[0]));
    assert!(differ(&s[0], &s[2]) < 600, "told to stay, it stays");
}

#[test]
fn blenders_video_moves_between_the_same_views() {
    let (mut e, _) = flight();
    let found = ok(&mut e, json!({"cmd": "blender_info"}))["found"] == true;
    if !found || !have("ffmpeg") {
        eprintln!("skipped: no Blender (or ffmpeg) here");
        return;
    }
    let f = film(&mut e, "bl", json!({"cmd": "render_blender", "fps": 2, "samples": 4, "width": 200, "height": 150}), "blender_status").unwrap();
    assert!(differ(&f[0], &f[1]) > 1500 && differ(&f[1], &f[2]) > 1500);
}

/// An older build opens a file with camera keys read-only instead of dropping them on save; without any, nothing is asked of it.
#[test]
fn a_file_with_camera_keys_says_so() {
    let (mut e, _) = flight();
    assert!(sketchcraft::format::to_string(&e.model).unwrap().contains("\"needs\":[\"anim_camera\"]"));
    ok(&mut e, json!({"cmd": "anim_clear", "camera": true}));
    assert!(!sketchcraft::format::to_string(&e.model).unwrap().contains("\"needs\""));
}
