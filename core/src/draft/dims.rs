//! Saved dimensions on a sheet, drawn from the live model (design step 5).
//!
//! `DimDraw` is a dimension worked out for paper: where each anchor is on the sheet now (or where it last was, when
//! it is broken) and what each span measures in the model. It is made fresh each time a sheet is built, so a moved
//! wall moves the dimension and its text. A broken anchor draws in magenta with a "!" badge at its last place, and
//! its span reads "?" (never a stale number, never silently moved).

use super::ir::*;
use crate::drafting::{DimMode, Dimension};
use crate::model::Model;
use glam::DVec3;
use viewmath::paper::{DimLine, Way};

/// Broken anchors and their spans.
pub const BROKEN: Rgb = [214, 0, 143];

/// How a dimension line ends where it meets an extension line (a dimension's `style`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DimEnd {
    /// a short 45 degree stroke across the line (architectural; what every dimension had before there was a choice)
    #[default]
    Tick,
    /// a filled arrowhead pointing out at the extension line
    Arrow,
    /// a filled dot on the extension line
    Dot,
    /// a longer, steeper oblique stroke (60 degrees)
    Slash,
    /// nothing
    None,
}

impl DimEnd {
    /// The style a dimension's `style` text names: tick (or "45", "architectural"), arrow, dot, slash (or
    /// "oblique"), none. Anything else (or no style) is the 45 degree tick.
    pub fn parse(style: Option<&str>) -> DimEnd {
        match style.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("arrow" | "arrowhead" | "closed arrow") => DimEnd::Arrow,
            Some("dot" | "point" | "circle") => DimEnd::Dot,
            Some("slash" | "oblique") => DimEnd::Slash,
            Some("none" | "off" | "plain") => DimEnd::None,
            _ => DimEnd::Tick,
        }
    }
    /// The names `parse` takes, for a command's description.
    pub const NAMES: &'static str = "tick, arrow, dot, slash, none";
}

/// The end mark at `at` (paper mm, y down), on a dimension line running `dir` (unit, along it) with `nrm` across it;
/// `inward` is the unit vector from this end toward the line's middle.
pub fn end_mark(cv: &mut Cv, to: &dyn Fn([f64; 2]) -> (f64, f64), at: [f64; 2], dir: [f64; 2], nrm: [f64; 2], inward: [f64; 2], end: DimEnd, pen: &Pen, ink: Rgb) {
    match end {
        DimEnd::None => {}
        DimEnd::Tick => {
            let h = std::f64::consts::FRAC_1_SQRT_2 * 1.8;
            let t = [(dir[0] + nrm[0]) * h, (dir[1] + nrm[1]) * h];
            cv.line(to([at[0] - t[0], at[1] - t[1]]), to([at[0] + t[0], at[1] + t[1]]), pen);
        }
        DimEnd::Slash => {
            // 60 degrees from the line: mostly across it
            let (c, s) = (0.5, 0.866_025_4);
            let t = [(dir[0] * c + nrm[0] * s) * 2.2, (dir[1] * c + nrm[1] * s) * 2.2];
            cv.line(to([at[0] - t[0], at[1] - t[1]]), to([at[0] + t[0], at[1] + t[1]]), pen);
        }
        DimEnd::Arrow => {
            let (len, half) = (3.0, 0.9);
            let base = [at[0] + inward[0] * len, at[1] + inward[1] * len];
            let side = [-inward[1] * half, inward[0] * half];
            let pts = [to(at), to([base[0] + side[0], base[1] + side[1]]), to([base[0] - side[0], base[1] - side[1]])];
            cv.path(&pts, true, Some(pen), Some(Fill { rgb: ink, even_odd: false }));
        }
        DimEnd::Dot => {
            let c = to(at);
            cv.circle(c.0, c.1, 0.8 * PT, Some(pen), Some(ink));
        }
    }
}

/// One dimension, ready to draw. Paper millimetres from the page's top left.
#[derive(Clone, Debug)]
pub struct DimDraw {
    /// where each anchor is on the sheet now; None: broken
    pub pts: Vec<Option<[f64; 2]>>,
    /// where each anchor last was on the sheet (where a broken one is drawn)
    pub last: Vec<[f64; 2]>,
    /// the spans: from anchor, to anchor, length in model metres (None: an end is broken)
    pub spans: Vec<(usize, usize, Option<f64>)>,
    pub mode: DimMode,
    pub offset_mm: f64,
    pub text_override: Option<String>,
    pub units: String,
    /// how its line ends
    pub end: DimEnd,
    /// a radial or diameter dimension's curve radius on paper, in mm (0 for every other kind)
    pub radius_mm: f64,
}

/// What a measured value reads as: degrees for an angular dimension, "R" and the radius, the slashed O and the
/// diameter, else a length in the model's units.
pub fn value_text(mode: DimMode, v: f64, units: &str) -> String {
    match mode {
        DimMode::Angular => format!("{v:.1}\u{b0}"),
        DimMode::Radial => format!("R{}", crate::units::format(v, units)),
        DimMode::Diameter => format!("\u{d8}{}", crate::units::format(v, units)),
        _ => crate::units::format(v, units),
    }
}

/// The dimension worked out against the live model, or None when no viewport on its sheet can place it (a
/// perspective view has no scale to measure in).
pub fn prepare(m: &Model, d: &Dimension) -> Option<DimDraw> {
    let (_, _, proj) = m.dimension_viewport(d)?;
    let me = m.measure(d, Some((proj.right, proj.up)));
    let pts = me.points.iter().map(|p| p.map(|w| proj.xy(w))).collect();
    let last = d.anchors.iter().map(|a| proj.xy(DVec3::from(a.last))).collect();
    let spans: Vec<(usize, usize, Option<f64>)> = me.segments.iter().map(|s| (s.from, s.to, s.value)).collect();
    let radius_mm = match (d.mode, spans.first()) {
        (DimMode::Radial | DimMode::Diameter, Some(&(_, _, Some(v)))) => {
            let c = d.anchors.first().and_then(|a| m.resolve_anchor(a)).unwrap_or(DVec3::from(d.anchors.first().map_or([0.0; 3], |a| a.last)));
            let (p, q) = (proj.xy(c), proj.xy(c + proj.right));
            (p[0] - q[0]).hypot(p[1] - q[1]) * if d.mode == DimMode::Diameter { v / 2.0 } else { v }
        }
        _ => 0.0,
    };
    Some(DimDraw { pts, last, spans, radius_mm, mode: d.mode, offset_mm: d.offset_mm, text_override: d.text_override.clone(), units: if m.units.is_empty() { "m".into() } else { m.units.clone() }, end: DimEnd::parse(d.style.as_deref()) })
}

/// Draw one dimension: the line `offset_mm` out from the measured points, extension lines, ticks and the text.
pub fn draw(cv: &mut Cv, pens: &Pens, d: &DimDraw) {
    let n = d.pts.len();
    match d.mode {
        DimMode::Angular if n >= 3 => return draw_angular(cv, pens, d),
        DimMode::Radial | DimMode::Diameter if n >= 1 => return draw_round(cv, pens, d),
        _ => {}
    }
    if n < 2 {
        return;
    }
    let pos: Vec<[f64; 2]> = (0..n).map(|i| d.pts[i].unwrap_or(d.last[i])).collect();
    let way = match d.mode {
        DimMode::Horizontal => Way::Horizontal,
        DimMode::Vertical => Way::Vertical,
        _ => Way::Aligned,
    };
    let line = DimLine::new(&pos, way, d.offset_mm);
    let DimLine { dir, nrm, sign, .. } = line;
    let h_mm = cv.h_mm;
    let to = |p: [f64; 2]| (p[0] * PT, (h_mm - p[1]) * PT);
    for (k, (i, j, value)) in d.spans.iter().enumerate() {
        let broken = d.pts[*i].is_none() || d.pts[*j].is_none();
        let ink = if broken { BROKEN } else { pens.ink };
        let pen = |w: f64| Pen::new(w, ink);
        // a baseline set stacks one line per span
        let row = if d.mode == DimMode::Baseline { k } else { 0 };
        let (a, b) = (line.on(pos[*i], row), line.on(pos[*j], row));
        let (pa, pb) = (to(a), to(b));
        cv.line(pa, pb, &pen(pens.thin));
        for (from, at, inward) in [(pos[*i], a, b), (pos[*j], b, a)] {
            let (dx, dy) = (at[0] - from[0], at[1] - from[1]);
            let l = dx.hypot(dy);
            if l > 1e-6 {
                let (ux, uy) = (dx / l, dy / l);
                let gap = 1.5f64.min(l * 0.3);
                cv.line(to([from[0] + ux * gap, from[1] + uy * gap]), to([at[0] + ux * 2.0, at[1] + uy * 2.0]), &pen(pens.hair));
            }
            // the line's end: a 45 degree tick across it unless the dimension says another style
            let l = (inward[0] - at[0]).hypot(inward[1] - at[1]).max(1e-9);
            let toward = [(inward[0] - at[0]) / l, (inward[1] - at[1]) / l];
            end_mark(cv, &to, at, dir, nrm, toward, d.end, &pen(pens.medium), ink);
        }
        // the text, along the line, on the far side from the model
        let label = match (&d.text_override, k, value) {
            (Some(t), 0, _) => t.clone(),
            (_, _, Some(v)) => value_text(d.mode, *v, &d.units),
            _ => "?".to_string(),
        };
        line_text(cv, pa, pb, nrm, sign, &label, broken, ink);
        // a badge where a broken anchor last was
        for e in [*i, *j] {
            if d.pts[e].is_none() {
                let (bx, by) = to(d.last[e]);
                cv.circle(bx, by, 2.6, Some(&pen(pens.medium)), None);
                cv.text(bx - 0.8, by - 2.0, "!", 6.0, true, BROKEN, 0.0);
            }
        }
    }
}

/// `label` along the line `pa`-`pb` (points), on the `nrm` (paper mm, y down) times `sign` side of it, upright.
#[allow(clippy::too_many_arguments)]
fn line_text(cv: &mut Cv, pa: (f64, f64), pb: (f64, f64), nrm: [f64; 2], sign: f64, label: &str, broken: bool, ink: Rgb) {
        let ang = (pb.1 - pa.1).atan2(pb.0 - pa.0);
        let ang = if !(-std::f64::consts::FRAC_PI_2..=std::f64::consts::FRAC_PI_2).contains(&ang) { ang + std::f64::consts::PI } else { ang };
        let (ca, sa) = (ang.cos(), ang.sin());
        let w = crate::callouts::text_w(label, 6.0);
        let (mx, my) = ((pa.0 + pb.0) / 2.0, (pa.1 + pb.1) / 2.0);
        // `nrm` is in sheet millimetres (y down); the text works in points (y up)
        let out = (nrm[0] * sign, -nrm[1] * sign);
        let up = if -sa * out.0 + ca * out.1 >= 0.0 { 1.0 } else { -1.0 };
        let base = if up > 0.0 { 2.0 } else { -6.5 };
        cv.text(mx - ca * w / 2.0 - sa * base, my - sa * w / 2.0 + ca * base, label, 6.0, broken, ink, ang);
}

/// An angular dimension: the arc `offset_mm` out from the vertex (anchor 0), between the rays through anchors 1 and
/// 2, extension lines along the rays, an end mark at each end of the arc and the degrees at its middle. A negative
/// offset is the reflex side.
fn draw_angular(cv: &mut Cv, pens: &Pens, d: &DimDraw) {
    let pos: Vec<[f64; 2]> = (0..3).map(|i| d.pts[i].unwrap_or(d.last[i])).collect();
    let broken = d.pts[..3].iter().any(Option::is_none);
    let ink = if broken { BROKEN } else { pens.ink };
    let pen = |w: f64| Pen::new(w, ink);
    let h_mm = cv.h_mm;
    let to = |p: [f64; 2]| (p[0] * PT, (h_mm - p[1]) * PT);
    let v = pos[0];
    let ang = |p: [f64; 2]| (p[1] - v[1]).atan2(p[0] - v[0]);
    let (a1, a2) = (ang(pos[1]), ang(pos[2]));
    let tau = std::f64::consts::TAU;
    let ccw = (a2 - a1).rem_euclid(tau);
    // the picked rays' smaller side, or the other when the offset is negative
    let first_is_small = ccw <= std::f64::consts::PI;
    let want_small = d.offset_mm >= 0.0;
    let (start, sweep) = if first_is_small == want_small { (a1, ccw) } else { (a2, tau - ccw) };
    let r = d.offset_mm.abs().max(2.0);
    let at = |t: f64, rad: f64| [v[0] + rad * t.cos(), v[1] + rad * t.sin()];
    let steps = ((sweep.to_degrees() / 4.0).ceil() as usize).clamp(2, 90);
    let arc: Vec<(f64, f64)> = (0..=steps).map(|k| to(at(start + sweep * k as f64 / steps as f64, r))).collect();
    cv.path(&arc, false, Some(&pen(pens.thin)), None);
    // extension lines along each ray, up to just past the arc
    for (p, t) in [(pos[1], a1), (pos[2], a2)] {
        let dist = (p[0] - v[0]).hypot(p[1] - v[1]);
        let from = if dist > r + 2.0 { at(t, dist - 1.5f64.min(dist * 0.3)) } else { p };
        cv.line(to(from), to(at(t, r + 2.0)), &pen(pens.hair));
    }
    for (t, sgn) in [(start, 1.0), (start + sweep, -1.0)] {
        let (c, s) = (t.cos(), t.sin());
        let tangent = [-s * sgn, c * sgn]; // toward the arc's middle
        end_mark(cv, &to, at(t, r), tangent, [c, s], tangent, d.end, &pen(pens.medium), ink);
    }
    let label = match (&d.text_override, d.spans.first()) {
        (Some(t), _) => t.clone(),
        (_, Some((_, _, Some(x)))) => value_text(DimMode::Angular, *x, &d.units),
        _ => "?".to_string(),
    };
    let c = to(at(start + sweep / 2.0, r + 4.0));
    cv.text_c(c.0, c.1, &label, 6.0, broken, ink);
    badges(cv, &to, &pen(pens.medium), d, 0..3);
}

/// A radial or diameter dimension about the curve at anchor 0 (its centre), `radius_mm` on paper. The leader runs
/// along the direction to anchor 1 when there is one (up and right when not): a radius from the centre out to the
/// curve and `offset_mm` past it, with an "R" label at its end; a diameter across the whole circle with the
/// slashed-O label along it.
fn draw_round(cv: &mut Cv, pens: &Pens, d: &DimDraw) {
    let c0 = d.pts[0].unwrap_or(d.last[0]);
    let broken = d.pts[0].is_none();
    let ink = if broken { BROKEN } else { pens.ink };
    let pen = |w: f64| Pen::new(w, ink);
    let h_mm = cv.h_mm;
    let to = |p: [f64; 2]| (p[0] * PT, (h_mm - p[1]) * PT);
    let mut dir = [std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2];
    if d.pts.len() > 1 {
        let p = d.pts[1].unwrap_or(d.last[1]);
        let (dx, dy) = (p[0] - c0[0], p[1] - c0[1]);
        let l = dx.hypot(dy);
        if l > 1e-9 {
            dir = [dx / l, dy / l];
        }
    }
    let nrm = [-dir[1], dir[0]];
    let r = d.radius_mm;
    let label = match (&d.text_override, d.spans.first()) {
        (Some(t), _) => t.clone(),
        (_, Some((_, _, Some(x)))) => value_text(d.mode, *x, &d.units),
        _ => "?".to_string(),
    };
    let at = |k: f64| [c0[0] + dir[0] * k, c0[1] + dir[1] * k];
    // a small cross at the centre
    for e in [[1.0, 0.0], [0.0, 1.0]] {
        cv.line(to([c0[0] - e[0], c0[1] - e[1]]), to([c0[0] + e[0], c0[1] + e[1]]), &pen(pens.hair));
    }
    if d.mode == DimMode::Diameter {
        let (pa, pb) = (to(at(-r)), to(at(r)));
        cv.line(pa, pb, &pen(pens.thin));
        end_mark(cv, &to, at(-r), dir, nrm, dir, d.end, &pen(pens.medium), ink);
        end_mark(cv, &to, at(r), dir, nrm, [-dir[0], -dir[1]], d.end, &pen(pens.medium), ink);
        line_text(cv, pa, pb, nrm, 1.0, &label, broken, ink);
    } else {
        let reach = r + d.offset_mm.abs();
        cv.line(to(c0), to(at(reach)), &pen(pens.thin));
        end_mark(cv, &to, at(r), dir, nrm, [-dir[0], -dir[1]], d.end, &pen(pens.medium), ink);
        let w = crate::callouts::text_w(&label, 6.0);
        let e = to(at(reach));
        let (sx, sy) = (if dir[0] >= 0.0 { 1.0 } else { -1.0 }, -dir[1]);
        cv.text_c(e.0 + sx * (w / 2.0 + 1.5), e.1 + sy * 3.0, &label, 6.0, broken, ink);
    }
    badges(cv, &to, &pen(pens.medium), d, 0..1);
}

/// A badge where a broken anchor last was.
fn badges(cv: &mut Cv, to: &dyn Fn([f64; 2]) -> (f64, f64), pen: &Pen, d: &DimDraw, which: std::ops::Range<usize>) {
    for e in which {
        if d.pts[e].is_none() {
            let (bx, by) = to(d.last[e]);
            cv.circle(bx, by, 2.6, Some(pen), None);
            cv.text(bx - 0.8, by - 2.0, "!", 6.0, true, BROKEN, 0.0);
        }
    }
}
