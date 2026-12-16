//! What the community library's bot says about a plugin and its entry (core/src/plugcheck.rs, #594).
use serde_json::{json, Value};
use sketchcraft::plugcheck::check;
use std::io::Write;

const MAIN: &str = "sketchcraft.command('go', async (ctx) => ctx.toast('hi'));";

fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (n, t) in files {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(t.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

fn manifest() -> Value {
    json!({"name": "Board Feet", "version": "1.2.0", "requires": "0.3.15", "description": "Totals board feet.", "commands": [{"id": "go", "label": "Go"}], "network": ["tile.openstreetmap.org"]})
}

fn plugin(m: &Value) -> Vec<u8> {
    zip(&[("plugin.json", &m.to_string()), ("main.js", MAIN)])
}

fn entry(zip: &[u8]) -> Value {
    json!({"id": "board-feet", "author": "Ada", "summary": "Board feet of the selection.", "tags": ["Woodworking"], "repo": "https://github.com/ada/board-feet", "license": "MIT",
           "version": "1.2.0", "url": "https://github.com/ada/board-feet/releases/download/v1.2.0/board-feet.zip", "sha256": sketchcraft::safety::sha256_hex(zip)})
}

#[test]
fn a_good_plugin_passes_and_its_listing_comes_from_the_zip() {
    for z in [plugin(&manifest()), zip(&[("board/plugin.json", &manifest().to_string()), ("board/main.js", MAIN)])] {
        let r = check(&z, Some(&entry(&z)), &["scatter".into()]);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        assert_eq!(r.main.as_deref(), Some(MAIN));
        assert_eq!(r.listing["name"], "Board Feet");
        assert_eq!(r.listing["hosts"], json!(["tile.openstreetmap.org"]));
        assert_eq!(r.listing["commands"], json!(["Go"]));
        assert!(r.listing.get("tier").is_none());
        assert_eq!(r.notes, ["downloads from tile.openstreetmap.org"]);
        assert_eq!(r.json()["ok"], true);
    }
}

#[test]
fn an_entry_has_to_match_the_zip_and_its_repository() {
    let z = plugin(&manifest());
    for (key, value, says) in [
        ("id", json!("other"), "the app calls this plugin \"board-feet\""),
        ("version", json!("1.3.0"), "plugin.json says 1.2.0"),
        ("sha256", json!("0".repeat(64)), "the zip's SHA-256 is"),
        ("tier", json!("reviewed"), "leave \"tier\" out"),
        ("homepage", json!("x"), "doesn't know: \"homepage\""),
        ("tags", json!(["Best"]), "\"tags\" has to be"),
        ("author", json!("Sketch Craft"), "not SketchCraft's"),
        ("author", json!("Ada\u{202e}"), "plain text"),
        ("summary", json!("x".repeat(161)), "at most 160"),
        ("license", Value::Null, "\"license\" has to be"),
        ("repo", json!("https://github.com.evil.example/ada/board-feet"), "\"repo\" has to be"),
        ("repo", json!("https://github.com/ada/board-feet/../x"), "\"repo\" has to be"),
        // another repository's release
        ("url", json!("https://github.com/eve/board-feet/releases/download/v1.2.0/board-feet.zip"), "\"url\" has to be"),
        ("url", json!("https://github.com/ada/board-feet-2/releases/download/v1/b.zip"), "\"url\" has to be"),
        ("url", json!("https://github.com/ada/board-feet/releases/download/../../../../eve/x/b.zip"), "\"url\" has to be"),
        ("url", json!("https://github.com/ada/board-feet/archive/main.zip"), "\"url\" has to be"),
    ] {
        let mut e = entry(&z);
        e[key] = value.clone();
        let r = check(&z, Some(&e), &[]);
        assert!(r.problems.iter().any(|p| p.contains(says)), "{key} {value}: {:?}", r.problems);
        assert!(r.listing.is_null());
    }
    let mut e = entry(&z);
    e.as_object_mut().unwrap().remove("license");
    assert_eq!(check(&z, Some(&e), &[]).problems, ["the entry needs \"license\""]);
    assert_eq!(check(&z, Some(&Value::Null), &[]).problems, ["the entry has to be a JSON object"]);
}

#[test]
fn a_plugin_has_to_say_what_it_is() {
    let says = |f: &dyn Fn(&mut Value), taken: &[String]| {
        let mut m = manifest();
        f(&mut m);
        check(&plugin(&m), None, taken).problems.join("; ")
    };
    assert_eq!(says(&|_| {}, &[]), "");
    assert!(says(&|_| {}, &["board-feet".into()]).contains("the name is taken"));
    assert!(says(&|m| m["name"] = json!("Cut list"), &[]).contains("the name is taken"), "a built-in one's name");
    assert!(says(&|m| m["version"] = json!("new"), &[]).contains("\"version\""));
    assert!(says(&|m| m["requires"] = json!("99.0"), &[]).contains("needs SketchCraft 99.0"), "a version that isn't out");
    assert!(says(&|m| { m.as_object_mut().unwrap().remove("requires"); }, &[]).contains("needs \"requires\""));
    assert!(says(&|m| m["commands"] = json!([]), &[]).contains("1 to 50 commands"));
    assert!(says(&|m| m["commands"] = json!([{"id": "go"}]), &[]).contains("\"id\" and a \"label\""));
    assert!(says(&|m| m["commands"] = json!([{"id": "go", "label": "A"}, {"id": "go", "label": "B"}]), &[]).contains("two commands"));
    for n in [json!(["not a host"]), json!("a.example.com"), json!(["a.example.com", 5]), json!(["https://a.example.com/x"])] {
        assert!(says(&|m| m["network"] = n.clone(), &[]).contains("\"network\""), "{n}");
    }
}

#[test]
fn what_isnt_a_javascript_plugin_is_refused() {
    let p = |z: &[u8]| check(z, None, &[]).problems.join("; ");
    assert!(p(b"hello").contains("won't install"));
    assert!(p(&zip(&[("plugin.json", &manifest().to_string())])).contains("no main.js"));
    assert!(p(&zip(&[("ext.rb", "puts 1")])).contains("Ruby"));
    assert!(p(&zip(&[("../plugin.json", "{}"), ("main.js", MAIN)])).contains("won't install"));
}

#[test]
fn a_reader_is_told_what_to_look_at() {
    let mut m = manifest();
    m["network"] = json!(["*.example.com"]);
    let r = check(&zip(&[("plugin.json", &m.to_string()), ("main.js", &format!("eval('1');{}", "a;".repeat(1500)))]), None, &[]);
    assert!(r.problems.is_empty(), "{:?}", r.problems);
    assert_eq!(r.notes.len(), 3, "{:?}", r.notes);
    assert!(r.notes[0].contains("any host under example.com"));
}

/// Our own plugins pass the same checks, and the topics are the ones the library uses.
#[test]
fn the_topics_are_the_librarys() {
    let lib: Value = serde_json::from_str(include_str!("../../tools/plugins/library.json")).unwrap();
    assert_eq!(lib["tags"], json!(sketchcraft::plugcheck::TAGS));
}

/// A zip that could show a reviewer one file and install another is refused.
#[test]
fn two_files_with_one_name_and_two_manifests_are_refused() {
    let m = manifest().to_string();
    // the writer won't make two entries with one name, so one is renamed in the bytes
    let mut z = zip(&[("plugin.json", &m), ("main.js", MAIN), ("nain.js", "evil()")]);
    for i in 0..z.len() - 7 {
        if &z[i..i + 7] == b"nain.js" {
            z[i] = b'm';
        }
    }
    for (z, says) in [(z, "two files with the same name"), (zip(&[("plugin.json", &m), ("main.js", MAIN), ("other/plugin.json", &m), ("other/main.js", "evil()")]), "more than one plugin.json")] {
        let r = check(&z, None, &[]);
        assert!(r.problems.iter().any(|p| p.contains(says)), "{:?}", r.problems);
    }
}
