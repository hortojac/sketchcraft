// What is on a page besides viewports, as the editor sees it: paper line work, text and dimensions (from
// `sheets_info`), their shapes in paper mm, hit testing, the points they snap to, and the title block's place.
// Unit tested in app/tests/sheeteditor.test.ts. The engine draws them (draft/sheet.rs, dims.rs); where an arc, a dimension
// and the title block lie is the same code here and there (viewmath/src/paper.rs).

import type { SheetInfo, SheetItemInfo } from "./pages";
import { arcThrough, dimSpans } from "../viewmath";
import type { P, Rect, SnapPoint } from "./snap";

export type ShapeKind = "line" | "polyline" | "arc" | "rect";
export interface ShapeItem {
  id: number;
  kind: ShapeKind;
  pts_mm: P[];
  pen?: { w_mm?: number; color?: string; dash_mm?: number[] };
  z?: number;
}
export type Align = "left" | "center" | "right";
export interface TextItem {
  id: number;
  kind: "text";
  at_mm: P;
  paragraphs: string[];
  height_mm?: number;
  /** a text block: [width, 0]; its paragraphs wrap to the width */
  box_mm?: [number, number];
  align?: Align;
  z?: number;
  /** from sheets_info: the box around the text as the engine lays it out (x, y, w, h), and its line count */
  layout?: { rect: Rect; lines: number };
}
export type Border = "grid" | "rules" | "outer" | "none";
export interface TableItem {
  id: number;
  kind: "table";
  at_mm: P;
  rows: string[][];
  cols_mm?: number[];
  header_rows?: number;
  header_cols?: number;
  title?: string;
  text_mm?: number;
  border?: Border;
  align?: Align[];
  /** "sheets": a drawing index, filled from the document's sheets */
  source?: string;
  z?: number;
  /** from sheets_info: column and row edges (paper mm), where the title is, the rows as drawn (a linked table's live ones) */
  layout?: { xs: number[]; ys: number[]; title_at?: P | null; rows: string[][]; text_mm: number; header_rows: number; pad_mm: number };
}
export interface DimItem {
  id: number;
  kind: "dimension";
  mode?: string;
  offset_mm?: number;
  paper_mm?: P[];
  viewport?: number;
  measured?: { spans?: { from: number; to: number; text: string }[]; attached?: boolean };
}
export type PaperItem = ShapeItem | TextItem | DimItem | TableItem;

const SHAPES = new Set(["line", "polyline", "arc", "rect"]);
export const isShape = (i: SheetItemInfo | PaperItem): i is ShapeItem => SHAPES.has(i.kind) && Array.isArray((i as ShapeItem).pts_mm);
export const isText = (i: SheetItemInfo | PaperItem): i is TextItem => i.kind === "text" && Array.isArray((i as TextItem).at_mm);
export const isDim = (i: SheetItemInfo | PaperItem): i is DimItem => i.kind === "dimension";
export const isTable = (i: SheetItemInfo | PaperItem): i is TableItem => i.kind === "table" && Array.isArray((i as TableItem).at_mm) && Array.isArray((i as TableItem).rows);

/** The page's line work, text and dimensions, in drawing order. */
export function paperItems(s: SheetInfo | undefined): PaperItem[] {
  const all = (s?.items ?? []) as unknown as PaperItem[];
  const z = (i: PaperItem) => ("z" in i ? (i.z ?? 0) : 0);
  return all.filter((i) => isShape(i) || isText(i) || isDim(i) || isTable(i)).sort((a, b) => z(a) - z(b) || a.id - b.id);
}

// ---- geometry ---------------------------------------------------------------------------------------------------

const sub = (a: P, b: P): P => [a[0] - b[0], a[1] - b[1]];
const dist = (a: P, b: P) => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** A shape as points along it (arcs in short steps): what the overlay draws and hit tests. */
export function polylineOf(kind: ShapeKind, pts: P[], arcSteps = 48): P[] {
  if (kind === "rect" && pts.length >= 2) {
    const [a, b] = pts;
    return [a, [b[0], a[1]], b, [a[0], b[1]], a];
  }
  if (kind === "arc" && pts.length >= 3) {
    const k = arcThrough(pts[0], pts[1], pts[2]);
    if (!k) return [pts[0], pts[2]];
    const out: P[] = [];
    for (let i = 0; i <= arcSteps; i++) {
      const t = k.a0 + (k.sweep * i) / arcSteps;
      out.push([k.c[0] + k.r * Math.cos(t), k.c[1] + k.r * Math.sin(t)]);
    }
    return out;
  }
  return pts;
}

/** The nearest point on segment ab to p, and how far along (0..1). */
export function nearestOnSeg(p: P, a: P, b: P): { q: P; t: number; d: number } {
  const ab = sub(b, a);
  const l2 = ab[0] * ab[0] + ab[1] * ab[1];
  const t = l2 < 1e-12 ? 0 : Math.max(0, Math.min(1, ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2));
  const q: P = [a[0] + ab[0] * t, a[1] + ab[1] * t];
  return { q, t, d: dist(p, q) };
}

/** How far a point is from a polyline. */
export function distToPolyline(p: P, line: P[]): number {
  let best = Infinity;
  for (let i = 0; i + 1 < line.length; i++) best = Math.min(best, nearestOnSeg(p, line[i], line[i + 1]).d);
  if (line.length === 1) best = dist(p, line[0]);
  return best;
}

/** A paper text's box (mm): its first line's baseline starts at at_mm (draft/sheet.rs `text_item`). */
export const CAP_OF_SIZE = 0.73;
export const TEXT_LEADING = 1.25;
export const TEXT_HEIGHT = 3.5;
export function textBox(t: TextItem, width: (s: string, sizeMm: number) => number): Rect {
  // the engine's own layout (wrapped blocks, alignment) when sheets_info gave it
  if (t.layout?.rect) return t.layout.rect;
  const h = t.height_mm ?? TEXT_HEIGHT;
  const size = h / CAP_OF_SIZE;
  const pitch = size * TEXT_LEADING;
  const w = Math.max(size, ...t.paragraphs.map((l) => width(l, size)));
  const top = t.at_mm[1] - h * 1.05;
  const bottom = t.at_mm[1] + (t.paragraphs.length - 1) * pitch + size * 0.25;
  return [t.at_mm[0], top, w, bottom - top];
}
/** A table's outline (mm), its title left out: from the engine's layout, else a guess from its size. */
export function tableRect(t: TableItem): Rect {
  const l = t.layout;
  if (l && l.xs.length >= 2 && l.ys.length >= 2) return [l.xs[0], l.ys[0], l.xs[l.xs.length - 1] - l.xs[0], l.ys[l.ys.length - 1] - l.ys[0]];
  const cols = Math.max(1, ...t.rows.map((r) => r.length));
  return [t.at_mm[0], t.at_mm[1], cols * 25, t.rows.length * 5.5];
}
/** The cell [row, column] under a paper point, or null outside the table. */
export function cellAt(t: TableItem, p: P): [number, number] | null {
  const l = t.layout;
  if (!l) return null;
  const find = (edges: number[], v: number) => {
    for (let i = 0; i + 1 < edges.length; i++) if (v >= edges[i] && v <= edges[i + 1]) return i;
    return -1;
  };
  const r = find(l.ys, p[1]);
  const c = find(l.xs, p[0]);
  return r < 0 || c < 0 ? null : [r, c];
}
/** A cell's rectangle (mm). */
export function cellRect(t: TableItem, r: number, c: number): Rect | null {
  const l = t.layout;
  if (!l || r + 1 >= l.ys.length || c + 1 >= l.xs.length) return null;
  return [l.xs[c], l.ys[r], l.xs[c + 1] - l.xs[c], l.ys[r + 1] - l.ys[r]];
}
/** The cell after [r, c] (Tab: across, then the next row; Enter: down), or null past the end. */
export function nextCell(t: TableItem, r: number, c: number, how: "tab" | "back" | "down"): [number, number] | null {
  const rows = (t.layout?.rows ?? t.rows).length;
  const cols = Math.max(1, ...(t.layout?.rows ?? t.rows).map((x) => x.length));
  if (how === "down") return r + 1 < rows ? [r + 1, c] : null;
  const i = r * cols + c + (how === "tab" ? 1 : -1);
  return i < 0 || i >= rows * cols ? null : [Math.floor(i / cols), i % cols];
}
/** What a paste makes: a grid copied from a spreadsheet (tabs, or commas across lines) into the picked table at
 * its cell, or a new table at `at`; plain words (no tabs or line breaks) are null (they go into the cell typed). */
export function pasteCommand(text: string, into: { table: number; cell: [number, number] } | null, sheet: number, at: P): Record<string, unknown> | null {
  const t = text.replace(/\r\n?/g, "\n").replace(/\n$/, "");
  if (!t.trim()) return null;
  const grid = t.includes("\t") || (t.includes("\n") && t.split("\n").every((l) => l.includes(",")));
  if (!grid) return null;
  if (into) return { cmd: "sheet_table_paste", id: into.table, at: into.cell, text };
  return { cmd: "sheet_table_paste", sheet, at_mm: [Math.round(at[0] * 100) / 100, Math.round(at[1] * 100) / 100], text };
}
/** A new table's size from the frame dragged for it: about 25 mm columns and one row per 6 mm (2 rows, 1 column at least). */
export function tableFromFrame(r: Rect): { size: [number, number]; cols_mm: number[] } {
  const cols = Math.max(1, Math.min(12, Math.round(r[2] / 25)));
  const rows = Math.max(2, Math.min(60, Math.round(r[3] / 6)));
  const w = Math.max(5, Math.round((r[2] / cols) * 10) / 10);
  return { size: [rows, cols], cols_mm: Array(cols).fill(w) };
}

/** A rough text width (no canvas: tests, or before the font loads): Inter averages about 0.55 of its size. */
export const roughWidth = (s: string, sizeMm: number) => s.length * sizeMm * 0.55;

/** The dimension's measured line on paper, per span (as the engine draws it), and its extension lines. */
export function dimLines(pts: P[], mode: string | undefined, offset: number): { spans: [P, P][]; ext: [P, P][] } {
  const spans = dimSpans(pts, mode, offset);
  return { spans, ext: spans.flatMap(([a, b], k): [P, P][] => [[pts[mode === "baseline" ? 0 : k], a], [pts[k + 1], b]]) };
}

/** Horizontal or vertical, whichever the points spread along more (Auto); or what was chosen. */
export function dimModeFor(pts: P[], choice: "auto" | "aligned" | "horizontal" | "vertical"): "aligned" | "horizontal" | "vertical" {
  if (choice !== "auto") return choice;
  if (pts.length < 2) return "horizontal";
  const xs = pts.map((p) => p[0]);
  const ys = pts.map((p) => p[1]);
  return Math.max(...xs) - Math.min(...xs) >= Math.max(...ys) - Math.min(...ys) ? "horizontal" : "vertical";
}

/** Where an item's ends and middles are, to snap to. */
export function itemPoints(items: PaperItem[], width = roughWidth): SnapPoint[] {
  const out: SnapPoint[] = [];
  for (const i of items) {
    if (isShape(i)) {
      const line = i.kind === "arc" ? i.pts_mm : polylineOf(i.kind, i.pts_mm);
      const corners = i.kind === "arc" ? [i.pts_mm[0], i.pts_mm[2]].filter(Boolean) : line;
      for (const p of corners) out.push({ p, why: "end" });
      if (i.kind !== "arc")
        for (let k = 0; k + 1 < line.length; k++) out.push({ p: [(line[k][0] + line[k + 1][0]) / 2, (line[k][1] + line[k + 1][1]) / 2], why: "midpoint" });
      else {
        const k = arcThrough(i.pts_mm[0], i.pts_mm[1], i.pts_mm[2]);
        if (k) out.push({ p: k.c, why: "centre" }, { p: polylineOf("arc", i.pts_mm, 2)[1], why: "midpoint" });
      }
    } else if (isText(i)) {
      out.push({ p: i.at_mm, why: "text" });
      void width;
    } else if (isTable(i)) {
      const [x, y, w, h] = tableRect(i);
      for (const p of [[x, y], [x + w, y], [x + w, y + h], [x, y + h]] as P[]) out.push({ p, why: "table corner" });
    }
  }
  return out;
}

/** How far the paper point is from the item (mm), for picking. */
export function distToItem(i: PaperItem, p: P, width = roughWidth): number {
  if (isShape(i)) return distToPolyline(p, polylineOf(i.kind, i.pts_mm));
  if (isText(i)) {
    const [x, y, w, h] = textBox(i, width);
    const dx = Math.max(x - p[0], 0, p[0] - (x + w));
    const dy = Math.max(y - p[1], 0, p[1] - (y + h));
    return Math.hypot(dx, dy);
  }
  if (isTable(i)) {
    const [x, y, w, h] = tableRect(i);
    const dx = Math.max(x - p[0], 0, p[0] - (x + w));
    const dy = Math.max(y - p[1], 0, p[1] - (y + h));
    return Math.hypot(dx, dy);
  }
  if (isDim(i) && i.paper_mm && i.paper_mm.length >= 2) {
    const g = dimLines(i.paper_mm, i.mode, i.offset_mm ?? 8);
    return Math.min(...g.spans.map(([a, b]) => distToPolyline(p, [a, b])));
  }
  return Infinity;
}

/** The topmost item within `tol` mm of p (nearest when several are), or null. */
export function itemAt(items: PaperItem[], p: P, tol: number, only?: (i: PaperItem) => boolean, width = roughWidth): PaperItem | null {
  let best: PaperItem | null = null;
  let bd = tol;
  for (let k = items.length - 1; k >= 0; k--) {
    const i = items[k];
    if (only && !only(i)) continue;
    const d = distToItem(i, p, width);
    if (d < bd - 1e-9) {
      bd = d;
      best = i;
    }
  }
  return best;
}

/** The item moved by (dx, dy): its points (line work), or its place (text). */
export function movedItem(i: PaperItem, d: P): Record<string, unknown> | null {
  const mv = (p: P): P => [Math.round((p[0] + d[0]) * 100) / 100, Math.round((p[1] + d[1]) * 100) / 100];
  if (isShape(i)) return { cmd: "sheet_line", id: i.id, pts_mm: i.pts_mm.map(mv) };
  if (isText(i)) return { cmd: "sheet_text", id: i.id, at_mm: mv(i.at_mm) };
  if (isTable(i)) return { cmd: "sheet_table", id: i.id, at_mm: mv(i.at_mm) };
  return null;
}

/** The part of a shape between two points on it (a trim's `cut`), for the preview: walked along its outline. */
export function cutPath(i: ShapeItem, from: P, to: P): P[] {
  const line = polylineOf(i.kind, i.pts_mm, 96);
  // where each point falls along the outline
  const at = (p: P) => {
    let best = { s: 0, d: Infinity };
    let run = 0;
    for (let k = 0; k + 1 < line.length; k++) {
      const n = nearestOnSeg(p, line[k], line[k + 1]);
      const len = dist(line[k], line[k + 1]);
      if (n.d < best.d) best = { s: run + n.t * len, d: n.d };
      run += len;
    }
    return best.s;
  };
  let s0 = at(from);
  let s1 = at(to);
  if (s1 < s0) [s0, s1] = [s1, s0];
  const out: P[] = [];
  let run = 0;
  for (let k = 0; k + 1 < line.length; k++) {
    const a = line[k];
    const b = line[k + 1];
    const len = dist(a, b);
    const lerp = (s: number): P => {
      const t = len < 1e-12 ? 0 : (s - run) / len;
      return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    };
    if (run + len >= s0 && run <= s1) {
      if (!out.length) out.push(lerp(Math.max(s0, run)));
      out.push(lerp(Math.min(s1, run + len)));
    }
    run += len;
  }
  return out.length >= 2 ? out : [from, to];
}

/** A shape's kind and size in words, for screen readers. */
export function describe(i: PaperItem, tr?: (id: string) => string): string {
  const T = (id: string, en: string) => (tr ? tr(`paper.d.${id}`) : en);
  const mm = (v: number) => `${Math.round(v)} mm`;
  if (isShape(i)) {
    const line = polylineOf(i.kind, i.pts_mm);
    let len = 0;
    for (let k = 0; k + 1 < line.length; k++) len += dist(line[k], line[k + 1]);
    if (i.kind === "rect") {
      const [a, b] = i.pts_mm;
      return T("rect", "Rectangle, {w} by {h}").replace("{w}", () => String(mm(Math.abs(b[0] - a[0])))).replace("{h}", () => String(mm(Math.abs(b[1] - a[1]))));
    }
    return T("long", "{what}, {len} long").replace("{what}", () => String(i.kind === "line" ? T("line", "Line") : i.kind === "arc" ? T("arc", "Arc") : T("poly", "Polyline of {n} points").replace("{n}", () => String(String(i.pts_mm.length))))).replace("{len}", () => String(mm(len)));
  }
  if (isText(i)) return `${i.box_mm ? T("textBlock", "Text block") : T("text", "Text")}: ${i.paragraphs.join(" / ").slice(0, 80)}`;
  if (isTable(i)) {
    const rows = i.layout?.rows ?? i.rows;
    const cols = Math.max(0, ...rows.map((r) => r.length));
    return `${i.source === "sheets" ? T("index", "Drawing index") : T("table", "Table")}${i.title ? ` "${i.title}"` : ""}, ${T("rowsCols", "{r} rows by {c} columns").replace("{r}", () => String(String(rows.length))).replace("{c}", () => String(String(cols)))}`;
  }
  if (isDim(i)) {
    const spans = i.measured?.spans ?? [];
    return `${spans.length > 1 ? T("chain", "Chain dimension of {n}").replace("{n}", () => String(String(spans.length))) : T("dim", "Dimension")}: ${spans.map((s) => s.text).join(", ")}${i.measured?.attached === false ? T("broken", " (broken: its geometry is gone)") : ""}`;
  }
  return T("item", "Item");
}
