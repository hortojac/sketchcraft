//! The drawing typeface: Inter (SIL OFL 1.1, see `assets/fonts/OFL-Inter.txt`), regular and
//! semibold, Latin, Latin Extended, Cyrillic and Greek, with Noto Sans fallbacks for Arabic,
//! Hebrew, Thai, Devanagari, Han and Hangul (#46). They're embedded as WOFF (small),
//! unpacked once to plain TrueType, measured with `skrifa`, and subset into the PDF
//! with `subsetter`. Text outside all of those draws as the font's "missing" box. There is
//! no shaping or bidi: characters are placed left to right in their nominal forms.

use std::io::Read;
use std::sync::OnceLock;
use skrifa::charmap::Charmap;
use skrifa::instance::{LocationRef, Size};
use skrifa::metrics::{GlyphMetrics, Metrics};
use skrifa::{FontRef, GlyphId as Gid, MetadataProvider};

/// Which weight a bundled face serves. `Any` faces (the Noto fallbacks) have one weight and
/// stand in for both regular and semibold text.
#[derive(Clone, Copy, PartialEq)]
enum Weight {
    Regular,
    Bold,
    Any,
}

/// How many bundled faces there are (faces are indexed `0..NFACES`).
pub const NFACES: usize = 19;

/// (name, WOFF, weight). The first four are Inter's Latin faces and keep their indices (the
/// drawings and PDFs refer to faces by index). The rest are looked up, in this order, only
/// for characters the Latin faces lack (#46): Inter's Cyrillic and Greek, then Noto Sans
/// (SIL OFL 1.1, `assets/fonts/OFL-Noto.txt`) for Arabic, Hebrew, Thai, Devanagari, and
/// subsets of Han (GB 2312 level 1 + kana + CJK punctuation), Kanji (JIS X 0208 kanji the
/// first lacks) and Hangul (KS X 1001).
const FACE_TABLE: [(&str, &[u8], Weight); NFACES] = [
    ("Inter-Regular", include_bytes!("../../assets/fonts/inter-latin-400-normal.woff"), Weight::Regular),
    ("Inter-Regular-Ext", include_bytes!("../../assets/fonts/inter-latin-ext-400-normal.woff"), Weight::Regular),
    ("Inter-SemiBold", include_bytes!("../../assets/fonts/inter-latin-600-normal.woff"), Weight::Bold),
    ("Inter-SemiBold-Ext", include_bytes!("../../assets/fonts/inter-latin-ext-600-normal.woff"), Weight::Bold),
    ("Inter-Cyrillic", include_bytes!("../../assets/fonts/inter-cyrillic-400-normal.woff"), Weight::Regular),
    ("Inter-CyrillicExt", include_bytes!("../../assets/fonts/inter-cyrillic-ext-400-normal.woff"), Weight::Regular),
    ("Inter-Greek", include_bytes!("../../assets/fonts/inter-greek-400-normal.woff"), Weight::Regular),
    ("Inter-GreekExt", include_bytes!("../../assets/fonts/inter-greek-ext-400-normal.woff"), Weight::Regular),
    ("Inter-SemiBold-Cyrillic", include_bytes!("../../assets/fonts/inter-cyrillic-600-normal.woff"), Weight::Bold),
    ("Inter-SemiBold-CyrillicExt", include_bytes!("../../assets/fonts/inter-cyrillic-ext-600-normal.woff"), Weight::Bold),
    ("Inter-SemiBold-Greek", include_bytes!("../../assets/fonts/inter-greek-600-normal.woff"), Weight::Bold),
    ("Inter-SemiBold-GreekExt", include_bytes!("../../assets/fonts/inter-greek-ext-600-normal.woff"), Weight::Bold),
    ("NotoSansArabic", include_bytes!("../../assets/fonts/noto-sans-arabic-400.woff"), Weight::Any),
    ("NotoSansHebrew", include_bytes!("../../assets/fonts/noto-sans-hebrew-400.woff"), Weight::Any),
    ("NotoSansThai", include_bytes!("../../assets/fonts/noto-sans-thai-400.woff"), Weight::Any),
    ("NotoSansDevanagari", include_bytes!("../../assets/fonts/noto-sans-devanagari-400.woff"), Weight::Any),
    ("NotoSansHan", include_bytes!("../../assets/fonts/noto-sans-han-subset-400.woff"), Weight::Any),
    ("NotoSansKanji", include_bytes!("../../assets/fonts/noto-sans-kanji-subset-400.woff"), Weight::Any),
    ("NotoSansHangul", include_bytes!("../../assets/fonts/noto-sans-hangul-subset-400.woff"), Weight::Any),
];

/// Whether face `i` is one of Inter's semibold faces (for the PDF's stem width).
pub fn is_bold_face(i: usize) -> bool {
    FACE_TABLE[i].2 == Weight::Bold
}

pub struct Face {
    pub charmap: Charmap<'static>,
    pub metrics: GlyphMetrics<'static>,
    pub font: FontRef<'static>,
    pub upem: f32,
}

pub struct Fonts {
    pub data: Vec<&'static [u8]>,
    pub faces: Vec<Face>,
}

impl Face {
    /// The font's own measures, in 1/1000 em: ascender, descender, cap height, and the glyph bounding box.
    pub fn measures(&self) -> (f32, f32, f32, [f32; 4]) {
        let m = Metrics::new(&self.font, Size::unscaled(), LocationRef::default());
        let k = 1000.0 / self.upem;
        let b = m.bounds.map_or([0.0; 4], |b| [b.x_min * k, b.y_min * k, b.x_max * k, b.y_max * k]);
        (m.ascent * k, m.descent * k, m.cap_height.unwrap_or(0.7 * self.upem) * k, b)
    }
}

/// WOFF 1 to a plain sfnt (TrueType) file.
fn unwoff(w: &[u8]) -> Option<Vec<u8>> {
    let be32 = |i: usize| w.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let be16 = |i: usize| w.get(i..i + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize);
    if w.get(0..4)? != b"wOFF" {
        return None;
    }
    let flavor = be32(4)?;
    let n = be16(12)?;
    let mut tables = Vec::new();
    for i in 0..n {
        let e = 44 + i * 20;
        let tag = w.get(e..e + 4)?;
        let (off, comp, orig, sum) = (be32(e + 4)?, be32(e + 8)?, be32(e + 12)?, be32(e + 16)?);
        let raw = w.get(off..off + comp)?;
        let data = if comp < orig {
            let mut v = Vec::with_capacity(orig);
            flate2::read::ZlibDecoder::new(raw).read_to_end(&mut v).ok()?;
            v
        } else {
            raw.to_vec()
        };
        tables.push((tag.to_vec(), sum, data));
    }
    let mut out = Vec::new();
    out.extend((flavor as u32).to_be_bytes());
    out.extend((n as u16).to_be_bytes());
    let mut sr = 1usize;
    let mut es = 0u16;
    while sr * 2 <= n {
        sr *= 2;
        es += 1;
    }
    out.extend(((sr * 16) as u16).to_be_bytes());
    out.extend(es.to_be_bytes());
    out.extend(((n * 16 - sr * 16) as u16).to_be_bytes());
    let mut off = 12 + n * 16;
    for (tag, sum, data) in &tables {
        out.extend(tag);
        out.extend((*sum as u32).to_be_bytes());
        out.extend((off as u32).to_be_bytes());
        out.extend((data.len() as u32).to_be_bytes());
        off += data.len().div_ceil(4) * 4;
    }
    for (_, _, data) in &tables {
        out.extend(data);
        out.resize(out.len().div_ceil(4) * 4, 0);
    }
    Some(out)
}

pub fn fonts() -> &'static Fonts {
    static F: OnceLock<Fonts> = OnceLock::new();
    F.get_or_init(|| {
        let data: Vec<&'static [u8]> = FACE_TABLE.iter().map(|(_, w, _)| &*Box::leak(unwoff(w).expect("the bundled font unpacks").into_boxed_slice())).collect();
        let faces = data
            .iter()
            .map(|d| {
                let font = FontRef::new(d).expect("the bundled font parses");
                let upem = Metrics::new(&font, Size::unscaled(), LocationRef::default()).units_per_em as f32;
                Face { charmap: font.charmap(), metrics: font.glyph_metrics(Size::unscaled(), LocationRef::default()), upem, font }
            })
            .collect();
        Fonts { data, faces }
    })
}

pub fn name(i: usize) -> &'static str {
    FACE_TABLE[i].0
}

/// Which bundled face draws `c`, and its glyph there. The faces of the wanted weight come
/// first (Latin, then Cyrillic and Greek), so Latin text is unchanged; then the
/// single-weight fallbacks. A character none has is the Latin face's glyph 0 (the "missing" box).
pub fn glyph(c: char, bold: bool) -> (usize, u16) {
    let f = fonts();
    let want = if bold { Weight::Bold } else { Weight::Regular };
    for pass in [want, Weight::Any] {
        for (i, (_, _, w)) in FACE_TABLE.iter().enumerate() {
            if *w != pass {
                continue;
            }
            if let Some(g) = f.faces[i].charmap.map(c) {
                if g.to_u32() != 0 {
                    return (i, g.to_u32() as u16);
                }
            }
        }
    }
    (if bold { 2 } else { 0 }, 0)
}

/// The advance of one glyph in 1/1000 em.
pub fn advance_1000(face: usize, g: u16) -> f64 {
    let f = &fonts().faces[face];
    f.metrics.advance_width(Gid::new(g as u32)).unwrap_or(0.0) as f64 * 1000.0 / f.upem as f64
}

/// The width of `s` at `size` (any unit: the result is in it).
pub fn width(s: &str, size: f64, bold: bool) -> f64 {
    s.chars()
        .map(|c| {
            let (f, g) = glyph(c, bold);
            advance_1000(f, g)
        })
        .sum::<f64>()
        * size
        / 1000.0
}

/// `s` split into runs of one face each: (face, glyphs with their characters).
pub fn runs(s: &str, bold: bool) -> Vec<(usize, Vec<(u16, char)>)> {
    let mut out: Vec<(usize, Vec<(u16, char)>)> = Vec::new();
    for c in s.chars() {
        let (f, g) = glyph(c, bold);
        match out.last_mut() {
            Some((lf, v)) if *lf == f => v.push((g, c)),
            _ => out.push((f, vec![(g, c)])),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The glyph's outline as a coverage fingerprint (its drawn contour points).
    fn shape(c: char) -> Vec<(i32, i32)> {
        use skrifa::outline::{DrawSettings, OutlinePen};
        use skrifa::MetadataProvider;
        struct P(Vec<(i32, i32)>);
        impl OutlinePen for P {
            fn move_to(&mut self, x: f32, y: f32) {
                self.0.push((x as i32, y as i32));
            }
            fn line_to(&mut self, x: f32, y: f32) {
                self.0.push((x as i32, y as i32));
            }
            fn quad_to(&mut self, _: f32, _: f32, x: f32, y: f32) {
                self.0.push((x as i32, y as i32));
            }
            fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, x: f32, y: f32) {
                self.0.push((x as i32, y as i32));
            }
            fn close(&mut self) {}
        }
        let (face, g) = glyph(c, false);
        let mut p = P(Vec::new());
        let f = &fonts().faces[face];
        if let Some(o) = f.font.outline_glyphs().get(skrifa::GlyphId::new(g as u32)) {
            let _ = o.draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut p);
        }
        p.0
    }

    #[test]
    fn non_latin_scripts_get_real_distinct_glyphs() {
        for s in ["中文字体", "日本語かな", "한국어", "Привет", "Ωμέγα", "שלום", "สวัสดี", "नमस्ते", "مرحبا"] {
            let mut shapes = Vec::new();
            for c in s.chars() {
                assert_ne!(glyph(c, false).1, 0, "{c:?} in {s} is the missing box");
                assert_ne!(glyph(c, true).1, 0, "{c:?} in {s} (bold) is the missing box");
                let sh = shape(c);
                assert!(!sh.is_empty(), "{c:?} has no outline");
                shapes.push(sh);
            }
            let tofu = shape('\u{10FFFF}');
            assert!(shapes.iter().all(|sh| *sh != tofu), "{s} drew the missing box");
            // different characters, different outlines
            let mut uniq = shapes.clone();
            uniq.sort();
            uniq.dedup();
            let chars: std::collections::HashSet<char> = s.chars().collect();
            assert_eq!(uniq.len(), chars.len(), "{s}: distinct characters share an outline");
            assert!(width(s, 10.0, false) > 0.0);
        }
    }

    #[test]
    fn latin_still_uses_inter() {
        assert_eq!(glyph('A', false).0, 0);
        assert_eq!(glyph('A', true).0, 2);
        assert_eq!(glyph('é', false).0, 0);
        assert_eq!(glyph('ž', false).0, 1);
        assert_eq!(glyph('ž', true).0, 3);
        // unmapped characters stay the Latin face's missing box
        assert_eq!(glyph('\u{10FFFF}', false), (0, 0));
        assert_eq!(glyph('\u{10FFFF}', true), (2, 0));
        // a Latin string's measure is the sum of Inter's advances, as before
        let sum: f64 = "Kitchen 3.50 m".chars().map(|c| {
            let (f, g) = glyph(c, false);
            assert!(f <= 1);
            advance_1000(f, g)
        }).sum();
        assert!((width("Kitchen 3.50 m", 1000.0, false) - sum).abs() < 1e-9);
    }
}
