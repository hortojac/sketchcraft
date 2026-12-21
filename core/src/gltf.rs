//! Self-contained glTF 2.0. Only bytes in the selected file are read: a URI in a model
//! must never give it access to a second file or a network request.
pub(crate) mod motion;
use crate::mesh::Mesh;
use crate::model::{Definition, Instance, Material, Model, Texture, MAX_COORD, MAX_ENTITIES, MAX_GROUP_DEPTH};
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use glam::{DMat4, DQuat, DVec3};
use serde_json::{json, Value};
use std::borrow::Cow;

fn number(v: &Value) -> Result<usize> {
    usize::try_from(v.as_u64().context("expected a glTF index or length")?).context("glTF index too large")
}
fn optional(v: &Value, default: usize) -> Result<usize> {
    if v.is_null() {
        Ok(default)
    } else {
        number(v)
    }
}
fn list(v: &Value) -> Result<&[Value]> {
    Ok(v.as_array().context("expected a glTF array")?)
}
fn item<'a>(array: &'a Value, index: &Value) -> Result<&'a Value> {
    array.get(number(index)?).context("glTF reference outside array")
}
fn part(data: &[u8], start: usize, len: usize) -> Result<&[u8]> {
    data.get(start..)
        .and_then(|s| s.get(..len))
        .context("glTF range outside buffer")
}
fn word(bytes: &[u8], offset: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(part(bytes, offset, 4)?.try_into()?) as usize)
}

fn unpack(bytes: &[u8]) -> Result<(Value, Option<&[u8]>)> {
    if !bytes.starts_with(b"glTF") {
        return Ok((serde_json::from_slice(bytes)?, None));
    }
    ensure!(
        word(bytes, 4)? == 2 && word(bytes, 8)? == bytes.len(),
        "invalid GLB 2 header"
    );
    let mut rest = &bytes[12..];
    let mut doc = None;
    let mut bin = None;
    while !rest.is_empty() {
        let len = word(rest, 0)?;
        let kind = part(rest, 4, 4)?;
        let data = part(rest, 8, len)?;
        ensure!(len % 4 == 0, "unaligned GLB chunk");
        match kind {
            b"JSON" if doc.is_none() => doc = Some(serde_json::from_slice(data)?),
            b"BIN\0" if doc.is_some() && bin.is_none() => bin = Some(data),
            _ if doc.is_none() || kind == b"JSON" || kind == b"BIN\0" => bail!("invalid GLB chunk order"),
            _ => {}
        }
        rest = &rest[8 + len..];
    }
    Ok((doc.context("missing GLB JSON")?, bin))
}

struct Document<'a> {
    root: Value,
    buffers: Vec<Cow<'a, [u8]>>,
}

const EMBED: &str = "Please embed buffers and images in the glTF file or export as GLB";
impl<'a> Document<'a> {
    fn read(bytes: &'a [u8]) -> Result<Self> {
        let (root, bin) = unpack(bytes)?;
        ensure!(root["asset"]["version"] == "2.0", "expected glTF 2.0");
        if let Some(required) = root["extensionsRequired"].as_array() {
            for ext in required {
                ensure!(
                    ext == "KHR_lights_punctual" || ext == "KHR_materials_unlit",
                    "unsupported required glTF extension: {ext}"
                );
            }
        }
        let mut buffers = Vec::new();
        for (i, b) in list(&root["buffers"])?.iter().enumerate() {
            let len = number(&b["byteLength"])?;
            let data = match b["uri"].as_str() {
                None if i == 0 => Cow::Borrowed(part(bin.context(EMBED)?, 0, len)?),
                Some(uri) if uri.starts_with("data:") => {
                    let (_, base64) = uri.split_once(";base64,").context(EMBED)?;
                    let decoded = STANDARD.decode(base64)?;
                    ensure!(decoded.len() == len, "wrong glTF buffer length");
                    Cow::Owned(decoded)
                }
                _ => bail!(EMBED),
            };
            buffers.push(data);
        }
        Ok(Self { root, buffers })
    }

    fn view(&self, index: &Value) -> Result<(&[u8], &Value)> {
        let v = item(&self.root["bufferViews"], index)?;
        let b = self.buffers.get(number(&v["buffer"])?).context("missing glTF buffer")?;
        Ok((part(b, optional(&v["byteOffset"], 0)?, number(&v["byteLength"])?)?, v))
    }

    // Prove the whole span fits before reading a single element, including interleaved attributes.
    fn accessor(&self, index: &Value, kind: &str) -> Result<Accessor<'_>> {
        let a = item(&self.root["accessors"], index)?;
        ensure!(
            a["type"] == (if kind == "TIME" { "SCALAR" } else { kind }) && a["sparse"].is_null(),
            "expected non-sparse {kind} accessor"
        );
        let component = number(&a["componentType"])?;
        let size = match (kind, component) {
            ("VEC3", 5126) => 12,
            ("VEC4", 5126) => 16,
            ("TIME", 5126) => 4,
            ("VEC2", 5126) => 8,
            ("VEC2", 5121 | 5123) if a["normalized"] == true => {
                if component == 5121 {
                    2
                } else {
                    4
                }
            }
            ("SCALAR", 5121) => 1,
            ("SCALAR", 5123) => 2,
            ("SCALAR", 5125) => 4,
            _ => bail!("unsupported glTF {kind} component type {component}"),
        };
        let (data, v) = self.view(&a["bufferView"])?;
        let data = data
            .get(optional(&a["byteOffset"], 0)?..)
            .context("bad accessor offset")?;
        let stride = optional(&v["byteStride"], size)?;
        let count = number(&a["count"])?;
        ensure!(
            stride >= size
                && stride <= 252
                && count > 0
                && data.len() >= size
                && count - 1 <= (data.len() - size) / stride,
            "bad glTF accessor range"
        );
        Ok(Accessor {
            data,
            stride,
            count,
            component,
        })
    }

    fn texture(&self, info: &Value, budget: &mut usize) -> Result<Texture> {
        ensure!(
            optional(&info["texCoord"], 0)? == 0,
            "only TEXCOORD_0 textures are supported"
        );
        let tex = item(&self.root["textures"], &info["index"])?;
        let image = item(&self.root["images"], &tex["source"])?;
        let data = if let Some(uri) = image["uri"].as_str() {
            ensure!(
                uri.starts_with("data:image/png;base64,") || uri.starts_with("data:image/jpeg;base64,"),
                "{EMBED}"
            );
            ensure!(uri.len() <= *budget, "too much glTF texture data");
            uri.to_owned()
        } else {
            let mime = image["mimeType"].as_str().context("missing glTF image type")?;
            ensure!(matches!(mime, "image/png" | "image/jpeg"), "expected PNG or JPEG");
            let (raw, _) = self.view(&image["bufferView"])?;
            ensure!(raw.len() <= *budget, "too much glTF texture data");
            format!("data:{mime};base64,{}", STANDARD.encode(raw))
        };
        *budget = budget.checked_sub(data.len()).context("too much glTF texture data")?;
        crate::safety::check_picture(&data)?;
        Ok(Texture {
            data,
            width: 1.,
            height: 1.,
            project: None,
            origin: None,
        })
    }
}

struct Accessor<'a> {
    data: &'a [u8],
    stride: usize,
    count: usize,
    component: usize,
}
impl Accessor<'_> {
    fn at(&self, i: usize) -> Result<&[u8]> {
        ensure!(i < self.count, "glTF vertex index out of range");
        Ok(&self.data[i * self.stride..])
    }
    fn index(&self, i: usize) -> Result<usize> {
        let b = self.at(i)?;
        Ok(match self.component {
            5121 => b[0] as usize,
            5123 => u16::from_le_bytes([b[0], b[1]]) as usize,
            _ => word(b, 0)?,
        })
    }
    fn values<const N: usize>(&self, i: usize) -> Result<[f32; N]> {
        let b = self.at(i)?;
        let mut out = [0.; N];
        for (k, v) in out.iter_mut().enumerate() {
            *v = match self.component {
                5121 => b[k] as f32 / 255.,
                5123 => u16::from_le_bytes([b[2 * k], b[2 * k + 1]]) as f32 / 65535.,
                _ => f32::from_le_bytes(b[4 * k..4 * k + 4].try_into()?),
            };
            ensure!(v.is_finite(), "non-finite glTF attribute");
        }
        Ok(out)
    }
}

fn transform(n: &Value) -> Result<DMat4> {
    if !n["matrix"].is_null() {
        return Ok(DMat4::from_cols_array(&serde_json::from_value(n["matrix"].clone())?));
    }
    let vector = |key: &str, default: DVec3| -> Result<DVec3> {
        Ok(if n[key].is_null() {
            default
        } else {
            DVec3::from_array(serde_json::from_value(n[key].clone())?)
        })
    };
    let rotation = if n["rotation"].is_null() {
        DQuat::IDENTITY
    } else {
        let q = DQuat::from_array(serde_json::from_value(n["rotation"].clone())?);
        ensure!((q.length_squared() - 1.).abs() < 0.001, "invalid glTF rotation");
        q.normalize()
    };
    Ok(DMat4::from_scale_rotation_translation(
        vector("scale", DVec3::ONE)?,
        rotation,
        vector("translation", DVec3::ZERO)?,
    ))
}

fn srgb(x: f32) -> f32 {
    if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    }
}

fn label(v: &Value, fallback: &str) -> String {
    v.as_str().unwrap_or(fallback).chars().take(80).collect()
}

struct Budget {
    triangles: usize,
    pictures: usize,
    primitives: usize,
}

impl Document<'_> {
    fn material(&self, model: &mut Model, def: &mut Model, index: &Value, budget: &mut Budget) -> Result<String> {
        let (v, id) = if index.is_null() {
            (&Value::Null, "default".to_owned())
        } else {
            (item(&self.root["materials"], index)?, number(index)?.to_string())
        };
        let base = format!("gltf:{}:{id}:{}", model.next_id, label(&v["name"], "Material"));
        let mut key = base.clone();
        let mut suffix = 0;
        while model.materials.contains_key(&key) {
            suffix += 1;
            key = format!("{base}.{suffix}");
        }
        if !def.materials.contains_key(&key) {
            let p = &v["pbrMetallicRoughness"];
            let [r, g, b, a]: [f32; 4] = if p["baseColorFactor"].is_null() {
                [1.; 4]
            } else {
                serde_json::from_value(p["baseColorFactor"].clone())?
            };
            ensure!(
                [r, g, b, a].iter().all(|v| (0.0..=1.0).contains(v)),
                "invalid glTF color"
            );
            let factor = |k: &str| p[k].as_f64().unwrap_or(1.).clamp(0., 1.) as f32;
            let texture = p
                .get("baseColorTexture")
                .map(|t| self.texture(t, &mut budget.pictures))
                .transpose()?;
            def.materials.insert(
                key.clone(),
                Material {
                    color: [r, g, b].map(srgb),
                    texture,
                    opacity: if v["alphaMode"] == "BLEND" { a } else { 1. },
                    roughness: Some(factor("roughnessFactor")),
                    metalness: Some(factor("metallicFactor")),
                    ..Default::default()
                },
            );
        }
        Ok(key)
    }

    fn primitive(
        &self,
        p: &Value,
        world: DMat4,
        model: &mut Model,
        mesh: &mut Mesh<'_>,
        budget: &mut Budget,
    ) -> Result<()> {
        let mode = optional(&p["mode"], 4)?;
        ensure!((4..=6).contains(&mode), "expected glTF triangles, strip or fan");
        let attrs = &p["attributes"];
        let positions = self.accessor(&attrs["POSITION"], "VEC3")?;
        let uv = attrs.get("TEXCOORD_0").map(|i| self.accessor(i, "VEC2")).transpose()?;
        let indices = p.get("indices").map(|i| self.accessor(i, "SCALAR")).transpose()?;
        let count = indices.as_ref().map_or(positions.count, |a| a.count);
        ensure!(
            count >= 3 && (mode != 4 || count % 3 == 0),
            "invalid glTF triangle count"
        );
        let triangles = if mode == 4 { count / 3 } else { count - 2 };
        budget.triangles = budget
            .triangles
            .checked_sub(triangles)
            .context("too many glTF triangles")?;
        let key = self.material(model, mesh.m, &p["material"], budget)?;
        let mirrored = world.determinant() < 0.;
        for t in 0..triangles {
            mesh.check_size()?;
            let mut corners = match mode {
                4 => [3 * t, 3 * t + 1, 3 * t + 2],
                5 if t % 2 == 0 => [t, t + 1, t + 2],
                5 => [t + 1, t, t + 2],
                _ => [0, t + 1, t + 2],
            };
            if mirrored {
                corners.swap(1, 2);
            }
            let mut points = [DVec3::ZERO; 3];
            let mut coords = [[0.; 2]; 3];
            for (k, j) in corners.into_iter().enumerate() {
                let i = if let Some(a) = &indices { a.index(j)? } else { j };
                let v = world.transform_point3(DVec3::from_array(positions.values::<3>(i)?.map(f64::from)));
                ensure!(
                    v.is_finite() && v.abs().max_element() <= MAX_COORD,
                    "glTF point outside model limits"
                );
                points[k] = DVec3::new(v.x, -v.z, v.y);
                if let Some(a) = &uv {
                    let [u, v] = a.values::<2>(i)?;
                    ensure!(u.abs().max(v.abs()) <= MAX_COORD as f32, "invalid glTF UV");
                    coords[k] = [u, 1. - v];
                }
            }
            if uv.is_some() {
                // The mesh builder may weld a corner to a nearby vertex.
                mesh.face_mapped(
                    &points,
                    &[],
                    Some(key.clone()),
                    Some(&|v| {
                        let nearest = (0..3)
                            .min_by(|&i, &j| v.distance_squared(points[i]).total_cmp(&v.distance_squared(points[j])))
                            .unwrap();
                        coords[nearest]
                    }),
                );
            } else {
                mesh.face(&points, &[], Some(key.clone()));
            }
        }
        Ok(())
    }
}

pub fn import(model: &mut Model, bytes: &[u8], name: &str, at: DVec3) -> Result<Value> {
    let doc = Document::read(bytes)?;
    let nodes = list(&doc.root["nodes"])?;
    ensure!(nodes.len() <= 100_000, "too many glTF nodes");
    let mut stack = Vec::new();
    let mut seen = vec![false; nodes.len()];
    let mut push = |stack: &mut Vec<_>, index: usize, parent, world, depth| -> Result<()> {
        let visited = seen.get_mut(index).context("missing glTF node")?;
        ensure!(
            !*visited && depth <= MAX_GROUP_DEPTH,
            "cyclic, shared or too deeply nested glTF node"
        );
        *visited = true;
        stack.push((index, parent, world, depth));
        Ok(())
    };
    if let Some(scenes) = doc.root.get("scenes") {
        let scene = scenes
            .get(optional(&doc.root["scene"], 0)?)
            .context("missing glTF scene")?;
        for id in list(&scene["nodes"])?.iter().rev() {
            push(&mut stack, number(id)?, None, DMat4::IDENTITY, 1)?;
        }
    } else {
        let mut roots = vec![true; nodes.len()];
        for node in nodes {
            if let Some(children) = node.get("children") {
                for id in list(children)? {
                    *roots.get_mut(number(id)?).context("missing child")? = false;
                }
            }
        }
        for (i, root) in roots.into_iter().enumerate().rev() {
            if root {
                push(&mut stack, i, None, DMat4::IDENTITY, 1)?;
            }
        }
    }
    // Stage everything in a detached definition. No partial import if a later accessor is corrupt.
    let mut def = Model::default();
    let mut mesh = Mesh::new(&mut def, None);
    let mut bindings = std::collections::BTreeMap::new();
    let mut meshes = 0;
    let mut budget = Budget {
        triangles: MAX_ENTITIES,
        pictures: 64 << 20,
        primitives: 100_000,
    };
    while let Some((index, parent, base, depth)) = stack.pop() {
        crate::deadline::poll();
        let n = &nodes[index];
        if n["mesh"].is_null() && n["children"].is_null() {
            continue;
        }
        let world = base * transform(n)?;
        ensure!(world.is_finite(), "invalid glTF transform");
        let source = n.get("mesh").map(|i| item(&doc.root["meshes"], i)).transpose()?;
        mesh.m.active_group = parent;
        let group = mesh.m.begin_group(label(
            n.get("name").unwrap_or(&source.unwrap_or(&Value::Null)["name"]),
            "Node",
        ));
        if doc.root.get("animations").is_some() { bindings.insert(index, (group, base)); }
        if let Some(source) = source {
            mesh.start_group(group);
            for p in list(&source["primitives"])? {
                budget.primitives = budget.primitives.checked_sub(1).context("too many glTF primitives")?;
                doc.primitive(p, world, model, &mut mesh, &mut budget)?;
            }
            meshes += 1;
        }
        if let Some(children) = n.get("children") {
            for id in list(children)?.iter().rev() {
                push(&mut stack, number(id)?, Some(group), world, depth + 1)?;
            }
        }
    }
    let (faces, skipped) = mesh.finish();
    ensure!(faces > 0, "no triangle faces in this glTF scene");
    def.active_group = None;
    let (motion, clips, unsupported) = doc.motion(&bindings);
    def.gltf_motion = motion;
    let groups = def.groups.len();
    model.materials.extend(def.materials.clone());
    let component = model.new_id();
    model.definitions.insert(
        component,
        Definition {
            name: name.to_owned(),
            model: std::sync::Arc::new(def),
            attrs: Default::default(),
            source: None,
            cuts: false,
            face_me: false,
            cut: None,
        },
    );
    let instance = model.new_id();
    model.instances.insert(
        instance,
        Instance {
            parent: model.active_group,
            def: component,
            name: name.to_owned(),
            transform: DMat4::from_translation(at),
            tag: None,
            hidden: false,
            attrs: Default::default(),
        },
    );
    Ok(
        json!({"instance":instance,"component":component,"meshes":meshes,"groups":groups,"faces":faces,"skipped":skipped,"animation_clips":clips,"skipped_channels":unsupported}),
    )
}
