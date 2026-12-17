//! LayOut files made to use up memory or time (the 0.3.22 security round): each is small on disk, and must be refused
//! or come in holding little. What is held is counted, not guessed from the process.

use serde_json::{json, Value};
use sketchcraft::commands::Engine;
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

struct Count;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
fn up(n: usize) {
    let live = LIVE.fetch_add(n, Relaxed) + n;
    PEAK.fetch_max(live, Relaxed);
}
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        // a broken limit stops the test here, not the machine it runs on
        if LIVE.load(Relaxed) + l.size() > 2 << 30 {
            return std::ptr::null_mut();
        }
        up(l.size());
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        System.dealloc(p, l)
    }
}
#[global_allocator]
static COUNT: Count = Count;
/// one at a time: they share the counter
static ONE: Mutex<()> = Mutex::new(());

const NS: &str = r#"xmlns:l="l" xmlns:r="r" xmlns:e="e""#;
const LINE: &str = r#"<e:path id="a"><elements>0,1</elements><points2f>1,1,2,2</points2f></e:path>"#;
const PLACE: &str = r#"<entity l:ref="a"/>"#;

/// Import a document of `pages` pages that all use the one page file, with `extra` in the document and a picture.
fn import(pages: usize, extra: &str, page: &str, picture: Option<&[u8]>) -> (Value, usize, f64) {
    let refs: String = (0..pages).map(|i| format!(r#"<pageRef r:id="p{i}" name="P{i}"/>"#)).collect();
    let document = format!(r#"<document {NS}><pageInfo width="11" height="8.5"/><layerManager><layerDefinition id="L1" name="Default" shared="0" visible="1"/></layerManager><pageManager>{refs}</pageManager>{extra}</document>"#);
    let targets: String = (0..pages).map(|i| format!(r#"<pageFileReference r:id="p{i}" internalTarget="pages/p.xml"/>"#)).collect();
    let references = format!(r#"<references {NS}>{targets}<imageFileReference r:id="i1" internalTarget="ref/i.png"/></references>"#);
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in [("document.xml", document.as_bytes()), ("references.xml", references.as_bytes()), ("pages/p.xml", page.as_bytes()), ("ref/i.png", picture.unwrap_or(b"none"))] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    let file = std::env::temp_dir().join(format!("sketchcraft-layout-limits-{}.layout", std::process::id()));
    std::fs::write(&file, zip.finish().unwrap().into_inner()).unwrap();
    let mut e = Engine::default();
    let (held, start) = (LIVE.load(Relaxed), std::time::Instant::now());
    PEAK.store(held, Relaxed);
    let said = e.exec_json(&json!({"cmd": "import_layout", "path": file}).to_string());
    std::fs::remove_file(&file).ok();
    (said, (PEAK.load(Relaxed) - held) >> 20, start.elapsed().as_secs_f64())
}

fn page(entities: &str, placed: &str) -> String {
    format!(r#"<page {NS}><layerEntityManager><entityList>{entities}</entityList><layerInstanceManager><layerInstance><layerDefinition l:ref="L1"/><entityList>{placed}</entityList></layerInstance></layerInstanceManager></layerEntityManager></page>"#)
}

fn small(what: &str, (said, mb, seconds): (Value, usize, f64)) -> Value {
    let text = said.to_string();
    println!("{what}: {mb} MB, {seconds:.1} s, {}", text.chars().take(160).collect::<String>());
    assert!(mb < 500, "{what} held {mb} MB");
    assert!(seconds < 60.0, "{what} took {seconds:.0} s");
    said
}

#[test]
fn an_element_inside_many_others_is_held_once() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let groups: String = (0..100).map(|i| format!(r#"<group id="g{i}">"#)).collect();
    let big = LINE.replace("id=\"a\"", &format!("id=\"a\" x=\"{}\"", "A".repeat(20 << 20)));
    let said = small("nested", import(1, "", &page(&format!("{groups}{big}{}", "</group>".repeat(100)), PLACE), None));
    assert_eq!(said["edges"], 1, "{said}");
}

#[test]
fn many_pages_take_the_memory_of_one() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let full = page(LINE, PLACE).replace("</page>", &("<a/>".repeat(900_000) + "</page>"));
    small("pages", import(60, "", &full, None));
    let said = small("pages, fewer", import(8, "", &full, None));
    assert_eq!(said["pages"], 8, "{said}");
}

#[test]
fn short_attributes_count_too() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let many = format!("<a{}/>", " b=''".repeat(12_000_000));
    let said = small("attributes", import(1, "", &page(&many, ""), None));
    assert_eq!(said["ok"], false);
}

#[test]
fn a_picture_placed_many_times_is_held_once() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut n = 1u32;
    let noise = image::RgbImage::from_fn(836, 836, |_, _| {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        image::Rgb([(n >> 8) as u8, (n >> 16) as u8, (n >> 24) as u8])
    });
    let mut png = std::io::Cursor::new(Vec::new());
    noise.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let placed: String = (0..2000).map(|i| format!(r#"<entity l:ref="a{i}"/>"#)).collect();
    let each: String = (0..2000).map(|i| format!(r#"<e:image id="a{i}"><imageFileReference r:id="i1"/><rectangleBase x="{}" y="1" width="2" height="2"/></e:image>"#, i * 3)).collect();
    let said = small("pictures", import(1, "", &page(&each, &placed), Some(png.get_ref())));
    assert_eq!(said["images"], 2000, "{said}");
}

#[test]
fn text_is_counted_for_the_page_as_well() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let text = format!(r#"<e:rtfText id="a"><rtfTextRep>{}</rtfTextRep><rectangleBase x="1" y="1" width="2" height="2"/></e:rtfText>"#, "word\\par ".repeat(150_000));
    let got = import(1, "", &page(&text, &PLACE.repeat(2000)), None);
    assert!(got.2 < 10.0, "it took {:.0} s", got.2);
    assert_eq!(small("text", got)["ok"], true);
}

#[test]
fn automatic_text_cannot_grow_without_end() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let value = format!(r#"<autoTextManager><autoTextDefinition name="m" type="3" textValue="{}"/></autoTextManager>"#, "B".repeat(100_000));
    let text = format!(r#"<e:rtfText id="a"><rtfTextRep>{}</rtfTextRep><rectangleBase x="1" y="1" width="2" height="2"/></e:rtfText>"#, "&lt;m&gt;".repeat(100_000));
    small("automatic text", import(1, &value, &page(&text, PLACE), None));
}

#[test]
fn a_long_name_used_many_times_is_kept_short() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let group = format!(r#"<group id="a" name="{}">{}</group>"#, "N".repeat(1 << 20), LINE.replace("id=\"a\"", ""));
    let said = small("names", import(1, "", &page(&group, &PLACE.repeat(20_000)), None));
    assert_eq!(said["ok"], true, "{said}");
}

#[test]
fn a_big_drawing_comes_in_quickly() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let points: Vec<String> = (0..40_000).map(|i| format!("{:.3},{:.3}", (i % 200) as f64 * 0.05, (i / 200) as f64 * 0.04 + (i % 2) as f64 * 0.01)).collect();
    let path = format!(r#"<e:path id="a"><elements>0{}</elements><points2f>{}</points2f></e:path>"#, ",1".repeat(39_999), points.join(","));
    let got = import(1, "", &page(&path, PLACE), None);
    assert!(got.2 < 20.0, "40,000 lines took {:.0} s", got.2);
    let said = small("lines", got);
    assert!(said["edges"].as_u64().unwrap() > 39_000, "{said}");

    let fills: String = (0..20_000).map(|i| format!(r#"<e:path id="f{i}"><graphicEntity shouldStroke="0" shouldFill="1" fillColor="-1"/><elements>0,1,1,3</elements><points2f>{0},{1},{2},{1},{2},{3}</points2f></e:path>"#, (i % 200) as f64 * 0.1, (i / 200) as f64 * 0.1, (i % 200) as f64 * 0.1 + 0.05, (i / 200) as f64 * 0.1 + 0.05)).collect();
    let placed: String = (0..20_000).map(|i| format!(r#"<entity l:ref="f{i}"/>"#)).collect();
    let got = import(1, "", &page(&fills, &placed), None);
    assert!(got.2 < 20.0, "20,000 fills took {:.0} s", got.2);
    assert_eq!(small("fills", got)["faces"], 20_000);
}

#[test]
fn placing_one_element_without_end_is_refused() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let said = small("placements", import(1, "", &page(LINE, &PLACE.repeat(600_000)), None));
    assert_eq!(said["ok"], false);
    assert!(said["error"].as_str().unwrap().contains("too many entities"), "{said}");
}
