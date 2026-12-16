//! Match Photo round trip: photograph a box with a known camera, draw the
//! lines a person would, and get the same camera back.

use glam::{DMat4, DVec3, DVec4};
use serde_json::{json, Value};
use viewmath::photo::{solve, Face, Wrong};

#[test]
fn recovers_the_camera_that_took_the_photo() {
    // from four sides of the building, eye level and from above
    for (eye, target, fov) in [
        (DVec3::new(9.0, -12.0, 1.7), DVec3::new(1.0, 2.0, 1.2), 50.0),
        (DVec3::new(-8.0, -10.0, 1.6), DVec3::new(3.0, 1.0, 1.0), 40.0),
        (DVec3::new(14.0, 11.0, 6.0), DVec3::new(2.0, 1.5, 0.5), 60.0),
        (DVec3::new(-10.0, 9.0, 2.0), DVec3::new(2.0, 2.0, 1.5), 35.0),
    ] {
        shoot(eye, target, fov);
    }
}

fn shoot(eye: DVec3, target: DVec3, fov: f64) {
    let (w, h) = (1600.0, 1000.0);
    let view = DMat4::look_at_rh(eye, target, DVec3::Z);
    let proj = DMat4::perspective_rh(fov.to_radians(), w / h, 0.1, 1000.0);
    let shot = |p: DVec3| {
        let q = proj * view * DVec4::new(p.x, p.y, p.z, 1.0);
        let n = q.truncate() / q.w;
        [(n.x + 1.0) / 2.0 * w, (1.0 - n.y) / 2.0 * h]
    };
    let seg = |a: DVec3, b: DVec3| {
        let (p, q) = (shot(a), shot(b));
        [p[0], p[1], q[0], q[1]]
    };
    // a 6 x 4 x 3 m building at the origin: its top and bottom edges
    let red = [seg(DVec3::new(0., 0., 0.), DVec3::new(6., 0., 0.)), seg(DVec3::new(0., 0., 3.), DVec3::new(6., 0., 3.))];
    let green = [seg(DVec3::new(0., 0., 0.), DVec3::new(0., 4., 0.)), seg(DVec3::new(0., 0., 3.), DVec3::new(0., 4., 3.))];
    let origin = shot(DVec3::ZERO);
    let cam = solve(w, h, red, green, None, origin).unwrap();
    let d = eye.length();
    // lines along upright edges agree with the others, so they change nothing here
    let blue = [seg(DVec3::ZERO, DVec3::new(0., 0., 3.)), seg(DVec3::new(6., 0., 0.), DVec3::new(6., 0., 3.))];
    let fitted = solve(w, h, red, green, Some(blue), origin).unwrap();
    assert!(fitted.eye(d).distance(eye) < 1e-6 && (fitted.fov - fov).abs() < 1e-6, "{:?}", fitted.eye(d));
    assert!((cam.fov - fov).abs() < 1e-6, "fov {}", cam.fov);
    assert!(cam.eye(d).distance(eye) < 1e-6, "eye {:?}", cam.eye(d));
    let dir = (cam.target(d) - cam.eye(d)).normalize();
    assert!(dir.dot((target - eye).normalize()) > 1.0 - 1e-9, "looking the same way");

    // sizes (#357): one known length gives the distance, on whichever face it is, and the others follow
    let door = seg(DVec3::new(1., 0., 0.), DVec3::new(1., 0., 2.1));
    for (line, face, length) in [(red[1], Face::Front, 6.0), (green[1], Face::Side, 4.0), (seg(DVec3::ZERO, DVec3::new(6., 4., 0.)), Face::Flat, 52f64.sqrt()), (door, Face::Front, 2.1)] {
        assert!((cam.distance_for(line, face, length).unwrap() - d).abs() < 1e-6);
    }
    let (a, b) = cam.ends(door, Face::Front, d).unwrap();
    assert!(a.distance(DVec3::new(1., 0., 0.)) < 1e-6 && b.distance(DVec3::new(1., 0., 2.1)) < 1e-6);
}

#[test]
fn parallel_lines_are_refused() {
    let r = solve(100.0, 100.0, [[0., 0., 10., 0.], [0., 5., 10., 5.]], [[0., 0., 0., 10.], [5., 0., 3., 10.]], None, [50., 50.]);
    assert_eq!(r.err(), Some(Wrong::Parallel));
}

/// A dresser 36 in wide, 18 in deep and 30 in tall, photographed from its right front; its nearest top corner is the dot.
/// `jitter`: how many pixels a hand is off, at most; `hand`: whose.
fn dresser(jitter: f64, hand: f64) -> Value {
    let inch = 0.0254;
    let (w, h) = (1600.0, 1200.0);
    let (eye, target) = (DVec3::new(1.3, -1.9, 0.75), DVec3::new(-0.35, 0.15, -0.35));
    let m = DMat4::perspective_rh(45f64.to_radians(), w / h, 0.1, 100.0) * DMat4::look_at_rh(eye, target, DVec3::Z);
    // a hand is a little off, a different way each time
    let n = std::cell::Cell::new(0);
    let shot = |x: f64, y: f64, z: f64| {
        let q = m * DVec4::new(x * inch, y * inch, z * inch, 1.0);
        n.set(n.get() + 1);
        let off = |k: f64| jitter * (n.get() as f64 * k + hand).sin();
        [(q.x / q.w + 1.0) / 2.0 * w + off(2.1), (1.0 - q.y / q.w) / 2.0 * h + off(3.7)]
    };
    let seg = |a: [f64; 3], b: [f64; 3]| {
        let (p, q) = (shot(a[0], a[1], a[2]), shot(b[0], b[1], b[2]));
        [p[0], p[1], q[0], q[1]]
    };
    // red runs to the dresser's left, green back, blue up; the top is at z = 0
    json!({"cmd": "match_photo", "name": "Dresser", "width": w, "height": h,
        "red": [seg([0., 0., 0.], [-36., 0., 0.]), seg([0., 0., -30.], [-36., 0., -30.])],
        "green": [seg([0., 0., 0.], [0., 18., 0.]), seg([0., 0., -30.], [0., 18., -30.])],
        "blue": [seg([0., 0., 0.], [0., 0., -30.]), seg([-36., 0., 0.], [-36., 0., -30.])],
        "origin": shot(0., 0., 0.),
        "known": {"line": seg([0., 0., 0.], [-36., 0., 0.]), "face": "front", "length": 36.0 * inch},
        "measure": [{"line": seg([0., 0., 0.], [0., 0., -30.]), "face": "front"}, {"line": seg([0., 0., 0.], [0., 18., 0.]), "face": "flat"},
                    {"line": seg([0., 0., -30.], [0., 18., -30.]), "face": "side"}, {"line": seg([-2., 0., -2.], [-34., 0., -2.])}]})
}

#[test]
fn a_photographed_dresser_is_measured_from_one_size() {
    for (jitter, within) in [(0.0, 1e-3), (1.0, 0.04)] {
        let mut e = sketchcraft::Engine::new();
        let r = e.exec_json(&dresser(jitter, 0.0).to_string());
        assert_eq!(r["ok"], true, "{r}");
        for (i, inches) in [30.0, 18.0, 18.0, 32.0].into_iter().enumerate() {
            let got = r["measured"][i]["length"].as_f64().unwrap() / 0.0254;
            assert!((got / inches - 1.0).abs() < within, "{i}: {got} in, not {inches} (off by {jitter} px)");
        }
        // it stands on the ground, though the dot was on the top, and the sizes are in the model
        assert!((r["raised"].as_f64().unwrap() / 0.0254 - 30.0).abs() < 1.0);
        assert!((r["measured"][0]["to"][2].as_f64().unwrap()).abs() < 1e-6);
        assert_eq!(e.model.annotations.len(), 4);
        assert_eq!(e.model.views.len(), 1);
        // the ends are there to snap to, each once
        assert!((jitter > 0.0 || e.model.guides.len() < 8) && e.model.guides.iter().all(|g| g.dir.is_none()));
        // and it is all one step
        e.exec_json(r#"{"cmd": "undo"}"#);
        assert!(e.model.annotations.is_empty() && e.model.guides.is_empty() && e.model.views.is_empty());
    }
}

/// Over many hands, each a pixel off: sizes within a few percent, and the lines along upright edges are why.
#[test]
fn upright_lines_make_the_depth_about_twice_as_exact() {
    let typical = |with_blue: bool, which: usize, inches: f64| {
        let mut off: Vec<f64> = (0..60)
            .map(|hand| {
                let mut c = dresser(1.0, hand as f64 * 1.7);
                if !with_blue {
                    c["blue"] = Value::Null;
                }
                let r = sketchcraft::Engine::new().exec_json(&c.to_string());
                (r["measured"][which]["length"].as_f64().unwrap() / 0.0254 / inches - 1.0).abs()
            })
            .collect();
        off.sort_by(f64::total_cmp);
        (off[30], off[54])
    };
    let ((height, height_worst), (depth, depth_worst), (without, _)) = (typical(true, 0, 30.0), typical(true, 1, 18.0), typical(false, 1, 18.0));
    println!("height {height:.4} {height_worst:.4}, depth {depth:.4} {depth_worst:.4}, depth without {without:.4}");
    assert!(height < 0.015 && height_worst < 0.025);
    assert!(depth < 0.025 && depth_worst < 0.05);
    assert!(without > depth * 1.5);
}

#[test]
fn a_size_off_its_face_is_refused_and_changes_nothing() {
    for (key, value, says) in [
        ("known", json!({"line": [10, 10, 10, 10], "length": 1.0}), "isn't on that face"),
        ("known", json!({"line": [10, 10, 90, 10], "length": -1.0}), "length over 0"),
        // the sky, above the top's horizon
        ("measure", json!([{"line": [100, 5, 900, 5], "face": "flat"}]), "size 1"),
    ] {
        let mut c = dresser(0.0, 0.0);
        c[key] = value;
        let mut e = sketchcraft::Engine::new();
        let r = e.exec_json(&c.to_string());
        assert!(r["ok"] == false && r["error"].as_str().unwrap().contains(says), "{r}");
        assert!(e.model.views.is_empty() && e.model.annotations.is_empty());
    }
}
