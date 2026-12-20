use glam::DVec3;
use serde_json::json;
use sketchcraft::{skp, Engine};

fn write(e: &mut Engine, name: &str) -> Vec<u8> {
    let dir = std::env::temp_dir().join(format!("sketchcraft-skp-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.skp"));
    let cmd = json!({"cmd":"export_skp","path":path}).to_string();
    let r = e.exec_json(&cmd);
    assert_eq!(r["ok"], true, "{r}");
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(e.exec_json(&cmd)["ok"], false);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    bytes
}
fn rectangle(e: &mut Engine) -> u32 {
    let r = e.exec_json(r#"{"cmd":"rect","from":[0,0,0],"to":[2,1,0]}"#);
    assert_eq!(r["ok"], true, "{r}");
    *e.model.faces.keys().next().unwrap()
}
#[test]
fn geometry_and_checksum() {
    let mut e = Engine::new();
    let id = rectangle(&mut e);
    let r = e.exec_json(&json!({"cmd":"pushpull","face":id,"distance":3}).to_string());
    assert_eq!(r["ok"], true, "{r}");
    let bytes = write(&mut e, "box");
    let file = skp::parse(&bytes).unwrap();
    assert_eq!(file.roots[0].faces.len(), 6);
    let start = sketchcraft::skp_vff::zip_start(&bytes).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes[start..])).unwrap();
    let mut hash = crc32fast::Hasher::new();
    for parity in 0..2 {
        for idx in (parity..zip.len()).step_by(2) {
            let crc = zip.by_index(idx).unwrap().crc32();
            hash.update(&if parity == 0 { !crc } else { crc.wrapping_sub(42) }.to_le_bytes());
        }
    }
    assert_eq!(&bytes[start - 4..start], hash.finalize().to_le_bytes());
    let mut reopened = Engine::new();
    use base64::Engine as _;
    let r = reopened.exec_json(
        &json!({"cmd":"import_skp","data":base64::engine::general_purpose::STANDARD.encode(&bytes),"top_level":true})
            .to_string(),
    );
    assert_eq!(r["ok"], true, "{r}");
    let (lo, hi) = reopened.model.world_bounds().unwrap();
    assert!((hi - lo - DVec3::new(2., 1., 3.)).length() < 1e-6);
}
#[test]
fn shared_components_and_nested_groups() {
    let mut e = Engine::new();
    let f = rectangle(&mut e);
    let first = e.model.make_component(&[f], "Panel".into()).unwrap();
    let def = e.model.instances[&first].def;
    let parent = e.model.begin_group("Outside".into());
    let child = e.model.begin_group("Inside".into());
    let inst = e.model.place(def, DVec3::X * 4., 90., Some("Second".into())).unwrap();
    e.model.instances.get_mut(&inst).unwrap().parent = Some(child);
    e.model.tags.insert("Furniture".into(), false);
    e.model.groups.get_mut(&parent).unwrap().tag = Some("Furniture".into());
    e.model.active_group = None;
    let file = skp::parse(&write(&mut e, "nested")).unwrap();
    assert_eq!(file.definitions.len(), 3);
    assert!(file
        .layers
        .values()
        .any(|(name, hidden)| name == "Furniture" && *hidden));
    let root = &file.roots[0];
    assert_eq!(root.instances.len(), 2);
    let panel = root.instances[1].0;
    let outer = &file.definitions[&root.instances[0].0].1;
    let inner = &file.definitions[&outer.instances[0].0].1;
    assert_eq!(inner.instances[0].0, panel);
    assert!((inner.instances[0].1.w_axis.x * 0.0254 - 4.).abs() < 1e-8);
}
#[test]
fn keeps_embedded_textures() {
    let mut e = Engine::new();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/skp_corpus/v16-textured.skp");
    let r = e.exec_json(&json!({"cmd":"import_skp","path":path,"top_level":true}).to_string());
    assert_eq!(r["ok"], true, "{r}");
    let file = skp::parse(&write(&mut e, "pictures")).unwrap();
    assert!(!file.textures.is_empty());
    assert!(file
        .definitions
        .values()
        .flat_map(|(_, d)| &d.faces)
        .any(|f| file.textures.contains_key(&f.material)));
}

#[test]
fn holes_wind_opposite_the_outer_ring_and_keep_their_paint() {
    let mut e = Engine::new();
    let f = rectangle(&mut e);
    let hole = [(0.2, 0.2), (0.8, 0.2), (0.8, 0.8), (0.2, 0.8)].map(|(x, y)| e.model.vertex(DVec3::new(x, y, 0.)));
    let mat = e.model.color_material([1., 0., 0.]);
    let face = e.model.faces.get_mut(&f).unwrap();
    face.holes.push(hole.to_vec());
    face.material = Some(mat);
    let file = skp::parse(&write(&mut e, "cutout")).unwrap();
    let face = &file.roots[0].faces[0];
    assert_eq!(face.holes.len(), 1);
    assert!(sketchcraft::geom::newell(&face.holes[0]).dot(face.normal) < -0.999);
    assert_eq!(file.materials[&face.material].1, [1., 0., 0.]);
}

#[test]
fn refuses_empty_exports_and_other_extensions() {
    let mut e = Engine::new();
    for ext in ["skp", "sketchcraft"] {
        let path = std::env::temp_dir().join(format!("no-skp-{}.{ext}", std::process::id()));
        let r = e.exec_json(&json!({"cmd":"export_skp","path":path}).to_string());
        assert_eq!(r["ok"], false, "{r}");
        assert!(!path.exists());
        if ext == "skp" {
            rectangle(&mut e);
        }
    }
}
