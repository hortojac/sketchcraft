//! 0.3.24 security round 1: the program's own hidden side files are never written through a link planted by a
//! hostile folder (an unzipped archive, a cloned repo, a shared drive).
#![cfg(unix)]
use sketchcraft::live::Live;
use std::os::unix::fs::symlink;

fn dir(n: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sc-hardening-0324-{n}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// `.<model>.aside.json` is a link to a file the person owns. Opening an unreadable model sets a copy aside and writes
/// the index: the link is replaced, its target survives.
#[test]
fn opening_an_unreadable_model_does_not_write_the_index_through_a_link() {
    let d = dir("index");
    let victim = d.join("victim.txt");
    std::fs::write(&victim, "IMPORTANT: do not lose me\n").unwrap();
    let doc = d.join("evil.sketchcraft");
    std::fs::write(&doc, "this is not a model").unwrap();
    symlink(&victim, d.join(".evil.sketchcraft.aside.json")).unwrap();
    let _live = Live::open(doc);
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "IMPORTANT: do not lose me\n");
    std::fs::remove_dir_all(&d).ok();
}

/// The legacy (pre-#870) index name as a link is not renamed onto the new name, and the dangling link at the new name is not written through.
#[test]
fn the_legacy_index_link_and_a_dangling_new_name_link_are_not_followed() {
    let d = dir("legacy");
    let outside = d.join("outside.txt");
    let arr = d.join("arr.json");
    std::fs::write(&arr, r#"["plan.unsaved-1700000000.sketchcraft"]"#).unwrap();
    symlink(&arr, d.join(".plan.aside.json")).unwrap();
    symlink(&outside, d.join(".plan.sketchcraft.aside.json")).unwrap();
    let doc = d.join("plan.sketchcraft");
    assert_eq!(sketchcraft::backups::read_index_checked(&doc), Some(vec![]));
    sketchcraft::backups::write_index(&doc, &["plan.damaged-1.sketchcraft".to_string()]);
    assert!(!std::fs::symlink_metadata(&outside).is_ok(), "the dangling target was not created");
    assert_eq!(std::fs::read_to_string(&arr).unwrap(), r#"["plan.unsaved-1700000000.sketchcraft"]"#);
    std::fs::remove_dir_all(&d).ok();
}

/// Security round 2: a FIFO at the index name (a tar can carry one) reads as no index, rather than waiting forever
/// for a writer on every backup.
#[test]
fn a_fifo_at_the_index_name_is_not_waited_on() {
    let d = dir("fifo");
    let doc = d.join("plan.sketchcraft");
    let name = sketchcraft::backups::index_path(&doc);
    assert!(std::process::Command::new("mkfifo").arg(&name).status().unwrap().success());
    let (tx, rx) = std::sync::mpsc::channel();
    let doc2 = doc.clone();
    std::thread::spawn(move || tx.send(sketchcraft::backups::read_index_checked(&doc2)).ok());
    let r = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("reading the index waited on the FIFO");
    assert_eq!(r, Some(vec![]));
    std::fs::remove_dir_all(&d).ok();
}
