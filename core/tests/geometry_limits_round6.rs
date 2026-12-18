//! Unbounded work the Black Team (round 6 of the 0.3.22 review) found reachable from a file or an agent: pushing a
//! many-cornered face (soften_smooth was quadratic), and building a terrain from a very long contour (the points were
//! laid out before being counted). Both are now bounded, for the person's own command and under an agent's clock.
use glam::DVec3;
use serde_json::{json, Value};
use sketchcraft::model::Face;
use sketchcraft::policy::{Caller, Workspace};
use sketchcraft::Engine;
use std::time::Instant;

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

/// Put a single closed face of `n` corners on z = 0 straight into the model, as a DXF/OBJ or a saved file would carry
/// it (the draw commands cap a face at 10,000 corners, but a file reaches MAX_FACE_CORNERS = 100,000). Returns its id.
fn big_ring_face(e: &mut Engine, n: usize) -> u32 {
    let ids: Vec<u32> = (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            // a wobbly radius so neighbouring corners are never collinear (the collinear-drop pass can't trim it away)
            let r = 10.0 + if i % 2 == 0 { 0.3 } else { 0.0 };
            e.model.vertex(DVec3::new(r * a.cos(), r * a.sin(), 0.0))
        })
        .collect();
    for i in 0..ids.len() {
        e.model.edge(ids[i], ids[(i + 1) % ids.len()]);
    }
    let fid = e.model.vertex(DVec3::new(1e6, 1e6, 1e6));
    e.model.vertices.remove(&fid);
    e.model.faces.insert(fid, Face { outer: ids, ..Default::default() });
    fid
}

#[test]
fn pushing_a_many_cornered_face_is_quick_for_the_person_and_an_agent() {
    for n in [8_000usize, 30_000] {
        let mut e = Engine::new();
        let f = big_ring_face(&mut e, n);
        let start = Instant::now();
        // the person has no clock: this must finish on its own, not run for minutes (soften_smooth was quadratic)
        e.model.pushpull(f, 3.0).unwrap();
        let took = start.elapsed().as_secs_f64();
        assert!(took < 10.0, "pushpull of a {n}-corner face took {took:.1}s (soften_smooth should be linear)");
    }
    // an agent's 10s clock stops it rather than the work running on for minutes past the limit
    let mut e = Engine::new();
    let f = big_ring_face(&mut e, 30_000);
    let start = Instant::now();
    let r = e.exec_json_as(&Caller::Mcp(Workspace::anywhere()), &json!({"cmd": "pushpull", "face": f, "distance": 3.0}).to_string());
    assert!(r["ok"] == true || r["error"].as_str().is_some(), "{r}");
    assert!(start.elapsed().as_secs_f64() < 12.0, "an agent's pushpull ran past its clock");
}

#[test]
fn a_terrain_from_one_enormous_contour_is_refused_at_once() {
    let mut e = Engine::new();
    // one edge spanning most of the coordinate range: at the smallest spacing this asks for ~1e10 points
    let a = ok(&mut e, json!({"cmd": "line", "points": [[0, 0, 0], [500_000_000.0, 0, 0]]}));
    let id = a["edges"].as_array().and_then(|v| v.first()).and_then(|x| x.as_u64()).expect(&format!("line gave {a}"));
    let start = Instant::now();
    let r = e.exec_json(&json!({"cmd": "terrain_from_contours", "ids": [id], "spacing": 0.05}).to_string());
    let took = start.elapsed().as_secs_f64();
    assert_eq!(r["ok"], false, "a contour that huge must be refused, not built: {r}");
    assert!(r["error"].as_str().unwrap_or_default().contains("too many points"), "{r}");
    assert!(took < 2.0, "refused only after laying the points out: {took:.1}s");
}
