//! OBJ/MTL export fidelity (#37): materials by identity, opacity, PBR maps, vertex colours, shared vertices.
use serde_json::{json, Value};
use sketchcraft::model::{FaceColors, Material, PbrMaps};
use sketchcraft::Engine;
use std::path::PathBuf;

fn run(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sketchcraft-objfid-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn picture(seed: u8) -> String {
    use base64::Engine as _;
    let img = image::RgbImage::from_fn(4, 4, |x, y| image::Rgb([(x * 30) as u8, (y * 30) as u8, seed]));
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png.into_inner()))
}

fn cube(e: &mut Engine) -> Vec<u64> {
    let f = run(e, json!({"cmd":"rect","from":[0,0,0],"to":[2,2,0]}))["face"].as_u64().unwrap();
    run(e, json!({"cmd":"pushpull","face":f,"distance":2.0}));
    e.model.faces.keys().map(|k| *k as u64).collect()
}

fn export(e: &mut Engine, dir: &PathBuf) -> (String, String) {
    run(e, json!({"cmd":"export_obj","path":dir.join("m.obj").to_str().unwrap()}));
    (std::fs::read_to_string(dir.join("m.obj")).unwrap(), std::fs::read_to_string(dir.join("m.mtl")).unwrap())
}

#[test]
fn materials_that_round_to_one_colour_stay_two_materials() {
    let dir = scratch("ident");
    let mut e = Engine::new();
    let ids = cube(&mut e);
    // 0.5000 and 0.5001 are the same 8-bit colour
    e.model.materials.insert("Paint A".into(), Material { color: [0.5, 0.5, 0.5], ..Default::default() });
    e.model.materials.insert("Paint B".into(), Material { color: [0.5001, 0.5, 0.5], ..Default::default() });
    run(&mut e, json!({"cmd":"paint","ids":&ids[..3],"material":"Paint A"}));
    run(&mut e, json!({"cmd":"paint","ids":&ids[3..],"material":"Paint B"}));
    let (obj, mtl) = export(&mut e, &dir);
    assert_eq!(mtl.matches("newmtl Paint_A\n").count(), 1, "{mtl}");
    assert_eq!(mtl.matches("newmtl Paint_B\n").count(), 1, "{mtl}");
    assert!(obj.contains("usemtl Paint_A") && obj.contains("usemtl Paint_B"), "{obj}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_translucent_material_writes_d_and_glass_is_see_through() {
    let dir = scratch("opacity");
    let mut e = Engine::new();
    let ids = cube(&mut e);
    e.model.materials.insert("Smoke".into(), Material { color: [0.2, 0.2, 0.2], opacity: 0.4, ..Default::default() });
    e.model.materials.insert("Pane".into(), Material { color: [0.8, 0.9, 1.0], glass: Some(true), ..Default::default() });
    e.model.materials.insert("Solid".into(), Material { color: [1.0, 0.0, 0.0], ..Default::default() });
    run(&mut e, json!({"cmd":"paint","ids":&ids[..1],"material":"Smoke"}));
    let (_, mtl) = export(&mut e, &dir);
    let block = |name: &str| mtl.split("newmtl ").find(|b| b.starts_with(&format!("{name}\n"))).unwrap().to_string();
    assert!(block("Smoke").contains("\nd 0.4\n"), "{mtl}");
    let pane = block("Pane");
    let d: f32 = pane.lines().find_map(|l| l.strip_prefix("d ")).expect("glass has d").parse().unwrap();
    assert!(d < 1.0);
    assert!(!block("Solid").contains("\nd "), "opaque writes no d");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_material_with_pictures_writes_the_diffuse_and_pbr_maps() {
    let dir = scratch("maps");
    let mut e = Engine::new();
    let ids = cube(&mut e);
    run(&mut e, json!({"cmd":"texture","name":"Plate","data":picture(10),"width":1.0,"height":1.0}));
    {
        let m = e.model.materials.get_mut("Plate").unwrap();
        m.roughness = Some(0.4);
        m.maps = Some(PbrMaps { roughness: Some(picture(20)), metalness: Some(picture(30)), normal: Some(picture(40)), normal_strength: 2.0 });
    }
    run(&mut e, json!({"cmd":"paint","ids":ids,"material":"Plate"}));
    let (_, mtl) = export(&mut e, &dir);
    for key in ["map_Kd ", "map_Pr ", "map_Pm ", "norm -bm 2 "] {
        let line = mtl.lines().find(|l| l.starts_with(key)).unwrap_or_else(|| panic!("{key} in {mtl}"));
        let file = line.rsplit(' ').next().unwrap();
        assert!(dir.join(file).is_file(), "{file} written beside the obj");
    }
    assert!(mtl.contains("\nPr 0.4\n"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn vertex_colours_are_written_only_when_set() {
    let dir = scratch("vcol");
    let mut e = Engine::new();
    let f = run(&mut e, json!({"cmd":"rect","from":[0,0,0],"to":[2,2,0]}))["face"].as_u64().unwrap() as u32;
    let (obj, _) = export(&mut e, &dir);
    assert!(obj.lines().filter(|l| l.starts_with("v ")).all(|l| l.split_whitespace().count() == 4), "plain geometry: {obj}");
    let n = e.model.faces[&f].outer.len();
    let mut cols = vec![[1.0, 1.0, 1.0, 1.0]; n];
    cols[0] = [1.0, 0.0, 0.0, 1.0];
    e.model.faces.get_mut(&f).unwrap().vcol = Some(FaceColors { outer: cols, holes: vec![] });
    let (obj, _) = export(&mut e, &dir);
    assert!(obj.lines().any(|l| l.starts_with("v ") && l.split_whitespace().count() == 7 && l.ends_with("1.0000 0.0000 0.0000")), "{obj}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_cube_shares_its_corners_and_normals_and_round_trips() {
    let dir = scratch("share");
    let mut e = Engine::new();
    cube(&mut e);
    let (obj, _) = export(&mut e, &dir);
    let count = |p: &str| obj.lines().filter(|l| l.starts_with(p)).count();
    assert_eq!(count("v "), 8, "eight corners, not 6 faces x 4: {obj}");
    assert_eq!(count("vn "), 6);
    assert_eq!(count("f "), 12);
    // every index points at a real vertex, and each triangle has three distinct corners
    for l in obj.lines().filter(|l| l.starts_with("f ")) {
        let v: Vec<usize> = l.split_whitespace().skip(1).map(|c| c.split('/').next().unwrap().parse().unwrap()).collect();
        assert!(v.iter().all(|i| (1..=8).contains(i)) && v[0] != v[1] && v[1] != v[2] && v[0] != v[2], "{l}");
    }
    // round trip: the import reads it back as the same solid
    let mut back = Engine::new();
    run(&mut back, json!({"cmd":"import_obj","path":dir.join("m.obj").to_str().unwrap()}));
    let (mut lo, mut hi) = (glam::DVec3::splat(f64::MAX), glam::DVec3::splat(f64::MIN));
    for f in back.model.world_faces() {
        for p in f.outer {
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    assert!((hi - lo - glam::DVec3::new(2.0, 2.0, 2.0)).abs().max_element() < 1e-3, "{lo:?} {hi:?}");
    std::fs::remove_dir_all(&dir).ok();
}
