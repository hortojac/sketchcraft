//! Save as plugin (#786): pack_plugin makes a plugin's .zip from its files, and what it makes installs.
use serde_json::{json, Value};
use sketchcraft::Engine;

fn run(e: &mut Engine, v: Value) -> Value {
    e.exec_json(&v.to_string())
}

#[test]
fn what_pack_plugin_makes_installs_and_what_would_not_install_is_refused() {
    let home = std::env::temp_dir().join(format!("sc-plugin-pack-{}", std::process::id()));
    std::fs::remove_dir_all(&home).ok();
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("SKETCHCRAFT_DOC", home.join("live.sketchcraft"));
    let mut e = Engine::new();
    let manifest = json!({"name": "Spiral stair", "version": "1.0.0", "author": "Sam", "commands": [{"id": "run", "label": "Spiral stair"}]}).to_string();
    let files = json!({"plugin.json": manifest, "main.js": "sketchcraft.command('run', async () => {}); // é"});

    // as base64, for install_plugin; nothing is installed by packing
    let r = run(&mut e, json!({"cmd": "pack_plugin", "files": files}));
    assert_eq!(r["ok"], true, "{r}");
    assert!(run(&mut e, json!({"cmd": "plugins"}))["plugins"].as_array().unwrap().iter().all(|p| p["id"] != "spiral-stair"));
    let r = run(&mut e, json!({"cmd": "install_plugin", "data": r["data"]}));
    assert_eq!((&r["ok"], &r["id"]), (&json!(true), &json!("spiral-stair")), "{r}");
    let list = run(&mut e, json!({"cmd": "plugins"}));
    let p = list["plugins"].as_array().unwrap().iter().find(|p| p["id"] == "spiral-stair").expect("listed");
    assert_eq!((&p["version"], &p["code"]), (&json!("1.0.0"), &files["main.js"]));

    // as a file (packing it again is fine although it is installed)
    let out = home.join("stair.zip");
    let r = run(&mut e, json!({"cmd": "pack_plugin", "files": files, "path": out}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(std::fs::read(&out).unwrap().len() as u64, r["bytes"].as_u64().unwrap());
    assert!(sketchcraft::plugcheck::check(&std::fs::read(&out).unwrap(), None, &[]).main.is_some());

    // a Ruby one
    let ruby = json!({"plugin.json": json!({"name": "Louvre", "ruby": true, "entry": ["script.rb"], "commands": []}).to_string(), "script.rb": "puts 1"});
    assert_eq!(run(&mut e, json!({"cmd": "pack_plugin", "files": ruby}))["ok"], true);

    // what an install would refuse, and then no file is written
    let no = home.join("no.zip");
    for (files, says) in [
        (json!({"main.js": "1"}), "no plugin.json"),
        (json!({"plugin.json": manifest}), "no main.js"),
        (json!({"plugin.json": "{", "main.js": "1"}), "valid JSON"),
        (json!({"plugin.json": json!({"name": "日本", "commands": []}).to_string(), "main.js": "1"}), "pick another name"),
        (json!({"plugin.json": manifest, "main.js": "1", "../x.js": "1"}), "unsafe file name"),
    ] {
        let r = run(&mut e, json!({"cmd": "pack_plugin", "files": files, "path": no}));
        assert_eq!(r["ok"], false, "{r}");
        assert!(r["error"].as_str().unwrap().contains(says), "{says}: {r}");
        assert!(!no.exists());
    }
    std::fs::remove_dir_all(&home).ok();
}
