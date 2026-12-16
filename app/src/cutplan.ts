// Tools > Cut plan: what to ask the engine for, and what to draw from its answer.
// The engine's `cut_stock` / `cut_plan` commands do the packing (core/src/cutplan.rs, docs/dev/woodworker.md); this is
// the stock form's numbers, the cutting diagram's shapes and the money and size words.
import type { Sel } from "./selection";
import { parseLength, parseLengths } from "./units";

export interface Placed {
  number: number;
  id: number;
  name: string;
  x: number;
  y: number;
  w: number;
  h: number;
  rotated: boolean;
  /** which sides are banded as it lies: top, right, bottom, left */
  band?: boolean[];
}
export interface SheetPlan {
  index: number;
  material: string;
  thickness: number;
  size: [number, number];
  grain: boolean;
  parts: Placed[];
  waste_pct: number;
  /** one the person already has */
  leftover?: boolean;
}
export interface BoardPart {
  number: number;
  id: number;
  name: string;
  x: number;
  length: number;
}
export interface BoardPlan {
  index: number;
  material: string;
  stock: string;
  length: number;
  cross: [number, number];
  parts: BoardPart[];
  waste_pct: number;
  board_feet: number;
  leftover?: boolean;
}
export type CutKind = "auto" | "sheet" | "board" | "solid";
export interface Band {
  thickness: number;
  price: number;
  reduce: boolean;
  over: number;
}
/** The banding of a part by name: its two long edges, then its two short ones. */
export type Edges = [string | null, string | null, string | null, string | null];
/** Parts that are cut the same way: one line of the parts list. */
export interface Line {
  material: string;
  kind: "sheet" | "board" | "solid";
  stock: string;
  name: string;
  qty: number;
  numbers: number[];
  ids: number[];
  size: number[];
  cut: number[];
  edges: (string | null)[];
  turn: "along" | "across" | "any" | null;
  skip: boolean;
  weight: number;
  board_feet: number;
}
export interface MaterialStock {
  sheet?: [number, number] | null;
  board_lengths?: number[] | null;
  grain: boolean;
  sheet_price: number;
  board_price: number;
  board_foot_price: number;
  kind?: CutKind;
  over?: number[];
  sheets?: { size: [number, number]; thickness?: number | null; price: number }[];
  leftovers?: { size: [number, number, number]; count: number }[];
  density?: number;
  waste?: number;
}
export interface Stock {
  kerf: number;
  trim: number;
  sheet: [number, number];
  board_lengths: number[];
  lengths_by_size: Record<string, number[]>;
  currency: string;
  materials: Record<string, MaterialStock>;
  bands?: Record<string, Band>;
}
export interface MaterialCost {
  material: string;
  sheets: number;
  boards: number;
  leftovers: number;
  board_feet: number;
  weight: number;
  cost: number;
  priced: boolean;
}
export interface CutPlanReply {
  ok?: boolean;
  units: string;
  sheets: SheetPlan[];
  boards: BoardPlan[];
  unplaced: { number: number; name: string; reason: string }[];
  parts: { number: number; name: string; material: string; kind: string; on: number | null }[];
  lines: Line[];
  bands: { name: string; edges: number; length: number; cost: number; priced: boolean }[];
  summary: { parts: number; skipped: number; weight: number; sheets: number; boards: number; unplaced: number; waste_pct: number };
  cost: { currency: string; total: number; by_material: MaterialCost[] };
  stock: Stock;
  [key: string]: unknown;
}

/** Sizes are typed in millimetres, or inches for an imperial model. */
export const stockUnits = (modelUnits: string): "mm" | "in" => (modelUnits === "ft" || modelUnits === "in" ? "in" : "mm");

const INCH = 0.0254;

/** A length in meters as the form shows it: whole millimetres, or inches to 1/16 as a decimal. */
export function lengthText(m: number, units: "mm" | "in"): string {
  if (units === "mm") return String(Math.round(m * 1000));
  return String(Math.round((m / INCH) * 16) / 16);
}

/** A length as words: 2440 mm, or 96" for an imperial model. */
export function lengthWords(m: number, units: "mm" | "in"): string {
  return units === "mm" ? `${Math.round(m * 1000)} mm` : `${lengthText(m, "in")}"`;
}

/** A size too fine for sixteenths (banding, a sheet's thickness): tenths of a millimetre, or thousandths of an inch. */
export const fineText = (m: number, units: "mm" | "in"): string => String(units === "mm" ? Math.round(m * 1e4) / 10 : Math.round((m / INCH) * 1000) / 1000);

export const sizeWords = (size: number[], units: "mm" | "in"): string => size.map((v) => lengthWords(v, units)).join(" × ");

const LB = 0.45359237;
/** kg for a cubic meter in a pound for a cubic foot */
const LB_FT3 = 16.018463;
export const weightWords = (kg: number, units: "mm" | "in"): string => (units === "mm" ? `${kg.toFixed(1)} kg` : `${(kg / LB).toFixed(1)} lb`);
export const bandLength = (m: number, units: "mm" | "in"): string => (units === "mm" ? `${m.toFixed(1)} m` : `${(m / 0.3048).toFixed(1)} ft`);

/** The parts list in its sections, one for each material and thickness (or lumber size). */
export function linesByStock(lines: Line[]) {
  const all = new Map<string, { key: string; material: string; stock: string; kind: Line["kind"]; qty: number; weight: number; lines: Line[] }>();
  for (const l of lines) {
    const key = `${l.material}|${l.kind}|${l.stock}`;
    const g = all.get(key) ?? { key, material: l.material, stock: l.stock, kind: l.kind, qty: 0, weight: 0, lines: [] };
    g.lines.push(l);
    if (!l.skip) {
      g.qty += l.qty;
      g.weight += l.weight;
    }
    all.set(key, g);
  }
  return [...all.values()];
}

/** The banding a click puts on: the one being typed, the one picked, the first the model has, or `usual`. */
export const bandOf = (typed: string, picked: string, names: string[], usual: string): string => typed.trim() || (names.includes(picked) ? picked : names[0]) || usual;

/** An edge clicked: it gets `band`, or none when it has that one already. */
export const toggleEdge = (edges: Edges, k: number, band: string): Edges => edges.map((e, i) => (i !== k ? e : e === band ? null : band)) as Edges;

export function money(currency: string, v: number): string {
  return `${currency}${v.toFixed(2)}`;
}

/** The groups and components the person has picked; none: every part. */
export function planCommand(sel: Sel): Record<string, unknown> {
  const ids = [...sel.groups, ...sel.instances];
  return { cmd: "cut_plan", ...(ids.length ? { ids } : {}) };
}

/** The form's text for the stock: what each field shows. */
export interface StockForm {
  kerf: string;
  trim: string;
  sheet: string;
  boardLengths: string;
  currency: string;
  materials: Record<string, { sheetPrice: string; boardPrice: string; boardFootPrice: string; grain: boolean; kind: CutKind; over: string; sizes: string; leftovers: string; density: string; waste: string }>;
  bands: { name: string; thickness: string; price: string; reduce: boolean }[];
  /** bandings taken off the list */
  gone: string[];
}

const price = (v: number | undefined) => (v ? String(v) : "");

export function formFromStock(s: Stock, units: "mm" | "in", used: string[]): StockForm {
  const len = (v: number) => lengthText(v, units);
  const fine = (v: number) => fineText(v, units);
  const per = units === "mm" ? 1 : 0.3048;
  const names = [...new Set([...used, ...Object.keys(s.materials)])].sort();
  return {
    kerf: lengthText(s.kerf, units),
    trim: lengthText(s.trim, units),
    sheet: s.sheet.map((v) => lengthText(v, units)).join(" × "),
    boardLengths: s.board_lengths.map((v) => lengthText(v, units)).join(", "),
    currency: s.currency,
    materials: Object.fromEntries(
      names.map((n) => {
        const m: Partial<MaterialStock> = s.materials[n] ?? {};
        const over = [...(m.over ?? [])];
        while (over.length && !over[over.length - 1]) over.pop();
        return [n, {
          sheetPrice: price(m.sheet_price),
          boardPrice: price(m.board_price),
          boardFootPrice: price(m.board_foot_price),
          grain: !!m.grain,
          kind: m.kind ?? "auto",
          over: over.map(fine).join(", "),
          sizes: (m.sheets ?? []).map((x) => [...x.size.map(len), ...(x.thickness ? [fine(x.thickness)] : [])].join(" × ") + (x.price ? ` = ${x.price}` : "")).join("; "),
          leftovers: (m.leftovers ?? []).map((x) => [len(x.size[0]), fine(x.size[1]), fine(x.size[2]), String(x.count)].join(" × ")).join("; "),
          density: price(Math.round(((m.density ?? 0) / (units === "mm" ? 1 : LB_FT3)) * 100) / 100),
          waste: price(m.waste),
        }];
      }),
    ),
    bands: Object.entries(s.bands ?? {}).map(([name, b]) => ({ name, thickness: fine(b.thickness), price: price(Math.round(b.price * per * 1e4) / 1e4), reduce: b.reduce })),
    gone: [],
  };
}

/** A price typed by hand: empty is no price, anything else must be a number of zero or more. NaN if it is not one. */
export function parsePrice(text: string): number {
  const t = text.trim().replace(/^[^\w.-]+/, "");
  if (!t) return 0;
  return /^\d+(\.\d+)?$/.test(t) ? Number(t) : NaN;
}

/** "3050 × 1525 × 18 = 92; …": each piece's numbers, and what follows the "=". Null when one is not a length. */
function pieces(text: string, least: number, most: number, len: (t: string) => number): { n: number[]; last: string; price: string }[] | null {
  const out = [];
  for (const part of text.split(";").filter((p) => p.trim())) {
    const [size, cost = "", more] = part.split("=");
    const t = size.split(/[x×*]/i);
    const n = t.slice(0, 3).map((v) => Math.round(len(v) * 1e6) / 1e6);
    if (more !== undefined || t.length < least || t.length > most || n.some((v) => !(v > 0))) return null;
    out.push({ n, last: t[3] ?? "", price: cost });
  }
  return out;
}

/** The `cut_stock` command for a form, or why it can not be sent. */
export function stockCommand(f: StockForm, units: "mm" | "in"): { cmd: Record<string, unknown> } | { error: string } {
  const len = (t: string) => parseLength(t, units);
  const kerf = t0(f.kerf, len);
  const trim = t0(f.trim, len);
  if (Number.isNaN(kerf) || kerf < 0) return { error: "kerf" };
  if (Number.isNaN(trim) || trim < 0) return { error: "trim" };
  const sheet = f.sheet.split(/[x×*]/i).map((p) => len(p));
  if (sheet.length !== 2 || sheet.some((v) => !(v > 0))) return { error: "sheet" };
  const lengths = parseLengths(f.boardLengths.replace(/\s+/g, " "), units);
  if (!lengths.length || lengths.some((v) => !(v > 0))) return { error: "boards" };
  const materials: Record<string, unknown> = {};
  for (const [name, m] of Object.entries(f.materials)) {
    const [sp, bp, bf] = [parsePrice(m.sheetPrice), parsePrice(m.boardPrice), parsePrice(m.boardFootPrice)];
    const sheets = pieces(m.sizes, 2, 3, len)?.map((p) => ({ size: [p.n[0], p.n[1]], ...(p.n[2] ? { thickness: p.n[2] } : {}), price: parsePrice(p.price) }));
    if (!sheets) return { error: "sizes" };
    if ([sp, bp, bf, ...sheets.map((x) => x.price)].some(Number.isNaN)) return { error: "price" };
    const leftovers = pieces(m.leftovers, 3, 4, len)?.map((p) => ({ size: p.n, count: p.last.trim() ? Number(p.last) : 1 }));
    if (!leftovers || leftovers.some((x) => !Number.isInteger(x.count) || x.count < 1)) return { error: "leftovers" };
    const over = m.over.trim() ? m.over.split(",").map((v) => t0(v, len)) : [];
    if (over.length > 3 || over.some((v) => !(v >= 0))) return { error: "over" };
    const [density, waste] = [parsePrice(m.density), parsePrice(m.waste)];
    if (Number.isNaN(density) || Number.isNaN(waste)) return { error: "number" };
    materials[name] = { sheet_price: sp, board_price: bp, board_foot_price: bf, grain: m.grain, kind: m.kind, over: [0, 1, 2].map((k) => over[k] ?? 0), sheets, leftovers, density: density * (units === "mm" ? 1 : LB_FT3), waste };
  }
  const bands: Record<string, unknown> = Object.fromEntries(f.gone.map((n) => [n, null]));
  for (const b of f.bands) {
    const [thickness, cost] = [t0(b.thickness, len), parsePrice(b.price)];
    if (!(thickness >= 0)) return { error: "band" };
    if (Number.isNaN(cost)) return { error: "price" };
    bands[b.name] = { thickness, price: cost / (units === "mm" ? 1 : 0.3048), reduce: b.reduce };
  }
  return { cmd: { cmd: "cut_stock", kerf, trim, sheet, board_lengths: lengths, currency: f.currency.trim().slice(0, 8), materials, bands } };
}

function t0(text: string, len: (t: string) => number): number {
  return text.trim() === "" ? 0 : len(text);
}

/** One rectangle of a cutting diagram, in the picture's own units. */
export interface Shape {
  key: string;
  x: number;
  y: number;
  w: number;
  h: number;
  number: number;
  name: string;
  size: string;
  tint: number;
  /** top, right, bottom, left */
  band?: boolean[];
}
export interface Diagram {
  width: number;
  height: number;
  /** the stock itself */
  stock: { x: number; y: number; w: number; h: number };
  shapes: Shape[];
}

const PAD = 4;

/** The shapes of one sheet drawn to fit `width` pixels. */
export function sheetDiagram(s: SheetPlan, width: number, units: "mm" | "in"): Diagram {
  const k = (width - 2 * PAD) / s.size[0];
  const shapes = s.parts.map((p, i) => ({ key: `p${p.number}`, x: PAD + p.x * k, y: PAD + p.y * k, w: p.w * k, h: p.h * k, number: p.number, name: p.name, size: `${lengthWords(p.w, units)} × ${lengthWords(p.h, units)}`, tint: i % 4, band: p.band }));
  return { width, height: s.size[1] * k + 2 * PAD, stock: { x: PAD, y: PAD, w: s.size[0] * k, h: s.size[1] * k }, shapes };
}

/** The shapes of one board drawn to fit `width` pixels, 36 high. */
export function boardDiagram(b: BoardPlan, width: number, units: "mm" | "in"): Diagram {
  const k = (width - 2 * PAD) / b.length;
  const h = 36;
  const shapes = b.parts.map((p, i) => ({ key: `p${p.number}`, x: PAD + p.x * k, y: PAD, w: p.length * k, h, number: p.number, name: p.name, size: lengthWords(p.length, units), tint: i % 4 }));
  return { width, height: h + 2 * PAD, stock: { x: PAD, y: PAD, w: b.length * k, h }, shapes };
}

/** What to call a sheet or board in a list: "Sheet 2 of 5 · Birch ply". */
export function stockTitle(kind: "sheet" | "board", index: number, of: number, material: string, t: (id: string) => string, extra = ""): string {
  const base = `${t(kind === "sheet" ? "cut.sheet" : "cut.board")} ${index} / ${of}`;
  return [base, material || t("cut.noMaterial"), extra].filter(Boolean).join(" · ");
}

/** The materials the plan uses, in order. */
export const usedMaterials = (r: CutPlanReply): string[] => [...new Set([...r.sheets.map((s) => s.material), ...r.boards.map((b) => b.material), ...r.lines.map((l) => l.material), ...r.unplaced.map((u) => (r.parts.find((p) => p.number === u.number)?.material ?? ""))])];
