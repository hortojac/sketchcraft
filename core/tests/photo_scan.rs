//! Photos into a scan into a model (#591), with a stand-in for the program that reads the photos.
#![cfg(unix)]

use serde_json::{json, Value};
use sketchcraft::policy::{permits, Caller};
use sketchcraft::Engine;

fn run(e: &mut Engine, c: Value) -> Value {
    e.exec_json(&c.to_string())
}

/// A box 2 wide, 1 deep and 1.5 high as a scan has it (y up), a triangle at a time.
fn cabinet() -> String {
    let (w, d, h) = (2.0, 1.0, 1.5);
    let mut t = String::new();
    for (x, y, z) in [(0., 0., 0.), (w, 0., 0.), (w, 0., -d), (0., 0., -d), (0., h, 0.), (w, h, 0.), (w, h, -d), (0., h, -d)] {
        t += &format!("v {x} {y} {z}\n");
    }
    t + "f 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\nf 5 6 7 8\nf 4 3 2 1\n"
}

#[test]
fn photos_become_a_model_at_its_real_size() {
    let dir = std::env::temp_dir().join(format!("photo-scan-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("photos")).unwrap();
    for i in 0..12 {
        std::fs::write(dir.join(format!("photos/{i}.jpg")), "x").unwrap();
    }
    std::fs::write(dir.join("scan.obj"), cabinet()).unwrap();
    let script = dir.join("helper");
    std::fs::write(&script, format!("#!/bin/sh\n[ \"$1\" = --check ] && exit 0\n[ \"$3\" = medium ] && {{ echo 'error too dark'; exit 5; }}\n[ \"$3\" = preview ] && exec sleep 60\necho progress 0.5\necho 'skipped photo 1: x'\ncp '{}' \"$2/scan.obj\"\necho done\n", dir.join("scan.obj").display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    // the only test in this program that reads or sets it
    std::env::set_var("SKETCHCRAFT_PHOTOSCAN", &script);

    let mut e = Engine::new();
    let info = run(&mut e, json!({"cmd": "photo_scan_info", "folder": dir.join("photos")}));
    assert_eq!((&info["can"], &info["photos"]), (&json!(true), &json!(12)), "{info}");
    assert!(run(&mut e, json!({"cmd": "import_scan"}))["error"].as_str().unwrap().contains("no finished scan"));

    let follow = |e: &mut Engine, detail: &str| -> Value {
        let r = run(e, json!({"cmd": "photo_scan", "folder": dir.join("photos"), "detail": detail}));
        assert_eq!(r["ok"], true, "{r}");
        for _ in 0..500 {
            let s = run(e, json!({"cmd": "photo_scan_status"}));
            if s["running"] == false {
                return s;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the scan never ended");
    };
    assert_eq!(follow(&mut e, "medium")["error"], "too dark");
    let s = follow(&mut e, "reduced");
    assert_eq!((&s["scan"], &s["skipped"]), (&json!(true), &json!(1)), "{s}");

    let r = run(&mut e, json!({"cmd": "import_scan", "size": {"along": "z", "length": 0.75}}));
    assert_eq!(r["ok"], true, "{r}");
    let size: Vec<f64> = r["size"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    for (have, want) in size.iter().zip([1.0, 0.5, 0.75]) {
        assert!((have - want).abs() < 1e-6, "{size:?}");
    }
    assert_eq!((r["faces"].as_u64(), e.model.faces.len(), e.model.clouds.len()), (Some(6), 6, 1));
    // a second one stands beside the first, and each is one undo
    let r = run(&mut e, json!({"cmd": "import_scan", "points": false, "up": "z", "turn": 1}));
    assert_eq!(r["ok"], true, "{r}");
    let (lo, _) = e.model.bounds().unwrap();
    assert!((lo.x + 0.5).abs() < 1e-5 && e.model.faces.len() == 12, "{lo} {} {r}", e.model.faces.len());
    run(&mut e, json!({"cmd": "undo"}));
    assert_eq!((e.model.faces.len(), e.model.clouds.len()), (6, 1));
    run(&mut e, json!({"cmd": "undo"}));
    assert_eq!((e.model.faces.len(), e.model.clouds.len()), (0, 0));
    for bad in [json!({"clean": false, "points": false}), json!({"up": "w"}), json!({"size": {"along": "z", "length": 0}}), json!({"size": {"along": "q", "length": 1}}), json!({"path": dir.join("helper")})] {
        let mut c = bad.clone();
        c["cmd"] = json!("import_scan");
        assert_eq!(run(&mut e, c)["ok"], false, "{bad}");
    }

    // stopped: no scan is left
    run(&mut e, json!({"cmd": "photo_scan", "folder": dir.join("photos"), "detail": "preview"}));
    run(&mut e, json!({"cmd": "photo_scan_stop"}));
    assert_eq!(run(&mut e, json!({"cmd": "photo_scan_status"}))["error"], "stopped");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_the_person_can_scan() {
    for c in ["photo_scan", "photo_scan_info", "photo_scan_status", "photo_scan_stop", "import_scan"] {
        assert!(permits(&Caller::Ui, c) && !permits(&Caller::Plugin, c), "{c}");
    }
}
