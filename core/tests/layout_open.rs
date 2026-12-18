//! Opening a LayOut document takes the place of the open model, so it is looked after as any other Open is: what was open
//! is in Backups first, and a model file that couldn't be read doesn't keep saving off.

use serde_json::{json, Value};
use sketchcraft::live::Live;
use std::io::Write;
use std::path::{Path, PathBuf};

struct Tmp(PathBuf);
impl Tmp {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("sketchcraft-layout-open-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ok(l: &mut Live, v: Value) -> Value {
    let r = l.exec(&v);
    assert_eq!(r["ok"], true, "{v}: {r}");
    r
}

/// as many groups as the model it replaces, so it isn't kept for having got smaller
fn layout(at: &Path) -> PathBuf {
    let ns = r#"xmlns:l="l" xmlns:r="r" xmlns:e="e""#;
    let path = |n: usize| format!(r#"<group id="g{n}" name="G{n}"><e:path><elements>0,1,1,1,3</elements><points2f>{n},1,{n}.5,1,{n}.5,2,{n},2</points2f></e:path></group>"#);
    let all: String = (1..9).map(path).collect();
    let placed: String = (1..9).map(|n| format!(r#"<entity l:ref="g{n}"/>"#)).collect();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in [
        ("document.xml", format!(r#"<document {ns}><pageInfo width="11" height="8.5"/><layerManager><layerDefinition id="L1" name="Default" shared="0" visible="1"/></layerManager><pageManager><pageRef r:id="p0" name="P"/></pageManager></document>"#)),
        ("references.xml", format!(r#"<references {ns}><pageFileReference r:id="p0" internalTarget="pages/p.xml"/></references>"#)),
        ("pages/p.xml", format!(r#"<page {ns}><layerEntityManager><entityList>{all}</entityList><layerInstanceManager><layerInstance><layerDefinition l:ref="L1"/><entityList>{placed}</entityList></layerInstance></layerInstanceManager></layerEntityManager></page>"#)),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    let file = at.join("Plan.layout");
    std::fs::write(&file, zip.finish().unwrap().into_inner()).unwrap();
    file
}

#[test]
fn what_was_open_is_kept_first() {
    let t = Tmp::new("kept");
    let mut l = Live::open(t.0.join("live.sketchcraft"));
    ok(&mut l, json!({"cmd": "rect", "from": [0, 0, 0], "to": [1, 1, 0]}));
    ok(&mut l, json!({"cmd": "line", "points": [[3, 3, 0], [4.125, 3, 0]]}));
    ok(&mut l, json!({"cmd": "import_layout", "path": layout(&t.0), "replace": true}));
    let kept = ok(&mut l, json!({"cmd": "list_backups"}));
    let text = kept.to_string();
    assert!(text.contains("before Open"), "{text}");
    // the newest one has the line that was drawn last
    let list = kept.as_object().unwrap().values().find_map(Value::as_array).unwrap_or_else(|| panic!("{kept}"));
    let newest = list.iter().find(|b| b.to_string().contains("before Open")).unwrap().clone();
    let name = newest["name"].as_str().or(newest["file"].as_str()).or(newest["id"].as_str()).unwrap_or_else(|| panic!("{newest}"));
    ok(&mut l, json!({"cmd": "restore_backup", "name": name}));
    assert!(l.engine.model.vertices.values().any(|v| (v.p.x - 4.125).abs() < 1e-9));
}

#[test]
fn saving_goes_on_after_a_file_that_could_not_be_read() {
    let t = Tmp::new("held");
    let doc = t.0.join("live.sketchcraft");
    std::fs::write(&doc, "{ not a model").unwrap();
    let mut l = Live::open(doc.clone());
    ok(&mut l, json!({"cmd": "import_layout", "path": layout(&t.0), "replace": true}));
    ok(&mut l, json!({"cmd": "line", "points": [[3, 3, 0], [4.125, 3, 0]]}));
    let on_disk = std::fs::read_to_string(&doc).unwrap();
    assert!(on_disk.contains("4.125"), "what was drawn never reached the file: {}", &on_disk[..on_disk.len().min(80)]);
}
