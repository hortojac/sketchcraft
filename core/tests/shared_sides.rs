//! A shape drawn over faces with its corners exactly on their sides: every side of every face is a line of the model,
//! the faces don't overlap, and no old line is left lying under the pieces it was cut into.
use serde_json::{json, Value};
use sketchcraft::Engine;
use std::collections::HashSet;

fn ok(e: &mut Engine, v: Value) {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// Sides of faces that have no line.
fn sides_without_a_line(e: &Engine) -> usize {
    let lines: HashSet<(u32, u32)> = e.model.edges.values().map(|x| key(x.a, x.b)).collect();
    e.model.faces.values().flat_map(|f| f.loops()).map(|l| (0..l.len()).filter(|&i| !lines.contains(&key(l[i], l[(i + 1) % l.len()]))).count()).sum()
}

/// Lines with a corner in the middle of them.
fn uncut_lines(e: &Engine) -> usize {
    let at = |v: u32| e.model.vertices[&v].p;
    e.model
        .edges
        .values()
        .filter(|x| {
            let (a, d) = (at(x.a), at(x.b) - at(x.a));
            e.model.vertices.values().any(|v| {
                let t = (v.p - a).dot(d) / d.length_squared();
                t > 1e-6 && t < 1.0 - 1e-6 && (a + d * t).distance(v.p) < 1e-6
            })
        })
        .count()
}

fn area(e: &Engine) -> f64 {
    e.model.faces.keys().map(|&f| e.model.face_area(f)).sum()
}

/// Two lines across a square, then a rectangle with two corners on one of them: the side of the face along that line
/// was left without one.
#[test]
fn a_rectangle_with_corners_on_a_line_cuts_the_faces_both_sides_of_it() {
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [4, 4, 0]}));
    ok(&mut e, json!({"cmd": "line", "points": [[4, 4, 0], [0, 2, 0]]}));
    ok(&mut e, json!({"cmd": "line", "points": [[3, 0, 0], [0, 3, 0]]}));
    ok(&mut e, json!({"cmd": "rect", "from": [1, 1, 0], "to": [2, 3, 0]}));
    assert_eq!(sides_without_a_line(&e), 0);
    assert_eq!(uncut_lines(&e), 0);
    // the face the rectangle cuts through is two faces, not one joined by a strip of no width
    assert_eq!(e.model.faces.len(), 8);
    assert!((area(&e) - 16.0).abs() < 1e-9);
    assert!(e.model.faces.values().all(|f| f.holes.is_empty() && f.outer.iter().collect::<HashSet<_>>().len() == f.outer.len()));
}

/// The line a rectangle crosses is cut where it does, and takes its style along.
#[test]
fn a_line_crossed_by_a_rectangle_is_its_pieces() {
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "rect", "from": [0, 0, 0], "to": [4, 4, 0]}));
    ok(&mut e, json!({"cmd": "line", "points": [[2, 0, 0], [2, 4, 0]]}));
    let id = *e.model.edges.iter().find(|(_, x)| [x.a, x.b].iter().all(|v| e.model.vertices[v].p.x == 2.0)).unwrap().0;
    ok(&mut e, json!({"cmd": "soften", "ids": [id], "soft": true}));
    ok(&mut e, json!({"cmd": "rect", "from": [1, 1, 0], "to": [3, 3, 0]}));
    assert_eq!((sides_without_a_line(&e), uncut_lines(&e)), (0, 0));
    let pieces: Vec<bool> = e.model.edges.values().filter(|x| [x.a, x.b].iter().all(|v| e.model.vertices[v].p.x == 2.0)).map(|x| x.soft).collect();
    assert_eq!(pieces, vec![true; 3]);
}

/// Many drawings on a grid, where corners keep landing on lines.
#[test]
fn no_side_is_left_without_a_line() {
    let mut r = 7u64;
    let mut up = |n: u64| {
        r = r * 48271 % 2147483647;
        r % n
    };
    for k in 0..3000 {
        let mut e = Engine::new();
        let mut log = vec![json!({"cmd": "rect", "from": [0, 0, 0], "to": [4, 4, 0]})];
        for _ in 0..1 + up(5) {
            log.push(json!({"cmd": "line", "points": [[up(5), up(5), 0], [up(5), up(5), 0]]}));
        }
        let (x, y) = (up(3), up(3));
        log.push(json!({"cmd": "rect", "from": [x, y, 0], "to": [x + 1 + up(3), y + 1 + up(3), 0]}));
        for c in &log {
            // (a line from a point to itself is refused, and changes nothing)
            e.exec_json(&c.to_string());
            assert_eq!(sides_without_a_line(&e), 0, "drawing {k}, after {c} of {log:?}");
        }
    }
}
