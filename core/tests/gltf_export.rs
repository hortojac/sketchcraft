//! The glTF/GLB export (#36): indexed vertices, opacity, PBR pictures without a base picture, one node per group,
//! saved views as cameras. Every file is checked for well-formed accessors, buffer views and indices.
use base64::Engine as _;
use serde_json::{json, Value};
use sketchcraft::Engine;

fn run(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

/// A 1 m cube in a group of its own, at `x`.
fn cube(e: &mut Engine, name: &str, x: f64) -> u64 {
    let g = run(e, json!({"cmd":"begin_group","name":name}))["group"].as_u64().unwrap();
    let f = run(e, json!({"cmd":"rect","from":[x,0,0],"to":[x + 1.0,1,0]}))["face"].as_u64().unwrap();
    let up = e.model.normal(f as _).z > 0.0;
    run(e, json!({"cmd":"pushpull","face":f,"distance": if up { 1.0 } else { -1.0 }}));
    run(e, json!({"cmd":"end_group"}));
    g
}

fn png(rgb: [u8; 3]) -> String {
    let img = image::RgbImage::from_pixel(4, 4, image::Rgb(rgb));
    let mut b = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b))
}

/// Export, read the JSON chunk back and check the buffer is laid out as the document says.
fn export(e: &Engine, tag: &str) -> (Value, usize) {
    let path = std::env::temp_dir().join(format!("gltf-export-{tag}-{}.glb", std::process::id()));
    let tris = sketchcraft::export::write_glb(&e.model, path.to_str().unwrap()).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let jl = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let doc: Value = serde_json::from_slice(&bytes[20..20 + jl]).unwrap();
    let bl = u32::from_le_bytes(bytes[20 + jl..24 + jl].try_into().unwrap()) as usize;
    validate(&doc, &bytes[28 + jl..28 + jl + bl]);
    (doc, tris)
}

fn validate(doc: &Value, bin: &[u8]) {
    let empty = vec![];
    let views = doc["bufferViews"].as_array().unwrap_or(&empty);
    for v in views {
        let end = v["byteOffset"].as_u64().unwrap_or(0) + v["byteLength"].as_u64().unwrap();
        assert!(end as usize <= bin.len(), "view {v} runs past the buffer ({})", bin.len());
    }
    let size = |c: u64| match c { 5126 | 5125 => 4, 5123 => 2, _ => 1 };
    let width = |t: &str| match t { "SCALAR" => 1, "VEC2" => 2, "VEC3" => 3, "VEC4" => 4, _ => panic!("{t}") };
    let accessors = doc["accessors"].as_array().unwrap_or(&empty);
    for a in accessors {
        let v = &views[a["bufferView"].as_u64().unwrap() as usize];
        let need = a["count"].as_u64().unwrap() * size(a["componentType"].as_u64().unwrap()) * width(a["type"].as_str().unwrap());
        assert!(need <= v["byteLength"].as_u64().unwrap(), "accessor {a} is bigger than its view {v}");
        assert_eq!(v["byteOffset"].as_u64().unwrap_or(0) % 4, 0, "view {v} is not aligned");
    }
    let nodes = doc["nodes"].as_array().map_or(0, |n| n.len());
    for s in doc["scenes"][0]["nodes"].as_array().unwrap() {
        assert!((s.as_u64().unwrap() as usize) < nodes);
    }
    for mesh in doc["meshes"].as_array().unwrap_or(&empty) {
        for p in mesh["primitives"].as_array().unwrap() {
            assert_eq!(p["mode"], 4);
            let count = |i: &Value| accessors[i.as_u64().unwrap() as usize]["count"].as_u64().unwrap();
            let verts = count(&p["attributes"]["POSITION"]);
            for (_, a) in p["attributes"].as_object().unwrap() {
                assert_eq!(count(a), verts);
            }
            let ia = &accessors[p["indices"].as_u64().unwrap() as usize];
            let (v, n) = (&views[ia["bufferView"].as_u64().unwrap() as usize], ia["count"].as_u64().unwrap() as usize);
            assert_eq!(n % 3, 0);
            let off = v["byteOffset"].as_u64().unwrap_or(0) as usize;
            for k in 0..n {
                let i = u32::from_le_bytes(bin[off + 4 * k..off + 4 * k + 4].try_into().unwrap()) as u64;
                assert!(i < verts, "index {i} past {verts} vertices");
            }
            assert!((p["material"].as_u64().unwrap() as usize) < doc["materials"].as_array().unwrap().len());
        }
    }
}

#[test]
fn a_cube_exports_indexed() {
    let mut e = Engine::new();
    cube(&mut e, "Box", 0.0);
    let (doc, tris) = export(&e, "cube");
    assert_eq!(tris, 12);
    let p = &doc["meshes"][0]["primitives"][0];
    let acc = |i: &Value| doc["accessors"][i.as_u64().unwrap() as usize].clone();
    let verts = acc(&p["attributes"]["POSITION"])["count"].as_u64().unwrap();
    let idx = acc(&p["indices"]);
    assert_eq!(idx["count"], 36);
    assert_eq!(idx["componentType"], 5125);
    assert!(verts <= 24 && verts < 36, "{verts} vertices for 12 triangles");
}

#[test]
/// (a plain colour made see-through with no say about glass is exported as glass: that is `pt::looks`, unchanged)
fn a_translucent_material_blends() {
    let mut e = Engine::new();
    let g = cube(&mut e, "Pane", 0.0);
    run(&mut e, json!({"cmd":"material","name":"Ghost","color":[0.2,0.5,0.8],"glass":false}));
    e.model.materials.get_mut("Ghost").unwrap().opacity = 0.4;
    run(&mut e, json!({"cmd":"paint","ids":[g],"material":"Ghost"}));
    let (doc, _) = export(&e, "alpha");
    let m = doc["materials"].as_array().unwrap().iter().find(|m| m["alphaMode"] == "BLEND").unwrap_or_else(|| panic!("a blended material in {}", doc["materials"]));
    let a = m["pbrMetallicRoughness"]["baseColorFactor"][3].as_f64().unwrap();
    assert!((a - 0.4).abs() < 1e-6, "{a}");
    assert!(doc["extensionsUsed"].is_null() || !doc["extensionsUsed"].to_string().contains("transmission"));
}

#[test]
fn pbr_pictures_ride_without_a_base_picture() {
    let mut e = Engine::new();
    let g = cube(&mut e, "Plate", 0.0);
    // a set with no picture of its own (an imported glTF can have one): the material command wants a picture first
    run(&mut e, json!({"cmd":"material","name":"Steel","color":[0.6,0.6,0.6]}));
    e.model.materials.get_mut("Steel").unwrap().maps = Some(sketchcraft::model::PbrMaps {
        roughness: Some(png([90, 120, 60])),
        metalness: Some(png([10, 20, 230])),
        normal: Some(png([128, 128, 255])),
        normal_strength: 1.0,
    });
    run(&mut e, json!({"cmd":"paint","ids":[g],"material":"Steel"}));
    let (doc, _) = export(&e, "pbr");
    let m = doc["materials"].as_array().unwrap().iter().find(|m| m["name"] == "Steel").expect("the material");
    assert!(m["pbrMetallicRoughness"]["baseColorTexture"].is_null());
    assert!(m["pbrMetallicRoughness"]["metallicRoughnessTexture"].is_object(), "{m}");
    assert!(m["normalTexture"].is_object(), "{m}");
    let p = &doc["meshes"][0]["primitives"][0];
    assert!(p["attributes"]["TEXCOORD_0"].is_u64(), "the pictures need UVs");
}

#[test]
fn each_group_is_a_node() {
    let mut e = Engine::new();
    cube(&mut e, "Left", 0.0);
    cube(&mut e, "Right", 3.0);
    let (doc, tris) = export(&e, "nodes");
    assert_eq!(tris, 24);
    let names: Vec<&str> = doc["nodes"].as_array().unwrap().iter().map(|n| n["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Left") && names.contains(&"Right"), "{names:?}");
    assert!(doc["nodes"].as_array().unwrap().len() >= 2);
}

#[test]
fn a_saved_view_is_a_camera() {
    let mut e = Engine::new();
    cube(&mut e, "Box", 0.0);
    run(&mut e, json!({"cmd":"save_view","name":"Front","eye":[0.5,-6,1],"target":[0.5,0.5,0.5],"fov":50}));
    let (doc, _) = export(&e, "camera");
    let cam = &doc["cameras"][0];
    assert_eq!(cam["type"], "perspective");
    assert!((cam["perspective"]["yfov"].as_f64().unwrap() - 50f64.to_radians()).abs() < 1e-9);
    let node = doc["nodes"].as_array().unwrap().iter().find(|n| n["camera"] == 0).expect("a camera node");
    assert_eq!(node["name"], "Front");
    // eye (x, y, z) in Z-up is (x, z, -y) in Y-up
    assert_eq!(node["translation"], json!([0.5, 1.0, 6.0]));
    // looking along +Y (Z-up) is looking along -Z (Y-up): the identity turn, give or take the slight tilt toward the cube
    let q = node["rotation"].as_array().unwrap();
    let len: f64 = q.iter().map(|x| x.as_f64().unwrap().powi(2)).sum::<f64>().sqrt();
    assert!((len - 1.0).abs() < 1e-9);
    assert!(q[3].as_f64().unwrap() > 0.9);
}
