//! Build the fixtures here so no downloaded model is needed.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use sketchcraft::Engine;

fn triangle() -> Value {
    // Interleaved positions, normalized UVs and padding. The last bytes hold the three indices.
    let mut data = Vec::new();
    for (x, z, u, v) in [(0f32, 0f32, 0, 0), (1., 0., 255, 0), (0., -1., 0, 255)] {
        for f in [x, 0., z] {
            data.extend(f.to_le_bytes());
        }
        data.extend([u, v, 0, 0]);
    }
    data.extend([0, 1, 2]);
    json!({
      "asset":{"version":"2.0"},"scene":1,"scenes":[{"nodes":[2]},{"nodes":[0]}],
      "nodes":[{"translation":[0,2,0],"children":[1],"name":"Room"},
        {"mesh":0,"scale":[-1,1,1],"name":"Wall"},{"mesh":0}],
      "meshes":[{"primitives":[{"attributes":{"POSITION":0,"TEXCOORD_0":1},"indices":2,"material":0}]}],
      "materials":[{"name":"Pink","alphaMode":"BLEND","pbrMetallicRoughness":{
          "baseColorFactor":[0.61519396,0.2411209,0.8,0.4],"metallicFactor":0}}],
      "buffers":[{"byteLength":data.len(),"uri":format!("data:application/octet-stream;base64,{}",STANDARD.encode(data))}],
      "bufferViews":[{"buffer":0,"byteLength":48,"byteStride":16},{"buffer":0,"byteOffset":48,"byteLength":3}],
      "accessors":[{"bufferView":0,"componentType":5126,"type":"VEC3","count":3},
       {"bufferView":0,"componentType":5121,"normalized":true,"byteOffset":12,"type":"VEC2","count":3},
       {"bufferView":1,"componentType":5121,"type":"SCALAR","count":3}]
    })
}
fn load(e: &mut Engine, data: &[u8]) -> Value {
    e.exec_json(&json!({"cmd":"import_gltf","data":STANDARD.encode(data),"name":"Test"}).to_string())
}

#[test]
fn nested_mirrored_scene_with_material_and_uvs() {
    let mut e = Engine::new();
    let r = load(&mut e, triangle().to_string().as_bytes());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["groups"], 2);
    assert_eq!(r["faces"], 1);
    let def = &e.model.definitions.values().next().unwrap().model;
    let face = def.faces.values().next().unwrap();
    let group = &def.groups[&face.group.unwrap()];
    assert_eq!(group.name, "Wall");
    assert_eq!(def.groups[&group.parent.unwrap()].name, "Room");
    let m = &def.materials[face.material.as_ref().unwrap()];
    assert_eq!(m.color.map(|x| (255. * x).round() as u8), [206, 135, 231]);
    assert_eq!(m.opacity, 0.4);
    assert_eq!(m.metalness, Some(0.));
    assert_eq!(face.uv.as_ref().unwrap().outer, [[0., 1.], [0., 0.], [1., 1.]]);
    let f = &e.model.world_faces()[0];
    assert!(f.normal.z > 0.99 && f.outer.iter().all(|p| p.z == 2.));
    assert!(f.outer.iter().any(|p| p.x == -1.));
    assert_eq!(e.exec_json(r#"{"cmd":"undo"}"#)["ok"], true);
    assert!(e.model.instances.is_empty() && e.model.materials.is_empty());
}

#[test]
fn embedded_png_and_glb_round_trip_by_path() {
    let mut e = Engine::new();
    let mut doc = triangle();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2, 1)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    doc["images"] = json!([{"uri":format!("data:image/png;base64,{}",STANDARD.encode(png.into_inner()))}]);
    doc["textures"] = json!([{"source":0}]);
    doc["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index":0});
    let r = load(&mut e, doc.to_string().as_bytes());
    assert_eq!(r["ok"], true, "{r}");
    let path = std::env::temp_dir().join(format!("sc-gltf-{}.glb", std::process::id()));
    sketchcraft::export::write_glb(&e.model, path.to_str().unwrap()).unwrap();
    let mut second = Engine::new();
    let result = second.exec_json(&json!({"cmd":"import_gltf","path":path}).to_string());
    let mut bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(result["faces"], 1, "{result}");
    assert!(second.model.materials.values().any(|m| m.texture.is_some()));
    bytes.truncate(bytes.len() - 1);
    assert_eq!(load(&mut second, &bytes)["ok"], false);
    assert_eq!(second.model.instances.len(), 1);
}

#[test]
fn bad_references_and_external_resources_are_rejected_atomically() {
    let mut e = Engine::new();
    for (pointer, value) in [
        ("/buffers/0/uri", json!("file:///tmp/other.bin")),
        ("/accessors/0/count", json!(u64::MAX)),
        ("/accessors/1/byteOffset", json!(999)),
        ("/bufferViews/1/byteOffset", json!(0xffff_ffffu32)),
        ("/nodes/0/children", json!([1, 0])),
        ("/nodes/0/children", json!([1, 99])),
        ("/meshes/0/primitives/0/indices", json!(42)),
    ] {
        let mut doc = triangle();
        *doc.pointer_mut(pointer).unwrap() = value;
        let r = load(&mut e, doc.to_string().as_bytes());
        assert_eq!(r["ok"], false, "{pointer}: {r}");
        assert!(e.model.instances.is_empty() && e.model.materials.is_empty());
    }
}

#[test]
fn repeated_mesh_nodes_keep_separate_geometry_and_share_material() {
    let mut doc = triangle();
    doc["nodes"][0]["children"] = json!([1, 2]);
    doc["nodes"][2]["matrix"] = json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 4, 0, 0, 1]);
    let mut engine = Engine::new();
    let r = load(&mut engine, doc.to_string().as_bytes());
    assert_eq!(r["faces"], 2, "{r}");
    let def = &engine.model.definitions.values().next().unwrap().model;
    assert_eq!(def.vertices.len(), 6);
    assert_eq!(def.materials.len(), 1);
    let (lo, hi) = engine.model.world_bounds().unwrap();
    assert_eq!((lo.x, hi.x), (-1., 5.));
    assert_eq!((lo.z, hi.z), (2., 2.));
}

#[test]
fn unindexed_fans_and_strips() {
    for mode in [5, 6] {
        let mut doc = triangle();
        let p = &mut doc["meshes"][0]["primitives"][0];
        p.as_object_mut().unwrap().remove("indices");
        p["mode"] = json!(mode);
        let r = load(&mut Engine::new(), doc.to_string().as_bytes());
        assert_eq!(r["faces"], 1, "{r}");
    }
}

fn moving_triangle() -> Value {
    let mut doc = triangle();
    let mut bytes = Vec::new();
    for f in [0f32, 2., 0., 0., 0., 1., 0., 1., 0., 0., 0., 0., 0., 3., 4., 5.] {
        bytes.extend(f.to_le_bytes());
    }
    doc["buffers"].as_array_mut().unwrap().push(json!({"byteLength":bytes.len(),"uri":format!("data:application/octet-stream;base64,{}",STANDARD.encode(bytes))}));
    for (offset, len, kind) in [(0, 8, "SCALAR"), (8, 32, "VEC4"), (40, 24, "VEC3")] {
        let view = doc["bufferViews"].as_array().unwrap().len();
        doc["bufferViews"]
            .as_array_mut()
            .unwrap()
            .push(json!({"buffer":1,"byteOffset":offset,"byteLength":len}));
        doc["accessors"]
            .as_array_mut()
            .unwrap()
            .push(json!({"bufferView":view,"componentType":5126,"type":kind,"count":2}));
    }
    doc["animations"] = json!([{"name":"Turn","channels":[
        {"sampler":0,"target":{"node":0,"path":"rotation"}},
        {"sampler":1,"target":{"node":1,"path":"translation"}}],
        "samplers":[{"input":3,"output":4},{"input":3,"output":5,"interpolation":"STEP"}]}]);
    doc
}

#[test]
fn preserve_motion_through_save_reopen_and_both_exports() {
    let mut e = Engine::new();
    let r = load(&mut e, moving_triangle().to_string().as_bytes());
    assert_eq!(r["animation_clips"], 1, "{r}");
    assert_eq!(r["skipped_channels"], 0);
    let bounds = e.model.world_bounds().unwrap();
    let saved = sketchcraft::format::to_string(&e.model).unwrap();
    let file: Value = serde_json::from_str(&saved).unwrap();
    assert!(file["needs"].as_array().unwrap().contains(&json!("gltf_motion")));
    let mut reopened = Engine::new();
    let r = reopened.exec_json(&json!({"cmd":"open","data":saved}).to_string());
    assert!(reopened.read_only.is_none());
    assert_eq!(r["ok"], true, "{r}");
    for ext in ["gltf", "glb"] {
        let path = std::env::temp_dir().join(format!("sc-motion-{}.{ext}", std::process::id()));
        let r = reopened.exec_json(&json!({"cmd":format!("export_{ext}"),"path":path}).to_string());
        assert_eq!(r["ok"], true, "{r}");
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        if ext == "gltf" {
            let out: Value = serde_json::from_slice(&bytes).unwrap();
            let clip = &out["animations"][0];
            assert_eq!(clip["name"], "Turn");
            assert_eq!(clip["samplers"][1]["interpolation"], "STEP");
            for (k, name) in ["Room", "Wall"].iter().enumerate() {
                let target = clip["channels"][k]["target"]["node"].as_u64().unwrap() as usize;
                assert_eq!(out["nodes"][target]["name"], *name);
            }
        }
        let mut copy = Engine::new();
        let r = load(&mut copy, &bytes);
        assert_eq!(r["animation_clips"], 1, "{r}");
        assert_eq!(r["skipped_channels"], 0);
        assert_eq!(copy.model.world_bounds().unwrap(), bounds);
    }
}

#[test]
fn bad_and_unsupported_channels_are_counted_individually() {
    let mut doc = moving_triangle();
    doc["animations"][0]["channels"][1]["target"]["path"] = json!("weights");
    let r = load(&mut Engine::new(), doc.to_string().as_bytes());
    assert_eq!(r["animation_clips"], 1);
    assert_eq!(r["skipped_channels"], 1);
    doc["animations"][0]["samplers"][0]["input"] = json!(42);
    let r = load(&mut Engine::new(), doc.to_string().as_bytes());
    assert_eq!(r["animation_clips"], 0);
    assert_eq!(r["skipped_channels"], 2);
    assert_eq!(r["faces"], 1);
}
