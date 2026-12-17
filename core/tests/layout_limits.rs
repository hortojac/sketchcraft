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

/// Import a one-page document whose page manager is `manager`.
fn import_document(manager: &str, page: &str) -> (Value, usize, f64) {
    MANAGER.set(Some(manager.to_string()));
    let got = import(1, "", page, None);
    MANAGER.set(None);
    got
}
thread_local! { static MANAGER: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) }; }

/// Import a document of `pages` pages that all use the one page file, with `extra` in the document and a picture.
fn import(pages: usize, extra: &str, page: &str, picture: Option<&[u8]>) -> (Value, usize, f64) {
    let refs: String = (0..pages).map(|i| format!(r#"<pageRef r:id="p{i}" name="P{i}"/>"#)).collect();
    let manager = MANAGER.with_borrow(Clone::clone).unwrap_or_else(|| format!("<pageManager>{refs}</pageManager>"));
    let document = format!(r#"<document {NS}><pageInfo width="11" height="8.5"/><layerManager><layerDefinition id="L1" name="Default" shared="0" visible="1"/></layerManager>{manager}{extra}</document>"#);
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

#[test]
fn elements_inside_each_other_are_not_read_once_each() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // one long list in the innermost of many nested pages, and of many nested layer instances
    let list = format!("<layerVisibility>{}</layerVisibility>", "1,".repeat(4_000_000));
    let nested = format!("<pageManager>{}{list}{}</pageManager>", r#"<pageRef r:id="p0" name="P">"#.repeat(110), "</pageRef>".repeat(110));
    let got = import_document(&nested, &page(LINE, PLACE));
    assert!(got.2 < 10.0, "it took {:.0} s", got.2);
    assert_eq!(small("nested pages", got)["pages"], 1);
    let refs = format!("<entityList>{}</entityList>", PLACE.repeat(150_000));
    let one = r#"<layerInstance><layerDefinition l:ref="L1"/>"#;
    let nested = format!(r#"<page {NS}><layerEntityManager><entityList>{LINE}</entityList><layerInstanceManager>{}{refs}{}</layerInstanceManager></layerEntityManager></page>"#, one.repeat(110), "</layerInstance>".repeat(110));
    small("nested instances", import(1, "", &nested, None));
}

/// Two star shapes of `corners` corners each, the second turned a little, so that their sides cross all the way round.
fn stars(corners: usize) -> String {
    let star = |id: &str, turn: f64, size: f64| {
        let points: Vec<String> = (0..corners)
            .map(|i| {
                let (a, r) = ((i as f64 + turn) / corners as f64 * std::f64::consts::TAU, if i % 2 == 0 { size } else { size * 0.5 });
                format!("{:.6},{:.6}", 5.0 + a.cos() * r, 4.0 + a.sin() * r)
            })
            .collect();
        format!(r#"<e:path id="{id}"><graphicEntity shouldStroke="0" shouldFill="1" fillColor="-1"/><elements>0{},3</elements><points2f>{}</points2f></e:path>"#, ",1".repeat(corners - 1), points.join(","))
    };
    page(&(star("a", 0.0, 3.0) + &star("b", 0.5, 2.9)), r#"<entity l:ref="a"/><entity l:ref="b"/>"#)
}

#[test]
fn shapes_that_cross_without_end_are_left_out() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    for (corners, all) in [(400, true), (10_000, false), (20_000, false)] {
        let got = import(1, "", &stars(corners), None);
        assert!(got.2 < 12.0, "{corners} corners took {:.0} s", got.2);
        let said = small("stars", got);
        assert_eq!((said["ok"].clone(), said["skipped"] == 0), (json!(true), all), "{corners}: {said}");
    }
}

#[test]
fn shapes_that_touch_without_end_are_held_to_the_time() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // two combs: the teeth of one end on the side of the other, over and over, and one lies partly on the other
    let comb = |id: &str, y: f64, tip: f64, shift: f64| {
        let points: Vec<String> = (0..9_000).map(|i| format!("{:.6},{:.6}", 1.0 + shift + i as f64 * 0.001, if i % 2 == 0 { y } else { tip })).chain([format!("10,{0}", y - 1.0), format!("1,{0}", y - 1.0)]).collect();
        format!(r#"<e:path id="{id}"><graphicEntity shouldStroke="0" shouldFill="1" fillColor="-1"/><elements>0{},3</elements><points2f>{}</points2f></e:path>"#, ",1".repeat(9_001), points.join(","))
    };
    for (tip, shift) in [(5.0, 0.0), (4.0, 0.0), (5.0, 0.0005)] {
        let file = page(&(comb("a", 4.0, 5.0, 0.0) + &comb("b", 4.5, tip, shift)), r#"<entity l:ref="a"/><entity l:ref="b"/>"#);
        let got = import(1, "", &file, None);
        assert!(got.2 < 25.0, "{tip} {shift} took {:.0} s", got.2);
        small("combs", got);
    }
}

fn fill(id: &str, points: &[(f64, f64)]) -> String {
    let at: Vec<String> = points.iter().map(|(x, y)| format!("{x:.6},{y:.6}")).collect();
    format!(r#"<e:path id="{id}"><graphicEntity shouldStroke="0" shouldFill="1" fillColor="-1"/><elements>0{},3</elements><points2f>{}</points2f></e:path>"#, ",1".repeat(points.len() - 1), at.join(","))
}

#[test]
fn a_shape_with_only_its_corners_inside_another_is_held_too() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // a comb, and a zigzag with each corner in a tooth: its sides cross every gap between them
    let teeth = 4_901;
    let w = 8.0 / teeth as f64;
    let mut comb = vec![(1.0, 7.0), (1.0, 1.0)];
    for i in 0..teeth {
        let x = 1.0 + i as f64 * w;
        comb.extend([(x + w * 0.6, 1.0), (x + w * 0.6, 6.5), (x + w, 6.5), (x + w, 1.0)]);
    }
    comb.extend([(1.0 + 8.0 + w * 0.5, 1.0), (1.0 + 8.0 + w * 0.5, 7.0)]);
    for bands in [20, 300, 1_000] {
        let (left, right) = (1.0 + w * 0.3, 1.0 + (teeth - 1) as f64 * w + w * 0.3);
        let h = 5.0 / bands as f64;
        let mut zigzag = vec![(1.0, 1.2)];
        zigzag.extend((0..bands).map(|i| (if i % 2 == 0 { right } else { left }, 1.2 + (i + 1) as f64 * h * 0.9)));
        zigzag.extend((0..bands).rev().map(|i| (if i % 2 == 0 { right - w } else { left + w }, 1.2 + (i + 1) as f64 * h * 0.9 + h * 0.4)));
        let file = page(&(fill("a", &comb) + &fill("b", &zigzag)), r#"<entity l:ref="a"/><entity l:ref="b"/>"#);
        let got = import(1, "", &file, None);
        assert!(got.2 < 25.0, "{bands} bands took {:.0} s", got.2);
        small(&format!("comb and zigzag, {bands}"), got);
    }
}

#[test]
fn a_big_outline_that_touches_another_is_joined_in_time() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let square = fill("a", &[(1.0, 1.0), (9.0, 1.0), (9.0, 8.0), (1.0, 8.0)]);
    for corners in [2_000, 10_000, 19_998] {
        let mut star: Vec<(f64, f64)> = (0..corners)
            .map(|i| {
                let (a, r) = (i as f64 / corners as f64 * std::f64::consts::TAU, if i % 2 == 0 { 3.0 } else { 1.5 });
                (5.0 + a.cos() * r, 4.5 + a.sin() * r)
            })
            .collect();
        star[0] = (9.0, 4.5);
        let got = import(1, "", &page(&(square.clone() + &fill("b", &star)), r#"<entity l:ref="a"/><entity l:ref="b"/>"#), None);
        assert!(got.2 < 25.0, "{corners} corners took {:.0} s", got.2);
        let said = small(&format!("star on a side, {corners}"), got);
        assert!(corners > 2_000 || said["faces"] == 2, "{said}");
    }
}
