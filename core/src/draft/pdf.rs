//! The PDF writer: a display list to a PDF with vector line work, embedded subsetted
//! fonts (Unicode text works, and copies out of the file as text) and raster images only
//! where a viewport asked for one. Line widths are paper millimeters (`w` = mm x 72/25.4).
//!
//! `PdfOpts` adds the printer's side of a set: bleed and crop marks (the page's own size stays the TrimBox) and
//! a bookmarks panel (one entry per page). A JPEG picture is embedded as it came (DCTDecode) and a picture with
//! opacity gets a soft mask. Colors are RGB; CMYK, PDF/X and PDF/A are not written (they need an ICC profile and
//! an output intent, which this writer does not carry).

use super::font;
use super::ir::*;
use anyhow::{bail, Result};
use pdf_writer::types::{CidFontType, FontFlags, LineCapStyle, LineJoinStyle, PageMode, StructRole, SystemInfo, TabOrder, UnicodeCmap};
use pdf_writer::writers::Resources;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use std::collections::BTreeMap;
use subsetter::GlyphRemapper;

/// Most pages one file takes (a PDF reader's page tree is flat here).
pub const MAX_PAGES: usize = 500;

/// Most bleed a page takes, in mm.
pub const MAX_BLEED_MM: f64 = 20.0;
/// Room outside the bleed for crop marks, in mm: a mark starts 1 mm past the bleed and is 6 mm long.
const MARK_ZONE_MM: f64 = 8.0;
const MARK_GAP_MM: f64 = 1.0;
const MARK_LEN_MM: f64 = 6.0;

/// How a PDF is written beyond its pages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PdfOpts {
    /// printer's bleed past each page's edge, in mm (0 to `MAX_BLEED_MM`); the page's own size is the TrimBox
    pub bleed_mm: f64,
    /// crop (trim) marks at each page corner, outside the bleed
    pub crop_marks: bool,
    /// a bookmarks panel: one entry per page, named by its title
    pub bookmarks: bool,
}

impl Default for PdfOpts {
    fn default() -> Self {
        PdfOpts { bleed_mm: 0.0, crop_marks: false, bookmarks: true }
    }
}

impl PdfOpts {
    /// How far the paper (MediaBox) reaches past the trimmed page on every side, in mm.
    fn margin_mm(&self) -> f64 {
        self.bleed_mm + if self.crop_marks { MARK_ZONE_MM } else { 0.0 }
    }
}

struct Face {
    remap: GlyphRemapper,
    /// new glyph id -> (old glyph id, a character it draws)
    used: BTreeMap<u16, (u16, char)>,
}

struct Ctx {
    faces: Vec<Option<Face>>,
    font_refs: Vec<Ref>,
    next: i32,
}

impl Ctx {
    fn alloc(&mut self) -> Ref {
        let r = Ref::new(self.next);
        self.next += 1;
        r
    }
}

fn zlib(data: &[u8]) -> Result<Vec<u8>> {
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;
    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
    e.write_all(data)?;
    Ok(e.finish()?)
}

fn f(v: f64) -> f32 {
    v as f32
}

/// One tagged marked-content sequence: its structure role, a figure's description, and (a table cell) its place.
struct Tag {
    role: StructRole,
    alt: Option<String>,
    /// (table, row, column)
    cell: Option<(u16, u16, u16)>,
}

struct PageOut {
    content: Vec<u8>,
    fonts: Vec<usize>,
    images: Vec<(usize, Ref)>,
    /// transparency groups drawn on the page: Fm names, and the ExtGState (Gs names) that fades each
    forms: Vec<(usize, Ref)>,
    gstates: Vec<(usize, Ref)>,
    /// the structure each marked-content id (0..n) belongs to: role, and a figure's description
    tags: Vec<Tag>,
}

struct Writer<'a> {
    c: Content,
    cx: &'a mut Ctx,
    page_h: f64,
    fonts: Vec<usize>,
    images: Vec<(usize, Ref)>,
    forms: Vec<(usize, Ref)>,
    gstates: Vec<(usize, Ref)>,
    tags: Vec<Tag>,
    in_figure: bool,
    /// the paper's size (trim plus margin), what `y` counts down from
    page_w: f64,
    /// where the trimmed page's top left sits on the paper, in mm (the margin for bleed and marks)
    ox: f64,
    oy: f64,
}

/// The fonts, pictures and transparency groups a content stream (a page or a form) draws, as its resources.
fn resources(res: &mut Resources, font_refs: &[Ref], fonts: &[usize], images: &[(usize, Ref)], forms: &[(usize, Ref)], gstates: &[(usize, Ref)]) {
    if !fonts.is_empty() {
        let mut fd = res.fonts();
        for i in fonts {
            fd.pair(Name(format!("F{i}").as_bytes()), font_refs[*i]);
        }
    }
    if !images.is_empty() || !forms.is_empty() {
        let mut xd = res.x_objects();
        for (n, r) in images {
            xd.pair(Name(format!("Im{n}").as_bytes()), *r);
        }
        for (n, r) in forms {
            xd.pair(Name(format!("Fm{n}").as_bytes()), *r);
        }
    }
    if !gstates.is_empty() {
        let mut gd = res.ext_g_states();
        for (n, r) in gstates {
            gd.pair(Name(format!("Gs{n}").as_bytes()), *r);
        }
    }
}

impl Writer<'_> {
    fn x(&self, mm: f64) -> f32 {
        f((mm + self.ox) * PT)
    }
    fn y(&self, mm: f64) -> f32 {
        f((self.page_h - self.oy - mm) * PT)
    }

    /// One packed line (`Prim::Lines`): exactly what `path` writes for a stroked `M`, `L` path with no fill.
    fn line(&mut self, a: [f64; 2], b: [f64; 2], pen: &Pen) {
        self.c.save_state();
        self.stroke_pen(pen);
        let (x, y) = (self.x(a[0]), self.y(a[1]));
        self.c.move_to(x, y);
        let (x, y) = (self.x(b[0]), self.y(b[1]));
        self.c.line_to(x, y);
        self.c.stroke();
        self.c.restore_state();
    }

    fn stroke_pen(&mut self, pen: &Pen) {
        self.c.set_stroke_rgb(pen.rgb[0] as f32 / 255.0, pen.rgb[1] as f32 / 255.0, pen.rgb[2] as f32 / 255.0);
        self.c.set_line_width(f(pen.w * PT));
        if pen.dash.is_empty() {
            self.c.set_line_cap(LineCapStyle::RoundCap).set_line_join(LineJoinStyle::RoundJoin);
        } else {
            self.c.set_line_cap(LineCapStyle::ButtCap).set_line_join(LineJoinStyle::MiterJoin);
            self.c.set_dash_pattern(pen.dash.iter().map(|d| f(d * PT)), 0.0);
        }
    }

    fn path(&mut self, p: &PathPrim) {
        if p.segs.is_empty() || (p.pen.is_none() && p.fill.is_none()) {
            return;
        }
        self.c.save_state();
        if let Some(fl) = p.fill {
            self.c.set_fill_rgb(fl.rgb[0] as f32 / 255.0, fl.rgb[1] as f32 / 255.0, fl.rgb[2] as f32 / 255.0);
        }
        if let Some(pen) = &p.pen {
            self.stroke_pen(pen);
        }
        for s in &p.segs {
            match *s {
                Seg::M(a) => {
                    let (x, y) = (self.x(a[0]), self.y(a[1]));
                    self.c.move_to(x, y);
                }
                Seg::L(a) => {
                    let (x, y) = (self.x(a[0]), self.y(a[1]));
                    self.c.line_to(x, y);
                }
                Seg::C(a, b, d) => {
                    let (a, b, d) = ((self.x(a[0]), self.y(a[1])), (self.x(b[0]), self.y(b[1])), (self.x(d[0]), self.y(d[1])));
                    self.c.cubic_to(a.0, a.1, b.0, b.1, d.0, d.1);
                }
                Seg::Z => {
                    self.c.close_path();
                }
            }
        }
        match (&p.pen, p.fill) {
            (Some(_), Some(fl)) => {
                if fl.even_odd {
                    self.c.fill_even_odd_and_stroke();
                } else {
                    self.c.fill_nonzero_and_stroke();
                }
            }
            (Some(_), None) => {
                self.c.stroke();
            }
            (None, Some(fl)) => {
                if fl.even_odd {
                    self.c.fill_even_odd();
                } else {
                    self.c.fill_nonzero();
                }
            }
            (None, None) => {
                self.c.end_path();
            }
        }
        self.c.restore_state();
    }

    /// A hatched region: clipped to the region (even-odd), its lines stroked with round caps (a dot is a
    /// zero-length line); or the tint, filled, when it has one.
    fn hatch(&mut self, h: &HatchPrim) {
        let segs = h.ring_segs();
        if segs.is_empty() || (h.tint.is_none() && h.lines.is_empty()) {
            return;
        }
        self.c.save_state();
        let ring = |w: &mut Self| {
            for s in &segs {
                match *s {
                    Seg::M(a) => {
                        let (x, y) = (w.x(a[0]), w.y(a[1]));
                        w.c.move_to(x, y);
                    }
                    Seg::L(a) => {
                        let (x, y) = (w.x(a[0]), w.y(a[1]));
                        w.c.line_to(x, y);
                    }
                    Seg::Z => {
                        w.c.close_path();
                    }
                    Seg::C(..) => {}
                }
            }
        };
        if let Some(t) = h.tint {
            self.c.set_fill_rgb(t[0] as f32 / 255.0, t[1] as f32 / 255.0, t[2] as f32 / 255.0);
            ring(self);
            self.c.fill_even_odd();
            self.c.restore_state();
            return;
        }
        ring(self);
        self.c.clip_even_odd();
        self.c.end_path();
        let p = &h.pen;
        self.c.set_stroke_rgb(p.rgb[0] as f32 / 255.0, p.rgb[1] as f32 / 255.0, p.rgb[2] as f32 / 255.0);
        self.c.set_line_width(f(p.w * PT));
        self.c.set_line_cap(LineCapStyle::RoundCap).set_line_join(LineJoinStyle::RoundJoin);
        for [a, b] in &h.lines {
            let (ax, ay, bx, by) = (self.x(a[0]), self.y(a[1]), self.x(b[0]), self.y(b[1]));
            self.c.move_to(ax, ay);
            self.c.line_to(bx, by);
        }
        self.c.stroke();
        self.c.restore_state();
    }

    fn text(&mut self, t: &TextPrim) {
        let size_pt = t.size * PT;
        let snap = |v: f64| if v.abs() < 1e-9 { 0.0 } else { v };
        let (cos, sin) = (snap(t.angle.cos()), snap(t.angle.sin()));
        let (mut x, mut y) = (t.at[0], t.at[1]); // paper mm, y down
        let clean: String = t.text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        for (face, glyphs) in font::runs(&clean, t.bold) {
            let fc = self.cx.faces[face].get_or_insert_with(|| {
                let mut remap = GlyphRemapper::new();
                remap.remap(0);
                Face { remap, used: BTreeMap::new() }
            });
            let mut bytes = Vec::with_capacity(glyphs.len() * 2);
            let mut adv = 0.0;
            for (g, ch) in &glyphs {
                let new = fc.remap.remap(*g);
                fc.used.entry(new).or_insert((*g, if *g == 0 { '\u{FFFD}' } else { *ch }));
                bytes.extend(new.to_be_bytes());
                adv += font::advance_1000(face, *g);
            }
            if !self.fonts.contains(&face) {
                self.fonts.push(face);
            }
            let name = format!("F{face}");
            self.c.begin_text();
            self.c.set_fill_rgb(t.rgb[0] as f32 / 255.0, t.rgb[1] as f32 / 255.0, t.rgb[2] as f32 / 255.0);
            self.c.set_font(Name(name.as_bytes()), f(size_pt));
            self.c.set_text_matrix([f(cos), f(sin), f(-sin), f(cos), f((x + self.ox) * PT), f((self.page_h - self.oy - y) * PT)]);
            self.c.show(Str(&bytes));
            self.c.end_text();
            let w_mm = adv * t.size / 1000.0;
            x += cos * w_mm;
            y -= sin * w_mm;
        }
    }

    fn image(&mut self, im: &ImagePrim, pdf: &mut Pdf) -> Result<()> {
        let id = self.cx.alloc();
        let (w, h) = (im.rgb.width() as i32, im.rgb.height() as i32);
        if let Some(jpeg) = &im.jpeg {
            // the picture's own JPEG, as it is: no second lossy pass
            let gray = super::ir::jpeg_components(jpeg) == Some(1);
            let mut x = pdf.image_xobject(id, jpeg);
            x.width(w).height(h).bits_per_component(8).filter(Filter::DctDecode);
            if gray {
                x.color_space().device_gray();
            } else {
                x.color_space().device_rgb();
            }
            x.finish();
        } else {
            let data = zlib(im.rgb.as_raw())?;
            // opacity: a gray image of the alpha, as the picture's soft mask
            let mask = match &im.alpha {
                Some(a) if a.len() == (w as usize) * (h as usize) => {
                    let mid = self.cx.alloc();
                    let md = zlib(a)?;
                    let mut m = pdf.image_xobject(mid, &md);
                    m.width(w).height(h).bits_per_component(8).filter(Filter::FlateDecode);
                    m.color_space().device_gray();
                    m.finish();
                    Some(mid)
                }
                _ => None,
            };
            let mut x = pdf.image_xobject(id, &data);
            x.width(w).height(h).bits_per_component(8).filter(Filter::FlateDecode);
            x.color_space().device_rgb();
            if let Some(mid) = mask {
                x.s_mask(mid);
            }
            x.finish();
        }
        let n = self.images.len() + 1;
        self.images.push((n, id));
        self.c.save_state();
        let [rx, ry, rw, rh] = im.rect;
        self.c.transform([f(rw * PT), 0.0, 0.0, f(rh * PT), self.x(rx), self.y(ry + rh)]);
        self.c.x_object(Name(format!("Im{n}").as_bytes()));
        self.c.restore_state();
        Ok(())
    }

    /// A group that shows through: drawn into a Form XObject with an isolated transparency group (so what
    /// overlaps inside it doesn't darken), placed through an ExtGState with the stroke and fill alpha.
    /// It sits in the page's stream where it comes, so stacked groups blend in z order.
    fn faded(&mut self, g: &Group, pdf: &mut Pdf) -> Result<()> {
        let outer = (
            std::mem::replace(&mut self.c, Content::new()),
            std::mem::take(&mut self.fonts),
            std::mem::take(&mut self.images),
            std::mem::take(&mut self.forms),
            std::mem::take(&mut self.gstates),
        );
        // the form's content is part of the figure around it (tagged content doesn't go inside a form)
        let was_figure = std::mem::replace(&mut self.in_figure, true);
        if let Some([x, y, w, h]) = g.clip {
            self.c.rect(self.x(x), self.y(y + h), f(w * PT), f(h * PT));
            self.c.clip_nonzero();
            self.c.end_path();
        }
        let r = self.prims(&g.children, pdf);
        self.in_figure = was_figure;
        let inner = std::mem::replace(&mut self.c, outer.0);
        let fonts = std::mem::replace(&mut self.fonts, outer.1);
        let images = std::mem::replace(&mut self.images, outer.2);
        let forms = std::mem::replace(&mut self.forms, outer.3);
        let gstates = std::mem::replace(&mut self.gstates, outer.4);
        r?;
        let (form, gs) = (self.cx.alloc(), self.cx.alloc());
        let data = zlib(&inner.finish())?;
        let mut x = pdf.form_xobject(form, &data);
        x.bbox(Rect::new(0.0, 0.0, f(self.page_w * PT), f(self.page_h * PT)));
        x.filter(Filter::FlateDecode);
        x.group().transparency().isolated(true).knockout(false).color_space().device_rgb();
        resources(&mut x.resources(), &self.cx.font_refs, &fonts, &images, &forms, &gstates);
        x.finish();
        let a = f(g.opacity.max(0.0));
        pdf.ext_graphics(gs).stroking_alpha(a).non_stroking_alpha(a);
        let n = self.forms.len() + 1;
        self.forms.push((n, form));
        self.gstates.push((n, gs));
        // a form's fonts are the page's fonts too (the list says which faces the page needs)
        for i in fonts {
            if !self.fonts.contains(&i) {
                self.fonts.push(i);
            }
        }
        self.c.save_state();
        self.c.set_parameters(Name(format!("Gs{n}").as_bytes()));
        self.c.x_object(Name(format!("Fm{n}").as_bytes()));
        self.c.restore_state();
        Ok(())
    }

    /// Crop marks at the four corners of the trimmed page (`w` x `h` mm): a short rule on each side of each corner,
    /// starting outside the bleed so no mark falls on the printed area.
    fn crop_marks(&mut self, w: f64, h: f64, bleed: f64) {
        let (gap, len) = (bleed + MARK_GAP_MM, MARK_LEN_MM);
        self.c.begin_marked_content(Name(b"Artifact"));
        self.c.save_state();
        self.c.set_stroke_rgb(0.0, 0.0, 0.0);
        self.c.set_line_width(f(0.25 * PT));
        self.c.set_line_cap(LineCapStyle::ButtCap);
        for (cx, sx) in [(0.0, -1.0), (w, 1.0)] {
            for (cy, sy) in [(0.0, -1.0), (h, 1.0)] {
                // along the page's side: a rule out from the corner across the top or bottom edge's line, and one across the side's
                let (x0, y0, x1, y1) = (self.x(cx + sx * gap), self.y(cy), self.x(cx + sx * (gap + len)), self.y(cy));
                self.c.move_to(x0, y0);
                self.c.line_to(x1, y1);
                let (x0, y0, x1, y1) = (self.x(cx), self.y(cy + sy * gap), self.x(cx), self.y(cy + sy * (gap + len)));
                self.c.move_to(x0, y0);
                self.c.line_to(x1, y1);
                self.c.stroke();
            }
        }
        self.c.restore_state();
        self.c.end_marked_content();
    }

    fn prims(&mut self, items: &[Prim], pdf: &mut Pdf) -> Result<()> {
        for p in items {
            match p {
                Prim::Path(p) => {
                    // line work is part of its figure; the sheet's own rules are artifacts
                    if self.in_figure {
                        self.path(p);
                    } else {
                        self.c.begin_marked_content(Name(b"Artifact"));
                        self.path(p);
                        self.c.end_marked_content();
                    }
                }
                Prim::Text(t) => {
                    let (role, cell) = match t.role {
                        Role::Paragraph => (StructRole::P, None),
                        Role::Heading1 => (StructRole::H1, None),
                        Role::Heading2 => (StructRole::H2, None),
                        Role::Heading3 => (StructRole::H3, None),
                        Role::Caption => (StructRole::Caption, None),
                        Role::Cell { table, row, col, header } => (if header { StructRole::TH } else { StructRole::TD }, Some((table, row, col))),
                    };
                    // inside a figure the text is part of the figure's one tagged sequence (tagged content
                    // never nests); it still extracts as text
                    if self.in_figure {
                        self.text(t);
                        continue;
                    }
                    let mcid = self.tags.len() as i32;
                    self.tags.push(Tag { role, alt: None, cell });
                    let missing = t.text.chars().any(|c| !c.is_control() && font::glyph(c, t.bold).1 == 0);
                    {
                        let mut mc = self.c.begin_marked_content_with_properties(Name(b"P"));
                        let mut props = mc.properties();
                        props.identify(mcid);
                        // a character the fonts lack is drawn as a box: the real text goes in ActualText
                        if missing {
                            props.actual_text(TextStr(&t.text));
                        }
                    }
                    self.text(t);
                    self.c.end_marked_content();
                }
                Prim::Hatch(h) => {
                    if self.in_figure {
                        self.hatch(h);
                    } else {
                        self.c.begin_marked_content(Name(b"Artifact"));
                        self.hatch(h);
                        self.c.end_marked_content();
                    }
                }
                Prim::Image(i) => {
                    if self.in_figure {
                        self.image(i, pdf)?;
                    } else {
                        self.c.begin_marked_content(Name(b"Artifact"));
                        self.image(i, pdf)?;
                        self.c.end_marked_content();
                    }
                }
                Prim::Group(g) => {
                    // a viewport is a figure, described by its caption
                    let figure = g.alt.is_some() && !self.in_figure;
                    if figure {
                        let mcid = self.tags.len() as i32;
                        self.tags.push(Tag { role: StructRole::Figure, alt: g.alt.clone(), cell: None });
                        self.c.begin_marked_content_with_properties(Name(b"Figure")).properties().identify(mcid);
                        self.in_figure = true;
                    }
                    if g.opacity < 1.0 {
                        self.faded(g, pdf)?;
                    } else {
                        self.c.save_state();
                        if let Some([x, y, w, h]) = g.clip {
                            self.c.rect(self.x(x), self.y(y + h), f(w * PT), f(h * PT));
                            self.c.clip_nonzero();
                            self.c.end_path();
                        }
                        self.prims(&g.children, pdf)?;
                        self.c.restore_state();
                    }
                    if figure {
                        self.c.end_marked_content();
                        self.in_figure = false;
                    }
                }
                // each line as its path would be written
                Prim::Lines(l) => {
                    for i in 0..l.len() {
                        let [a, b] = l.ends[i];
                        let pen = &l.pens[l.pen[i] as usize];
                        if self.in_figure {
                            self.line(a, b, pen);
                        } else {
                            self.c.begin_marked_content(Name(b"Artifact"));
                            self.line(a, b, pen);
                            self.c.end_marked_content();
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// The PDF of `doc`: every page, in order (a bookmark for each, no bleed or marks).
pub fn write(doc: &Doc) -> Result<Vec<u8>> {
    write_opts(doc, &PdfOpts::default())
}

/// The PDF of `doc` with a printer's bleed and crop marks and a bookmarks panel as `opts` says.
pub fn write_opts(doc: &Doc, opts: &PdfOpts) -> Result<Vec<u8>> {
    if !opts.bleed_mm.is_finite() || !(0.0..=MAX_BLEED_MM).contains(&opts.bleed_mm) {
        bail!("bleed is 0 to {MAX_BLEED_MM} mm");
    }
    let margin = opts.margin_mm();
    if doc.pages.is_empty() {
        bail!("nothing to write: no pages");
    }
    if doc.pages.len() > MAX_PAGES {
        bail!("at most {MAX_PAGES} pages in one PDF");
    }
    let mut pdf = Pdf::new();
    let catalog = Ref::new(1);
    let tree = Ref::new(2);
    let mut cx = Ctx { faces: (0..font::NFACES).map(|_| None).collect(), font_refs: Vec::new(), next: 3 };
    let font_refs: Vec<Ref> = (0..font::NFACES).map(|_| cx.alloc()).collect();
    cx.font_refs = font_refs.clone();
    let mut kids = Vec::new();
    let mut outs: Vec<(Ref, Ref, PageOut, [f64; 2])> = Vec::new();
    for page in &doc.pages {
        let (mw, mh) = (page.w + 2.0 * margin, page.h + 2.0 * margin);
        let mut w = Writer { c: Content::new(), cx: &mut cx, page_h: mh, fonts: Vec::new(), images: Vec::new(), forms: Vec::new(), gstates: Vec::new(), tags: Vec::new(), in_figure: false, page_w: mw, ox: margin, oy: margin };
        if let Some(bg) = page.bg {
            // the paper color runs out through the bleed
            let b = opts.bleed_mm;
            w.c.set_fill_rgb(bg[0] as f32 / 255.0, bg[1] as f32 / 255.0, bg[2] as f32 / 255.0);
            w.c.rect(f((margin - b) * PT), f((margin - b) * PT), f((page.w + 2.0 * b) * PT), f((page.h + 2.0 * b) * PT));
            w.c.fill_nonzero();
        }
        w.prims(&page.items, &mut pdf)?;
        if opts.crop_marks {
            w.crop_marks(page.w, page.h, opts.bleed_mm);
        }
        let out = PageOut { content: w.c.finish().to_vec(), fonts: w.fonts, images: w.images, forms: w.forms, gstates: w.gstates, tags: w.tags };
        let (pid, cid) = (cx.alloc(), cx.alloc());
        kids.push(pid);
        outs.push((pid, cid, out, [page.w, page.h]));
    }
    for (page_no, (pid, cid, out, [w, h])) in outs.iter().enumerate() {
        let data = zlib(&out.content)?;
        pdf.stream(*cid, &data).filter(Filter::FlateDecode);
        let mut p = pdf.page(*pid);
        p.parent(tree).media_box(Rect::new(0.0, 0.0, f((w + 2.0 * margin) * PT), f((h + 2.0 * margin) * PT))).contents(*cid);
        if margin > 0.0 {
            // the finished page, and the page with its bleed: what a printer trims to and prints to
            let b = opts.bleed_mm;
            p.trim_box(Rect::new(f(margin * PT), f(margin * PT), f((margin + w) * PT), f((margin + h) * PT)));
            p.bleed_box(Rect::new(f((margin - b) * PT), f((margin - b) * PT), f((margin + w + b) * PT), f((margin + h + b) * PT)));
        }
        p.struct_parents(page_no as i32).tab_order(TabOrder::StructureOrder);
        let mut res = p.resources();
        resources(&mut res, &font_refs, &out.fonts, &out.images, &out.forms, &out.gstates);
        res.finish();
        p.finish();
    }
    // the structure tree: a Document of headings, captions, paragraphs and one figure per viewport (described
    // by its caption); the sheet's own rules are artifacts
    let (root, docelem, ptree) = (cx.alloc(), cx.alloc(), cx.alloc());
    let mut paragraphs: Vec<Vec<Ref>> = Vec::new();
    let mut parents: Vec<Vec<Ref>> = Vec::new();
    for (pid, _, out, _) in &outs {
        use std::collections::BTreeMap;
        // a page's tables (schedules) are Tables of rows of cells; a cell's lines (several runs) are one cell
        let mut cell_refs: BTreeMap<(u16, u16, u16), Ref> = BTreeMap::new();
        let refs: Vec<Ref> = out.tags.iter().map(|t| match t.cell {
            Some(c) => *cell_refs.entry(c).or_insert_with(|| cx.alloc()),
            None => cx.alloc(),
        }).collect();
        let rows: BTreeMap<(u16, u16), Ref> = cell_refs.keys().map(|c| ((c.0, c.1), cx.alloc())).collect();
        let tables: BTreeMap<u16, Ref> = rows.keys().map(|r| (r.0, cx.alloc())).collect();
        for (mcid, (r, t)) in refs.iter().zip(&out.tags).enumerate() {
            if t.cell.is_some() {
                continue;
            }
            let mut e = pdf.struct_element(*r);
            e.kind(t.role).parent(docelem).page(*pid);
            if let Some(a) = &t.alt {
                e.alt(TextStr(a));
            }
            e.marked_content_child().marked_content_id(mcid as i32);
        }
        for (c, r) in &cell_refs {
            let mcids: Vec<i32> = out.tags.iter().enumerate().filter(|(_, t)| t.cell == Some(*c)).map(|(i, _)| i as i32).collect();
            let header = out.tags.iter().any(|t| t.cell == Some(*c) && t.role == StructRole::TH);
            let mut e = pdf.struct_element(*r);
            e.kind(if header { StructRole::TH } else { StructRole::TD }).parent(rows[&(c.0, c.1)]).page(*pid);
            let mut k = e.children();
            for m in mcids {
                k.marked_content_id(m);
            }
        }
        for ((table, row), tr) in &rows {
            let cells: Vec<Ref> = cell_refs.iter().filter(|(c, _)| c.0 == *table && c.1 == *row).map(|(_, r)| *r).collect();
            let mut e = pdf.struct_element(*tr);
            e.kind(StructRole::TR).parent(tables[table]).page(*pid);
            e.insert(Name(b"K")).array().items(cells);
        }
        for (table, tref) in &tables {
            let mut e = pdf.struct_element(*tref);
            e.kind(StructRole::Table).parent(docelem).page(*pid);
            e.insert(Name(b"K")).array().items(rows.iter().filter(|(r, _)| r.0 == *table).map(|(_, r)| *r));
        }
        // reading order: what is not a cell in drawing order, each table where its first cell was drawn
        let mut said: Vec<Ref> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (r, t) in refs.iter().zip(&out.tags) {
            let r = t.cell.map_or(*r, |c| tables[&c.0]);
            if seen.insert(r) {
                said.push(r);
            }
        }
        paragraphs.push(said);
        parents.push(refs);
    }
    {
        let mut e = pdf.struct_element(docelem);
        e.kind(StructRole::Document).parent(root);
        let mut kids = e.insert(Name(b"K")).array();
        kids.items(paragraphs.iter().flatten().copied());
    }
    {
        let mut d = pdf.indirect(ptree).dict();
        let mut nums = d.insert(Name(b"Nums")).array();
        for (i, refs) in parents.iter().enumerate() {
            nums.item(i as i32);
            nums.push().array().items(refs.iter().copied());
        }
    }
    {
        let mut d = pdf.indirect(root).dict();
        d.pair(Name(b"Type"), Name(b"StructTreeRoot"));
        d.pair(Name(b"K"), docelem);
        d.pair(Name(b"ParentTree"), ptree);
    }
    // bookmarks: one per page, in order, named by the page's title
    let outline = if opts.bookmarks && !outs.is_empty() {
        let (root, items): (Ref, Vec<Ref>) = (cx.alloc(), outs.iter().map(|_| cx.alloc()).collect());
        pdf.outline(root).first(items[0]).last(items[items.len() - 1]).count(items.len() as i32);
        for (i, item) in items.iter().enumerate() {
            let name = &doc.pages[i].title;
            let title = if name.trim().is_empty() { format!("Page {}", i + 1) } else { name.clone() };
            let mut o = pdf.outline_item(*item);
            o.title(TextStr(&title)).parent(root);
            if i > 0 {
                o.prev(items[i - 1]);
            }
            if i + 1 < items.len() {
                o.next(items[i + 1]);
            }
            o.dest().page(outs[i].0).fit();
        }
        Some(root)
    } else {
        None
    };
    {
        let mut cat = pdf.catalog(catalog);
        cat.pages(tree);
        if let Some(root) = outline {
            cat.outlines(root);
            cat.page_mode(PageMode::UseOutlines);
        }
        cat.pair(Name(b"Lang"), TextStr(if doc.lang.is_empty() { "en" } else { &doc.lang }));
        cat.pair(Name(b"StructTreeRoot"), root);
        cat.mark_info().marked(true);
        cat.viewer_preferences().display_doc_title(true);
    }
    pdf.pages(tree).kids(kids.iter().copied()).count(kids.len() as i32);
    // the fonts: only what the text used, as a CID font so any Unicode text works
    for i in 0..font::NFACES {
        if cx.faces[i].is_none() {
            continue;
        }
        let (type0, cid, desc, file, cmap) = (font_refs[i], cx.alloc(), cx.alloc(), cx.alloc(), cx.alloc());
        let Some(fc) = &cx.faces[i] else { continue };
        let fonts = font::fonts();
        let face = &fonts.faces[i];
        let subset = subsetter::subset(fonts.data[i], 0, &fc.remap).map_err(|e| anyhow::anyhow!("couldn't subset the font: {e:?}"))?;
        let base = format!("{}{}", tag(i), font::name(i));
        let sub = zlib(&subset)?;
        pdf.stream(file, &sub).filter(Filter::FlateDecode);
        let (ascent, descent, cap, bb) = face.measures();
        pdf.font_descriptor(desc)
            .name(Name(base.as_bytes()))
            .flags(FontFlags::NON_SYMBOLIC)
            .bbox(Rect::new(bb[0], bb[1], bb[2], bb[3]))
            .italic_angle(0.0)
            .ascent(ascent)
            .descent(descent)
            .cap_height(cap)
            .stem_v(if font::is_bold_face(i) { 120.0 } else { 80.0 })
            .font_file2(file);
        let info = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
        pdf.type0_font(type0).base_font(Name(base.as_bytes())).encoding_predefined(Name(b"Identity-H")).descendant_font(cid).to_unicode(cmap);
        let mut cf = pdf.cid_font(cid);
        cf.subtype(CidFontType::Type2).base_font(Name(base.as_bytes())).system_info(info).font_descriptor(desc).default_width(0.0);
        cf.cid_to_gid_map_predefined(Name(b"Identity"));
        {
            let mut ws = cf.widths();
            for (new, (old, _)) in &fc.used {
                ws.consecutive(*new, [font::advance_1000(i, *old) as f32]);
            }
        }
        cf.finish();
        let mut um = UnicodeCmap::new(Name(b"Custom"), info);
        for (new, (_, ch)) in &fc.used {
            um.pair(*new, *ch);
        }
        pdf.cmap(cmap, &um.finish()).name(Name(b"Custom"));
    }
    let info = cx.alloc();
    let mut di = pdf.document_info(info);
    di.title(TextStr(if doc.title.is_empty() { "Drawing sheets" } else { &doc.title })).producer(TextStr("SketchCraft"));
    di.finish();
    Ok(pdf.finish())
}

/// A subset's six-letter tag (the PDF spec wants one in the font name).
fn tag(i: usize) -> String {
    let mut s = String::new();
    let mut n = 0x2f_3a1 + i * 7919;
    for _ in 0..6 {
        s.push((b'A' + (n % 26) as u8) as char);
        n /= 26;
        n += 11;
    }
    format!("{s}+")
}
