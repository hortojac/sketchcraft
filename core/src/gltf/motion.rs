//! Preserve transform clips separately from SketchCraft keyframes. The importer bakes
//! node transforms into vertices. On export each animated group therefore needs its
//! original parent frame * animated TRS * inverse rest frame around the edited mesh.
use super::*;
use crate::model::Id;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Motion {
    targets: BTreeMap<Id, Target>,
    clips: Vec<Clip>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Target {
    parent: DMat4,
    translation: DVec3,
    rotation: DQuat,
    scale: DVec3,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Clip {
    name: String,
    channels: Vec<Channel>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Channel {
    group: Id,
    path: String,
    interpolation: String,
    times: Vec<f32>,
    values: Vec<f32>,
}

impl Channel {
    fn width(&self) -> Result<usize> {
        let width = match self.path.as_str() {
            "rotation" => 4,
            "translation" | "scale" => 3,
            _ => bail!("unsupported animation target"),
        };
        let multiplier = match self.interpolation.as_str() {
            "CUBICSPLINE" => 3,
            "LINEAR" | "STEP" => 1,
            _ => bail!("unsupported animation interpolation"),
        };
        ensure!(
            !self.times.is_empty()
                && self.times[0] >= 0.
                && self.times.windows(2).all(|t| t[0] < t[1])
                && self.values.len() == self.times.len() * width * multiplier,
            "invalid glTF animation samples"
        );
        Ok(width)
    }
}

impl Document<'_> {
    fn samples<const N: usize>(&self, index: &Value, kind: &str, remaining: &mut usize) -> Result<Vec<f32>> {
        let accessor = self.accessor(index, kind)?;
        ensure!(accessor.component == 5126, "expected floating point animation data");
        *remaining = remaining
            .checked_sub(accessor.count)
            .context("too many animation samples")?;
        let mut data = Vec::with_capacity(accessor.count * N);
        for i in 0..accessor.count {
            crate::deadline::poll();
            data.extend(accessor.values::<N>(i)?);
        }
        Ok(data)
    }

    fn channel(
        &self,
        clip: &Value,
        c: &Value,
        bindings: &BTreeMap<usize, (Id, DMat4)>,
        motion: &mut Motion,
        remaining: &mut usize,
    ) -> Result<Channel> {
        let target = &c["target"];
        let node = number(&target["node"])?;
        let &(group, parent) = bindings.get(&node).context("animation outside the imported scene")?;
        let path = target["path"].as_str().context("missing animation path")?;
        let s = item(&clip["samplers"], &c["sampler"])?;
        let values = match path {
            "rotation" => self.samples::<4>(&s["output"], "VEC4", remaining)?,
            "translation" | "scale" => self.samples::<3>(&s["output"], "VEC3", remaining)?,
            _ => bail!("unsupported animation path"),
        };
        let channel = Channel {
            group,
            path: path.into(),
            interpolation: s["interpolation"].as_str().unwrap_or("LINEAR").into(),
            times: self.samples::<1>(&s["input"], "TIME", remaining)?,
            values,
        };
        channel.width()?;
        let n = &self.root["nodes"][node];
        ensure!(n["matrix"].is_null(), "animated glTF node needs TRS");
        let rest = Target {
            parent,
            translation: n
                .get("translation")
                .map(DVec3::deserialize)
                .transpose()?
                .unwrap_or(DVec3::ZERO),
            rotation: n
                .get("rotation")
                .map(DQuat::deserialize)
                .transpose()?
                .unwrap_or(DQuat::IDENTITY),
            scale: n
                .get("scale")
                .map(DVec3::deserialize)
                .transpose()?
                .unwrap_or(DVec3::ONE),
        };
        rest.inverse()?;
        motion.targets.insert(group, rest);
        Ok(channel)
    }

    pub(super) fn motion(
        &self,
        bindings: &BTreeMap<usize, (Id, DMat4)>,
    ) -> (Option<std::sync::Arc<Motion>>, usize, usize) {
        let mut motion = Motion {
            targets: BTreeMap::new(),
            clips: Vec::new(),
        };
        let mut remaining = crate::anim::MAX_GLB_SAMPLES;
        let mut skipped = 0;
        for a in self.root["animations"].as_array().into_iter().flatten() {
            let mut channels = vec![];
            for c in a["channels"].as_array().into_iter().flatten() {
                crate::deadline::poll();
                match self.channel(a, c, bindings, &mut motion, &mut remaining) {
                    Ok(ch) => channels.push(ch),
                    Err(_) => skipped += 1,
                }
            }
            if !channels.is_empty() {
                motion.clips.push(Clip {
                    name: label(&a["name"], "Animation"),
                    channels,
                });
            }
        }
        let count = motion.clips.len();
        ((count > 0).then(|| std::sync::Arc::new(motion)), count, skipped)
    }
}

impl Target {
    fn inverse(&self) -> Result<DMat4> {
        ensure!(
            (self.rotation.length_squared() - 1.).abs() < 0.001,
            "invalid animation rotation"
        );
        let world = self.parent
            * DMat4::from_scale_rotation_translation(self.scale, self.rotation.normalize(), self.translation);
        ensure!(world.determinant() != 0., "singular animation rest transform");
        let inverse = world.inverse();
        ensure!(inverse.is_finite(), "invalid animation transform");
        Ok(inverse)
    }
}

fn attach(nodes: &mut Vec<Value>, parent: usize, node: Value) -> usize {
    let id = nodes.len();
    nodes.push(node);
    let children = nodes[parent]
        .as_object_mut()
        .unwrap()
        .entry("children")
        .or_insert_with(|| json!([]));
    children.as_array_mut().unwrap().push(json!(id));
    id
}

// Animation targets in the new document, indexed by stable SketchCraft group ID.
pub(crate) struct Placement<'a> {
    motion: &'a Motion,
    ids: BTreeMap<Id, usize>,
}

impl Motion {
    pub(crate) fn place(
        &self,
        def: &Model,
        instance: &Instance,
        nodes: &mut Vec<Value>,
        roots: &mut Vec<usize>,
        meshes: &mut Vec<Value>,
        mut add: impl FnMut(&mut [crate::components::WFace]) -> Vec<Value>,
    ) -> Result<Placement<'_>> {
        let axis = DMat4::from_cols(glam::DVec4::X, -glam::DVec4::Z, glam::DVec4::Y, glam::DVec4::W);
        let placement = axis * instance.transform * axis.transpose();
        let root = nodes.len();
        roots.push(root);
        nodes.push(json!({"name":instance.name,"matrix":placement.to_cols_array()}));
        let mut ids = BTreeMap::new();
        let mut frames = BTreeMap::new();
        let nearest = |mut g: Option<Id>| {
            for _ in 0..MAX_GROUP_DEPTH {
                let id = g?;
                if self.targets.contains_key(&id) {
                    return Some(id);
                }
                g = def.groups.get(&id)?.parent;
            }
            None
        };
        // First make all the targets, then link them. Group IDs need not follow tree order.
        for (&id, t) in &self.targets {
            let group = def
                .groups
                .get(&id)
                .context("An animated glTF group was removed. Undo the removal to export its animation.")?;
            let node = nodes.len();
            nodes.push(json!({"name":group.name,"translation":t.translation.to_array(),"rotation":t.rotation.to_array(),"scale":t.scale.to_array()}));
            let frame = attach(nodes, node, json!({"matrix":t.inverse()?.to_cols_array()}));
            ids.insert(id, node);
            frames.insert(id, frame);
        }
        let frame_for = |group| nearest(group).and_then(|g| frames.get(&g).copied()).unwrap_or(root);
        for (&id, t) in &self.targets {
            let parent = frame_for(def.groups[&id].parent);
            attach(
                nodes,
                parent,
                json!({"matrix":t.parent.to_cols_array(),"children":[ids[&id]]}),
            );
        }
        let mut parts: BTreeMap<usize, Vec<_>> = BTreeMap::new();
        for f in def.world_faces() {
            parts.entry(frame_for(f.group)).or_default().push(f);
        }
        for (frame, mut part) in parts {
            let primitives = add(&mut part);
            if !primitives.is_empty() {
                nodes[frame]["mesh"] = json!(meshes.len());
                meshes.push(json!({"primitives":primitives}));
            }
        }
        Ok(Placement { motion: self, ids })
    }
}

impl Placement<'_> {
    pub(crate) fn write(
        &self,
        animations: &mut Vec<Value>,
        remaining: &mut usize,
        mut samples: impl FnMut(&[f32], &str, usize, Option<(Vec<f32>, Vec<f32>)>) -> usize,
    ) -> Result<()> {
        for clip in &self.motion.clips {
            let mut samplers = vec![];
            let mut channels = vec![];
            for c in &clip.channels {
                let width = c.width()?;
                *remaining = remaining
                    .checked_sub(c.times.len() + c.values.len() / width)
                    .context("too many glTF animation samples to export")?;
                let target = self.ids.get(&c.group).context("missing glTF animation target")?;
                let input = samples(
                    &c.times,
                    "SCALAR",
                    1,
                    Some((vec![c.times[0]], vec![*c.times.last().unwrap()])),
                );
                let output = samples(&c.values, if width == 4 { "VEC4" } else { "VEC3" }, width, None);
                channels.push(json!({"sampler":samplers.len(),"target":{"node":target,"path":c.path}}));
                samplers.push(json!({"input":input,"output":output,"interpolation":c.interpolation}));
            }
            animations.push(json!({"name":clip.name,"samplers":samplers,"channels":channels}));
        }
        Ok(())
    }
}
