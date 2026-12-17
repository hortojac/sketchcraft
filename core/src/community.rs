//! Community models (#298): one model packed for submission to the warehouse, and the check every submission must pass.
//!
//! What is shared is built from a short list of what a part needs (shape, names, plain materials), so nothing else of the
//! person's document goes along: no pictures, hidden things, scenes, sheets, notes, map location, scripts, plugin data or
//! tags, and whatever a later version adds to a model stays out until it is put on the list here.
//! `check` packs a submission's model again and compares: a file with anything more in it is refused.
//! See docs/dev/community-models.md.

use crate::model::{Definition, Edge, Face, Group, Id, Instance, Material, Model, Vertex};
use crate::plugcatalog::text;
use anyhow::{bail, Result};
use glam::{DMat4, DVec3};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};

/// What the person agrees to, word for word; kept in the submission. A change of the words needs a new `VERSION`.
pub const CONSENT: &str = "I made this model myself, or I have the right to share it. I put it in the public domain (CC0 1.0): anyone may use, change and sell it, without asking or naming me. This can't be taken back.";
pub const VERSION: u64 = 1;
pub const LICENSE: &str = "CC0-1.0";
/// A warehouse part is placed many times over, so it stays light.
pub const MAX_FACES: usize = 20_000;
pub const MAX_BYTES: usize = 4 << 20;
const MAX_NAME: usize = 80;
const SIDES_M: std::ops::RangeInclusive<f64> = 0.001..=200.0;

pub struct Packed {
    pub model: Model,
    pub text: String,
    pub faces: usize,
    pub size: [f64; 3],
    /// what stayed behind, by kind
    pub left_out: Vec<(&'static str, usize)>,
}

#[derive(Default)]
struct Left {
    hidden: usize,
    pictures: usize,
}

/// The parts of `m` that are shared. `roots`: only these groups and placements (None: everything).
fn plain(m: &Model, roots: Option<&[Id]>, tags_off: &BTreeSet<&str>, left: &mut Left) -> Model {
    let off = |hidden: bool, tag: &Option<String>| hidden || tag.as_deref().is_some_and(|t| tags_off.contains(t));
    // hidden groups take what is in them along
    let hidden: Vec<Id> = m.groups.iter().filter(|(_, g)| off(g.hidden, &g.tag)).map(|(&k, _)| k).collect();
    let hidden = m.subtrees(&hidden);
    let wanted = roots.map(|r| m.subtrees(&r.iter().copied().filter(|id| m.groups.contains_key(id)).collect::<Vec<_>>()));
    let asked = |group: Option<Id>| wanted.as_ref().is_none_or(|w| group.is_some_and(|g| w.contains(&g)));
    let seen = |group: Option<Id>| group.is_none_or(|g| !hidden.contains(&g));
    let label = |s: &str| text(&json!(s), MAX_NAME).unwrap_or_else(|| "Part".into());

    let mut out = Model { next_id: m.next_id, ..Default::default() };
    for (&k, g) in m.groups.iter().filter(|(k, _)| asked(Some(**k))) {
        if hidden.contains(&k) {
            left.hidden += 1;
            continue;
        }
        let parent = g.parent.filter(|p| asked(Some(*p)));
        out.groups.insert(k, Group { name: label(&g.name), tag: None, hidden: false, parent, locked: false, recipe: None, axes: None, cut: None });
    }
    for (&k, f) in m.faces.iter().filter(|(_, f)| asked(f.group)) {
        if f.hidden || !seen(f.group) {
            left.hidden += 1;
            continue;
        }
        let material = f.material.as_ref().filter(|n| m.materials.contains_key(*n)).map(|n| label(n));
        if let Some(mat) = f.material.as_ref().and_then(|n| m.materials.get(n)) {
            left.pictures += (mat.texture.is_some() || mat.maps.is_some()) as usize;
            let plain = Material { color: mat.color, texture: None, opacity: mat.opacity, roughness: mat.roughness, metalness: mat.metalness, glass: mat.glass, emission: mat.emission, maps: None };
            out.materials.insert(material.clone().unwrap(), plain);
        }
        out.faces.insert(k, Face { outer: f.outer.clone(), holes: f.holes.clone(), material, group: f.group, vcol: f.vcol.clone(), ..Default::default() });
    }
    // the sides of what is sent: such an edge may be hidden or soft (a smooth surface); any other one that isn't drawn stays behind
    let side = |a: Id, b: Id| (a.min(b), a.max(b));
    let sides: HashSet<(Id, Id)> = out.faces.values().flat_map(|f| f.loops()).flat_map(|l| (0..l.len()).map(move |i| side(l[i], l[(i + 1) % l.len()]))).collect();
    for (&k, e) in m.edges.iter().filter(|(_, e)| asked(e.group) && seen(e.group)) {
        if (e.hidden || e.soft) && !sides.contains(&side(e.a, e.b)) {
            left.hidden += 1;
            continue;
        }
        out.edges.insert(k, Edge { a: e.a, b: e.b, group: e.group, soft: e.soft, curve: e.curve, hidden: e.hidden, draft: None, seam: false, knots: e.knots });
    }
    let ends: BTreeSet<Id> = out.edges.values().flat_map(|e| [e.a, e.b]).chain(out.faces.values().flat_map(|f| f.loops().flatten().copied())).collect();
    out.vertices = ends.into_iter().filter_map(|v| m.vertices.get(&v).map(|x| (v, Vertex { p: x.p, group: x.group }))).collect();
    for (&k, i) in m.instances.iter().filter(|(k, i)| asked(i.parent) || roots.is_some_and(|r| r.contains(k))) {
        if off(i.hidden, &i.tag) || !seen(i.parent) {
            left.hidden += 1;
            continue;
        }
        let parent = i.parent.filter(|p| out.groups.contains_key(p));
        out.instances.insert(k, Instance { def: i.def, name: label(&i.name), transform: i.transform, tag: None, hidden: false, attrs: Default::default(), parent });
    }
    out
}

/// The model (or the groups and placements `ids` of it) as it is shared: standing on the ground at the origin.
pub fn pack(m: &Model, ids: &[Id]) -> Result<Packed> {
    if let Some(id) = ids.iter().find(|id| !m.groups.contains_key(id) && !m.instances.contains_key(id)) {
        bail!("{id} isn't a group or a component: make what you want to share a group first");
    }
    let mut left = Left::default();
    let tags_off: BTreeSet<&str> = m.tags.iter().filter(|(_, on)| !**on).map(|(k, _)| k.as_str()).collect();
    let mut out = plain(m, (!ids.is_empty()).then_some(ids), &tags_off, &mut left);
    // the components it uses, all the way down
    let mut todo: Vec<Id> = out.instances.values().map(|i| i.def).collect();
    while let Some(id) = todo.pop() {
        if out.definitions.contains_key(&id) {
            continue;
        }
        let Some(d) = m.definitions.get(&id) else { bail!("a component in it is missing its shape") };
        let part = plain(&d.model, None, &tags_off, &mut left);
        todo.extend(part.instances.values().map(|i| i.def));
        let name = text(&json!(d.name), MAX_NAME).unwrap_or_else(|| "Part".into());
        out.definitions.insert(id, Definition { name, model: std::sync::Arc::new(part), attrs: Default::default(), source: None, cuts: d.cuts, face_me: d.face_me, cut: None });
    }
    out.check_nesting(MAX_FACES * 20).map_err(|why| anyhow::anyhow!("it can't be shared: {why}"))?;
    let faces = out.world_faces().len();
    if faces == 0 {
        bail!("there is no shape to share: draw something with faces first");
    }
    if faces > MAX_FACES {
        bail!("it has {faces} faces; a shared model may have {MAX_FACES}");
    }
    let Some((lo, hi)) = out.world_bounds() else { bail!("there is no shape to share") };
    let size = (hi - lo).to_array();
    let longest = size.iter().copied().fold(0.0, f64::max);
    if !SIDES_M.contains(&longest) {
        bail!("it is {longest:.3} m long; a shared model is between 1 mm and 200 m");
    }
    // on the ground, its middle at the origin (a hair off is left alone, so packing it again changes nothing)
    let by = DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z);
    if by.abs().max_element() > 1e-6 {
        out.vertices.values_mut().for_each(|v| v.p -= by);
        out.instances.values_mut().for_each(|i| i.transform = DMat4::from_translation(-by) * i.transform);
    }
    let text = crate::format::to_string(&out)?;
    if text.len() > MAX_BYTES {
        bail!("the file would be {:.1} MB; a shared model may be {} MB", text.len() as f64 / 1e6, MAX_BYTES >> 20);
    }
    let used: BTreeSet<Id> = BTreeSet::from_iter(ids.iter().copied());
    let whole = used.is_empty();
    let mut left_out = vec![("hidden", left.hidden), ("pictures", left.pictures)];
    if whole {
        left_out.extend([("notes", m.annotations.len()), ("scenes", m.views.len()), ("sheets", m.sheets.len()), ("scans", m.clouds.len())]);
    }
    left_out.retain(|(_, n)| *n > 0);
    Ok(Packed { model: out, text, faces, size, left_out })
}

/// A folder name for the model: its title in plain letters, and the start of its file's fingerprint so no two collide.
fn folder(title: &str, sha: &str) -> String {
    let mut s = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        match c {
            'a'..='z' | '0'..='9' => s.push(c),
            _ if !s.is_empty() && !s.ends_with('-') => s.push('-'),
            _ => {}
        }
    }
    s.truncate(40);
    let s = s.trim_matches('-');
    format!("{}-{}", if s.is_empty() { "model" } else { s }, &sha[..8])
}

/// The record that goes with a packed model.
fn record(p: &Packed, title: &str, description: &str, by: &str) -> (String, Value) {
    let sha = crate::safety::sha256_hex(p.text.as_bytes());
    let name = folder(title, &sha);
    let r = json!({"version": VERSION, "title": title, "description": description, "by": by, "license": LICENSE, "consent": CONSENT, "sha256": sha, "bytes": p.text.len(), "faces": p.faces, "size": p.size});
    (name, r)
}

fn words(v: &Value, what: &str, most: usize, needed: bool) -> Result<String> {
    let raw = v.as_str().unwrap_or_default().trim();
    let clean = text(&json!(raw), most).unwrap_or_default();
    if needed && clean.is_empty() {
        bail!("it needs {what}");
    }
    if raw.chars().count() > most {
        bail!("{what} may be {most} characters long");
    }
    Ok(clean)
}

/// A submission, ready to send: `{folder, files: {model.sketchcraft, submission.json}, picture, left_out, ...}`.
pub fn submission(m: &Model, ids: &[Id], title: &str, description: &str, by: &str, consent: &str) -> Result<Value> {
    let (title, description, by) = (words(&json!(title), "a title", 60, true)?, words(&json!(description), "a description", 400, false)?, words(&json!(by), "a name to credit", 60, true)?);
    if consent != CONSENT {
        bail!("the person has to agree that the model goes into the public domain first");
    }
    let p = pack(m, ids)?;
    let (folder, record) = record(&p, &title, &description, &by);
    Ok(json!({"folder": folder, "files": {"model.sketchcraft": p.text, "submission.json": serde_json::to_string_pretty(&record)? + "\n"}, "faces": p.faces, "size": p.size, "bytes": p.text.len(), "left_out": left_json(&p), "sha256": crate::safety::sha256_hex(p.text.as_bytes())}))
}

fn left_json(p: &Packed) -> Value {
    p.left_out.iter().map(|(k, n)| (k.to_string(), json!(n))).collect::<serde_json::Map<_, _>>().into()
}

/// What would be sent, to look at before agreeing: the packed model drawn (PNG, base64), its numbers, what stays behind.
pub fn preview(m: &Model, ids: &[Id]) -> Result<Value> {
    use base64::Engine as _;
    let p = pack(m, ids)?;
    let picture = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(picture(&p.model, 480)?));
    Ok(json!({"picture": picture, "faces": p.faces, "size": p.size, "bytes": p.text.len(), "left_out": left_json(&p), "names": names_in(&p.model), "consent": CONSENT, "sha256": crate::safety::sha256_hex(p.text.as_bytes())}))
}

/// The packed model from above its front corner, all of it in the picture.
pub fn picture(m: &Model, px: u32) -> Result<Vec<u8>> {
    // a tiny part would be nearer to the camera than anything is drawn: it is drawn larger
    let longest = m.world_bounds().map_or(1.0, |(lo, hi)| (hi - lo).max_element());
    let larger = (longest > 0.0 && longest < 1.0).then(|| {
        let mut big = m.clone();
        big.vertices.values_mut().for_each(|v| v.p /= longest);
        big.instances.values_mut().for_each(|i| i.transform = DMat4::from_scale(DVec3::splat(1.0 / longest)) * i.transform);
        big
    });
    let m = larger.as_ref().unwrap_or(m);
    let mut opts = crate::render::RenderOpts { width: px, height: px, paper: true, grid: false, annotations: false, view: "iso".into(), ..Default::default() };
    // the usual view fills a wide picture; this one is square, so it is taken from further back
    let mut cam = crate::render::camera_for(m, &opts);
    for i in 0..3 {
        cam.eye[i] = cam.target[i] + (cam.eye[i] - cam.target[i]) * 1.2;
    }
    opts.camera = Some(cam);
    let mut out = std::io::Cursor::new(Vec::new());
    crate::render::render(m, &opts).write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// The same data, numbers compared as numbers (a file's `1` is `1.0`, and reading a number may move its last digit).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64().zip(y.as_f64()).is_some_and(|(x, y)| x == y || (x - y).abs() <= 1e-12 * x.abs().max(y.abs())),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

pub struct Report {
    pub problems: Vec<String>,
    pub model: Option<Model>,
    /// every name in the file, for the person who reviews it to read
    pub names: BTreeSet<String>,
}

/// Is this submission exactly what the app would have packed? `folder`: the folder it is in.
pub fn check(folder_name: &str, submission: &[u8], model: &[u8]) -> Report {
    let mut r = Report { problems: vec![], model: None, names: BTreeSet::new() };
    if model.len() > MAX_BYTES || submission.len() > 20_000 {
        r.problems.push("a file in it is too big".into());
        return r;
    }
    match checked(folder_name, submission, model) {
        Ok((m, names)) => {
            r.model = Some(m);
            r.names = names;
        }
        Err(e) => r.problems.push(e.to_string()),
    }
    r
}

/// Every name in a packed model: its groups, components and materials (a plain colour's name is only its number).
fn names_in(m: &Model) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for x in std::iter::once(m).chain(m.definitions.values().map(|d| &*d.model)) {
        names.extend(x.groups.values().map(|g| g.name.clone()).chain(x.instances.values().map(|i| i.name.clone())).chain(x.materials.keys().cloned()));
    }
    names.extend(m.definitions.values().map(|d| d.name.clone()));
    names.retain(|n| !n.is_empty() && !(n.len() == 7 && n.starts_with('#') && n[1..].bytes().all(|b| b.is_ascii_hexdigit())));
    names
}

/// JSON in which no object says the same key twice. Readers differ in which of the two they take, so what was checked
/// might not be what is read later.
struct Once;
impl<'de> serde::Deserialize<'de> for Once {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Once;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON")
            }
            fn visit_bool<E>(self, _: bool) -> Result<Once, E> {
                Ok(Once)
            }
            fn visit_i64<E>(self, _: i64) -> Result<Once, E> {
                Ok(Once)
            }
            fn visit_u64<E>(self, _: u64) -> Result<Once, E> {
                Ok(Once)
            }
            fn visit_f64<E>(self, _: f64) -> Result<Once, E> {
                Ok(Once)
            }
            fn visit_str<E>(self, _: &str) -> Result<Once, E> {
                Ok(Once)
            }
            fn visit_unit<E>(self) -> Result<Once, E> {
                Ok(Once)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut a: A) -> Result<Once, A::Error> {
                while a.next_element::<Once>()?.is_some() {}
                Ok(Once)
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut a: A) -> Result<Once, A::Error> {
                let mut seen = HashSet::new();
                while let Some(k) = a.next_key::<String>()? {
                    if !seen.insert(k) {
                        return Err(serde::de::Error::custom("the same key twice"));
                    }
                    a.next_value::<Once>()?;
                }
                Ok(Once)
            }
        }
        d.deserialize_any(V)
    }
}

fn checked(folder_name: &str, submission: &[u8], model: &[u8]) -> Result<(Model, BTreeSet<String>)> {
    let rec: Value = serde_json::from_slice(submission).map_err(|_| anyhow::anyhow!("submission.json isn't valid JSON"))?;
    let Ok(raw) = std::str::from_utf8(model) else { bail!("model.sketchcraft isn't text") };
    let Ok(given) = serde_json::from_str::<Value>(raw) else { bail!("model.sketchcraft isn't a SketchCraft file") };
    if serde_json::from_slice::<Once>(submission).is_err() || serde_json::from_str::<Once>(raw).is_err() {
        bail!("a file in it isn't plain JSON (it may say one thing twice)");
    }
    let (m, _) = crate::library::parse_model(raw, "the model")?;
    let p = pack(&m, &[])?;
    if !same(&given, &serde_json::from_str(&p.text)?) {
        bail!("the model has something in it that a shared model may not have (the app leaves it out when it packs one)");
    }
    let (title, description, by) = (words(&rec["title"], "a title", 60, true)?, words(&rec["description"], "a description", 400, false)?, words(&rec["by"], "a name to credit", 60, true)?);
    if rec["consent"] != CONSENT || rec["license"] != LICENSE || rec["version"] != VERSION {
        bail!("the agreement to the public domain isn't in submission.json as the app writes it");
    }
    // the record of the file that was sent, not of the one packed again (a number's last digit may differ)
    let sent = Packed { text: raw.to_string(), ..p };
    let (want_folder, want) = record(&sent, &title, &description, &by);
    if !same(&rec, &want) {
        bail!("submission.json doesn't describe this model (its size, faces or fingerprint), or has more in it");
    }
    if folder_name != want_folder {
        bail!("the folder is named {folder_name:?}; it should be {want_folder:?}");
    }
    let mut names = names_in(&sent.model);
    names.extend([title, description, by].into_iter().filter(|n| !n.is_empty()));
    Ok((sent.model, names))
}
