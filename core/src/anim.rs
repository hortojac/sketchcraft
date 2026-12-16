//! Object animation: keyframes on groups and components (#412).
//!
//! The Previz timeline (see `timeline`) moves the camera; this moves the objects. Each animated group or component
//! has a track, and a track has channels (position, rotation, scale and visibility, per axis), and a channel has
//! keys: a time in seconds, a value, how the curve leaves the key (linear, stepped, auto spline or flat) and an
//! easing for that stretch.
//!
//! The values are changes on top of the model, not a copy of it: position is a move in meters, rotation is turns
//! in degrees (about the object's centre; X, then Y, then Z), scale is a factor, visibility is 1 or 0. An object
//! with no keys is left alone, and a channel with no keys keeps its resting value (0, 0, 1, shown). Nothing here
//! writes to the model while it is worked out: `eval` gives numbers, and `posed` gives a *copy* of the model with
//! the poses applied, for pictures and playback to show. The model itself stays as the person drew it.

//!
//! The camera has a track of its own (`Anim::camera`, #615): where it stands, what it looks at and how wide it sees,
//! on the same timeline. While it has keys, videos are seen through it. It is kept beside the objects' tracks, so an
//! older SketchCraft that opens the file just doesn't see it. Commands name it by the id `CAMERA`.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{bail, Result};
use glam::{DMat3, DMat4, DVec3};
use serde::{Deserialize, Serialize};

use crate::model::{Id, Model};

/// The id commands and the windows use for the camera: no group or component has it (ids start at 1).
pub const CAMERA: Id = 0;
/// How wide the camera may see, degrees top to bottom.
const FOV: (f64, f64) = (2.0, 150.0);

/// Most keys one channel holds, and most animated objects in a model.
pub const MAX_KEYS: usize = 5000;
pub const MAX_TRACKS: usize = 5000;

/// The most samples a glTF export writes, all animated objects together (each is about 40 bytes).
pub const MAX_GLB_SAMPLES: usize = 1_000_000;
/// Most frames one animation export renders.
pub const MAX_EXPORT_FRAMES: usize = 720;
pub const NOTHING_KEYED: &str = "there is nothing animated: key a group, a component or the camera first";
/// Longest the animation runs: one hour.
pub const MAX_SECONDS: f64 = 3600.0;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Px,
    Py,
    Pz,
    Rx,
    Ry,
    Rz,
    Sx,
    Sy,
    Sz,
    /// 1 shown, 0 hidden (always stepped)
    Vis,
    // the camera's (meters): where it stands, what it looks at
    Ex,
    Ey,
    Ez,
    Tx,
    Ty,
    Tz,
    /// how wide it sees, degrees top to bottom
    Fov,
}

/// The camera's channels.
pub const CAMERA_CHANNELS: [Channel; 7] = [Channel::Ex, Channel::Ey, Channel::Ez, Channel::Tx, Channel::Ty, Channel::Tz, Channel::Fov];

/// An object's channels.
pub const CHANNELS: [Channel; 10] =
    [Channel::Px, Channel::Py, Channel::Pz, Channel::Rx, Channel::Ry, Channel::Rz, Channel::Sx, Channel::Sy, Channel::Sz, Channel::Vis];

impl Channel {
    /// what an unkeyed channel holds
    pub fn rest(self) -> f64 {
        match self {
            Channel::Sx | Channel::Sy | Channel::Sz | Channel::Vis => 1.0,
            Channel::Fov => 40.0,
            _ => 0.0,
        }
    }

    /// The camera's channel, not an object's?
    pub fn is_camera(self) -> bool {
        CAMERA_CHANNELS.contains(&self)
    }

    pub fn name(self) -> &'static str {
        match self {
            Channel::Px => "px",
            Channel::Py => "py",
            Channel::Pz => "pz",
            Channel::Rx => "rx",
            Channel::Ry => "ry",
            Channel::Rz => "rz",
            Channel::Sx => "sx",
            Channel::Sy => "sy",
            Channel::Sz => "sz",
            Channel::Vis => "vis",
            Channel::Ex => "ex",
            Channel::Ey => "ey",
            Channel::Ez => "ez",
            Channel::Tx => "tx",
            Channel::Ty => "ty",
            Channel::Tz => "tz",
            Channel::Fov => "fov",
        }
    }

    /// A channel by name, or a group of them: "position", "rotation", "scale", "visibility" (and "all").
    pub fn parse(s: &str) -> Result<Vec<Channel>> {
        use Channel::*;
        Ok(match s.to_ascii_lowercase().as_str() {
            "px" => vec![Px],
            "py" => vec![Py],
            "pz" => vec![Pz],
            "rx" => vec![Rx],
            "ry" => vec![Ry],
            "rz" => vec![Rz],
            "sx" => vec![Sx],
            "sy" => vec![Sy],
            "sz" => vec![Sz],
            "vis" | "visible" | "visibility" => vec![Vis],
            "position" | "pos" | "move" => vec![Px, Py, Pz],
            "rotation" | "rot" | "rotate" => vec![Rx, Ry, Rz],
            "scale" => vec![Sx, Sy, Sz],
            "all" => CHANNELS.to_vec(),
            "ex" => vec![Ex],
            "ey" => vec![Ey],
            "ez" => vec![Ez],
            "tx" => vec![Tx],
            "ty" => vec![Ty],
            "tz" => vec![Tz],
            "fov" | "lens" => vec![Fov],
            "eye" => vec![Ex, Ey, Ez],
            "target" => vec![Tx, Ty, Tz],
            other => bail!("{other:?} isn't a channel: use px py pz rx ry rz sx sy sz vis, or position, rotation, scale, visibility; the camera has ex ey ez tx ty tz fov, or eye, target, fov"),
        })
    }
}

/// How the curve leaves a key, toward the next one.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Interp {
    /// a straight line to the next key
    Linear,
    /// holds this value until the next key, then jumps
    Stepped,
    /// a smooth spline through the neighbouring keys (no overshoot at the peaks)
    #[default]
    Auto,
    /// a smooth curve that levels off at both keys
    Flat,
}

/// A shaping of the time along one stretch (key to next key).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    #[default]
    None,
    /// starts slowly
    In,
    /// ends slowly
    Out,
    /// slow at both ends
    InOut,
}

impl Ease {
    fn is_none(&self) -> bool {
        *self == Ease::None
    }

    fn shape(self, u: f64) -> f64 {
        match self {
            Ease::None => u,
            Ease::In => u * u * u,
            Ease::Out => 1.0 - (1.0 - u).powi(3),
            Ease::InOut => u * u * (3.0 - 2.0 * u),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Key {
    /// seconds
    pub t: f64,
    pub v: f64,
    #[serde(default)]
    pub interp: Interp,
    #[serde(default, skip_serializing_if = "Ease::is_none")]
    pub ease: Ease,
}

/// Every channel's keys for one group or component; each list is in time order, one key per time.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Track {
    pub channels: BTreeMap<Channel, Vec<Key>>,
}

impl Track {
    pub fn has_keys(&self) -> bool {
        self.channels.values().any(|k| !k.is_empty())
    }

    fn no_keys(&self) -> bool {
        !self.has_keys()
    }
}

/// The whole animation: tracks by group or component id, and the playback settings.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Anim {
    #[serde(default)]
    pub tracks: BTreeMap<Id, Track>,
    /// the camera's keys (only `CAMERA_CHANNELS`)
    #[serde(default, skip_serializing_if = "Track::no_keys")]
    pub camera: Track,
    #[serde(default = "default_fps")]
    pub fps: f64,
    /// the range played, seconds (None: from the first key to the last)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
}

fn default_fps() -> f64 {
    24.0
}

impl Default for Anim {
    fn default() -> Self {
        Anim { tracks: BTreeMap::new(), camera: Track::default(), fps: default_fps(), start: None, end: None }
    }
}

impl Anim {
    /// A model with no animation writes nothing to its file.
    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty() && self.camera.no_keys() && self.fps == default_fps() && self.start.is_none() && self.end.is_none()
    }

    pub fn has_keys(&self) -> bool {
        self.camera.has_keys() || self.tracks.values().any(Track::has_keys)
    }

    /// As the app's windows read it: the camera's track is with the others, under its id.
    pub fn for_window(&self) -> serde_json::Value {
        let mut v = serde_json::json!(self);
        if let (Some(cam), Some(tracks)) = (v.as_object_mut().and_then(|o| o.remove("camera")), v.get_mut("tracks").and_then(|t| t.as_object_mut())) {
            tracks.insert(CAMERA.to_string(), cam);
        }
        v
    }

    /// The keys of one object, or of the camera.
    pub fn track(&self, id: Id) -> Option<&Track> {
        if id == CAMERA {
            return self.camera.has_keys().then_some(&self.camera);
        }
        self.tracks.get(&id)
    }

    /// First and last key times, if there are keys.
    pub fn key_span(&self) -> Option<(f64, f64)> {
        let mut it = self.tracks.values().chain([&self.camera]).flat_map(|t| t.channels.values()).flatten().map(|k| k.t);
        let first = it.next()?;
        Some(it.fold((first, first), |(a, b), t| (a.min(t), b.max(t))))
    }

    /// The range played: the set one, or the span of the keys (and at least a frame long).
    pub fn range(&self) -> (f64, f64) {
        let (a, b) = self.key_span().unwrap_or((0.0, 0.0));
        let s = self.start.unwrap_or(a);
        let e = self.end.unwrap_or(b).max(s);
        (s, e.max(s + 1.0 / self.fps.max(1.0)))
    }

    /// Put a key on `ch` of object `id`: a new one, or the one already at that time changed.
    pub fn set_key(&mut self, id: Id, ch: Channel, key: Key) -> Result<()> {
        if !key.t.is_finite() || !key.v.is_finite() || key.t < 0.0 || key.t > MAX_SECONDS {
            bail!("a key's time is 0 to {MAX_SECONDS} seconds, and its value a number");
        }
        if ch.is_camera() != (id == CAMERA) {
            bail!("{} is {} channel", ch.name(), if ch.is_camera() { "the camera's" } else { "an object's" });
        }
        let n = self.tracks.len();
        let track = if id == CAMERA { &mut self.camera } else { self.tracks.entry(id).or_default() };
        if id != CAMERA && track.channels.is_empty() && n >= MAX_TRACKS {
            bail!("that's {MAX_TRACKS} animated objects, the most there can be");
        }
        let keys = track.channels.entry(ch).or_default();
        let key = if ch == Channel::Vis { Key { interp: Interp::Stepped, ease: Ease::None, v: if key.v >= 0.5 { 1.0 } else { 0.0 }, ..key } } else { key };
        let key = if ch == Channel::Fov { Key { v: key.v.clamp(FOV.0, FOV.1), ..key } } else { key };
        match keys.iter().position(|k| (k.t - key.t).abs() < 1e-6) {
            Some(i) => keys[i] = Key { t: keys[i].t, ..key },
            None => {
                if keys.len() >= MAX_KEYS {
                    bail!("a channel holds at most {MAX_KEYS} keys");
                }
                let at = keys.partition_point(|k| k.t < key.t);
                keys.insert(at, key);
            }
        }
        Ok(())
    }

    /// Remove keys: all of `ids`' (or everyone's), narrowed to `channels` and to the key at `time` when given.
    /// Returns how many keys went.
    pub fn clear(&mut self, ids: Option<&[Id]>, channels: Option<&[Channel]>, time: Option<f64>) -> usize {
        let mut gone = 0;
        let who: Vec<Id> = match ids {
            Some(i) => i.iter().copied().filter(|i| *i == CAMERA || self.tracks.contains_key(i)).collect(),
            None => self.tracks.keys().copied().chain([CAMERA]).collect(),
        };
        for id in who {
            let Some(tr) = (if id == CAMERA { Some(&mut self.camera) } else { self.tracks.get_mut(&id) }) else { continue };
            for (ch, keys) in tr.channels.iter_mut() {
                if channels.is_some_and(|c| !c.contains(ch)) {
                    continue;
                }
                let before = keys.len();
                keys.retain(|k| time.is_some_and(|t| (k.t - t).abs() >= 1e-6));
                gone += before - keys.len();
            }
            tr.channels.retain(|_, k| !k.is_empty());
            if tr.channels.is_empty() {
                self.tracks.remove(&id);
            }
        }
        gone
    }

    /// Drop the tracks of objects that no longer exist.
    pub fn prune(&mut self, m: &Model) {
        self.tracks.retain(|id, _| m.groups.contains_key(id) || m.instances.contains_key(id));
    }
}

/// One channel's value at `t` seconds: held before the first key and after the last.
pub fn value_at(keys: &[Key], t: f64) -> Option<f64> {
    let first = keys.first()?;
    let last = keys.last()?;
    if t <= first.t || keys.len() == 1 {
        return Some(first.v);
    }
    if t >= last.t {
        return Some(last.v);
    }
    let i = keys.partition_point(|k| k.t <= t) - 1;
    let (a, b) = (&keys[i], &keys[i + 1]);
    let h = (b.t - a.t).max(1e-12);
    let u = ((t - a.t) / h).clamp(0.0, 1.0);
    Some(match a.interp {
        Interp::Stepped => a.v,
        Interp::Linear => a.v + (b.v - a.v) * a.ease.shape(u),
        Interp::Flat => hermite(a.v, b.v, 0.0, 0.0, h, a.ease.shape(u)),
        Interp::Auto => hermite(a.v, b.v, auto_slope(keys, i), auto_slope(keys, i + 1), h, a.ease.shape(u)),
    })
}

/// The slope of the smooth curve at key `i`: through the neighbours, level at a peak or a dip, level at the ends.
fn auto_slope(keys: &[Key], i: usize) -> f64 {
    if i == 0 || i + 1 >= keys.len() {
        return 0.0;
    }
    let (p, k, n) = (&keys[i - 1], &keys[i], &keys[i + 1]);
    if (k.v - p.v) * (n.v - k.v) <= 0.0 {
        return 0.0;
    }
    (n.v - p.v) / (n.t - p.t).max(1e-12)
}

fn hermite(v0: f64, v1: f64, m0: f64, m1: f64, h: f64, u: f64) -> f64 {
    let (u2, u3) = (u * u, u * u * u);
    (2.0 * u3 - 3.0 * u2 + 1.0) * v0 + (u3 - 2.0 * u2 + u) * h * m0 + (-2.0 * u3 + 3.0 * u2) * v1 + (u3 - u2) * h * m1
}

/// Where one object is at a time.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Pose {
    pub id: Id,
    /// "group" or "instance"
    pub kind: &'static str,
    pub position: [f64; 3],
    /// degrees
    pub rotation: [f64; 3],
    pub scale: [f64; 3],
    pub visible: bool,
    /// the point it turns and scales about (its centre)
    pub pivot: [f64; 3],
    /// the change as a 4 x 4 matrix by columns (a move, then the turn and scale about the pivot): put in front of
    /// the object's own transform
    pub transform: [f64; 16],
}

impl Pose {
    pub fn matrix(&self) -> DMat4 {
        DMat4::from_cols_array(&self.transform)
    }
}

/// The matrix of a change: scale and turn about `pivot`, then move.
pub fn delta_matrix(position: [f64; 3], rotation: [f64; 3], scale: [f64; 3], pivot: DVec3) -> DMat4 {
    let r = viewmath::turn::rotation(DVec3::from(rotation));
    let lin = r * DMat3::from_diagonal(DVec3::from(scale));
    let about = DMat4::from_translation(pivot) * DMat4::from_mat3(lin) * DMat4::from_translation(-pivot);
    DMat4::from_translation(DVec3::from(position)) * about
}

/// The corners (vertex ids), and the groups and components, that move with group `id`: it and every group inside it.
struct Members {
    groups: BTreeSet<Id>,
    corners: BTreeSet<Id>,
    placements: Vec<Id>,
}

fn members(m: &Model, id: Id) -> Members {
    let mut groups = BTreeSet::from([id]);
    let mut grew = true;
    while grew {
        grew = false;
        for (&g, grp) in &m.groups {
            if !groups.contains(&g) && grp.parent.is_some_and(|p| groups.contains(&p)) {
                groups.insert(g);
                grew = true;
            }
        }
    }
    let mut corners = BTreeSet::new();
    for f in m.faces.values().filter(|f| f.group.is_some_and(|g| groups.contains(&g))) {
        corners.extend(f.loops().flatten().copied());
    }
    for e in m.edges.values().filter(|e| e.group.is_some_and(|g| groups.contains(&g))) {
        corners.extend([e.a, e.b]);
    }
    let placements = m.instances.iter().filter(|(_, i)| i.parent.is_some_and(|p| groups.contains(&p))).map(|(&i, _)| i).collect();
    Members { groups, corners, placements }
}

fn centre(m: &Model, corners: &BTreeSet<Id>) -> DVec3 {
    let mut lo = DVec3::splat(f64::MAX);
    let mut hi = DVec3::splat(f64::MIN);
    let mut any = false;
    for v in corners.iter().filter_map(|c| m.vertices.get(c)) {
        lo = lo.min(v.p);
        hi = hi.max(v.p);
        any = true;
    }
    if any {
        (lo + hi) * 0.5
    } else {
        DVec3::ZERO
    }
}

fn channel_value(tr: &Track, ch: Channel, t: f64) -> f64 {
    tr.channels.get(&ch).and_then(|k| value_at(k, t)).unwrap_or(ch.rest())
}

/// A track's position, rotation (degrees), scale and visibility at `t` seconds.
fn values_at(tr: &Track, t: f64) -> ([f64; 3], [f64; 3], [f64; 3], bool) {
    let g = |c| channel_value(tr, c, t);
    ([g(Channel::Px), g(Channel::Py), g(Channel::Pz)], [g(Channel::Rx), g(Channel::Ry), g(Channel::Rz)], [g(Channel::Sx), g(Channel::Sy), g(Channel::Sz)], g(Channel::Vis) >= 0.5)
}

/// The values of `keys` read at `n` evenly spaced times from `from` to `to` (the graph editor draws these).
pub fn sample(keys: &[Key], from: f64, to: f64, n: usize) -> Vec<f64> {
    let n = n.clamp(2, 2000);
    (0..n).map(|i| value_at(keys, from + (to - from) * i as f64 / (n - 1) as f64).unwrap_or(0.0)).collect()
}

/// The poses of the animated objects (all of them, or just `only`) at `t` seconds, for the objects that still exist.
pub fn eval(m: &Model, t: f64, only: Option<&[Id]>) -> Vec<Pose> {
    let mut out = vec![];
    for (&id, tr) in &m.anim.tracks {
        if only.is_some_and(|o| !o.contains(&id)) {
            continue;
        }
        let (kind, pivot) = if m.groups.contains_key(&id) {
            ("group", centre(m, &members(m, id).corners))
        } else if let Some(i) = m.instances.get(&id) {
            ("instance", i.transform.w_axis.truncate())
        } else {
            continue;
        };
        let (position, rotation, scale, visible) = values_at(tr, t);
        out.push(Pose {
            id,
            kind,
            position,
            rotation,
            scale,
            visible,
            pivot: pivot.to_array(),
            transform: delta_matrix(position, rotation, scale, pivot).to_cols_array(),
        });
    }
    out
}

/// The keyed camera at `t` seconds (None: the camera has no keys). A channel with no keys of its own stays where the
/// view that frames the model has it.
pub fn camera_at(m: &Model, t: f64) -> Option<crate::render::CameraSpec> {
    let tr = &m.anim.camera;
    if !tr.has_keys() {
        return None;
    }
    let base = crate::render::camera_for(m, &crate::render::RenderOpts::default());
    let g = |c: Channel, rest: f64| tr.channels.get(&c).and_then(|k| value_at(k, t)).unwrap_or(rest);
    let eye = DVec3::new(g(Channel::Ex, base.eye[0]), g(Channel::Ey, base.eye[1]), g(Channel::Ez, base.eye[2]));
    let mut target = DVec3::new(g(Channel::Tx, base.target[0]), g(Channel::Ty, base.target[1]), g(Channel::Tz, base.target[2]));
    // a camera that passes through what it looks at still looks somewhere
    if eye.distance(target) < 1e-6 {
        target = eye + DVec3::Y;
    }
    Some(crate::render::CameraSpec { eye: eye.to_array(), target: target.to_array(), fov: g(Channel::Fov, base.fov).clamp(FOV.0, FOV.1) })
}

/// A copy of the model with every pose at `t` seconds put on: the moved groups' corners, the moved components'
/// transforms and the hidden ones' flags. The model it came from is not touched.
pub fn posed(m: &Model, t: f64) -> Model {
    let mut v = m.clone();
    if m.anim.tracks.is_empty() {
        return v;
    }
    let poses = eval(m, t, None);
    // a group inside an animated group goes with it, and what is animated inside it moves on its own first: the inner
    // pose is put on, then the outer carries the result (the way a glTF node tree reads), so the deepest goes first
    let mut by_depth: Vec<&Pose> = poses.iter().collect();
    let depth = |p: &Pose| {
        let mut d = 0;
        let mut at = if p.kind == "group" { m.groups.get(&p.id).and_then(|g| g.parent) } else { m.instances.get(&p.id).and_then(|i| i.parent) };
        while let Some(x) = at {
            d += 1;
            at = m.groups.get(&x).and_then(|g| g.parent);
            if d > 64 {
                break;
            }
        }
        d
    };
    by_depth.sort_by_key(|p| std::cmp::Reverse(depth(p)));
    for p in by_depth {
        let d = p.matrix();
        let identity = d.abs_diff_eq(DMat4::IDENTITY, 1e-12);
        if p.kind == "group" {
            let mem = members(m, p.id);
            if !identity {
                for c in &mem.corners {
                    if let Some(x) = v.vertices.get_mut(c) {
                        x.p = d.transform_point3(x.p);
                    }
                }
                for i in &mem.placements {
                    if let Some(x) = v.instances.get_mut(i) {
                        x.transform = d * x.transform;
                    }
                }
            }
            if !p.visible {
                for g in &mem.groups {
                    if let Some(x) = v.groups.get_mut(g) {
                        x.hidden = true;
                    }
                }
            }
        } else if let Some(i) = v.instances.get_mut(&p.id) {
            if !identity {
                i.transform = d * i.transform;
            }
            if !p.visible {
                i.hidden = true;
            }
        }
    }
    v
}

/// An animated object as a glTF node (see `export::write_glb_only`): where it hangs, the point its mesh is made around,
/// and its local transform at every sampled time, already in glTF's axes (Y up).
pub struct GlbNode {
    pub id: Id,
    pub name: String,
    /// the animated object this one is inside (the nearest), else it hangs from the scene
    pub parent: Option<Id>,
    /// the point (model space, Z up) the node's mesh is made around: its centre
    pub pivot: DVec3,
    /// its rest translation, glTF axes, relative to its parent: this pivot minus the parent's
    pub rest: [f32; 3],
    /// per sampled time: translation, rotation (a quaternion x y z w), scale
    pub samples: Vec<([f32; 3], [f32; 4], [f32; 3])>,
}

pub struct GlbPlan {
    /// seconds from the start of the range, one per sample
    pub times: Vec<f32>,
    /// parents before the objects inside them
    pub nodes: Vec<GlbNode>,
}

/// The nearest animated group around `id` (a group or a component), if any.
pub fn animated_parent(m: &Model, id: Id, animated: &BTreeSet<Id>) -> Option<Id> {
    let mut at = if m.groups.contains_key(&id) { m.groups[&id].parent } else { m.instances.get(&id).and_then(|i| i.parent) };
    for _ in 0..64 {
        let g = at?;
        if animated.contains(&g) {
            return Some(g);
        }
        at = m.groups.get(&g).and_then(|g| g.parent);
    }
    None
}

fn gltf_axes(v: DVec3) -> [f32; 3] {
    [v.x as f32, v.z as f32, -v.y as f32]
}

/// Everything a glTF export needs to carry the animation: one node per animated object that exists, with its
/// transform at each frame of the range (hidden is a scale of zero). None when nothing is animated.
pub fn glb_plan(m: &Model) -> Option<GlbPlan> {
    let animated: BTreeSet<Id> = m
        .anim
        .tracks
        .iter()
        .filter(|(id, t)| t.channels.values().any(|k| !k.is_empty()) && (m.groups.contains_key(id) || m.instances.contains_key(id)))
        .map(|(id, _)| *id)
        .collect();
    if animated.is_empty() {
        return None;
    }
    let fps = m.anim.fps.max(1.0);
    let (rs, re) = m.anim.range();
    let wanted = (((re - rs) * fps).ceil() as usize + 1).clamp(2, 9000);
    // all the objects' samples together stay under a budget (a file of many animated objects, each over a long span, would
    // otherwise write hundreds of megabytes): past it the samples are spread further apart over the same span
    let n = wanted.min((MAX_GLB_SAMPLES / animated.len()).max(2));
    let step = if n < wanted { (re - rs) / (n - 1) as f64 } else { 1.0 / fps };
    let times: Vec<f32> = (0..n).map(|k| (k as f64 * step) as f32).collect();
    let pivot_of = |id: Id| -> DVec3 { if m.groups.contains_key(&id) { centre(m, &members(m, id).corners) } else { m.instances[&id].transform.w_axis.truncate() } };
    let pivots: std::collections::BTreeMap<Id, DVec3> = animated.iter().map(|&id| (id, pivot_of(id))).collect();
    // axes: model (x, y, z) is glTF (x, z, -y)
    let c = DMat3::from_cols(DVec3::new(1.0, 0.0, 0.0), DVec3::new(0.0, 0.0, -1.0), DVec3::new(0.0, 1.0, 0.0));
    let mut nodes: Vec<GlbNode> = vec![];
    let mut order: Vec<Id> = animated.iter().copied().collect();
    // parents first
    let depth = |id: Id| {
        let (mut d, mut at) = (0, animated_parent(m, id, &animated));
        while let Some(p) = at {
            d += 1;
            at = animated_parent(m, p, &animated);
            if d > 64 {
                break;
            }
        }
        d
    };
    order.sort_by_key(|&id| (depth(id), id));
    for id in order {
        let tr = &m.anim.tracks[&id];
        let parent = animated_parent(m, id, &animated);
        let (c0, p0) = (pivots[&id], parent.map_or(DVec3::ZERO, |p| pivots[&p]));
        let mut samples = Vec::with_capacity(n);
        let mut last: Option<[f32; 4]> = None;
        for k in 0..n {
            let (pos, rot, scale, visible) = values_at(tr, rs + k as f64 * step);
            let r = viewmath::turn::rotation(DVec3::from(rot));
            let rg = c * r * c.transpose();
            let mut q = glam::DQuat::from_mat3(&rg).normalize();
            // the short way round between samples
            if let Some(l) = last {
                if (q.x as f32) * l[0] + (q.y as f32) * l[1] + (q.z as f32) * l[2] + (q.w as f32) * l[3] < 0.0 {
                    q = -q;
                }
            }
            let quat = [q.x as f32, q.y as f32, q.z as f32, q.w as f32];
            last = Some(quat);
            let s = if visible { [scale[0] as f32, scale[2] as f32, scale[1] as f32] } else { [0.0; 3] };
            samples.push((gltf_axes(DVec3::from(pos) + c0 - p0), quat, s));
        }
        let name = m.groups.get(&id).map(|g| g.name.clone()).or_else(|| m.instances.get(&id).map(|i| i.name.clone())).unwrap_or_default();
        nodes.push(GlbNode { id, name, parent, pivot: c0, rest: gltf_axes(c0 - p0), samples });
    }
    Some(GlbPlan { times, nodes })
}

/// Render the animation (the range, at `fps`) to `path`, a .gif or an .mp4 (which needs ffmpeg): each frame is the model
/// posed at its time, seen through the keyed camera, or (with no camera keys, or `fixed`) from one camera: the one the
/// opts name, else the one that frames the model at rest. Returns the number of frames. The model itself is not touched.
pub fn export(m: &Model, path: &str, fps: Option<f64>, base: &crate::render::RenderOpts, fixed: bool) -> Result<usize> {
    if !m.anim.has_keys() {
        bail!("{NOTHING_KEYED}");
    }
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
    if ext != "gif" && ext != "mp4" {
        bail!("an animation goes to a .gif or an .mp4");
    }
    let fps = fps.unwrap_or(m.anim.fps).clamp(1.0, 60.0);
    let (rs, re) = m.anim.range();
    let n = (((re - rs) * fps).round() as usize + 1).max(2);
    if n > MAX_EXPORT_FRAMES {
        bail!("that's {n} frames; the most is {MAX_EXPORT_FRAMES} (shorten the range or lower the frame rate)");
    }
    let one = crate::render::camera_for(m, base);
    let ms = vec![((1000.0 / fps).round() as u32).max(10); n];
    crate::flipbook::encode(path, &ext, &ms, |sink| {
        for k in 0..n {
            crate::deadline::check()?;
            let t = rs + k as f64 / fps;
            let cam = if fixed { None } else { camera_at(m, t) }.unwrap_or_else(|| one.clone());
            let posed = posed(m, t);
            // flat figures turn to face this camera, as in a render
            let turned = posed.facing(DVec3::from(cam.eye));
            let opts = crate::render::RenderOpts { camera: Some(cam), ..base.clone() };
            sink(k, crate::render::render(turned.as_ref().unwrap_or(&posed), &opts))?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(t: f64, v: f64, interp: Interp) -> Key {
        Key { t, v, interp, ease: Ease::None }
    }

    #[test]
    fn linear_stepped_and_holds() {
        let keys = [k(0.0, 0.0, Interp::Linear), k(2.0, 10.0, Interp::Stepped), k(4.0, 20.0, Interp::Linear)];
        assert_eq!(value_at(&keys, -1.0), Some(0.0));
        assert_eq!(value_at(&keys, 1.0), Some(5.0));
        // stepped holds its value until the next key
        assert_eq!(value_at(&keys, 3.9), Some(10.0));
        assert_eq!(value_at(&keys, 4.0), Some(20.0));
        assert_eq!(value_at(&keys, 99.0), Some(20.0));
        assert_eq!(value_at(&[], 1.0), None);
    }

    #[test]
    fn auto_is_smooth_and_does_not_overshoot() {
        let keys = [k(0.0, 0.0, Interp::Auto), k(1.0, 10.0, Interp::Auto), k(2.0, 0.0, Interp::Auto), k(3.0, 5.0, Interp::Auto)];
        // passes through the keys
        for key in &keys {
            assert!((value_at(&keys, key.t).unwrap() - key.v).abs() < 1e-9);
        }
        // the peak at 10 is level, so the curve never goes over it
        let mut t = 0.0;
        while t <= 2.0 {
            let v = value_at(&keys, t).unwrap();
            assert!((-1e-9..=10.0 + 1e-9).contains(&v), "{t}: {v}");
            t += 0.01;
        }
        // and it differs from the straight line in between
        assert!((value_at(&keys, 0.25).unwrap() - 2.5).abs() > 0.1);
    }

    #[test]
    fn flat_levels_off_at_both_keys() {
        let keys = [k(0.0, 0.0, Interp::Flat), k(1.0, 1.0, Interp::Flat)];
        assert!((value_at(&keys, 0.5).unwrap() - 0.5).abs() < 1e-9);
        assert!(value_at(&keys, 0.1).unwrap() < 0.1);
        assert!(value_at(&keys, 0.9).unwrap() > 0.9);
    }

    #[test]
    fn easing_reshapes_time_and_none_leaves_it() {
        let plain = [k(0.0, 0.0, Interp::Linear), k(1.0, 1.0, Interp::Linear)];
        let slow_in = [Key { ease: Ease::In, ..plain[0] }, plain[1]];
        let slow_out = [Key { ease: Ease::Out, ..plain[0] }, plain[1]];
        let both = [Key { ease: Ease::InOut, ..plain[0] }, plain[1]];
        assert_eq!(value_at(&plain, 0.25), Some(0.25));
        assert!(value_at(&slow_in, 0.25).unwrap() < 0.25);
        assert!(value_at(&slow_out, 0.25).unwrap() > 0.25);
        assert!((value_at(&both, 0.5).unwrap() - 0.5).abs() < 1e-9);
        assert!(value_at(&both, 0.25).unwrap() < 0.25);
        // easing never moves the end points
        for e in [&slow_in, &slow_out, &both] {
            assert_eq!(value_at(e, 0.0), Some(0.0));
            assert_eq!(value_at(e, 1.0), Some(1.0));
        }
    }

    #[test]
    fn set_key_keeps_time_order_and_replaces_at_the_same_time() {
        let mut a = Anim::default();
        for (t, v) in [(2.0, 2.0), (0.0, 0.0), (1.0, 1.0)] {
            a.set_key(7, Channel::Px, k(t, v, Interp::Linear)).unwrap();
        }
        a.set_key(7, Channel::Px, k(1.0, 5.0, Interp::Flat)).unwrap();
        let keys = &a.tracks[&7].channels[&Channel::Px];
        assert_eq!(keys.iter().map(|k| (k.t, k.v)).collect::<Vec<_>>(), vec![(0.0, 0.0), (1.0, 5.0), (2.0, 2.0)]);
        assert_eq!(keys[1].interp, Interp::Flat);
        assert!(a.set_key(7, Channel::Px, k(f64::NAN, 0.0, Interp::Linear)).is_err());
        assert!(a.set_key(7, Channel::Px, k(-1.0, 0.0, Interp::Linear)).is_err());
        assert_eq!(a.key_span(), Some((0.0, 2.0)));
    }

    #[test]
    fn visibility_keys_are_stepped_zero_or_one() {
        let mut a = Anim::default();
        a.set_key(1, Channel::Vis, k(0.0, 0.2, Interp::Auto)).unwrap();
        a.set_key(1, Channel::Vis, k(1.0, 0.9, Interp::Linear)).unwrap();
        let keys = &a.tracks[&1].channels[&Channel::Vis];
        assert_eq!((keys[0].v, keys[0].interp), (0.0, Interp::Stepped));
        assert_eq!((keys[1].v, keys[1].interp), (1.0, Interp::Stepped));
        assert_eq!(value_at(keys, 0.5), Some(0.0));
    }

    #[test]
    fn clear_by_object_channel_and_time() {
        let mut a = Anim::default();
        for id in [1, 2] {
            for ch in [Channel::Px, Channel::Py] {
                a.set_key(id, ch, k(0.0, 1.0, Interp::Linear)).unwrap();
                a.set_key(id, ch, k(1.0, 2.0, Interp::Linear)).unwrap();
            }
        }
        assert_eq!(a.clear(Some(&[1]), Some(&[Channel::Px]), Some(1.0)), 1);
        assert_eq!(a.tracks[&1].channels[&Channel::Px].len(), 1);
        // no channel and no time: everything of that object goes, and its track with it
        assert_eq!(a.clear(Some(&[1]), None, None), 3);
        assert!(!a.tracks.contains_key(&1) && a.tracks.contains_key(&2));
        assert_eq!(a.clear(None, None, None), 4);
        assert!(a.is_empty());
    }
}
