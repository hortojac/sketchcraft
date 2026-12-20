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

fn report(e: &mut Engine) -> serde_json::Value {
    let r = e.exec_json(r#"{"cmd":"skp_export_report"}"#);
    assert_eq!(r["ok"], true, "{r}");
    r["report"].clone()
}

#[test]
fn report_only_lists_actual_losses_and_counts_each_part_once() {
    use sketchcraft::model::{Annotation, Guide};
    let mut e = Engine::new();
    let f = rectangle(&mut e);
    let mat = e.model.color_material([1., 0., 0.]);
    e.model.faces.get_mut(&f).unwrap().material = Some(mat);
    let expected = json!({"geometry":{},"changed":{},"omitted":{}});
    assert_eq!(report(&mut e), expected);
    for x in [3, 7] {
        let r = e.exec_json(&json!({"cmd":"stairs","at":[x,0,0],"rise":2.7,"width":1.0}).to_string());
        assert_eq!(r["ok"], true, "{r}");
    }
    e.model
        .annotations
        .push(Annotation::dimension(100, DVec3::ZERO, DVec3::X, DVec3::Y));
    e.model.guides.push(Guide {
        id: 101,
        p: DVec3::ZERO,
        dir: None,
    });
    e.model.plugin_data.insert("example".into(), "private".into());
    let before = serde_json::to_value(&e.model).unwrap();
    assert_eq!(
        report(&mut e),
        json!({"geometry":{"stairs":2},"changed":{},"omitted":{"dimensions":1,"guides":1,"plugins":1}})
    );
    assert_eq!(before, serde_json::to_value(&e.model).unwrap());
}

#[test]
fn report_follows_the_exporters_uv_fit_and_counts_definitions_once() {
    use sketchcraft::model::{FaceUv, Texture};
    let mut e = Engine::new();
    let f = rectangle(&mut e);
    let mat = e.model.color_material([1., 0., 0.]);
    e.model.materials.get_mut(&mat).unwrap().texture = Some(Texture {
        data: String::new(),
        width: 1.,
        height: 1.,
        project: None,
        origin: None,
    });
    let face = e.model.faces.get_mut(&f).unwrap();
    face.material = Some(mat);
    face.uv = Some(FaceUv {
        outer: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        holes: vec![],
    });
    assert_eq!(report(&mut e), json!({"geometry":{},"changed":{},"omitted":{}}));
    e.model.faces.get_mut(&f).unwrap().uv.as_mut().unwrap().outer[3][0] = 0.4;
    assert_eq!(report(&mut e)["changed"], json!({"uv":1}));
    let uv = e.model.faces[&f].uv.clone();
    let first = e.model.make_component(&[f], "Panel".into()).unwrap();
    let def = e.model.instances[&first].def;
    // Creating a component rebuilds its faces, so apply the UVs to the definition itself.
    let panel = std::sync::Arc::make_mut(&mut e.model.definitions.get_mut(&def).unwrap().model);
    panel.faces.values_mut().next().unwrap().uv = uv;
    e.model.place(def, DVec3::X * 3., 0., None).unwrap();
    assert_eq!(report(&mut e)["changed"], json!({"uv":1}));
}

#[test]
fn scene_order_camera_and_visibility_snapshots() {
    let mut e = Engine::new();
    let f = rectangle(&mut e);
    let first = e.model.make_component(&[f], "Panel".into()).unwrap();
    let def = e.model.instances[&first].def;
    let second = e.model.place(def, DVec3::X * 4., 0., None).unwrap();
    e.model.tags.insert("Furniture".into(), true);
    let r = e.exec_json(
        r#"{"cmd":"save_view","name":"Cozinha à noite","eye":[0,0,6],"target":[0,0,1],"fov":42,"camera_only":true}"#,
    );
    assert_eq!(r["ok"], true, "{r}");
    let mut v = e.model.views[0].clone();
    v.name = "All".into();
    v.hidden = Some(vec![]);
    v.tags = Some(Default::default());
    v.style = Some(json!({"parallel":true}));
    e.model.views.push(v.clone());
    v.name = "Selected".into();
    v.only = Some(vec![first]);
    v.tags.as_mut().unwrap().insert("Furniture".into(), false);
    e.model.views.push(v.clone());
    v.name = "Hidden".into();
    v.only = Some(vec![u32::MAX]);
    v.hidden = Some(vec![first, u32::MAX]);
    e.model.views.push(v);
    assert_eq!(report(&mut e)["omitted"], json!({}));
    let file = skp::parse(&write(&mut e, "scenes")).unwrap();
    let scenes = &file.scenes;
    assert_eq!(
        scenes.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        ["Cozinha à noite", "All", "Selected", "Hidden"]
    );
    let c = scenes[0].camera.as_ref().unwrap();
    assert!(c.perspective && c.fov == 42.);
    assert!((c.eye.z * 0.0254 - 6.).abs() < 1e-8 && (c.target.z * 0.0254 - 1.).abs() < 1e-8);
    assert_eq!(scenes[0].hidden_tags, None);
    assert_eq!(scenes[0].hidden_placements, None);
    assert!(!scenes[1].camera.as_ref().unwrap().perspective);
    assert_eq!(scenes[1].hidden_tags, Some(vec![]));
    assert_eq!(scenes[1].hidden_placements, Some(vec![]));
    let ids = &file.roots[0].instance_ids;
    assert_eq!(scenes[2].hidden_placements, Some(vec![ids[1]]));
    assert_eq!(scenes[3].hidden_placements, Some(vec![ids[0]]));
    let tag = scenes[2].hidden_tags.as_ref().unwrap()[0];
    assert_eq!(file.layers[&tag].0, "Furniture");
    assert!(!e.model.instances[&second].hidden);
    let view = &mut e.model.views[0];
    view.photo = Some("photo".into());
    view.section = Some([0., 0., 0., 0., 0., 1.]);
    view.style = Some(json!({"face":"shaded"}));
    assert_eq!(
        report(&mut e)["omitted"],
        json!({"scenePhotos":1,"sceneCuts":1,"sceneStyles":1})
    );
    e.model.views[0].eye = e.model.views[0].target;
    assert_eq!(report(&mut e)["omitted"], json!({"scenes":1}));
    assert_eq!(skp::parse(&write(&mut e, "invalid-camera")).unwrap().scenes.len(), 3);
}
