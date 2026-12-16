//! `viewport_look`: orbit, pan and zoom the model inside a viewport on a sheet (#628).
//!
//! A look is what a viewport shows of the model: its view, the point pinned to its middle and its scale. Moving it
//! leaves the frame, the caption and everything else on the page alone. What "pan" and "zoom" mean depends on the
//! view: a view to scale moves its pinned point and changes its scale; a perspective one moves its camera.

use super::sheets::{drop_legacy, spec_of};
use super::command::LookArgs;
use super::Engine;
use crate::draft::hidden::Proj;
use crate::draft::ir::{Page, Pens};
use crate::drafting::{Extra, Home, ItemKind, SheetItem, ViewKind, Viewport};
use crate::model::Id;
use anyhow::{bail, Result};
use glam::DVec3;
use serde_json::{json, Value};
use std::sync::Arc;

/// How near to straight up or down an orbit stops (degrees): past it the picture would flip over.
const MAX_ALTITUDE: f64 = 89.9;
/// The scales a zoom stays within (the N of 1:N), and how near and far a camera may be from what it looks at (m).
const SCALES: (f64, f64) = (0.01, 1.0e6);
const DISTANCES: (f64, f64) = (0.01, 1.0e6);
/// How far from its target the camera of a view to scale is put when it has none (its distance draws nothing).
const PARALLEL_DISTANCE: f64 = 10.0;

/// Is the view drawn to scale? A perspective view and one fitted to its frame are pictures with no scale.
fn to_scale(v: &Viewport) -> bool {
    !matches!(v.view, ViewKind::View3d { parallel: false, .. })
}

fn fitted(v: &Viewport) -> bool {
    v.extra.get("legacy").and_then(|l| l.get("fit")) == Some(&json!(true))
}

/// The direction the view looks in.
fn look_dir(v: &ViewKind) -> DVec3 {
    match v {
        ViewKind::Plan { .. } => DVec3::NEG_Z,
        ViewKind::Elevation { dir, .. } => -DVec3::from(*dir),
        ViewKind::Section { normal, .. } => DVec3::new(normal[0], normal[1], 0.0),
        ViewKind::View3d { eye, target, .. } => DVec3::from(*target) - DVec3::from(*eye),
    }
}

/// `dir` (from the model toward the viewer) turned by degrees: around the vertical, then up or down.
fn orbited(dir: DVec3, around: f64, up: f64) -> DVec3 {
    let flat = dir.x.hypot(dir.y);
    // straight down, the top of the page is +Y (`Proj`), which is the view from the south tipped up
    let az = if flat < 1e-3 { -90f64.to_radians() } else { dir.y.atan2(dir.x) } + around.to_radians();
    let alt = (dir.z.atan2(flat).to_degrees() + up).clamp(-MAX_ALTITUDE, MAX_ALTITUDE).to_radians();
    DVec3::new(alt.cos() * az.cos(), alt.cos() * az.sin(), alt.sin())
}

/// Move what `v` shows by `a`: orbit, then pan, then zoom.
fn moved(v: &mut Viewport, a: &LookArgs) -> Result<()> {
    if fitted(v) {
        // fitted to its frame: a 3D view is a perspective picture; a flat one takes the scale and middle it was saved with
        drop_legacy(v, "fit");
        if let ViewKind::View3d { parallel, .. } = &mut v.view {
            *parallel = false;
        }
    }
    if look_dir(&v.view).length_squared() < 1e-12 {
        bail!("this viewport looks at nothing: pick a view for it first");
    }
    if let Some([around, up]) = a.orbit.filter(|o| *o != [0.0, 0.0]) {
        let dir = orbited(-look_dir(&v.view).normalize(), around, up);
        let (at, dist, fov, parallel) = match &v.view {
            ViewKind::View3d { eye, target, fov, parallel: false, .. } => (DVec3::from(*target), DVec3::from(*eye).distance(DVec3::from(*target)), *fov, false),
            ViewKind::View3d { eye, target, fov, .. } => (DVec3::from(v.anchor), DVec3::from(*eye).distance(DVec3::from(*target)), *fov, true),
            // a plan, elevation or section turns into a 3D view to the same scale, about its middle
            _ => {
                v.extra.remove("legacy");
                (DVec3::from(v.anchor), PARALLEL_DISTANCE, 40.0, true)
            }
        };
        v.view = ViewKind::View3d { eye: (at + dir * dist).to_array(), target: at.to_array(), fov, parallel, extra: Extra::new() };
    }
    let look = look_dir(&v.view);
    // (only the directions are used: 1 mm of paper is worked out below)
    let axes = Proj::new(DVec3::ZERO, look, 1.0, [0.0, 0.0]);
    let per_mm = |v: &Viewport| match &v.view {
        ViewKind::View3d { eye, target, fov, parallel: false, .. } => 2.0 * DVec3::from(*eye).distance(DVec3::from(*target)) * (fov.to_radians() * 0.5).tan() / v.rect_mm[3],
        _ => v.scale / 1000.0,
    };
    // paper mm (right, down) to the model, in the plane of the view
    let across = |mm: [f64; 2], per: f64| axes.right * (mm[0] * per) - axes.up * (mm[1] * per);
    let mut shift = DVec3::ZERO;
    if let Some(p) = a.pan_mm {
        shift -= across(p, per_mm(v));
    }
    if let Some(f) = a.zoom {
        if !(f.is_finite() && f > 0.0) {
            bail!("zoom is a factor above 0 (2 shows things twice as big)");
        }
        let before = per_mm(v);
        match &mut v.view {
            ViewKind::View3d { eye, target, parallel: false, .. } => {
                let (e, t) = (DVec3::from(*eye), DVec3::from(*target));
                let d = e.distance(t);
                *eye = (t + (e - t) / d * (d / f).clamp(DISTANCES.0, DISTANCES.1)).to_array();
            }
            _ => v.scale = (v.scale / f).clamp(SCALES.0, SCALES.1),
        }
        // the model under `at_mm` stays there
        if let Some(at) = a.at_mm {
            let [x, y, w, h] = v.rect_mm;
            shift += across([at[0] - x - w / 2.0, at[1] - y - h / 2.0], before - per_mm(v));
        }
    }
    v.anchor = (DVec3::from(v.anchor) + shift).to_array();
    if let ViewKind::View3d { eye, target, parallel, .. } = &mut v.view {
        *eye = (DVec3::from(*eye) + shift).to_array();
        *target = (DVec3::from(*target) + shift).to_array();
        if !*parallel {
            // where it is pinned if it is put to scale later
            v.anchor = *target;
        }
    }
    Ok(())
}

impl Engine {
    pub(super) fn viewport_look(&mut self, id: Id, a: LookArgs) -> Result<Value> {
        let Some(item) = self.model.sheet_items.get(&id).cloned() else { bail!("no sheet item {id}") };
        let SheetItem::Known(ItemKind::Viewport(old)) = &*item else { bail!("sheet item {id} is a {}, not a viewport", item.kind_name()) };
        let mut v = old.clone();
        if a.reset {
            let Some(h) = v.home.take() else { bail!("viewport {id} already shows the view it was given") };
            (v.view, v.anchor, v.scale) = (h.view, h.anchor, h.scale);
            match h.legacy {
                Some(l) => v.extra.insert("legacy".into(), l),
                None => v.extra.remove("legacy"),
            };
        } else {
            if let Some(from) = &a.from {
                // a flat view that was turned on the way here has lost its plan or section options, as `moved` does
                if std::mem::discriminant(&from.view) != std::mem::discriminant(&v.view) {
                    v.extra.remove("legacy");
                }
                drop_legacy(&mut v, "fit");
                (v.view, v.anchor, v.scale) = (from.view.clone(), from.anchor, from.scale);
            }
            moved(&mut v, &a)?;
            if v.home.is_none() && (&v.view, v.anchor, v.scale) != (&old.view, old.anchor, old.scale) {
                v.home = Some(Box::new(Home { view: old.view.clone(), anchor: old.anchor, scale: old.scale, legacy: old.extra.get("legacy").cloned() }));
            }
        }
        super::sheets::validate(&v)?;
        let item = SheetItem::Known(ItemKind::Viewport(v.clone()));
        if !item.sane() {
            bail!("that moves the view further than a drawing can hold");
        }
        let look = json!({"view": v.view, "anchor": v.anchor, "scale": v.scale});
        if a.preview {
            let mut out = self.viewport_picture(&v, a.px_per_mm)?;
            out["viewport"] = json!(id);
            out["look"] = look;
            out["to_scale"] = json!(to_scale(&v));
            return Ok(out);
        }
        self.model.sheet_items.insert(id, Arc::new(item));
        Ok(json!({"viewport": id, "look": look, "to_scale": to_scale(&v)}))
    }

    /// One viewport's drawing as its page shows it (the same function draws the PDF), and nothing else on the page.
    fn viewport_picture(&self, v: &Viewport, px_per_mm: Option<f64>) -> Result<Value> {
        let (_, _, _, blueprint, w, h) = self.sheet_look(v.sheet)?;
        let m = &self.model;
        let mut pens = Pens::new(blueprint);
        pens.hatches = Some(self.drawings.hatches.clone());
        let mut spec = vec![spec_of(m, v)];
        spec[0].px_per_mm = px_per_mm.map(|p| p.clamp(0.5, 6.0));
        crate::draft::sheet::place(&mut spec, w, h);
        // a viewport that follows a scene moves inside the model as that scene shows it (#769); the copy is made once
        // and kept for every frame of the visit
        let items = match v.scene.as_deref().and_then(|n| self.drawings.scene_model(m, n, self.drawings.epoch())) {
            Some(sm) => {
                pens.world = Some(sm.world.clone());
                crate::draft::sheet::viewport(&sm.m, sm.bm(), &spec[0], &pens, h)?
            }
            None => {
                let bm = crate::environment::without(m);
                crate::draft::sheet::viewport(m, &bm, &spec[0], &pens, h)?
            }
        };
        Ok(crate::draft::irjson::page(&Page { w, h, bg: None, title: String::new(), items }, None))
    }
}
