//! PDF output profiles and layout (#855): paper sizes and orientation per page, bleed and crop marks, bookmarks,
//! JPEG passthrough and alpha, and dimension end styles.

#[path = "pdftext/mod.rs"]
mod pdftext;

use sketchcraft::draft::{self, dims::{self, DimDraw, DimEnd}, ir::*, pdf::PdfOpts};
use sketchcraft::drafting::DimMode;
use sketchcraft::layout::PageSpec;
use sketchcraft::Engine;

fn blank_doc(sizes: &[(f64, f64)]) -> Doc {
    Doc { title: "Set".into(), lang: "en".into(), pages: sizes.iter().enumerate().map(|(i, (w, h))| {
        let mut p = Page::new(*w, *h);
        p.title = format!("Sheet {}", i + 1);
        p
    }).collect() }
}

fn rounded(v: [f64; 4]) -> [f64; 4] {
    v.map(|x| (x / PT * 10.0).round() / 10.0)
}

#[test]
fn paper_names_take_an_orientation_and_more_sizes() {
    use sketchcraft::layout::sheet_mm;
    assert_eq!(sheet_mm("a3").unwrap(), (420.0, 297.0));
    assert_eq!(sheet_mm("A3 portrait").unwrap(), (297.0, 420.0));
    assert_eq!(sheet_mm("a3-p").unwrap(), (297.0, 420.0));
    assert_eq!(sheet_mm("a3 landscape").unwrap(), (420.0, 297.0));
    assert_eq!(sheet_mm("letter portrait").unwrap(), (215.9, 279.4));
    assert_eq!(sheet_mm("legal").unwrap(), (355.6, 215.9));
    assert_eq!(sheet_mm("ANSI A").unwrap(), (279.4, 215.9));
    assert_eq!(sheet_mm("ansi e portrait").unwrap(), (863.6, 1117.6));
    assert!(sheet_mm("a9").is_err());
}

#[test]
fn each_page_of_a_set_has_its_own_paper() {
    let e = Engine::new();
    let pages = vec![
        PageSpec { title: "Plan".into(), ..Default::default() },
        PageSpec { title: "Detail".into(), paper: Some("a4 portrait".into()), ..Default::default() },
        PageSpec { title: "Poster".into(), paper: Some("a1".into()), ..Default::default() },
    ];
    let d = draft::sheet::build_with(&e.model, "a3", "Fixture", pages, false, &[], "2026-12-20", false).unwrap();
    let got: Vec<(f64, f64)> = d.pages.iter().map(|p| (p.w, p.h)).collect();
    assert_eq!(got, vec![(420.0, 297.0), (210.0, 297.0), (841.0, 594.0)]);
    let pdf = pdftext::parse(&draft::pdf::write(&d).unwrap());
    let boxes: Vec<[f64; 4]> = pdf.pages().iter().map(|p| rounded(pdf.media_box(*p))).collect();
    assert_eq!(boxes, vec![[0.0, 0.0, 420.0, 297.0], [0.0, 0.0, 210.0, 297.0], [0.0, 0.0, 841.0, 594.0]]);
}

#[test]
fn a_page_with_an_unknown_paper_is_refused() {
    let e = Engine::new();
    let pages = vec![PageSpec { paper: Some("a9".into()), ..Default::default() }];
    assert!(draft::sheet::build_with(&e.model, "a3", "Fixture", pages, false, &[], "2026-12-20", false).is_err());
}

fn moves(d: &Doc, o: &PdfOpts) -> (usize, String) {
    let bytes = draft::pdf::write_opts(d, o).unwrap();
    let pdf = pdftext::parse(&bytes);
    let p = pdf.pages()[0];
    let c = pdf.content(p);
    (c.matches(" m\n").count(), pdf.objs[&p].dict.clone())
}

#[test]
fn bleed_and_crop_marks_grow_the_paper_and_keep_the_trim() {
    let d = blank_doc(&[(210.0, 297.0)]);
    let (plain_moves, plain_dict) = moves(&d, &PdfOpts::default());
    assert!(!plain_dict.contains("/TrimBox") && !plain_dict.contains("/BleedBox"), "no boxes when there is nothing outside the page");

    // marks only: 8 mm of room all round, the trim box is the page
    let (m, dict) = moves(&d, &PdfOpts { crop_marks: true, ..Default::default() });
    assert_eq!(m - plain_moves, 8, "two rules at each of four corners");
    let pdf = pdftext::parse(&draft::pdf::write_opts(&d, &PdfOpts { crop_marks: true, ..Default::default() }).unwrap());
    let p = pdf.pages()[0];
    assert_eq!(rounded(pdf.media_box(p)), [0.0, 0.0, 226.0, 313.0]);
    assert!(dict.contains("/TrimBox [") && dict.contains("/BleedBox ["), "{dict}");
    let trim = box_of(&dict, "/TrimBox");
    assert_eq!(rounded(trim), [8.0, 8.0, 218.0, 305.0]);

    // bleed and marks: the bleed box is the trim plus the bleed, the marks start outside it
    let o = PdfOpts { bleed_mm: 3.0, crop_marks: true, bookmarks: true };
    let pdf = pdftext::parse(&draft::pdf::write_opts(&d, &o).unwrap());
    let p = pdf.pages()[0];
    assert_eq!(rounded(pdf.media_box(p)), [0.0, 0.0, 232.0, 319.0]);
    assert_eq!(rounded(box_of(&pdf.objs[&p].dict, "/TrimBox")), [11.0, 11.0, 221.0, 308.0]);
    assert_eq!(rounded(box_of(&pdf.objs[&p].dict, "/BleedBox")), [8.0, 8.0, 224.0, 311.0]);

    // bleed alone: the paper is the bleed box, no marks
    let (m, _) = moves(&d, &PdfOpts { bleed_mm: 3.0, ..Default::default() });
    assert_eq!(m, plain_moves);

    assert!(draft::pdf::write_opts(&d, &PdfOpts { bleed_mm: -1.0, ..Default::default() }).is_err());
    assert!(draft::pdf::write_opts(&d, &PdfOpts { bleed_mm: 50.0, ..Default::default() }).is_err());
}

fn box_of(dict: &str, key: &str) -> [f64; 4] {
    let i = dict.find(key).unwrap() + key.len();
    let rest = &dict[i..];
    let inner = &rest[rest.find('[').unwrap() + 1..rest.find(']').unwrap()];
    let v: Vec<f64> = inner.split_whitespace().map(|t| t.parse().unwrap()).collect();
    [v[0], v[1], v[2], v[3]]
}

#[test]
fn bookmarks_name_every_page() {
    let d = blank_doc(&[(420.0, 297.0), (297.0, 420.0), (420.0, 297.0)]);
    let pdf = pdftext::parse(&draft::pdf::write(&d).unwrap());
    let cat = pdf.objs.values().find(|o| o.dict.contains("/Type /Catalog")).unwrap();
    assert!(cat.dict.contains("/Outlines ") && cat.dict.contains("/PageMode /UseOutlines"), "{}", cat.dict);
    let root = pdf.objs.values().find(|o| o.dict.contains("/Type /Outlines")).expect("an outline");
    assert!(root.dict.contains("/Count 3"), "{}", root.dict);
    let items: Vec<&str> = pdf.objs.values().filter(|o| o.dict.contains("/Title") && o.dict.contains("/Dest [")).map(|o| o.dict.as_str()).collect();
    assert_eq!(items.len(), 3);
    assert!(items.iter().all(|i| i.contains("/Fit")));
    // the titles are the pages' own
    let all: String = items.concat();
    assert!(all.contains("Sheet 1") && all.contains("Sheet 3"), "{all}");

    // off: no outline
    let off = pdftext::parse(&draft::pdf::write_opts(&d, &PdfOpts { bookmarks: false, ..Default::default() }).unwrap());
    assert!(!off.objs.values().any(|o| o.dict.contains("/Type /Outlines")));
}

fn picture_doc(im: ImagePrim) -> Doc {
    let mut d = blank_doc(&[(100.0, 100.0)]);
    d.pages[0].items.push(Prim::Image(im));
    d
}

fn rgb_gradient() -> image::RgbImage {
    image::RgbImage::from_fn(16, 16, |x, y| image::Rgb([(x * 16) as u8, (y * 16) as u8, 128]))
}

#[test]
fn a_jpeg_is_embedded_as_it_came() {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80).encode_image(&rgb_gradient()).unwrap();
    let im = ImagePrim::from_jpeg(jpeg.clone(), [10.0, 10.0, 50.0, 50.0]).unwrap();
    assert!(im.jpeg.is_some());
    let pdf = pdftext::parse(&draft::pdf::write(&picture_doc(im)).unwrap());
    let img = pdf.objs.values().find(|o| o.dict.contains("/Subtype /Image")).expect("an image");
    assert!(img.dict.contains("/DCTDecode") && img.dict.contains("/DeviceRGB"), "{}", img.dict);
    assert!(!img.dict.contains("/FlateDecode"));
    assert_eq!(img.stream.as_deref(), Some(&jpeg[..]), "the same bytes, no second lossy pass");

    // a picture that isn't a JPEG still goes in as flate-coded pixels
    let flat = pdftext::parse(&draft::pdf::write(&picture_doc(ImagePrim::new(rgb_gradient(), [0.0, 0.0, 10.0, 10.0]))).unwrap());
    let img = flat.objs.values().find(|o| o.dict.contains("/Subtype /Image")).unwrap();
    assert!(img.dict.contains("/FlateDecode") && !img.dict.contains("/SMask"));
}

#[test]
fn a_picture_with_opacity_gets_a_soft_mask() {
    let rgba = image::RgbaImage::from_fn(8, 8, |x, y| image::Rgba([200, 30, 30, if x < 4 { 255 } else { (y * 30) as u8 }]));
    let im = ImagePrim::from_rgba(&rgba, [0.0, 0.0, 20.0, 20.0]);
    assert!(im.alpha.is_some());
    let pdf = pdftext::parse(&draft::pdf::write(&picture_doc(im)).unwrap());
    let imgs: Vec<_> = pdf.objs.values().filter(|o| o.dict.contains("/Subtype /Image")).collect();
    assert_eq!(imgs.len(), 2, "the picture and its mask");
    assert!(imgs.iter().any(|o| o.dict.contains("/SMask ")));
    assert!(imgs.iter().any(|o| o.dict.contains("/DeviceGray")));
    // an opaque RGBA has no mask
    let opaque = image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]));
    assert!(ImagePrim::from_rgba(&opaque, [0.0; 4]).alpha.is_none());
}

fn dim(end: DimEnd) -> Vec<Prim> {
    let d = DimDraw { pts: vec![Some([20.0, 50.0]), Some([120.0, 50.0])], last: vec![[20.0, 50.0], [120.0, 50.0]], spans: vec![(0, 1, Some(5.0))], mode: DimMode::Horizontal, offset_mm: 8.0, text_override: None, units: "m".into(), end, radius_mm: 0.0 };
    let mut cv = Cv::new(200.0);
    dims::draw(&mut cv, &Pens::new(false), &d);
    cv.out
}

fn count(items: &[Prim], f: impl Fn(&PathPrim) -> bool) -> usize {
    items.iter().filter(|p| matches!(p, Prim::Path(x) if f(x))).count()
}

#[test]
fn a_dimension_ends_in_the_style_it_names() {
    assert_eq!(DimEnd::parse(None), DimEnd::Tick);
    assert_eq!(DimEnd::parse(Some("Arrow")), DimEnd::Arrow);
    assert_eq!(DimEnd::parse(Some("oblique")), DimEnd::Slash);
    assert_eq!(DimEnd::parse(Some("whatever")), DimEnd::Tick);
    let filled = |p: &PathPrim| p.fill.is_some();
    let tick = dim(DimEnd::Tick);
    let none = dim(DimEnd::None);
    let arrow = dim(DimEnd::Arrow);
    let dot = dim(DimEnd::Dot);
    let slash = dim(DimEnd::Slash);
    assert_eq!(count(&tick, filled), 0);
    // two more strokes than a dimension with no ends (one tick at each end)
    assert_eq!(count(&tick, |_| true), count(&none, |_| true) + 2);
    assert_eq!(count(&slash, |_| true), count(&none, |_| true) + 2);
    assert_ne!(format!("{:?}", tick), format!("{:?}", slash), "a slash is steeper than the 45 degree tick");
    // arrowheads and dots are filled shapes, one at each end
    assert_eq!(count(&arrow, filled), 2);
    assert_eq!(count(&dot, filled), 2);
    assert_eq!(count(&none, filled), 0);
    // the arrowhead is a triangle with its tip on the extension line (3 points, closed)
    let tri = arrow.iter().find_map(|p| match p { Prim::Path(x) if x.fill.is_some() => Some(x), _ => None }).unwrap();
    assert_eq!(tri.segs.iter().filter(|s| matches!(s, Seg::L(_))).count(), 2);
    // and every style still writes a PDF
    for e in [DimEnd::Tick, DimEnd::Arrow, DimEnd::Dot, DimEnd::Slash, DimEnd::None] {
        let mut d = blank_doc(&[(200.0, 200.0)]);
        d.pages[0].items = dim(e);
        draft::pdf::write(&d).unwrap();
    }
}

fn ok(e: &mut Engine, v: serde_json::Value) -> serde_json::Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

/// Saved sheets of different papers export as one PDF (each keeps its size and orientation), with bookmarks, bleed
/// and marks asked for in the export command; a dimension's `style` is its end style.
#[test]
fn export_sheets_keeps_each_sheets_paper_and_takes_the_print_options() {
    use serde_json::json;
    let mut e = Engine::new();
    ok(&mut e, json!({"cmd": "wall", "points": [[0, 0, 0], [4, 0, 0], [4, 3, 0], [0, 3, 0]], "closed": true, "height": 2.5}));
    ok(&mut e, json!({"cmd": "rect", "from": [10, 10, 0], "to": [14, 13, 0]}));
    let a = ok(&mut e, json!({"cmd": "sheet_add", "name": "Plan", "paper": "a3"}))["sheet"].clone();
    ok(&mut e, json!({"cmd": "sheet_add", "name": "Detail", "paper": "a4 portrait"}));
    ok(&mut e, json!({"cmd": "sheet_add", "name": "Odd", "paper": {"w_mm": 500, "h_mm": 300, "name": "Custom"}}));
    ok(&mut e, json!({"cmd": "viewport_add", "sheet": a, "view": {"type": "plan", "cut_z": 1.2, "floor_z": 0.0}, "scale": "1:50", "rect_mm": [15, 15, 250, 180]}));
    let r = ok(&mut e, json!({"cmd": "sheet_dim", "sheet": a, "anchors": [{"point": [10, 10, 0]}, {"point": [14, 10, 0]}], "mode": "horizontal", "style": "arrow"}));
    assert!(r["dimension"].is_u64(), "{r}");
    let dir = std::env::temp_dir().join(format!("sc-pdfprof-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("set.pdf");
    let r = ok(&mut e, json!({"cmd": "export_sheets", "path": path.to_str().unwrap(), "bleed_mm": 3, "crop_marks": true}));
    assert_eq!(r["pages"], 3, "{r}");
    let pdf = pdftext::parse(&std::fs::read(&path).unwrap());
    let boxes: Vec<[f64; 4]> = pdf.pages().iter().map(|p| rounded(pdf.media_box(*p))).collect();
    // trim size plus 3 mm bleed plus 8 mm of marks on each side
    assert_eq!(boxes, vec![[0.0, 0.0, 442.0, 319.0], [0.0, 0.0, 232.0, 319.0], [0.0, 0.0, 522.0, 322.0]]);
    assert!(pdf.objs.values().any(|o| o.dict.contains("/Type /Outlines")));
    // a bleed beyond the limit is refused
    let r = e.exec_json(&json!({"cmd": "export_sheets", "path": path.to_str().unwrap(), "bleed_mm": 99}).to_string());
    assert_eq!(r["ok"], false, "{r}");
    // and a PDF with none of it is the same one as before
    ok(&mut e, json!({"cmd": "export_sheets", "path": path.to_str().unwrap(), "bookmarks": false}));
    let plain = pdftext::parse(&std::fs::read(&path).unwrap());
    assert!(!plain.objs.values().any(|o| o.dict.contains("/Type /Outlines")));
    assert_eq!(rounded(plain.media_box(plain.pages()[1])), [0.0, 0.0, 210.0, 297.0]);
    std::fs::remove_dir_all(&dir).ok();
}
