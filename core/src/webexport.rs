//! File > Export > Web page: one folder (or one .zip of it) that shows the model in a view-only 3D page, anywhere that
//! hosts static files.
//!
//! The page is `index.html`, `viewer.js` and `viewer.css` (the app hands those over: they are its own viewer build,
//! `app/src/viewer`) and `model.js`, which this module makes: the model's scene as the engine sends it to the viewport
//! (`scene::viewer_bytes`, drawn triangles and lines already worked out, so the page carries no engine), once for what
//! the model shows now and once more for each saved scene that shows something else, and a small description of the
//! page (title, look, saved cameras, which controls it shows, the model's section planes and each floor's plan, their cuts worked out). `model.js` is a script and not a file the page fetches, so the page also opens
//! from disk, where browsers refuse a fetch. Nothing here talks to a network: SketchCraft never uploads or hosts.

use crate::model::Model;
use crate::scene;
use anyhow::{bail, Result};
use base64::Engine as _;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};

/// The files the app supplies: the page and the viewer. Anything else named is refused (so no name can leave the folder).
pub const ASSET_NAMES: [&str; 3] = ["index.html", "viewer.js", "viewer.css"];
/// The file this module writes: the model and the page's settings.
pub const MODEL_FILE: &str = "model.js";
/// The file of the "model file only" export: the same data as `model.js`, as plain JSON, for the hosted viewer to load
/// from any https address (`app/src/viewer/source.ts`). Data only: it holds no script.
pub const MODEL_JSON: &str = "model.json";
/// The place in `index.html` where the page's title goes (escaped).
pub const TITLE_SLOT: &str = "{{title}}";
/// The name the page's data goes under, which `viewer.js` reads.
pub const GLOBAL: &str = "SKETCHCRAFT_PAGE";
/// The most a viewer file may be: the viewer is a few hundred kilobytes, so more is not ours.
const MAX_ASSET_BYTES: usize = 4 << 20;
/// The most saved scenes that may show something other than the model as it is (each is another copy of the geometry).
const MAX_SCENE_PICTURES: usize = 12;
/// The most the pictures of a page may weigh together: past it, a scene shows the model as it is (about 85 MB of
/// `model.js`, which a browser still opens).
const MAX_PICTURE_BYTES: usize = 64 << 20;
/// The most the model's own picture may weigh: past it, no browser page holds it well.
const MAX_BASE_PICTURE_BYTES: usize = 192 << 20;
const MAX_TITLE_CHARS: usize = 120;
const FOV_RANGE: std::ops::RangeInclusive<f64> = 5.0..=120.0;
/// The most section planes a page carries (each holds its cut's triangles).
const MAX_SECTIONS: usize = crate::model::MAX_ACTIVE_SECTIONS;
/// The most a section's cut may weigh as text: a plane whose cut is bigger is still listed, but without its fills.
const MAX_CUT_BYTES: usize = 1 << 20;
/// Decimals a cut's numbers keep: a hundredth of a millimetre, far under what shows.
const CUT_DECIMALS: f64 = 1e5;
/// Version of the page's data, for `viewer.js` to refuse what it doesn't know.
const FORMAT: u32 = 2;

pub const BACKGROUNDS: [&str; 7] = ["sky", "daylight", "default", "grey", "paper", "blueprint", "night"];
const FACES: [&str; 6] = ["textured", "shaded", "monochrome", "hiddenline", "wireframe", "physical"];
/// The style flags a page keeps: the look of the model, not anything about editing.
const FLAGS: [&str; 10] = ["profiles", "sketchy", "extensions", "edges", "shadows", "xray", "vertexColors", "ao", "backEdges", "parallel"];
/// The controls a page can show (the author picks): standard views, floor plans, the view bar's switches, and the section cuts.
pub const CONTROLS: [&str; 11] = ["iso", "top", "front", "right", "plan", "xray", "parallel", "shadows", "edges", "backEdges", "sections"];
/// What a page shows when the author chose nothing: the views and the usual switches (back edges is for line work).
pub const DEFAULT_CONTROLS: [&str; 10] = ["iso", "top", "front", "right", "plan", "xray", "parallel", "shadows", "edges", "sections"];
/// The most floors a page carries a plan of.
const MAX_PLANS: usize = 12;

/// What the person chose in the dialog, and the look the window has now.
#[derive(Default)]
pub struct Request {
    pub title: String,
    /// a background that replaces the style's own
    pub background: Option<String>,
    pub auto_rotate: bool,
    /// the saved scene the page opens on; none: the window's view
    pub start: Option<String>,
    /// the window's style, for a model that saved none
    pub style: Option<Value>,
    /// the window's camera
    pub camera: Option<Value>,
    /// the controls the page shows (`CONTROLS`); none: `DEFAULT_CONTROLS`
    pub controls: Option<Vec<String>>,
    /// write only the data as JSON (no page, no viewer files): for the hosted viewer
    pub file_only: bool,
}

/// The files of the page, and their sizes.
pub struct Page {
    pub files: Vec<(String, Vec<u8>)>,
    /// `files` is the one JSON data file, written to the path itself rather than into a folder
    pub file_only: bool,
    /// saved scenes that got their own copy of the geometry, and how many were left to the base picture for lack of room
    pub pictures: usize,
    pub left_out: usize,
}

impl Page {
    pub fn bytes(&self) -> usize {
        self.files.iter().map(|(_, b)| b.len()).sum()
    }
}

/// A style as a page keeps it: known keys with the right kind of value, nothing else.
fn clean_style(v: &Value) -> Value {
    let mut out = Map::new();
    if let Some(o) = v.as_object() {
        if let Some(f) = o.get("face").and_then(Value::as_str).filter(|f| FACES.contains(f)) {
            out.insert("face".into(), json!(f));
        }
        if let Some(b) = o.get("background").and_then(Value::as_str).filter(|b| BACKGROUNDS.contains(b)) {
            out.insert("background".into(), json!(b));
        }
        for k in FLAGS {
            if let Some(b) = o.get(k).and_then(Value::as_bool) {
                out.insert(k.into(), json!(b));
            }
        }
    }
    Value::Object(out)
}

/// A point or direction of three finite numbers.
fn vec3(v: Option<&Value>) -> Option<[f64; 3]> {
    let a = v?.as_array()?;
    let n: Vec<f64> = a.iter().filter_map(Value::as_f64).filter(|x| x.is_finite()).collect();
    (a.len() == 3 && n.len() == 3).then(|| [n[0], n[1], n[2]])
}

/// A camera as `{eye, target, fov}`, or none when it is not one.
fn clean_camera(v: &Value) -> Option<Value> {
    let (eye, target) = (vec3(v.get("eye"))?, vec3(v.get("target"))?);
    let fov = v.get("fov").and_then(Value::as_f64).filter(|f| FOV_RANGE.contains(f)).unwrap_or(40.0);
    (eye != target).then(|| json!({"eye": eye, "target": target, "fov": fov}))
}

/// The controls to show: the author's choice in the page's order, each once; none given: the default set.
fn clean_controls(chosen: Option<&[String]>) -> Result<Vec<&'static str>> {
    let Some(chosen) = chosen else { return Ok(DEFAULT_CONTROLS.to_vec()) };
    if let Some(bad) = chosen.iter().find(|c| !CONTROLS.contains(&c.as_str())) {
        bail!("no control {bad:?}: use any of {CONTROLS:?}");
    }
    Ok(CONTROLS.into_iter().filter(|c| chosen.iter().any(|x| x == c)).collect())
}

/// `v` with every number rounded (see `CUT_DECIMALS`), so a cut's thousands of coordinates do not each weigh seventeen digits.
fn rounded(v: &mut Value) {
    match v {
        Value::Number(n) => {
            if let Some(f) = n.as_f64().filter(|_| n.is_f64()) {
                *v = json!((f * CUT_DECIMALS).round() / CUT_DECIMALS);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(rounded),
        Value::Object(o) => o.values_mut().for_each(rounded),
        _ => {}
    }
}

/// The model's section planes for the page, the active one first, each with the cut the app draws on it (fills, hatches,
/// outlines) worked out here, so the page needs no engine. A plane that is not a plane, or has nothing to cut, is left out
/// or listed without fills. `on`: the model had a section cutting.
fn sections(model: &Model) -> (Vec<Value>, bool) {
    let mut planes: Vec<&crate::model::SectionPlane> = model.sections.iter().filter(|s| s.origin.iter().chain(&s.normal).all(|x| x.is_finite()) && s.normal.iter().any(|&x| x != 0.0)).collect();
    planes.sort_by_key(|s| !model.active_sections.contains(&s.id));
    let list = planes
        .into_iter()
        .take(MAX_SECTIONS)
        .map(|s| json!({"active": model.active_sections.contains(&s.id), "name": clean_title(&s.name), "origin": s.origin, "normal": s.normal, "cut": cut_at(model, s.origin, s.normal)}))
        .collect();
    (list, model.active_sections.iter().any(|id| model.sections.iter().any(|s| s.id == *id)))
}

/// The cut the app draws where the plane through `origin` facing `normal` meets the model (fills, hatches, outlines),
/// as the page draws it; none when nothing is there or it is too big to carry.
fn cut_at(model: &Model, origin: [f64; 3], normal: [f64; 3]) -> Option<Value> {
    model
        .section_styled(origin.into(), normal.into(), &model.drafting)
        .ok()
        .map(|c| {
            let mut a = crate::commands::cut_answer(&c, &model.drafting);
            // what the page does not draw: which part each fill belongs to
            a.as_object_mut().map(|o| o.remove("fillOwners"));
            rounded(&mut a);
            a
        })
        .filter(|a| a.to_string().len() <= MAX_CUT_BYTES)
}

/// Each floor's plan, lowest first, as the Floors panel cuts it: a level plane `PLAN_CUT_HEIGHT` above the floor,
/// keeping what is below, with its cut worked out. A model with no floors has none.
fn plans(model: &Model) -> Vec<Value> {
    crate::layout::floor_levels(&crate::environment::without(model))
        .into_iter()
        .take(MAX_PLANS)
        .map(|level| {
            let (origin, normal) = ([0.0, 0.0, level + crate::layout::PLAN_CUT_HEIGHT], [0.0, 0.0, -1.0]);
            json!({"level": level, "origin": origin, "normal": normal, "cut": cut_at(model, origin, normal)})
        })
        .collect()
}

/// Is there room in the page for one more picture of `next` bytes? (`MAX_PICTURE_BYTES` for them all)
fn room_for(pictures: &[Vec<u8>], next: usize) -> bool {
    pictures.iter().map(Vec::len).sum::<usize>() + next <= MAX_PICTURE_BYTES
}

/// A title for the tab: no control characters, not too long.
fn clean_title(t: &str) -> String {
    let t: String = t.chars().filter(|c| !c.is_control()).take(MAX_TITLE_CHARS).collect();
    let t = t.trim();
    if t.is_empty() { "SketchCraft model".into() } else { t.to_string() }
}

/// Text for the inside of an HTML element or a quoted attribute.
pub fn escape_html(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            c => o.push(c),
        }
    }
    o
}

/// JSON text that stays inert wherever it ends up: `<`, `>`, `&` and the two line separators (which older scripts take for
/// a line end inside a string) as \u escapes. They can only be inside a string, where the escape means the same.
fn script_safe(json: &str) -> String {
    let mut o = String::with_capacity(json.len());
    for c in json.chars() {
        match c {
            '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

fn stamp(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// Build the page for `model`. `files` are the viewer's files as (name, text), see `ASSET_NAMES`.
pub fn build(model: &Model, req: &Request, files: &[(String, String)]) -> Result<Page> {
    let mut assets: BTreeMap<&str, &str> = BTreeMap::new();
    // the data file alone needs none of the viewer's files
    for (name, body) in files.iter().filter(|_| !req.file_only) {
        if !ASSET_NAMES.contains(&name.as_str()) {
            bail!("{name:?} is not a file of the web page");
        }
        if body.len() > MAX_ASSET_BYTES {
            bail!("{name} is larger than a viewer file can be");
        }
        if assets.insert(name, body).is_some() {
            bail!("{name} is given twice");
        }
    }
    for name in ASSET_NAMES.iter().filter(|_| !req.file_only) {
        if !assets.contains_key(name) {
            bail!("the viewer's {name} is missing: export from the SketchCraft app, which has it");
        }
    }
    let title = clean_title(&req.title);
    let background = match req.background.as_deref() {
        None | Some("") | Some("model") => None,
        Some(b) if BACKGROUNDS.contains(&b) => Some(b.to_string()),
        Some(b) => bail!("no background {b:?}: use one of {BACKGROUNDS:?}"),
    };
    if model.faces.is_empty() && model.instances.is_empty() {
        bail!("there is nothing to show: the model has no faces yet");
    }

    // the picture of the model as it is, then one for each saved scene that shows something else
    let mut pictures: Vec<Vec<u8>> = vec![scene::viewer_bytes(model)];
    if pictures[0].len() > MAX_BASE_PICTURE_BYTES {
        bail!("the model is too big for a web page ({} MB of drawing; the most is {} MB): simplify it or hide what doesn't need showing", pictures[0].len() >> 20, MAX_BASE_PICTURE_BYTES >> 20);
    }
    let mut seen: HashMap<u64, usize> = HashMap::from([(stamp(&pictures[0]), 0)]);
    let (mut scenes, mut left_out) = (Vec::new(), 0);
    for v in &model.views {
        let mut shown = model.clone();
        shown.apply_view(v);
        let bytes = scene::viewer_bytes(&shown);
        let picture = match seen.get(&stamp(&bytes)).copied().filter(|&i| pictures[i] == bytes) {
            Some(i) => i,
            None if pictures.len() > MAX_SCENE_PICTURES || !room_for(&pictures, bytes.len()) => {
                left_out += 1;
                0
            }
            None => {
                seen.insert(stamp(&bytes), pictures.len());
                pictures.push(bytes);
                pictures.len() - 1
            }
        };
        let Some(cam) = clean_camera(&json!({"eye": v.eye, "target": v.target, "fov": v.fov})) else { continue };
        let mut s = Map::new();
        s.insert("name".into(), json!(clean_title(&v.name)));
        s.insert("camera".into(), cam);
        s.insert("picture".into(), json!(picture));
        if let Some(style) = &v.style {
            s.insert("style".into(), clean_style(style));
        }
        if let Some(sec) = v.section.filter(|s| s.iter().all(|x| x.is_finite())) {
            s.insert("section".into(), json!({"origin": [sec[0], sec[1], sec[2]], "normal": [sec[3], sec[4], sec[5]]}));
        }
        scenes.push(Value::Object(s));
    }
    let start = match req.start.as_deref() {
        None | Some("") => None,
        Some(name) => Some(scenes.iter().position(|s| s["name"] == json!(clean_title(name))).ok_or_else(|| anyhow::anyhow!("the model has no scene named {name:?}"))?),
    };
    let controls = clean_controls(req.controls.as_deref())?;
    let (sections, sections_on) = sections(model);
    // floors take a while to find: only for a page that offers plans
    let plans = if controls.contains(&"plan") { plans(model) } else { vec![] };
    let b64 = base64::engine::general_purpose::STANDARD;
    let data = json!({
        "format": FORMAT,
        "title": title,
        "background": background,
        "autoRotate": req.auto_rotate,
        "style": req.style.as_ref().map(clean_style).unwrap_or_else(|| json!({})),
        "camera": req.camera.as_ref().and_then(clean_camera),
        "start": start,
        "controls": controls,
        "sections": sections,
        "sectionsOn": sections_on,
        "plans": plans,
        "scenes": scenes,
        "pictures": pictures.iter().map(|p| b64.encode(p)).collect::<Vec<_>>(),
    });
    let count = pictures.len();
    if req.file_only {
        return Ok(Page { files: vec![(MODEL_JSON.to_string(), serde_json::to_vec(&data)?)], file_only: true, pictures: count - 1, left_out });
    }
    let model_js = format!("window.{GLOBAL}={};\n", script_safe(&serde_json::to_string(&data)?));

    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for name in ASSET_NAMES {
        let body = assets[name];
        files.push((name.to_string(), if name == "index.html" { body.replace(TITLE_SLOT, &escape_html(&title)).into_bytes() } else { body.as_bytes().to_vec() }));
    }
    files.push((MODEL_FILE.to_string(), model_js.into_bytes()));
    Ok(Page { files, file_only: false, pictures: count - 1, left_out })
}

/// Write the page into the folder `path`, or as a .zip of the same files when `path` ends in .zip (a browser has no folder to write to).
pub fn write(page: &Page, path: &str) -> Result<()> {
    if page.file_only {
        let [(_, body)] = page.files.as_slice() else { bail!("the data file is one file") };
        if std::path::Path::new(path).is_dir() {
            bail!("{path} is a folder: pick a file name for the model file");
        }
        return Ok(crate::safety::write_atomic(path, body)?);
    }
    if path.to_ascii_lowercase().ends_with(".zip") {
        use std::io::Write as _;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            for (name, body) in &page.files {
                z.start_file(name, opts)?;
                z.write_all(body)?;
            }
            z.finish()?;
        }
        crate::safety::write_atomic(path, buf.get_ref())?;
        return Ok(());
    }
    let dir = std::path::Path::new(path);
    if dir.is_file() {
        bail!("{path} is a file: pick a folder for the page");
    }
    std::fs::create_dir_all(dir)?;
    for (name, body) in &page.files {
        crate::safety::write_atomic(dir.join(name), body)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_picture_past_the_page_budget_is_left_to_the_model_as_it_is() {
        // found by the 0.3.18 gate (R0318-E02): 13 copies of a big model made a 1 GB page
        let half = vec![vec![0u8; MAX_PICTURE_BYTES / 2]];
        assert!(room_for(&half, MAX_PICTURE_BYTES / 2));
        assert!(!room_for(&half, MAX_PICTURE_BYTES / 2 + 1));
    }

    #[test]
    fn titles_are_escaped_and_trimmed() {
        assert_eq!(escape_html("<script>\"a\" & 'b'</script>"), "&lt;script&gt;&quot;a&quot; &amp; &#39;b&#39;&lt;/script&gt;");
        assert_eq!(clean_title("  \u{7}My\nroom  "), "Myroom");
        assert_eq!(clean_title(" \t"), "SketchCraft model");
        assert_eq!(clean_title(&"x".repeat(500)).chars().count(), MAX_TITLE_CHARS);
    }

    #[test]
    fn hostile_names_cannot_leave_their_string_in_model_js() {
        let hostile = "</script><img src=x onerror=alert(1)>\" \\ \u{2028}\u{2029} &amp;";
        let text = script_safe(&json!({"scenes": [{"name": clean_title(hostile)}], "title": hostile}).to_string());
        for bad in ["<", ">", "&", "\u{2028}", "\u{2029}"] {
            assert!(!text.contains(bad), "{bad:?} in {text}");
        }
        // what the page reads back is the same text
        let back: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back["title"], json!(hostile));
    }

    #[test]
    fn styles_keep_only_known_values() {
        let s = clean_style(&json!({"face": "physical", "background": "javascript:", "edges": true, "profiles": "yes", "shadows": false, "live": true, "extra": {"a": 1}}));
        assert_eq!(s, json!({"face": "physical", "edges": true, "shadows": false}));
        assert_eq!(clean_style(&json!("nope")), json!({}));
    }

    #[test]
    fn cameras_must_be_finite_and_look_somewhere() {
        assert!(clean_camera(&json!({"eye": [1, 2, 3], "target": [0, 0, 0], "fov": 35})).is_some());
        assert!(clean_camera(&json!({"eye": [1, 2], "target": [0, 0, 0]})).is_none());
        assert!(clean_camera(&json!({"eye": [1, 1, 1], "target": [1, 1, 1]})).is_none());
        assert_eq!(clean_camera(&json!({"eye": [1, 2, 3], "target": [0, 0, 0], "fov": 900})).unwrap()["fov"], json!(40.0));
    }
}
