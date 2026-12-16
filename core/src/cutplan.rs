//! The cut plan (docs/dev/woodworker.md): the Cut list's parts packed onto sheet goods and boards, what to buy and what
//! it costs, cutting diagrams (SVG and PDF) and part labels (PDF).
//!
//! The parts are `plugins::measure`'s (the same ones `parts` and the Cut list report, numbered in `parts_layout`'s
//! order). Stock, kerf, trim and prices are kept in the model (`Model::cut_stock`). Sheets are packed with a guillotine
//! heuristic (best short side fit, shorter-leftover-axis split: every cut runs edge to edge, so a panel saw can make
//! them), boards with first-fit decreasing. Both are deterministic: ties are broken by size, name and id, never by how
//! the model happens to be stored.

use crate::draft::ir::{Doc, Fill, Page, PathPrim, Pen, Prim, Role, Seg, TextPrim, BLACK};
use crate::draft::{font, pdf, svg};
use crate::model::{Id, Model};
use crate::plugins::Measured;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const EPS: f64 = 1e-9;
/// Most parts one plan takes (the packing looks at every open sheet for each part).
pub const MAX_PARTS: usize = 5000;
const MAX_MATERIALS: usize = 200;
const MAX_LENGTHS: usize = 32;
const MAX_SHEETS: usize = 16;
const MAX_LEFTOVERS: usize = 100;
const INCH: f64 = 0.0254;

fn d_kerf() -> f64 {
    0.003
}
fn d_sheet() -> [f64; 2] {
    [2.44, 1.22]
}
fn d_lengths() -> Vec<f64> {
    vec![2.44]
}
fn d_currency() -> String {
    "$".into()
}

/// How a material's parts are cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// by each part's size (`is_sheet`)
    #[default]
    Auto,
    /// from sheets: plywood, MDF
    Sheet,
    /// from lengths of their own cross-section: lumber, mouldings, profiles
    Board,
    /// from rough wood, ripped and planed: bought by volume, no diagram
    Solid,
}

/// Which way a part lies on a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Turn {
    /// its length along the sheet's length (the grain)
    Along,
    /// its width along the sheet's length
    Across,
    Any,
}

/// What a person says about a part: kept on its group or, for a component, on the component (so every placement has it).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PartMarks {
    /// the edge banding by name, on the two long edges, then the two short ones
    #[serde(skip_serializing_if = "unbanded")]
    pub edges: [Option<String>; 4],
    /// which way it lies on the sheet (None: as its material says)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<Turn>,
    /// not cut: bought ready made, or there for the picture
    #[serde(skip_serializing_if = "crate::model::is_false")]
    pub skip: bool,
}

fn unbanded(e: &[Option<String>; 4]) -> bool {
    e.iter().all(Option::is_none)
}

impl PartMarks {
    /// The marks of part `id` (a group or a component placement).
    pub fn of(m: &Model, id: Id) -> PartMarks {
        let on = match m.instances.get(&id) {
            Some(i) => m.definitions.get(&i.def).and_then(|d| d.cut.as_ref()),
            None => m.groups.get(&id).and_then(|g| g.cut.as_ref()),
        };
        on.cloned().unwrap_or_default()
    }
}

/// An edge banding.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Band {
    /// meters
    pub thickness: f64,
    /// for a meter of it
    pub price: f64,
    /// the part is cut smaller by the thickness, so it is the drawn size with its banding on
    pub reduce: bool,
    /// extra length for each edge, to trim flush, meters
    pub over: f64,
}
impl Default for Band {
    fn default() -> Self {
        Band { thickness: 0.001, price: 0.0, reduce: true, over: 0.05 }
    }
}

/// A banding's name: some text, at most 100 characters.
pub fn band_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.chars().count() > 100 {
        bail!("an edge banding's name is 1 to 100 characters");
    }
    Ok(())
}

/// A sheet size sold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetSize {
    /// [length, width], meters
    pub size: [f64; 2],
    /// only for parts this thick (None: for all of the material)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
    #[serde(default)]
    pub price: f64,
}

/// Pieces left from another job: used before anything is bought.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leftover {
    /// [length, width, thickness], meters
    pub size: [f64; 3],
    #[serde(default = "one")]
    pub count: usize,
}
fn one() -> usize {
    1
}
/// Thicknesses (and widths) this close are the same stock.
const SAME: f64 = 0.0006;

/// What is bought, per material.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MaterialStock {
    /// the sheet size [length, width] in meters, when it is not the default
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<[f64; 2]>,
    /// the board lengths sold, when they are not the default
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board_lengths: Option<Vec<f64>>,
    /// the material has a grain: its parts keep their length along the sheet's length (never turned a quarter turn)
    pub grain: bool,
    /// the price of one sheet
    pub sheet_price: f64,
    /// the price of one board, whatever its size (used when there is no price per board foot)
    pub board_price: f64,
    /// the price of a board foot; wins over `board_price` when it is set
    pub board_foot_price: f64,
    /// how its parts are cut
    #[serde(skip_serializing_if = "is_auto")]
    pub kind: Kind,
    /// added to a part's length, width and (solid wood) thickness, to be planed or trimmed off later, meters
    #[serde(skip_serializing_if = "is_zero3")]
    pub over: [f64; 3],
    /// other sheet sizes it is sold in, beside `sheet`
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sheets: Vec<SheetSize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub leftovers: Vec<Leftover>,
    /// kg for a cubic meter
    #[serde(skip_serializing_if = "is_zero")]
    pub density: f64,
    /// solid wood: how much more to buy than the parts hold, a percent
    #[serde(skip_serializing_if = "is_zero")]
    pub waste: f64,
}

fn is_auto(k: &Kind) -> bool {
    *k == Kind::Auto
}
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn is_zero3(v: &[f64; 3]) -> bool {
    v.iter().all(is_zero)
}

impl MaterialStock {
    /// Does it hold anything SketchCraft 0.3.19 and older would drop on save?
    fn is_newer(&self) -> bool {
        let old = MaterialStock { sheet: self.sheet, board_lengths: self.board_lengths.clone(), grain: self.grain, sheet_price: self.sheet_price, board_price: self.board_price, board_foot_price: self.board_foot_price, ..Default::default() };
        *self != old
    }
}

/// The stock, kerf, trim and prices of a model (saved with it).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CutStock {
    /// the saw's cut, meters
    pub kerf: f64,
    /// cut away around a sheet's edge and a board's ends before anything is placed, meters
    pub trim: f64,
    /// the default sheet [length, width], meters (4 × 8 ft)
    pub sheet: [f64; 2],
    /// the default board lengths sold, meters (8 ft)
    pub board_lengths: Vec<f64>,
    /// board lengths by lumber name ("2×4") or "T×W mm" for other boards, where they are not the default
    pub lengths_by_size: BTreeMap<String, Vec<f64>>,
    /// shown before prices
    pub currency: String,
    pub materials: BTreeMap<String, MaterialStock>,
    /// edge banding by name
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bands: BTreeMap<String, Band>,
}

impl Default for CutStock {
    fn default() -> Self {
        CutStock { kerf: d_kerf(), trim: 0.0, sheet: d_sheet(), board_lengths: d_lengths(), lengths_by_size: BTreeMap::new(), currency: d_currency(), materials: BTreeMap::new(), bands: BTreeMap::new() }
    }
}

impl CutStock {
    pub fn is_default(&self) -> bool {
        *self == CutStock::default()
    }

    /// Does it hold anything SketchCraft 0.3.19 and older would drop on save?
    pub fn is_newer(&self) -> bool {
        !self.bands.is_empty() || self.materials.values().any(MaterialStock::is_newer)
    }

    fn material(&self, name: &str) -> MaterialStock {
        self.materials.get(name).cloned().unwrap_or_default()
    }

    /// The numbers must be ones a saw and a lumber yard could mean.
    pub fn check(&self) -> Result<()> {
        let size = |v: f64, what: &str| -> Result<()> {
            if !v.is_finite() || !(0.05..=20.0).contains(&v) {
                bail!("{what} must be between 0.05 and 20 meters");
            }
            Ok(())
        };
        if !self.kerf.is_finite() || !(0.0..=0.05).contains(&self.kerf) {
            bail!("the kerf must be between 0 and 0.05 meters");
        }
        if !self.trim.is_finite() || !(0.0..=0.5).contains(&self.trim) {
            bail!("the trim must be between 0 and 0.5 meters");
        }
        size(self.sheet[0], "a sheet's length")?;
        size(self.sheet[1], "a sheet's width")?;
        let lengths = |v: &Vec<f64>| -> Result<()> {
            if v.is_empty() || v.len() > MAX_LENGTHS {
                bail!("give 1 to {MAX_LENGTHS} board lengths");
            }
            v.iter().try_for_each(|l| size(*l, "a board's length"))
        };
        lengths(&self.board_lengths)?;
        if self.lengths_by_size.len() > MAX_MATERIALS || self.materials.len() > MAX_MATERIALS {
            bail!("at most {MAX_MATERIALS} materials and board sizes");
        }
        for (k, v) in &self.lengths_by_size {
            if k.len() > 100 {
                bail!("a board size name is at most 100 characters");
            }
            lengths(v)?;
        }
        if self.currency.chars().count() > 8 {
            bail!("the currency sign is at most 8 characters");
        }
        for (k, m) in &self.materials {
            if k.chars().count() > 100 {
                bail!("a material's name is at most 100 characters");
            }
            if let Some(s) = m.sheet {
                size(s[0], "a sheet's length")?;
                size(s[1], "a sheet's width")?;
            }
            if let Some(l) = &m.board_lengths {
                lengths(l)?;
            }
            for (p, what) in [(m.sheet_price, "a sheet price"), (m.board_price, "a board price"), (m.board_foot_price, "a price per board foot")] {
                if !p.is_finite() || !(0.0..=1e7).contains(&p) {
                    bail!("{what} must be between 0 and 10,000,000");
                }
            }
            if m.over.iter().any(|v| !(0.0..=0.5).contains(v)) {
                bail!("an allowance must be between 0 and 0.5 meters");
            }
            if !(0.0..=25_000.0).contains(&m.density) {
                bail!("a density must be between 0 and 25,000 kg for a cubic meter");
            }
            if !(0.0..=500.0).contains(&m.waste) {
                bail!("the waste must be between 0 and 500 percent");
            }
            if m.sheets.len() > MAX_SHEETS || m.leftovers.len() > MAX_LEFTOVERS {
                bail!("at most {MAX_SHEETS} sheet sizes and {MAX_LEFTOVERS} leftovers for a material");
            }
            let thick = |t: f64| -> Result<()> {
                if !(0.0001..=2.0).contains(&t) {
                    bail!("a thickness must be between 0.0001 and 2 meters");
                }
                Ok(())
            };
            for s in &m.sheets {
                size(s.size[0], "a sheet's length")?;
                size(s.size[1], "a sheet's width")?;
                s.thickness.map_or(Ok(()), thick)?;
                if !(0.0..=1e7).contains(&s.price) {
                    bail!("a sheet price must be between 0 and 10,000,000");
                }
            }
            for l in &m.leftovers {
                size(l.size[0], "a leftover's length")?;
                // (of a board: as narrow as a batten)
                thick(l.size[1])?;
                thick(l.size[2])?;
                if !(1..=1000).contains(&l.count) {
                    bail!("a leftover's count is 1 to 1000");
                }
            }
        }
        if self.bands.len() > MAX_MATERIALS {
            bail!("at most {MAX_MATERIALS} edge bandings");
        }
        for (k, b) in &self.bands {
            band_name(k)?;
            if !(0.0..=0.05).contains(&b.thickness) || !(0.0..=1.0).contains(&b.over) {
                bail!("an edge banding is at most 0.05 meters thick, with at most 1 meter extra for each edge");
            }
            if !(0.0..=1e7).contains(&b.price) {
                bail!("an edge banding's price must be between 0 and 10,000,000");
            }
        }
        Ok(())
    }

    /// `cut_stock`'s arguments applied: what is given changes, the rest stays. A material given as null is removed.
    pub fn apply(&mut self, a: &Value) -> Result<()> {
        let obj = a.as_object().cloned().unwrap_or_default();
        if obj.get("reset").and_then(Value::as_bool) == Some(true) {
            *self = CutStock::default();
        }
        let num = |k: &str| obj.get(k).and_then(Value::as_f64);
        if let Some(v) = num("kerf") {
            self.kerf = v;
        }
        if let Some(v) = num("trim") {
            self.trim = v;
        }
        let pair = |v: &Value| -> Result<[f64; 2]> {
            match v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()) {
                Some(p) if p.len() == 2 => Ok([p[0], p[1]]),
                _ => bail!("a sheet size is [length, width] in meters"),
            }
        };
        let list = |v: &Value| -> Result<Vec<f64>> {
            match v.as_array() {
                Some(a) if a.iter().all(Value::is_number) => Ok(a.iter().filter_map(Value::as_f64).collect()),
                _ => bail!("board lengths are a list of meters"),
            }
        };
        if let Some(v) = obj.get("sheet") {
            self.sheet = pair(v)?;
        }
        if let Some(v) = obj.get("board_lengths") {
            self.board_lengths = list(v)?;
        }
        if let Some(v) = obj.get("currency").and_then(Value::as_str) {
            self.currency = v.to_string();
        }
        if let Some(by) = obj.get("lengths_by_size").and_then(Value::as_object) {
            for (k, v) in by {
                if v.is_null() {
                    self.lengths_by_size.remove(k);
                } else {
                    self.lengths_by_size.insert(k.clone(), list(v)?);
                }
            }
        }
        if let Some(ms) = obj.get("materials").and_then(Value::as_object) {
            for (name, v) in ms {
                if v.is_null() {
                    self.materials.remove(name);
                    continue;
                }
                let Some(o) = v.as_object() else { bail!("a material is an object: {{sheet_price, board_price, ...}}") };
                let m = self.materials.entry(name.clone()).or_default();
                for (k, x) in o {
                    match k.as_str() {
                        "sheet" => m.sheet = if x.is_null() { None } else { Some(pair(x)?) },
                        "board_lengths" => m.board_lengths = if x.is_null() { None } else { Some(list(x)?) },
                        "grain" => m.grain = x.as_bool().ok_or_else(|| anyhow::anyhow!("grain is true or false"))?,
                        "sheet_price" => m.sheet_price = x.as_f64().ok_or_else(|| anyhow::anyhow!("a price is a number"))?,
                        "board_price" => m.board_price = x.as_f64().ok_or_else(|| anyhow::anyhow!("a price is a number"))?,
                        "board_foot_price" => m.board_foot_price = x.as_f64().ok_or_else(|| anyhow::anyhow!("a price is a number"))?,
                        "kind" => m.kind = part(x, "a material's kind is auto, sheet, board or solid")?,
                        "over" => m.over = part(x, "an allowance is [length, width, thickness] in meters")?,
                        "sheets" => m.sheets = part(x, "sheets is a list of {size: [length, width], thickness?, price?}")?,
                        "leftovers" => m.leftovers = part(x, "leftovers is a list of {size: [length, width, thickness], count?}")?,
                        "density" => m.density = part(x, "a density is a number (kg for a cubic meter)")?,
                        "waste" => m.waste = part(x, "the waste is a percent")?,
                        other => bail!("a material has sheet, board_lengths, grain, sheet_price, board_price, board_foot_price, kind, over, sheets, leftovers, density and waste (not {other:?})"),
                    }
                }
            }
        }
        if let Some(bs) = obj.get("bands").and_then(Value::as_object) {
            for (name, v) in bs {
                if v.is_null() {
                    self.bands.remove(name);
                    continue;
                }
                // what is given changes, the rest stays
                let mut all = serde_json::to_value(self.bands.get(name).cloned().unwrap_or_default())?;
                let Some(o) = v.as_object() else { bail!("an edge banding is an object: {{thickness, price, reduce, over}}") };
                for (k, x) in o {
                    all[k] = x.clone();
                }
                self.bands.insert(name.clone(), part(&all, "an edge banding has thickness, price, reduce and over")?);
            }
        }
        self.check()
    }
}

/// `v` as a T, or what it should have been.
fn part<T: serde::de::DeserializeOwned>(v: &Value, what: &str) -> Result<T> {
    T::deserialize(v).map_err(|_| anyhow::anyhow!("{what}"))
}

// ---- the lumber names (the Cut list plugin's table, core/plugins/cutlist/main.js) -------------------------------------

/// Dimensional lumber: nominal [thickness, width] in inches to the actual size.
const NOMINAL_T: [(u32, f64); 4] = [(1, 0.75), (2, 1.5), (4, 3.5), (6, 5.5)];
const NOMINAL_W: [(u32, f64); 7] = [(2, 1.5), (3, 2.5), (4, 3.5), (6, 5.5), (8, 7.25), (10, 9.25), (12, 11.25)];

/// The lumber a thickness and width (meters) are, within 1.5 mm either way round: its name ("2×4") and nominal size.
pub fn lumber(thick: f64, wide: f64) -> Option<(String, [f64; 2])> {
    let (a, b) = (thick.min(wide), thick.max(wide));
    for (nt, at) in NOMINAL_T {
        for (nw, aw) in NOMINAL_W {
            if nw >= nt && (at * INCH - a).abs() <= 0.0015 && (aw * INCH - b).abs() <= 0.0015 {
                return Some((format!("{nt}×{nw}"), [nt as f64, nw as f64]));
            }
        }
    }
    None
}

/// A part is sheet goods when it is at most 40 mm thick and at least 100 mm wide (the Cut list's rule).
pub fn is_sheet(size: [f64; 3]) -> bool {
    size[2] <= 0.04 && size[1] >= 0.1
}

/// Meters to inches to the nearest 1/16: `1 3/4"`.
pub fn inches(m: f64) -> String {
    let sixteenths = (m / INCH * 16.0).round() as i64;
    let (whole, mut f, mut d) = (sixteenths.div_euclid(16), sixteenths.rem_euclid(16), 16);
    while f != 0 && f % 2 == 0 {
        f /= 2;
        d /= 2;
    }
    if f != 0 && whole == 0 {
        format!("{f}/{d}\"")
    } else if f != 0 {
        format!("{whole} {f}/{d}\"")
    } else {
        format!("{whole}\"")
    }
}

/// A length the way the model shows lengths: millimeters, or inches for the imperial units.
pub fn fmt_len(m: f64, units: &str) -> String {
    if matches!(units, "ft" | "in") {
        inches(m)
    } else {
        format!("{} mm", (m * 1000.0).round() as i64)
    }
}

fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}
fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

// ---- the plan ------------------------------------------------------------------------------------------------------

/// A part placed on a sheet: its corner (from the sheet's top left, y down) and the room it takes there.
#[derive(Clone, Debug, Serialize)]
pub struct Placed {
    pub number: usize,
    pub id: Id,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// turned a quarter turn (its length runs across the sheet)
    pub rotated: bool,
    /// which of its sides are banded as it lies: top, right, bottom, left
    #[serde(skip_serializing_if = "unmarked")]
    pub band: [bool; 4],
}

fn unmarked(b: &[bool; 4]) -> bool {
    !b.contains(&true)
}

#[derive(Clone, Debug, Serialize)]
pub struct SheetOut {
    pub index: usize,
    pub material: String,
    pub thickness: f64,
    pub size: [f64; 2],
    pub grain: bool,
    pub parts: Vec<Placed>,
    pub waste_pct: f64,
    pub price: f64,
    /// one the person already has: not bought
    pub leftover: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct BoardPart {
    pub number: usize,
    pub id: Id,
    pub name: String,
    /// where it starts along the board
    pub x: f64,
    pub length: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct BoardOut {
    pub index: usize,
    pub material: String,
    /// "2×4", or "T×W mm" for a board that is not dimensional lumber
    pub stock: String,
    pub length: f64,
    /// [thickness, width]
    pub cross: [f64; 2],
    pub parts: Vec<BoardPart>,
    pub waste_pct: f64,
    pub board_feet: f64,
    /// one the person already has: not bought
    pub leftover: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Unplaced {
    pub number: usize,
    pub id: Id,
    pub name: String,
    pub material: String,
    pub size: [f64; 3],
    pub reason: String,
}

/// One part of the model as the plan names it.
#[derive(Clone, Debug, Serialize)]
pub struct PartOut {
    pub number: usize,
    pub id: Id,
    pub name: String,
    pub material: String,
    pub size: [f64; 3],
    /// the size it is sawn to: less its banding, plus the material's allowance
    pub cut: [f64; 3],
    /// "sheet", "board" or "solid"
    pub kind: &'static str,
    /// the stock it is cut from, "2×4" for lumber
    pub stock: String,
    pub grain: bool,
    /// as the person set it (None: as the material says)
    pub turn: Option<Turn>,
    pub edges: [Option<String>; 4],
    pub skip: bool,
    /// kg
    pub weight: f64,
    pub board_feet: f64,
    /// the sheet or board it is on (1-based), None when it fits nowhere
    pub on: Option<usize>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MaterialCost {
    pub material: String,
    pub sheets: usize,
    pub boards: usize,
    /// sheets and boards the person already has that are used (not in `sheets`, `boards` or the cost)
    pub leftovers: usize,
    pub board_feet: f64,
    /// of the parts, kg
    pub weight: f64,
    pub cost: f64,
    /// false when the material has no price (its cost is counted as 0)
    pub priced: bool,
}

/// How much of an edge banding to buy.
#[derive(Clone, Debug, Serialize)]
pub struct BandOut {
    pub name: String,
    pub edges: usize,
    /// meters
    pub length: f64,
    pub cost: f64,
    pub priced: bool,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub units: String,
    pub stock: CutStock,
    pub parts: Vec<PartOut>,
    pub sheets: Vec<SheetOut>,
    pub boards: Vec<BoardOut>,
    pub unplaced: Vec<Unplaced>,
    pub by_material: Vec<MaterialCost>,
    pub bands: Vec<BandOut>,
    pub total: f64,
}

#[derive(Clone, Copy)]
struct R {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

struct Item<'a> {
    number: usize,
    p: &'a Measured,
    /// the size it is sawn to
    cut: [f64; 3],
    turn: Turn,
    edges: [Option<String>; 4],
}

/// Parts of one kind, material and (sheets) thickness, or (boards) cross-section.
fn mm(v: f64) -> i64 {
    (v * 1000.0).round() as i64
}

/// A free rectangle chosen for a part: (bin, free rect, score, width, height, turned).
type Fit = (usize, usize, (f64, f64), f64, f64, bool);

/// A size of stock a plan may open: bought (as many as it takes) or a leftover the person has (`left` of them).
#[derive(Clone, Copy, Debug)]
struct Offer {
    /// [length, width]; a board's width is 0
    size: [f64; 2],
    price: f64,
    /// how many there are (None: bought, as many as it takes)
    left: Option<usize>,
}

/// What a way of packing costs: parts left over, money (0 when a size has no price), stock used up, pieces of stock.
type Cost = (usize, f64, f64, usize);

fn cheaper(a: &Cost, b: &Cost) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() <= 1e-6;
    if a.0 != b.0 {
        return a.0 < b.0;
    }
    if !near(a.1, b.1) {
        return a.1 < b.1;
    }
    if !near(a.2, b.2) {
        return a.2 < b.2;
    }
    a.3 < b.3
}

fn cost_of(opened: impl Iterator<Item = usize>, offers: &[Offer], unplaced: usize) -> Cost {
    let bought: Vec<&Offer> = opened.map(|o| &offers[o]).filter(|o| o.left.is_none()).collect();
    let priced = offers.iter().all(|o| o.left.is_some() || o.price > 0.0);
    let room = |o: &&Offer| if o.size[1] > 0.0 { o.size[0] * o.size[1] } else { o.size[0] };
    (unplaced, if priced { bought.iter().map(|o| o.price).sum() } else { 0.0 }, bought.iter().map(room).sum(), bought.len())
}

/// The order new stock is opened in: leftovers first (the smallest that will do), then `first`, then the other sizes sold,
/// small to large.
fn opening_order(offers: &[Offer], first: usize) -> Vec<usize> {
    let mut v: Vec<usize> = (0..offers.len()).collect();
    let room = |i: usize| offers[i].size[0] * offers[i].size[1].max(1e-6);
    v.sort_by(|&a, &b| {
        let rank = |i: usize| if offers[i].left.is_some() { 0 } else if i == first { 1 } else { 2 };
        rank(a).cmp(&rank(b)).then(room(a).total_cmp(&room(b))).then(a.cmp(&b))
    });
    v
}

/// One sheet being filled: which offer it is, the free rectangles, and what is on it.
struct Bin {
    offer: usize,
    free: Vec<R>,
    parts: Vec<Placed>,
    items: Vec<usize>,
}

/// Put item `i` on the sheet with the smallest short side left over, opening one of `open` (offers, in order) when no
/// sheet has room. False when it fits on nothing.
#[allow(clippy::too_many_arguments)]
fn place(bins: &mut Vec<Bin>, items: &[Item], i: usize, offers: &[Offer], open: &[usize], used: &mut [usize], trim: f64, kerf: f64) -> bool {
    let it = &items[i];
    let ways: &[bool] = match it.turn {
        Turn::Along => &[false],
        Turn::Across => &[true],
        Turn::Any => &[false, true],
    };
    let offer = |best: &mut Option<Fit>, b: usize, fi: usize, r: &R| {
        for &rot in ways {
            let (pw, ph) = if rot { (it.cut[1], it.cut[0]) } else { (it.cut[0], it.cut[1]) };
            let (lw, lh) = (r.w - pw - kerf, r.h - ph - kerf);
            if lw < -EPS || lh < -EPS {
                continue;
            }
            let score = (lw.min(lh), lw.max(lh));
            if best.as_ref().is_none_or(|x| score.0 < x.2 .0 - EPS || (score.0 < x.2 .0 + EPS && score.1 < x.2 .1 - EPS)) {
                *best = Some((b, fi, score, pw, ph, rot));
            }
        }
    };
    let mut best: Option<Fit> = None;
    for (b, bin) in bins.iter().enumerate() {
        for (fi, r) in bin.free.iter().enumerate() {
            offer(&mut best, b, fi, r);
        }
    }
    if best.is_none() {
        for &o in open {
            if offers[o].left.is_some_and(|n| used[o] >= n) {
                continue;
            }
            // every piece and the sheet grow by one kerf, so each cut is paid once and the last piece needs none
            let fresh = R { x: 0.0, y: 0.0, w: offers[o].size[0] - 2.0 * trim + kerf, h: offers[o].size[1] - 2.0 * trim + kerf };
            offer(&mut best, bins.len(), 0, &fresh);
            if best.is_some() {
                used[o] += 1;
                bins.push(Bin { offer: o, free: vec![fresh], parts: Vec::new(), items: Vec::new() });
                break;
            }
        }
    }
    let Some((b, fi, _, pw, ph, rot)) = best else { return false };
    let bin = &mut bins[b];
    let r = bin.free.remove(fi);
    let (iw, ih) = (pw + kerf, ph + kerf);
    // the banded edges as they lie: the long ones are top and bottom until the part is turned
    let [l1, l2, s1, s2] = std::array::from_fn(|k| it.edges[k].is_some());
    let band = if rot { [s1, l1, s2, l2] } else { [l1, s2, l2, s1] };
    bin.items.push(i);
    bin.parts.push(Placed { number: it.number, id: it.p.id, name: it.p.name.clone(), x: r6(trim + r.x), y: r6(trim + r.y), w: r6(pw), h: r6(ph), rotated: rot, band });
    // split what is left by the shorter leftover side, so the longer one stays whole
    let (lw, lh) = (r.w - iw, r.h - ih);
    let (right, top) = if lw <= lh {
        (R { x: r.x + iw, y: r.y, w: lw, h: ih }, R { x: r.x, y: r.y + ih, w: r.w, h: lh })
    } else {
        (R { x: r.x + iw, y: r.y, w: lw, h: r.h }, R { x: r.x, y: r.y + ih, w: iw, h: lh })
    };
    bin.free.extend([right, top].into_iter().filter(|f| f.w > EPS && f.h > EPS));
    true
}

/// More parts than this in one group are packed one way only: every way looks at every sheet for every part.
const TRY_ALL: usize = 800;

/// Pack `items` on sheets: guillotine, best short side fit, biggest first. Every size sold is tried as the usual one, in
/// three orders, and the cheapest is kept (the least stock where a size has no price); a sheet whose parts fit on a cheaper
/// one becomes that. Returns (offer, placements) for each sheet, and the items that fit on no sheet.
fn pack_sheets(items: &[Item], offers: &[Offer], trim: f64, kerf: f64) -> (Vec<(usize, Vec<Placed>)>, Vec<usize>) {
    let by = |key: &dyn Fn(&Item) -> f64| {
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by(|&a, &b| {
            let (x, y) = (&items[a], &items[b]);
            key(y).total_cmp(&key(x)).then(y.cut[0].total_cmp(&x.cut[0])).then_with(|| x.p.name.cmp(&y.p.name)).then(x.p.id.cmp(&y.p.id))
        });
        order
    };
    let orders = [by(&|i| i.cut[0] * i.cut[1]), by(&|i| i.cut[0]), by(&|i| i.cut[1])];
    let sold: Vec<usize> = (0..offers.len()).filter(|&o| offers[o].left.is_none()).collect();
    let mut best: Option<(Cost, Vec<Bin>, Vec<usize>)> = None;
    for &first in if items.len() > TRY_ALL { &sold[..1] } else { &sold[..] } {
        let open = opening_order(offers, first);
        for order in &orders[..if items.len() > TRY_ALL { 1 } else { 3 }] {
            let (mut bins, mut un, mut used) = (Vec::new(), Vec::new(), vec![0; offers.len()]);
            for &i in order {
                if !place(&mut bins, items, i, offers, &open, &mut used, trim, kerf) {
                    un.push(i);
                }
            }
            for b in bins.iter_mut().filter(|b| offers[b.offer].left.is_none()) {
                for &o in &sold {
                    if !cheaper(&cost_of([o].into_iter(), offers, 0), &cost_of([b.offer].into_iter(), offers, 0)) {
                        continue;
                    }
                    let (mut one, mut n) = (Vec::new(), vec![0; offers.len()]);
                    if b.items.iter().all(|&i| place(&mut one, items, i, offers, &[o], &mut n, trim, kerf)) && one.len() == 1 {
                        *b = one.remove(0);
                    }
                }
            }
            let cost = cost_of(bins.iter().map(|b| b.offer), offers, un.len());
            if best.as_ref().is_none_or(|b| cheaper(&cost, &b.0)) {
                best = Some((cost, bins, un));
            }
        }
    }
    let Some((_, bins, un)) = best else { return (Vec::new(), (0..items.len()).collect()) };
    (bins.into_iter().map(|b| (b.offer, b.parts)).collect(), un)
}

/// Pack `items` on boards, longest first, each on the first board with room. Every length sold is tried as the usual one and
/// the least wood is kept; a board whose parts fit on a shorter one becomes that. Returns (offer, parts) for each board, and
/// the items longer than any board.
fn pack_boards(items: &[Item], offers: &[Offer], trim: f64, kerf: f64) -> (Vec<(usize, Vec<BoardPart>)>, Vec<usize>) {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = (&items[a], &items[b]);
        y.cut[0].total_cmp(&x.cut[0]).then_with(|| x.p.name.cmp(&y.p.name)).then(x.p.id.cmp(&y.p.id))
    });
    let usable = |o: usize| offers[o].size[0] - 2.0 * trim + kerf;
    let mut sold: Vec<usize> = (0..offers.len()).filter(|&o| offers[o].left.is_none()).collect();
    sold.sort_by(|&a, &b| offers[a].size[0].total_cmp(&offers[b].size[0]));
    let mut best: Option<(Cost, Vec<(usize, f64, Vec<BoardPart>)>, Vec<usize>)> = None;
    // `None`: the shortest length that holds the part
    let ways = std::iter::once(None).chain(sold.iter().copied().map(Some).filter(|_| items.len() <= TRY_ALL));
    for first in ways {
        let open = opening_order(offers, first.unwrap_or(usize::MAX));
        let mut used = vec![0usize; offers.len()];
        let mut bins: Vec<(usize, f64, Vec<BoardPart>)> = Vec::new();
        let mut un = Vec::new();
        for &i in &order {
            let it = &items[i];
            let need = it.cut[0] + kerf;
            let at = bins.iter().position(|b| usable(b.0) - b.1 + EPS >= need).or_else(|| {
                let o = *open.iter().find(|&&o| usable(o) + EPS >= need && offers[o].left.is_none_or(|n| used[o] < n))?;
                used[o] += 1;
                bins.push((o, 0.0, Vec::new()));
                Some(bins.len() - 1)
            });
            let Some(at) = at else {
                un.push(i);
                continue;
            };
            let b = &mut bins[at];
            b.2.push(BoardPart { number: it.number, id: it.p.id, name: it.p.name.clone(), x: r6(trim + b.1), length: r6(it.cut[0]) });
            b.1 += need;
        }
        for b in bins.iter_mut().filter(|b| offers[b.0].left.is_none()) {
            if let Some(&o) = sold.iter().find(|&&o| usable(o) + EPS >= b.1) {
                b.0 = o;
            }
        }
        // boards are compared by length: one price per board says nothing about which length is the better buy
        let bought = || bins.iter().filter(|b| offers[b.0].left.is_none());
        let cost = (un.len(), 0.0, bought().map(|b| offers[b.0].size[0]).sum::<f64>(), bought().count());
        if best.as_ref().is_none_or(|b| cheaper(&cost, &b.0)) {
            best = Some((cost, bins, un));
        }
    }
    let Some((_, bins, un)) = best else { return (Vec::new(), (0..items.len()).collect()) };
    (bins.into_iter().map(|(o, _, p)| (o, p)).collect(), un)
}

/// The size a part is sawn to: its own, less the banding that goes on (where that counts), plus the material's allowance.
fn cut_size(size: [f64; 3], kind: Kind, marks: &PartMarks, ms: &MaterialStock, stock: &CutStock) -> [f64; 3] {
    // a sheet's parts have its thickness, a board's its thickness and width
    let over = match kind {
        Kind::Solid => ms.over,
        Kind::Sheet => [ms.over[0], ms.over[1], 0.0],
        _ => [ms.over[0], 0.0, 0.0],
    };
    let band = |k: usize| marks.edges[k].as_ref().and_then(|n| stock.bands.get(n)).filter(|b| b.reduce).map_or(0.0, |b| b.thickness);
    // a band on a long edge takes from the width, one on an end from the length
    let less = [band(2) + band(3), band(0) + band(1), 0.0];
    std::array::from_fn(|k| if less[k] + 1e-4 < size[k] { r6(size[k] - less[k] + over[k]) } else { size[k] })
}

/// Board feet of a size, meters.
fn board_feet(t_in: f64, w_in: f64, length: f64) -> f64 {
    t_in * w_in * (length / INCH) / 144.0
}

/// The cut plan for `ids` (groups or components), or every part.
pub fn plan(m: &Model, ids: &[Id], stock: &CutStock) -> Result<Plan> {
    stock.check()?;
    let wanted = crate::plugins::wanted_parts(m, ids);
    // far more than any cut plan holds: refuse before measuring (a few of them may be flat and not count)
    if wanted.len() > MAX_PARTS * 4 {
        bail!("{} parts is more than a cut plan takes ({MAX_PARTS}); pick some of them", wanted.len());
    }
    let mut parts = crate::plugins::measure_parts(m, wanted);
    if parts.len() > MAX_PARTS {
        bail!("{} parts is more than a cut plan takes ({MAX_PARTS}); pick some of them", parts.len());
    }
    crate::parts_layout::sort_parts(&mut parts);
    let units = m.units.clone();
    let mat = |p: &Measured| p.material.clone().unwrap_or_default();
    let cross_name = |p: &Measured| lumber(p.size[2], p.size[1]).map(|l| l.0).unwrap_or_else(|| format!("{}×{} mm", mm(p.size[2]), mm(p.size[1])));
    // sheets by (material, thickness mm); boards by (material, stock name, thickness mm, width mm)
    let mut sheet_groups: BTreeMap<(String, i64), Vec<Item>> = BTreeMap::new();
    let mut board_groups: BTreeMap<(String, String, i64, i64), Vec<Item>> = BTreeMap::new();
    let mut part_out: Vec<PartOut> = Vec::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        let (marks, ms) = (PartMarks::of(m, p.id), stock.material(&mat(p)));
        let kind = match ms.kind {
            Kind::Auto if is_sheet(p.size) => Kind::Sheet,
            Kind::Auto => Kind::Board,
            k => k,
        };
        let cut = cut_size(p.size, kind, &marks, &ms, stock);
        let turn = marks.turn.unwrap_or(if ms.grain { Turn::Along } else { Turn::Any });
        let dimensional = lumber(p.size[2], p.size[1]).filter(|_| kind == Kind::Board);
        let feet = match (&dimensional, kind) {
            (_, Kind::Sheet) => 0.0,
            (Some((_, nom)), _) => board_feet(nom[0], nom[1], cut[0]),
            _ => board_feet(cut[2] / INCH, cut[1] / INCH, cut[0]) * if kind == Kind::Solid { 1.0 + ms.waste / 100.0 } else { 1.0 },
        };
        part_out.push(PartOut {
            number: i + 1,
            id: p.id,
            name: p.name.clone(),
            material: mat(p),
            size: p.size,
            cut,
            kind: match kind {
                Kind::Sheet => "sheet",
                Kind::Solid => "solid",
                _ => "board",
            },
            stock: if kind == Kind::Board { cross_name(p) } else { fmt_len(p.size[2], &units) },
            grain: kind != Kind::Sheet || ms.grain,
            turn: marks.turn,
            edges: marks.edges.clone(),
            skip: marks.skip,
            weight: r6(p.size.iter().product::<f64>() * ms.density),
            board_feet: r6(feet),
            on: None,
        });
        if marks.skip || kind == Kind::Solid {
            continue;
        }
        let item = Item { number: i + 1, p, cut, turn, edges: marks.edges };
        if kind == Kind::Sheet {
            sheet_groups.entry((mat(p), mm(p.size[2]))).or_default().push(item);
        } else {
            board_groups.entry((mat(p), cross_name(p), mm(p.size[2]), mm(p.size[1]))).or_default().push(item);
        }
    }
    let mut sheets: Vec<SheetOut> = Vec::new();
    let mut boards: Vec<BoardOut> = Vec::new();
    let mut unplaced: Vec<Unplaced> = Vec::new();
    let mut note_unplaced = |items: &[Item], idx: &[usize], reason: &str| {
        for &k in idx {
            let p = items[k].p;
            unplaced.push(Unplaced { number: items[k].number, id: p.id, name: p.name.clone(), material: mat(p), size: p.size, reason: reason.into() });
        }
    };
    for ((material, _), items) in &sheet_groups {
        let ms = stock.material(material);
        let thickness = items[0].p.size[2];
        let same = |t: f64| (t - thickness).abs() <= SAME;
        let mut offers: Vec<Offer> = ms.sheets.iter().filter(|s| s.thickness.is_none_or(same)).map(|s| Offer { size: s.size, price: s.price, left: None }).collect();
        // sizes for this very thickness are the ones it is sold in
        if ms.sheets.iter().any(|s| s.thickness.is_some_and(same)) {
            offers = ms.sheets.iter().filter(|s| s.thickness.is_some_and(same)).map(|s| Offer { size: s.size, price: s.price, left: None }).collect();
        } else {
            offers.insert(0, Offer { size: ms.sheet.unwrap_or(stock.sheet), price: ms.sheet_price, left: None });
        }
        offers.extend(ms.leftovers.iter().filter(|l| same(l.size[2])).map(|l| Offer { size: [l.size[0], l.size[1]], price: 0.0, left: Some(l.count) }));
        let (placed, un) = pack_sheets(items, &offers, stock.trim, stock.kerf);
        note_unplaced(items, &un, "bigger than a sheet");
        for (o, ps) in placed {
            let size = offers[o].size;
            let used: f64 = ps.iter().map(|p| p.w * p.h).sum();
            let index = sheets.len() + 1;
            for p in &ps {
                part_out[p.number - 1].on = Some(index);
            }
            sheets.push(SheetOut { index, material: material.clone(), thickness, size, grain: ms.grain, parts: ps, waste_pct: r2(100.0 * (1.0 - used / (size[0] * size[1]))), price: offers[o].price, leftover: offers[o].left.is_some() });
        }
    }
    for ((material, name, _, _), items) in &board_groups {
        let ms = stock.material(material);
        let lengths = stock.lengths_by_size.get(name).or(ms.board_lengths.as_ref()).unwrap_or(&stock.board_lengths);
        let p0 = items[0].p;
        let cross = [p0.size[2], p0.size[1]];
        let mut offers: Vec<Offer> = lengths.iter().map(|l| Offer { size: [*l, 0.0], price: ms.board_price, left: None }).collect();
        offers.extend(ms.leftovers.iter().filter(|l| (l.size[2] - cross[0]).abs() <= SAME && (l.size[1] - cross[1]).abs() <= SAME).map(|l| Offer { size: [l.size[0], 0.0], price: 0.0, left: Some(l.count) }));
        let (placed, un) = pack_boards(items, &offers, stock.trim, stock.kerf);
        note_unplaced(items, &un, "longer than any board");
        // board feet by the nominal size for dimensional lumber, the actual size for the rest
        let (t_in, w_in) = match lumber(p0.size[2], p0.size[1]) {
            Some((_, nom)) => (nom[0], nom[1]),
            None => (cross[0] / INCH, cross[1] / INCH),
        };
        for (o, ps) in placed {
            let length = offers[o].size[0];
            let used: f64 = ps.iter().map(|p| p.length).sum();
            let index = boards.len() + 1;
            for p in &ps {
                part_out[p.number - 1].on = Some(index);
            }
            boards.push(BoardOut { index, material: material.clone(), stock: name.clone(), length, cross, parts: ps, waste_pct: r2(100.0 * (1.0 - used / length)), board_feet: r6(board_feet(t_in, w_in, length)), leftover: offers[o].left.is_some() });
        }
    }
    unplaced.sort_by_key(|u| u.number);
    // what it costs, per material
    let made = || part_out.iter().filter(|p| !p.skip);
    let mut names: Vec<String> = made().filter(|p| p.on.is_some() || p.kind == "solid").map(|p| p.material.clone()).collect();
    names.sort();
    names.dedup();
    let mut by_material = Vec::new();
    let mut total = 0.0;
    for name in names {
        let ms = stock.material(&name);
        let of: Vec<&SheetOut> = sheets.iter().filter(|s| s.material == name && !s.leftover).collect();
        let bs: Vec<&BoardOut> = boards.iter().filter(|b| b.material == name && !b.leftover).collect();
        let leftovers = sheets.iter().filter(|s| s.material == name && s.leftover).count() + boards.iter().filter(|b| b.material == name && b.leftover).count();
        // + 0.0: an empty f64 sum is -0.0, which printed as "-0.00" board ft for a sheet-only material (#356)
        let solid: f64 = made().filter(|p| p.kind == "solid" && p.material == name).map(|p| p.board_feet).sum::<f64>() + 0.0;
        let bf: f64 = bs.iter().map(|b| b.board_feet).sum::<f64>() + 0.0;
        let boards_cost = if ms.board_foot_price > 0.0 { bf * ms.board_foot_price } else { bs.len() as f64 * ms.board_price };
        let cost = r2(of.iter().map(|s| s.price).sum::<f64>() + boards_cost + solid * ms.board_foot_price);
        let priced = of.iter().all(|s| s.price > 0.0) && (bs.is_empty() || ms.board_foot_price > 0.0 || ms.board_price > 0.0) && (solid <= 0.0 || ms.board_foot_price > 0.0);
        total += cost;
        let weight = made().filter(|p| p.material == name).map(|p| p.weight).sum::<f64>() + 0.0;
        by_material.push(MaterialCost { material: name, sheets: of.len(), boards: bs.len(), leftovers, board_feet: r2(bf + solid), weight: r2(weight), cost, priced });
    }
    // the banding: each edge is as long as the part, and a little more
    let mut rolls: BTreeMap<String, (usize, f64)> = BTreeMap::new();
    for p in made() {
        for (k, name) in p.edges.iter().enumerate() {
            let Some(name) = name else { continue };
            let roll = rolls.entry(name.clone()).or_default();
            roll.0 += 1;
            roll.1 += p.size[if k < 2 { 0 } else { 1 }] + stock.bands.get(name).cloned().unwrap_or_default().over;
        }
    }
    let bands: Vec<BandOut> = rolls
        .into_iter()
        .map(|(name, (edges, length))| {
            let price = stock.bands.get(&name).map_or(0.0, |b| b.price);
            total += r2(length * price);
            BandOut { name, edges, length: r6(length), cost: r2(length * price), priced: price > 0.0 }
        })
        .collect();
    Ok(Plan { units, stock: stock.clone(), parts: part_out, sheets, boards, unplaced, by_material, bands, total: r2(total) })
}

/// Parts that are cut the same way, one line of the parts list.
#[derive(Clone, Debug, Serialize)]
pub struct Line {
    pub material: String,
    pub kind: &'static str,
    pub stock: String,
    pub name: String,
    pub qty: usize,
    pub numbers: Vec<usize>,
    pub ids: Vec<Id>,
    pub size: [f64; 3],
    pub cut: [f64; 3],
    pub edges: [Option<String>; 4],
    pub turn: Option<Turn>,
    pub skip: bool,
    /// of all of them, kg (0: the material has no density)
    pub weight: f64,
    pub board_feet: f64,
}

/// A copy is the same part: "Shelf copy" and "Shelf copy copy" are shelves.
fn own_name(name: &str) -> &str {
    let mut n = name.trim();
    while let Some(s) = n.strip_suffix(" copy").filter(|s| !s.trim().is_empty()) {
        n = s.trim_end();
    }
    n
}

impl Plan {
    /// The parts list: the same part with the same size, material and marks is one line with a count, by material and
    /// thickness (thickest first), longest first.
    pub fn lines(&self) -> Vec<Line> {
        let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut out: Vec<Line> = Vec::new();
        for p in &self.parts {
            let name = own_name(&p.name);
            let key = format!("{:?}", (&p.material, p.kind, name, p.size.map(|v| (v * 1e4).round() as i64), &p.edges, p.turn, p.skip));
            let k = *at.entry(key).or_insert_with(|| {
                out.push(Line { material: p.material.clone(), kind: p.kind, stock: p.stock.clone(), name: name.to_string(), qty: 0, numbers: vec![], ids: vec![], size: p.size, cut: p.cut, edges: p.edges.clone(), turn: p.turn, skip: p.skip, weight: 0.0, board_feet: 0.0 });
                out.len() - 1
            });
            let l = &mut out[k];
            l.qty += 1;
            l.numbers.push(p.number);
            l.ids.push(p.id);
            l.weight += p.weight;
            l.board_feet += p.board_feet;
        }
        for l in &mut out {
            (l.weight, l.board_feet) = (r2(l.weight), r2(l.board_feet));
        }
        out.sort_by(|a, b| a.material.cmp(&b.material).then(b.size[2].total_cmp(&a.size[2])).then_with(|| a.stock.cmp(&b.stock)).then(a.numbers[0].cmp(&b.numbers[0])));
        out
    }

    /// The parts list as a spreadsheet file: numbers in millimeters, or inches for an imperial model.
    pub fn list_csv(&self) -> String {
        let (unit, k, digits) = if self.imperial() { ("in", 1.0 / INCH, 4) } else { ("mm", 1000.0, 1) };
        // a spreadsheet runs a cell that starts like a formula: a name is only a name
        let cell = |s: &str| {
            let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.to_string() };
            if s.contains(['"', ',', '\n', '\r', ';']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
        };
        let len = |v: f64| {
            let t = format!("{:.digits$}", v * k);
            t.trim_end_matches('0').trim_end_matches('.').to_string()
        };
        let mut head: Vec<String> = ["No.", "Part", "Qty", "Material", "Stock"].map(String::from).into();
        head.extend(["Length", "Width", "Thickness", "Cut length", "Cut width", "Cut thickness"].map(|h| format!("{h} ({unit})")));
        head.extend(["Long edge 1", "Long edge 2", "Short edge 1", "Short edge 2", "Lies", "Board ft", "Weight (kg)"].map(String::from));
        // the mark that tells Excel the file is UTF-8
        let mut out = format!("\u{feff}{}\r\n", head.join(","));
        for l in self.lines().iter().filter(|l| !l.skip) {
            let mut row = vec![cell(&l.numbers.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" ")), cell(&l.name), l.qty.to_string(), cell(&l.material), cell(&l.stock)];
            row.extend(l.size.iter().chain(&l.cut).map(|v| len(*v)));
            row.extend(l.edges.iter().map(|e| cell(e.as_deref().unwrap_or(""))));
            row.push(match l.turn {
                Some(Turn::Along) => "along the grain".into(),
                Some(Turn::Across) => "across the grain".into(),
                Some(Turn::Any) => "any way".into(),
                None => String::new(),
            });
            row.push(if l.kind == "sheet" { String::new() } else { l.board_feet.to_string() });
            row.push(if l.weight > 0.0 { l.weight.to_string() } else { String::new() });
            out += &(row.join(",") + "\r\n");
        }
        out
    }
}

impl Plan {
    fn imperial(&self) -> bool {
        matches!(self.units.as_str(), "ft" | "in")
    }

    /// After the Total, the materials it leaves out because they have no price: " (no price: Pine)", or "" (#356).
    pub fn unpriced_note(&self) -> String {
        let all: Vec<String> = self.by_material.iter().filter(|c| !c.priced).map(|c| Self::name_of(&c.material)).chain(self.bands.iter().filter(|b| !b.priced).map(|b| b.name.clone())).collect();
        // a model with many unpriced materials, or one with a very long name, still makes a short line
        let names: Vec<String> = all.iter().take(6).map(|n| if n.chars().count() > 30 { format!("{}...", n.chars().take(30).collect::<String>()) } else { n.clone() }).collect();
        let more = if all.len() > 6 { format!(" and {} more", all.len() - 6) } else { String::new() };
        if names.is_empty() { String::new() } else { format!(" (no price: {}{})", names.join(", "), more) }
    }

    /// Waste over everything bought, a percent: the stock's area (sheets) and length (boards) that is not a part.
    pub fn waste_pct(&self) -> f64 {
        let mut bought = 0.0;
        let mut used = 0.0;
        for s in &self.sheets {
            bought += s.size[0] * s.size[1];
            used += s.parts.iter().map(|p| p.w * p.h).sum::<f64>();
        }
        for b in &self.boards {
            let a = b.length * b.cross[1];
            bought += a;
            used += b.parts.iter().map(|p| p.length).sum::<f64>() * b.cross[1];
        }
        if bought <= 0.0 {
            0.0
        } else {
            r2(100.0 * (1.0 - used / bought))
        }
    }

    /// The labels: one per part, in part-number order.
    pub fn labels(&self) -> Vec<Value> {
        let u = &self.units;
        self.parts
            .iter()
            .filter(|p| !p.skip)
            .map(|p| {
                let place = match (p.on, p.kind) {
                    (Some(n), "sheet") => format!("Sheet {n} of {}", self.sheets.len()),
                    (Some(n), _) => format!("Board {n} of {}", self.boards.len()),
                    (None, "solid") => "solid wood".to_string(),
                    (None, _) => "not placed".to_string(),
                };
                json!({
                    "number": p.number, "id": p.id, "name": p.name, "material": p.material, "stock": p.stock, "grain": p.grain, "on": p.on,
                    "size": p.size, "size_text": format!("{} × {} × {}", fmt_len(p.size[0], u), fmt_len(p.size[1], u), fmt_len(p.size[2], u)), "place": place,
                    "bands": p.edges.iter().enumerate().filter_map(|(k, e)| e.as_ref().map(|e| (k, e))).fold(BTreeMap::<&String, [usize; 2]>::new(), |mut m, (k, e)| {
                        m.entry(e).or_default()[k / 2] += 1;
                        m
                    }).iter().map(|(e, [l, s])| format!("{e}: {l} long, {s} short")).collect::<Vec<_>>().join(" · "),
                })
            })
            .collect()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "units": self.units,
            "kerf": self.stock.kerf, "trim": self.stock.trim,
            "parts": self.parts, "sheets": self.sheets, "boards": self.boards, "unplaced": self.unplaced,
            "lines": self.lines(), "bands": self.bands,
            "summary": {"parts": self.parts.iter().filter(|p| !p.skip).count(), "skipped": self.parts.iter().filter(|p| p.skip).count(), "weight": r2(self.by_material.iter().map(|c| c.weight).sum::<f64>()), "sheets": self.sheets.len(), "boards": self.boards.len(), "unplaced": self.unplaced.len(), "waste_pct": self.waste_pct()},
            "cost": {"currency": self.stock.currency, "total": self.total, "by_material": self.by_material},
            "stock": self.stock,
        })
    }
}

// ---- drawing -------------------------------------------------------------------------------------------------------

const MARGIN: f64 = 10.0;

fn pen(w: f64, rgb: [u8; 3]) -> Pen {
    Pen::new(w, rgb)
}

fn rect(x: f64, y: f64, w: f64, h: f64, stroke: Option<Pen>, fill: Option<[u8; 3]>) -> Prim {
    Prim::Path(PathPrim { segs: vec![Seg::M([x, y]), Seg::L([x + w, y]), Seg::L([x + w, y + h]), Seg::L([x, y + h]), Seg::Z], pen: stroke, fill: fill.map(|rgb| Fill { rgb, even_odd: false }), prov: None })
}

fn line(a: [f64; 2], b: [f64; 2], p: Pen) -> Prim {
    Prim::Path(PathPrim { segs: vec![Seg::M(a), Seg::L(b)], pen: Some(p), fill: None, prov: None })
}

fn text(x: f64, y: f64, size: f64, bold: bool, s: &str) -> Prim {
    Prim::Text(TextPrim { at: [x, y], size, bold, rgb: BLACK, angle: 0.0, text: s.to_string(), role: Role::Paragraph })
}

/// `s` cut short with an ellipsis until it is at most `max` wide.
fn fit(s: &str, size: f64, bold: bool, max: f64) -> String {
    if font::width(s, size, bold) <= max {
        return s.to_string();
    }
    let mut v: Vec<char> = s.chars().collect();
    while !v.is_empty() {
        v.pop();
        let t: String = v.iter().collect::<String>() + "…";
        if font::width(&t, size, bold) <= max {
            return t;
        }
    }
    String::new()
}

/// Text centered on a box, as big as fits (at most `size`), or nothing when it would be unreadably small.
fn centered(items: &mut Vec<Prim>, bx: [f64; 4], size: f64, bold: bool, s: &str, dy: f64) {
    let mut sz = size;
    while sz >= 1.6 && font::width(s, sz, bold) > bx[2] - 1.0 {
        sz -= 0.2;
    }
    if sz < 1.6 || sz > bx[3] - 0.5 {
        return;
    }
    let w = font::width(s, sz, bold);
    items.push(text(bx[0] + (bx[2] - w) / 2.0, bx[1] + bx[3] / 2.0 + sz * 0.35 + dy, sz, bold, s));
}

const TINTS: [[u8; 3]; 4] = [[236, 222, 196], [222, 232, 210], [210, 224, 236], [238, 214, 214]];

impl Plan {
    fn paper(&self, paper: Option<&str>) -> Result<(f64, f64)> {
        Ok(match paper.map(str::to_ascii_lowercase).as_deref() {
            Some("a4") => (297.0, 210.0),
            Some("letter") => (279.4, 215.9),
            None => {
                if self.imperial() {
                    (279.4, 215.9)
                } else {
                    (297.0, 210.0)
                }
            }
            Some(o) => bail!("paper is \"a4\" or \"letter\" (got {o:?})"),
        })
    }

    fn name_of(m: &str) -> String {
        if m.is_empty() {
            "No material".into()
        } else {
            m.to_string()
        }
    }

    /// The diagrams, one page each: a summary, then every sheet, then boards (as many to a page as fit).
    pub fn diagram_pages(&self, paper: Option<&str>) -> Result<Vec<Page>> {
        let (pw, ph) = self.paper(paper)?;
        let u = &self.units;
        let mut pages = Vec::new();
        // the summary
        let mut p = Page::new(pw, ph);
        p.title = "Cutting diagrams".into();
        let mut y = MARGIN + 6.0;
        p.items.push(text(MARGIN, y, 7.0, true, "Cutting plan"));
        y += 9.0;
        let s = &self.stock;
        let lines = [
            format!("{} parts: {} sheet{}, {} board{}, waste {}%", self.parts.len(), self.sheets.len(), if self.sheets.len() == 1 { "" } else { "s" }, self.boards.len(), if self.boards.len() == 1 { "" } else { "s" }, self.waste_pct()),
            format!("Saw kerf {} · trim {}", fmt_len(s.kerf, u), fmt_len(s.trim, u)),
        ];
        for l in lines {
            p.items.push(text(MARGIN, y, 4.0, false, &l));
            y += 6.0;
        }
        y += 3.0;
        p.items.push(text(MARGIN, y, 4.0, true, "Material"));
        for (x, h) in [(110.0, "Sheets"), (140.0, "Boards"), (170.0, "Board ft"), (205.0, "Cost")] {
            p.items.push(text(x, y, 4.0, true, h));
        }
        y += 6.0;
        for c in &self.by_material {
            if y > ph - MARGIN - 20.0 {
                break;
            }
            p.items.push(text(MARGIN, y, 3.8, false, &fit(&Self::name_of(&c.material), 3.8, false, 95.0)));
            p.items.push(text(110.0, y, 3.8, false, &c.sheets.to_string()));
            p.items.push(text(140.0, y, 3.8, false, &c.boards.to_string()));
            // a sheet-only material has no boards, so no board feet: a dash, not 0.00 (#356)
            p.items.push(text(170.0, y, 3.8, false, &if c.boards == 0 { "–".to_string() } else { format!("{:.2}", c.board_feet) }));
            p.items.push(text(205.0, y, 3.8, false, &if c.priced { format!("{}{:.2}", s.currency, c.cost) } else { "no price".into() }));
            y += 5.5;
        }
        for b in &self.bands {
            if y > ph - MARGIN - 20.0 {
                break;
            }
            let m = if self.imperial() { format!("{:.1} ft", b.length / 0.3048) } else { format!("{:.1} m", b.length) };
            p.items.push(text(MARGIN, y, 3.8, false, &fit(&format!("Edge banding {}", b.name), 3.8, false, 95.0)));
            p.items.push(text(110.0, y, 3.8, false, &format!("{m}, {} edges", b.edges)));
            p.items.push(text(205.0, y, 3.8, false, &if b.priced { format!("{}{:.2}", s.currency, b.cost) } else { "no price".into() }));
            y += 5.5;
        }
        y += 3.0;
        p.items.push(text(MARGIN, y, 4.5, true, &format!("Total {}{:.2}{}", s.currency, self.total, self.unpriced_note())));
        y += 8.0;
        if !self.unplaced.is_empty() {
            p.items.push(text(MARGIN, y, 4.0, true, &format!("{} part{} fit on no stock:", self.unplaced.len(), if self.unplaced.len() == 1 { "" } else { "s" })));
            y += 5.5;
            for un in self.unplaced.iter().take(8) {
                p.items.push(text(MARGIN, y, 3.6, false, &format!("#{} {} ({})", un.number, un.name, un.reason)));
                y += 5.0;
            }
        }
        pages.push(p);
        pages.extend(self.list_pages(pw, ph));
        // the sheets
        for sh in &self.sheets {
            let mut p = Page::new(pw, ph);
            p.title = format!("Sheet {}", sh.index);
            let head = format!("Sheet {} of {}: {} {}", sh.index, self.sheets.len(), Self::name_of(&sh.material), fmt_len(sh.thickness, u));
            p.items.push(text(MARGIN, MARGIN + 5.0, 5.5, true, &head));
            let sub = format!("{} × {} · {} parts · waste {}%{}", fmt_len(sh.size[0], u), fmt_len(sh.size[1], u), sh.parts.len(), sh.waste_pct, if sh.grain { " · grain runs along the long side" } else { "" }) + if sh.leftover { " · a leftover" } else { "" };
            p.items.push(text(MARGIN, MARGIN + 11.0, 3.6, false, &sub));
            let (ax, ay, aw, ah) = (MARGIN, MARGIN + 16.0, pw - 2.0 * MARGIN, ph - 2.0 * MARGIN - 16.0);
            let k = (aw / sh.size[0]).min(ah / sh.size[1]);
            p.items.push(rect(ax, ay, sh.size[0] * k, sh.size[1] * k, Some(pen(0.5, BLACK)), Some([250, 247, 240])));
            for (n, q) in sh.parts.iter().enumerate() {
                let b = [ax + q.x * k, ay + q.y * k, q.w * k, q.h * k];
                p.items.push(rect(b[0], b[1], b[2], b[3], Some(pen(0.25, BLACK)), Some(TINTS[n % TINTS.len()])));
                // banded sides: a heavy line just inside the edge
                let i = 0.6;
                let (l, t, r, bt) = (b[0] + i, b[1] + i, b[0] + b[2] - i, b[1] + b[3] - i);
                for (_, (a, z)) in q.band.iter().zip([([l, t], [r, t]), ([r, t], [r, bt]), ([l, bt], [r, bt]), ([l, t], [l, bt])]).filter(|(on, _)| **on) {
                    p.items.push(line(a, z, pen(0.9, [190, 60, 40])));
                }
                centered(&mut p.items, b, 6.0, true, &format!("#{}", q.number), -3.5);
                centered(&mut p.items, b, 3.2, false, &q.name, 1.5);
                centered(&mut p.items, b, 2.8, false, &format!("{} × {}", fmt_len(q.w, u), fmt_len(q.h, u)), 5.0);
            }
            pages.push(p);
        }
        // the boards, as many to a page as fit
        let pitch = 17.0;
        let per = (((ph - 2.0 * MARGIN - 12.0) / pitch).floor() as usize).max(1);
        let longest = self.boards.iter().map(|b| b.length).fold(0.0, f64::max);
        for (pi, chunk) in self.boards.chunks(per).enumerate() {
            let mut p = Page::new(pw, ph);
            p.title = format!("Boards {}", pi + 1);
            p.items.push(text(MARGIN, MARGIN + 5.0, 5.5, true, &format!("Boards, page {} of {}", pi + 1, self.boards.len().div_ceil(per))));
            let k = (pw - 2.0 * MARGIN) / longest;
            for (r, b) in chunk.iter().enumerate() {
                let y0 = MARGIN + 12.0 + r as f64 * pitch;
                let head = format!("Board {} of {}: {} {} · {} · waste {}%", b.index, self.boards.len(), b.stock, Self::name_of(&b.material), fmt_len(b.length, u), b.waste_pct) + if b.leftover { " · a leftover" } else { "" };
                p.items.push(text(MARGIN, y0 + 3.0, 3.6, true, &head));
                p.items.push(rect(MARGIN, y0 + 4.5, b.length * k, 9.0, Some(pen(0.4, BLACK)), Some([250, 247, 240])));
                for (i, q) in b.parts.iter().enumerate() {
                    let bx = [MARGIN + q.x * k, y0 + 4.5, q.length * k, 9.0];
                    p.items.push(rect(bx[0], bx[1], bx[2], bx[3], Some(pen(0.25, BLACK)), Some(TINTS[i % TINTS.len()])));
                    centered(&mut p.items, bx, 4.0, true, &format!("#{} {} · {}", q.number, q.name, fmt_len(q.length, u)), 0.0);
                }
            }
            pages.push(p);
        }
        Ok(pages)
    }

    /// The parts list, as many lines to a page as fit.
    fn list_pages(&self, pw: f64, ph: f64) -> Vec<Page> {
        let u = &self.units;
        let lines: Vec<Line> = self.lines().into_iter().filter(|l| !l.skip).collect();
        let (top, pitch) = (MARGIN + 18.0, 5.5);
        let per = (((ph - MARGIN - top) / pitch).floor() as usize).max(1);
        let cols = [(0.0, 9.0, "Qty"), (10.0, 52.0, "Part"), (64.0, 44.0, "Material"), (110.0, 52.0, "Size"), (164.0, 52.0, "Cut to"), (218.0, pw - 2.0 * MARGIN - 218.0, "Banding")];
        let size = |s: [f64; 3]| format!("{} × {} × {}", fmt_len(s[0], u), fmt_len(s[1], u), fmt_len(s[2], u));
        let of = lines.len().div_ceil(per);
        lines
            .chunks(per)
            .enumerate()
            .map(|(n, chunk)| {
                let mut p = Page::new(pw, ph);
                p.title = format!("Parts {}", n + 1);
                p.items.push(text(MARGIN, MARGIN + 5.0, 5.5, true, &if of > 1 { format!("Parts list, page {} of {of}", n + 1) } else { "Parts list".into() }));
                for (x, _, h) in cols {
                    p.items.push(text(MARGIN + x, MARGIN + 13.0, 3.6, true, h));
                }
                for (r, l) in chunk.iter().enumerate() {
                    let y = top + r as f64 * pitch;
                    p.items.push(line([MARGIN, y - 3.9], [pw - MARGIN, y - 3.9], pen(0.1, [200, 200, 200])));
                    let count = |r: std::ops::Range<usize>| l.edges[r].iter().flatten().count();
                    let bands = if count(0..4) == 0 { String::new() } else { format!("{} long, {} short", count(0..2), count(2..4)) };
                    let cells = [l.qty.to_string(), l.name.clone(), format!("{} {}", Self::name_of(&l.material), l.stock), size(l.size), if l.cut == l.size { String::new() } else { size(l.cut) }, bands];
                    for ((x, w, _), c) in cols.iter().zip(cells) {
                        p.items.push(text(MARGIN + x, y, 3.2, false, &fit(&c, 3.2, false, w - 1.0)));
                    }
                }
                p
            })
            .collect()
    }

    /// The diagrams as a PDF.
    pub fn diagrams_pdf(&self, paper: Option<&str>) -> Result<Vec<u8>> {
        pdf::write(&Doc { title: "Cutting diagrams".into(), lang: String::new(), pages: self.diagram_pages(paper)? })
    }

    /// The diagrams as one SVG: the pages one under another.
    pub fn diagrams_svg(&self, paper: Option<&str>) -> Result<String> {
        let pages = self.diagram_pages(paper)?;
        let mut all = Page::new(pages[0].w, pages.iter().map(|p| p.h).sum());
        all.title = "Cutting diagrams".into();
        let mut dy = 0.0;
        for p in pages {
            for it in p.items {
                all.items.push(shift(it, dy));
            }
            dy += p.h;
            // a rule between pages
            all.items.push(line([0.0, dy], [p.w, dy], pen(0.2, [180, 180, 180])));
        }
        Ok(svg::page(&all))
    }

    /// The label sheets as a PDF: a grid of labels, one per part.
    pub fn labels_pdf(&self, paper: Option<&str>) -> Result<Vec<u8>> {
        let (w, h) = self.paper(paper)?;
        // portrait
        let (pw, ph) = (w.min(h), w.max(h));
        let (lw, lh) = (63.5, 38.1);
        let cols = (((pw - 10.0) / lw).floor() as usize).max(1);
        let rows = (((ph - 20.0) / lh).floor() as usize).max(1);
        let (x0, y0) = ((pw - cols as f64 * lw) / 2.0, (ph - rows as f64 * lh) / 2.0);
        let labels = self.labels();
        let mut pages = Vec::new();
        if labels.is_empty() {
            bail!("there are no parts to label");
        }
        for chunk in labels.chunks(cols * rows) {
            let mut p = Page::new(pw, ph);
            p.title = "Part labels".into();
            for (i, l) in chunk.iter().enumerate() {
                let (c, r) = (i % cols, i / cols);
                let (x, y) = (x0 + c as f64 * lw, y0 + r as f64 * lh);
                let s = |k: &str| l[k].as_str().unwrap_or_default().to_string();
                p.items.push(rect(x, y, lw, lh, Some(pen(0.15, [150, 150, 150])), None));
                let num = format!("#{}", l["number"]);
                p.items.push(text(x + 3.0, y + 10.0, 9.0, true, &num));
                let nx = x + 4.0 + font::width(&num, 9.0, true);
                p.items.push(text(nx, y + 9.0, 4.2, true, &fit(&s("name"), 4.2, true, x + lw - 3.0 - nx)));
                p.items.push(text(x + 3.0, y + 17.0, 4.0, false, &fit(&s("size_text"), 4.0, false, lw - 6.0)));
                let mat = if s("material").is_empty() { s("stock") } else { format!("{} · {}", s("material"), s("stock")) };
                p.items.push(text(x + 3.0, y + 22.5, 3.4, false, &fit(&mat, 3.4, false, lw - 6.0)));
                p.items.push(text(x + 3.0, y + 27.5, 3.4, false, &fit(&s("place"), 3.4, false, lw - 6.0)));
                if !s("bands").is_empty() {
                    p.items.push(text(x + 3.0, y + 31.0, 2.6, false, &fit(&s("bands"), 2.6, false, lw - 6.0)));
                }
                // the grain arrow runs along the part's length
                let ay = y + lh - 4.0;
                if l["grain"] == true {
                    let (a, b) = (x + 4.0, x + lw - 4.0);
                    let pn = pen(0.35, BLACK);
                    p.items.push(line([a, ay], [b, ay], pn.clone()));
                    for (tip, dir) in [(a, 1.0), (b, -1.0)] {
                        p.items.push(line([tip, ay], [tip + dir * 2.0, ay - 1.0], pn.clone()));
                        p.items.push(line([tip, ay], [tip + dir * 2.0, ay + 1.0], pn.clone()));
                    }
                    p.items.push(text(x + lw / 2.0 - font::width("grain", 2.6, false) / 2.0, ay - 1.5, 2.6, false, "grain"));
                } else {
                    p.items.push(text(x + 3.0, ay + 1.0, 2.8, false, "no grain direction"));
                }
            }
            pages.push(p);
        }
        pdf::write(&Doc { title: "Part labels".into(), lang: String::new(), pages })
    }
}

fn shift(p: Prim, dy: f64) -> Prim {
    match p {
        Prim::Path(mut q) => {
            for s in &mut q.segs {
                *s = match *s {
                    Seg::M(a) => Seg::M([a[0], a[1] + dy]),
                    Seg::L(a) => Seg::L([a[0], a[1] + dy]),
                    Seg::C(a, b, c) => Seg::C([a[0], a[1] + dy], [b[0], b[1] + dy], [c[0], c[1] + dy]),
                    Seg::Z => Seg::Z,
                };
            }
            Prim::Path(q)
        }
        Prim::Text(mut t) => {
            t.at[1] += dy;
            Prim::Text(t)
        }
        other => other,
    }
}
