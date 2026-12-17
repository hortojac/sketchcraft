//! Faces of one plane that overlap each other (a saved file can hold them: nothing draws them) and a shape drawn
//! over them: cutting the pieces apart is held to limits, for the person's own command too (round 4 of the 0.3.22 review).
use glam::DVec3;
use serde_json::{json, Value};
use sketchcraft::policy::{Caller, Workspace};
use sketchcraft::model::Face;
use sketchcraft::Engine;
use std::time::Instant;

/// A comb on z = 0 from (0,0) to (1,1): `teeth` teeth across x (or across y when `across_y`), as long as the comb is wide.
fn comb(teeth: usize, across_y: bool) -> Vec<(f64, f64)> {
    let w = 1.0 / teeth as f64;
    let mut pts = vec![(0.0, -0.05)];
    for i in 0..teeth {
        let x = i as f64 * w;
        pts.extend([(x + w * 0.5, -0.05), (x + w * 0.5, 1.0), (x + w, 1.0), (x + w, -0.05)]);
    }
    pts.push((1.0, -0.1));
    pts.push((0.0, -0.1));
    if across_y {
        pts = pts.into_iter().map(|(x, y)| (y, x)).rev().collect();
    }
    pts
}

/// Put a face straight into the model, as a file would hold it (no splitting against what is there).
fn raw_face(e: &mut Engine, pts: &[(f64, f64)]) {
    let ids: Vec<u32> = pts.iter().map(|&(x, y)| e.model.vertex(DVec3::new(x, y, 0.0))).collect();
    for i in 0..ids.len() {
        e.model.edge(ids[i], ids[(i + 1) % ids.len()]);
    }
    let spare = e.model.vertex(DVec3::new(50.0, 50.0, 50.0));
    e.model.vertices.remove(&spare);
    e.model.faces.insert(spare, Face { outer: ids, ..Default::default() });
}

fn overlapping(teeth: usize) -> Engine {
    let mut e = Engine::new();
    raw_face(&mut e, &comb(teeth, false));
    raw_face(&mut e, &comb(teeth, true));
    e
}

#[test]
fn a_shape_over_faces_that_overlap_is_cut_or_refused_in_time() {
    for teeth in [300, 2_000] {
        for agent in [false, true] {
            let mut e = overlapping(teeth);
            let before = e.model.faces.len();
            let start = Instant::now();
            let cmd = json!({"cmd": "rect", "from": [-0.2, -0.2, 0], "to": [1.2, 1.2, 0]});
            let r: Value = if agent { e.exec_json_as(&Caller::Mcp(Workspace::anywhere()), &cmd.to_string()) } else { e.exec_json(&cmd.to_string()) };
            let took = start.elapsed().as_secs_f64();
            eprintln!("{teeth} teeth, agent {agent}: {took:.1} s, {r}");
            assert!(took < 12.0, "{teeth} teeth (agent {agent}) took {took:.1} s");
            assert_eq!(r["ok"], false, "{r}");
            assert_eq!(e.model.faces.len(), before, "nothing changed");
        }
    }
}

#[test]
fn ordinary_overlap_is_still_cut() {
    // a few teeth: few crossings, cut as before
    let mut e = overlapping(4);
    let r = e.exec_json(&json!({"cmd": "rect", "from": [-0.2, -0.2, 0], "to": [1.2, 1.2, 0]}).to_string());
    assert_eq!(r["ok"], true, "{r}");
}
