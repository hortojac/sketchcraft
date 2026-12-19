//! Saving over a file another program changed. The app opens a model file, somebody else rewrites it (another copy of
//! SketchCraft, a sync client, a script), and the person presses Save or the autosave runs: that must never silently
//! write the older model over the newer file. `open` answers with the `stamp` (the version of the bytes it read), a
//! protected `save` (`expect`, or `expect_missing`) writes only while the file is still what it expects and otherwise
//! answers `conflict` ("changed" or "missing") and `found` (the version there now, to save over it on purpose).
use serde_json::{json, Value};
use sketchcraft::live::Live;
use sketchcraft::policy::{Caller, Workspace};
use sketchcraft::safety::{file_version, TempDir};
use sketchcraft::Engine;
use std::path::Path;

fn run(e: &mut Engine, v: Value) -> Value {
    e.exec_json(&v.to_string())
}

fn ok(e: &mut Engine, v: Value) -> Value {
    let r = run(e, v.clone());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

/// A scratch folder for the files (removed at the end).
fn scratch() -> TempDir {
    TempDir::new("sc-save-conflict").unwrap()
}

/// An engine with a model of `n` rectangles in it.
fn engine_with(n: i64) -> Engine {
    let mut e = Engine::new();
    for i in 0..n {
        ok(&mut e, json!({"cmd": "rect", "from": [i * 10, 0, 0], "to": [i * 10 + 4, 4, 0]}));
    }
    e
}

/// A model file on disk, as another program would write it (a model of `n` rectangles).
fn model_file(path: &Path, n: i64) {
    let mut other = engine_with(n);
    ok(&mut other, json!({"cmd": "save", "path": path.to_str().unwrap()}));
}

fn p(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Open `path` in a fresh engine and return the engine with the stamp it answered.
fn opened(path: &Path) -> (Engine, String) {
    let mut e = Engine::new();
    let r = ok(&mut e, json!({"cmd": "open", "path": p(path)}));
    let stamp = r["stamp"].as_str().expect("an opened file has a stamp").to_string();
    (e, stamp)
}

/// How many faces the model in a file has.
fn faces_in(path: &Path) -> usize {
    opened(path).0.model.faces.len()
}

/// The version on disk now, as a token.
fn version_now(path: &Path) -> String {
    file_version(path).expect("readable").expect("there").to_token()
}

/// Another program rewrites the file in place (same file on disk, new contents).
fn rewrite_in_place(path: &Path, bytes: &[u8]) {
    std::fs::write(path, bytes).unwrap();
}

/// Put the modification time back (a program that hides its write, or a coarse clock).
fn set_mtime(path: &Path, t: std::time::SystemTime) {
    std::fs::File::options().write(true).open(path).unwrap().set_modified(t).unwrap();
}

#[test]
fn file_status_reports_a_change_even_when_already_seen() {
    let d = scratch();
    let f = d.path().join("office.sketchcraft");
    model_file(&f, 1);
    let (mut e, stamp) = opened(&f);
    let mut cmd = json!({"cmd": "file_status", "path": f, "stamp": stamp});
    let r = ok(&mut e, cmd.clone());
    assert_eq!(r["status"], "unchanged");
    assert!(r.get("stamp").is_none());
    model_file(&f, 2);
    let found = version_now(&f);
    for _ in 0..2 {
        let r = ok(&mut e, cmd.clone());
        assert_eq!(r["status"], "changed");
        assert_eq!(r["found"], found);
        cmd["seen"] = json!(found);
    }
    assert_eq!(e.model.faces.len(), 1);
    std::fs::remove_file(&f).unwrap();
    assert_eq!(ok(&mut e, cmd.clone())["status"], "missing");
    std::fs::create_dir(&f).unwrap();
    assert_eq!(ok(&mut e, cmd)["status"], "unavailable");
}

#[test]
fn file_status_refreshes_the_stamp_when_only_the_time_changed() {
    let d = scratch();
    let f = d.path().join("office.sketchcraft");
    model_file(&f, 1);
    let (mut e, stamp) = opened(&f);
    set_mtime(&f, std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000));
    let r = ok(&mut e, json!({"cmd": "file_status", "path": f, "stamp": stamp}));
    assert_eq!(r["status"], "unchanged");
    assert_ne!(r["stamp"], stamp);
    assert_eq!(r["stamp"], version_now(&f));
    ok(&mut e, json!({"cmd": "save", "path": f, "expect": r["stamp"]}));
}

#[test]
fn only_the_app_can_check_the_file() {
    let mut e = Engine::new();
    let cmd = json!({"cmd": "file_status", "path": "office.sketchcraft", "stamp": "unknown"}).to_string();
    assert_eq!(e.exec_json_as(&Caller::Plugin, &cmd)["ok"], false);
    assert_eq!(e.exec_json_as(&Caller::Mcp(Workspace::anywhere()), &cmd)["ok"], false);
}

#[test]
fn file_status_needs_valid_tokens() {
    let d = scratch();
    let f = d.path().join("office.sketchcraft");
    model_file(&f, 1);
    let (mut e, stamp) = opened(&f);
    for bad in ["unknown", "v1:0:0:0:0", "v2:bad", &format!("{stamp}0")] {
        for key in ["stamp", "seen"] {
            let mut cmd = json!({"cmd": "file_status", "path": f, "stamp": stamp});
            cmd[key] = json!(bad);
            assert_eq!(ok(&mut e, cmd)["status"], "unavailable");
        }
    }
}

#[test]
fn a_file_changed_by_another_program_is_not_saved_over() {
    let d = scratch();
    let f = d.path().join("house.sketchcraft");
    model_file(&f, 1);
    let (mut e, stamp) = opened(&f);
    // the person works on it here...
    ok(&mut e, json!({"cmd": "rect", "from": [50, 0, 0], "to": [54, 4, 0]}));
    // ...while another program saves a newer version
    let newer = d.path().join("newer.sketchcraft");
    model_file(&newer, 3);
    let b = std::fs::read(&newer).unwrap();
    rewrite_in_place(&f, &b);
    let r = run(&mut e, json!({"cmd": "save", "path": p(&f), "expect": stamp}));
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["conflict"], "changed", "{r}");
    assert_eq!(r["found"], version_now(&f), "found is the version there now");
    assert_eq!(std::fs::read(&f).unwrap(), b, "their file is left byte for byte");
    // nothing left beside it: no temporary file
    let names: Vec<String> = std::fs::read_dir(d.path()).unwrap().map(|x| x.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
}

#[test]
fn ones_own_save_is_not_a_change_and_a_write_right_after_it_is() {
    let d = scratch();
    let f = d.path().join("own.sketchcraft");
    model_file(&f, 1);
    let (mut e, stamp) = opened(&f);
    ok(&mut e, json!({"cmd": "rect", "from": [50, 0, 0], "to": [54, 4, 0]}));
    let r = ok(&mut e, json!({"cmd": "save", "path": p(&f), "expect": stamp}));
    let mine = r["stamp"].as_str().unwrap().to_string();
    assert_ne!(mine, stamp, "a new version for the new contents");
    assert_eq!(mine, version_now(&f), "the version a save answers is the file's");
    // saving again and again with the version each save answered works (the same clock tick, most likely)
    let mut mine = mine;
    for i in 0..3 {
        ok(&mut e, json!({"cmd": "rect", "from": [60 + i * 10, 0, 0], "to": [64 + i * 10, 4, 0]}));
        let r = ok(&mut e, json!({"cmd": "save", "path": p(&f), "expect": mine}));
        mine = r["stamp"].as_str().unwrap().to_string();
    }
    // another program writes the moment after: seen
    rewrite_in_place(&f, b"{\"not\": \"the same\"}");
    let r = run(&mut e, json!({"cmd": "save", "path": p(&f), "expect": mine}));
    assert_eq!(r["conflict"], "changed", "{r}");
    assert_eq!(r["found"], version_now(&f));
    assert_eq!(std::fs::read(&f).unwrap(), b"{\"not\": \"the same\"}");
}

/// A change in the middle of a big file (past the first and last 64 KB a quick fingerprint looks at), the same size,
/// written in place, with the clock put back: only the whole content tells.
#[test]
fn a_change_in_the_middle_of_a_big_file_with_the_same_size_and_time_is_seen() {
    let d = scratch();
    let f = d.path().join("big.sketchcraft");
    model_file(&f, 700);
    let (mut e, stamp) = opened(&f);
    let meta = std::fs::metadata(&f).unwrap();
    assert!(meta.len() > 200 * 1024, "big enough: {} bytes", meta.len());
    let mut bytes = std::fs::read(&f).unwrap();
    let at = (bytes.len() / 2..bytes.len()).find(|&i| bytes[i].is_ascii_digit()).unwrap();
    bytes[at] = if bytes[at] == b'9' { b'8' } else { bytes[at] + 1 };
    rewrite_in_place(&f, &bytes);
    set_mtime(&f, meta.modified().unwrap());
    let now = std::fs::metadata(&f).unwrap();
    assert_eq!((now.len(), now.modified().unwrap()), (meta.len(), meta.modified().unwrap()), "the metadata looks the same");
    // Polling sees matching metadata and skips the read. Save still checks every byte.
    assert_eq!(ok(&mut e, json!({"cmd": "file_status", "path": f, "stamp": stamp}))["status"], "unchanged");
    let r = run(&mut e, json!({"cmd": "save", "path": p(&f), "expect": stamp}));
    assert_eq!(r["conflict"], "changed", "{r}");
    assert_eq!(std::fs::read(&f).unwrap(), bytes);
}

#[test]
fn a_file_put_in_its_place_by_a_rename_is_a_change() {
    let d = scratch();
    let f = d.path().join("swapped.sketchcraft");
    model_file(&f, 1);
    let (mut e, stamp) = opened(&f);
    // another program writes its version beside it and renames it over (what most editors and sync clients do)
    let tmp = d.path().join(".swapped.tmp");
    model_file(&tmp, 4);
    let theirs = std::fs::read(&tmp).unwrap();
    std::fs::rename(&tmp, &f).unwrap();
    let r = run(&mut e, json!({"cmd": "save", "path": p(&f), "expect": stamp}));
    assert_eq!(r["conflict"], "changed", "{r}");
    assert_eq!(std::fs::read(&f).unwrap(), theirs);
}

#[test]
fn a_file_that_is_gone_is_not_made_again_without_asking() {
    let d = scratch();
    let f = d.path().join("gone.sketchcraft");
    model_file(&f, 1);
    let (mut e, stamp) = opened(&f);
    std::fs::rename(&f, d.path().join("moved.sketchcraft")).unwrap();
    let r = run(&mut e, json!({"cmd": "save", "path": p(&f), "expect": stamp}));
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["conflict"], "missing", "{r}");
    assert_eq!(r["found"], Value::Null);
    assert!(!f.exists(), "not made again");
    // the person said to save it there again: made while the name is still free
    let r = ok(&mut e, json!({"cmd": "save", "path": p(&f), "expect_missing": true}));
    assert_eq!(r["stamp"], version_now(&f));
    assert_eq!(faces_in(&f), 1);
}

/// The person is asked whether to save a file that is gone back where it was; while the question is open a sync
/// client brings a new version there. Saying yes must not write over it.
#[test]
fn saving_where_a_file_was_never_replaces_one_that_came_back() {
    let d = scratch();
    let f = d.path().join("back.sketchcraft");
    let mut e = engine_with(2);
    model_file(&f, 5);
    let theirs = std::fs::read(&f).unwrap();
    let r = run(&mut e, json!({"cmd": "save", "path": p(&f), "expect_missing": true}));
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["conflict"], "changed", "{r}");
    assert_eq!(r["found"], version_now(&f), "{r}");
    assert_eq!(std::fs::read(&f).unwrap(), theirs, "the version that came back is left alone");
    // and both at once is not a request that makes sense
    assert_eq!(run(&mut e, json!({"cmd": "save", "path": p(&f), "expect_missing": true, "expect": version_now(&f)}))["ok"], false);
    assert_eq!(std::fs::read(&f).unwrap(), theirs);
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1, "no temporary file left");
}

#[test]
fn saving_over_theirs_on_purpose_still_catches_a_third_version() {
    let d = scratch();
    let f = d.path().join("three.sketchcraft");
    model_file(&f, 1);
    let (mut e, stamp) = opened(&f);
    let b = d.path().join("b.sketchcraft");
    model_file(&b, 2);
    rewrite_in_place(&f, &std::fs::read(&b).unwrap());
    let r = run(&mut e, json!({"cmd": "save", "path": p(&f), "expect": stamp}));
    let found = r["found"].as_str().unwrap().to_string();
    // the person chooses "Save over it", but before that goes through a third version lands
    let c = d.path().join("c.sketchcraft");
    model_file(&c, 3);
    let third = std::fs::read(&c).unwrap();
    rewrite_in_place(&f, &third);
    let r = run(&mut e, json!({"cmd": "save", "path": p(&f), "expect": found}));
    assert_eq!(r["conflict"], "changed", "{r}");
    assert_eq!(std::fs::read(&f).unwrap(), third);
    // with the version of the third, the overwrite goes through and writes this model
    let r = ok(&mut e, json!({"cmd": "save", "path": p(&f), "expect": r["found"].clone()}));
    assert_eq!(r["stamp"], version_now(&f));
    assert_eq!(faces_in(&f), 1, "this engine's model is in the file now");
}

#[test]
fn a_save_without_expect_works_as_before() {
    let d = scratch();
    let f = d.path().join("plain.sketchcraft");
    let mut e = engine_with(2);
    let r = ok(&mut e, json!({"cmd": "save", "path": p(&f)}));
    assert_eq!(r["path"], p(&f));
    assert_eq!(r["stamp"], version_now(&f));
    // over a file somebody else changed too: no `expect`, no check (the CLI, scripts)
    rewrite_in_place(&f, b"{}");
    ok(&mut e, json!({"cmd": "save", "path": p(&f)}));
    assert_eq!(faces_in(&f), 2);
}

#[test]
fn an_example_or_a_browser_file_has_no_stamp() {
    let d = scratch();
    let f = d.path().join("data.sketchcraft");
    model_file(&f, 1);
    let mut e = Engine::new();
    let r = ok(&mut e, json!({"cmd": "open", "data": std::fs::read_to_string(&f).unwrap()}));
    assert_eq!(r["stamp"], Value::Null, "{r}");
}

#[test]
fn only_the_version_there_now_is_saved_over() {
    let d = scratch();
    let f = d.path().join("token.sketchcraft");
    model_file(&f, 1);
    let t = version_now(&f);
    assert!(t.starts_with("v2:"), "{t}");
    let parts: Vec<&str> = t.split(':').collect();
    // anything but the version there now writes nothing, and says which version is there (the app asks the person,
    // then saves over that one on purpose): "unknown", garbage, a near miss, the first build's v1 tokens
    let before = std::fs::read(&f).unwrap();
    let mut e = engine_with(3);
    for bad in [
        String::new(),
        "unknown".into(),
        "garbage".into(),
        format!("{t}:extra"),
        format!("v3:{}", &t[3..]),
        format!("{}{}", &t[..t.len() - 1], if t.ends_with('0') { '1' } else { '0' }),
        format!("v1:{}:{}:{}:deadbeef", parts[1], parts[2], parts[3]),
    ] {
        let r = run(&mut e, json!({"cmd": "save", "path": p(&f), "expect": bad}));
        assert_eq!((r["ok"].clone(), r["conflict"].clone(), r["found"].clone()), (json!(false), json!("changed"), json!(t)), "{bad:?}: {r}");
        assert_eq!(std::fs::read(&f).unwrap(), before);
    }
    let r = run(&mut e, json!({"cmd": "save", "path": p(&d.path().join("none.sketchcraft")), "expect": "unknown"}));
    assert_eq!(r["conflict"], "missing", "{r}");
    ok(&mut e, json!({"cmd": "save", "path": p(&f), "expect": t}));
    assert_eq!(faces_in(&f), 3);
}

/// A file that can't be read (no permission, a sync client's error) is not "the version you opened", and not gone either.
#[cfg(unix)]
#[test]
fn a_file_that_cant_be_read_is_never_saved_over() {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch();
    let f = d.path().join("locked.sketchcraft");
    model_file(&f, 1);
    let (mut e, stamp) = opened(&f);
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&f).is_ok() {
        return; // running as root: every file can be read
    }
    let r = run(&mut e, json!({"cmd": "save", "path": p(&f), "expect": stamp}));
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["conflict"], Value::Null, "neither changed nor missing: unknown, {r}");
    assert!(r["error"].as_str().unwrap().contains("couldn't be read"), "{r}");
    assert_eq!(faces_in(&f), 1, "the file is as it was");
}

/// The app's own path: its commands go through `Live` (the live model file), and the refusal reaches it whole.
#[test]
fn the_refusal_reaches_the_app_through_the_live_model() {
    let d = scratch();
    let live_dir = d.path().join("live");
    std::fs::create_dir_all(&live_dir).unwrap();
    let mut live = Live::open(live_dir.join("live.sketchcraft"));
    let f = d.path().join("mine.sketchcraft");
    model_file(&f, 1);
    let r = live.exec(&json!({"cmd": "open", "path": p(&f)}));
    assert_eq!(r["ok"], true, "{r}");
    let stamp = r["stamp"].as_str().unwrap().to_string();
    assert_eq!(live.exec(&json!({"cmd": "rect", "from": [50, 0, 0], "to": [54, 4, 0]}))["ok"], true);
    model_file(&d.path().join("b.sketchcraft"), 3);
    let theirs = std::fs::read(d.path().join("b.sketchcraft")).unwrap();
    rewrite_in_place(&f, &theirs);
    let r = live.exec(&json!({"cmd": "save", "path": p(&f), "expect": stamp}));
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["conflict"], "changed", "{r}");
    assert!(r["found"].is_string(), "{r}");
    assert_eq!(std::fs::read(&f).unwrap(), theirs);
    // the model in the app is untouched by the refusal: its own two faces are still there
    assert_eq!(live.engine.model.faces.len(), 2);
    let r = live.exec(&json!({"cmd": "save", "path": p(&f), "expect": r["found"].clone()}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["stamp"], version_now(&f));
}
