// Snapping on paper (design §5): what there is to snap to, and the marker that says what was taken. Where a dragged frame,
// a handle or a clicked point lands is Rust (viewmath/src/papersnap.rs). Unit tested in app/tests/sheeteditor.test.ts. Everything is in paper millimetres, y down from the sheet's top left.
//
// What snaps, nearest first within the tolerance: points (the model's corners and middles from `viewport_points`, the
// ends and middles of paper line work), then lines (the page's edges, its margin and middle, other items' edges and
// centres), then the paper grid. A frame being moved snaps its left edge, centre or right edge (and top, middle or
// bottom), whichever is nearest a line; the same on each axis on its own.

import { paperFrame, paperHandle, paperNearest, paperPoint, paperStraight, type PaperLines } from "../viewmath";

export type P = [number, number];
/** x, y, width, height */
export type Rect = [number, number, number, number];

/** A line something may snap to: x = v (a vertical line) or y = v, and what it is, for the marker. */
export interface Guide {
  v: number;
  why: string;
}
export interface SnapPoint {
  p: P;
  why: string;
  /** what the point stands for (a `viewport_points` entry's anchor, for a dimension) */
  ref?: unknown;
  /** the viewport it came from */
  viewport?: number;
}
export interface Guides {
  xs: Guide[];
  ys: Guide[];
  points: SnapPoint[];
}
export interface SnapOpts {
  /** the grid's spacing, mm */
  grid: number;
  gridOn: boolean;
  /** how near counts, mm (a few screen pixels at the zoom) */
  tol: number;
}
/** What the overlay shows for a snap: a guide line across the page, a point marker, or a grid cross. */
export type Marker = { kind: "x"; v: number; why: string } | { kind: "y"; v: number; why: string } | { kind: "point"; at: P; why: string } | { kind: "grid"; at: P; why: string };

/** The sheet border sits this far in from the paper's edge (draft/sheet.rs), mm. */
export const MARGIN = 10;
export const GRID_DEFAULT = 5;
/** Snaps reach this many screen pixels. */
export const SNAP_PX = 8;
/** The smallest frame a drag makes, mm. */
export const MIN_SIZE = 5;

export const emptyGuides = (): Guides => ({ xs: [], ys: [], points: [] });

/** The page's own lines: its edges, the border margin, and the middle. */
export function pageGuides(w: number, h: number, margin = MARGIN): Guides {
  return {
    xs: [
      { v: 0, why: "page edge" },
      { v: w, why: "page edge" },
      { v: margin, why: "margin" },
      { v: w - margin, why: "margin" },
      { v: w / 2, why: "page middle" },
    ],
    ys: [
      { v: 0, why: "page edge" },
      { v: h, why: "page edge" },
      { v: margin, why: "margin" },
      { v: h - margin, why: "margin" },
      { v: h / 2, why: "page middle" },
    ],
    points: [],
  };
}

/** Other items' frames: their edges and centres. */
export function rectGuides(rects: Rect[]): Guides {
  const g = emptyGuides();
  for (const [x, y, w, h] of rects) {
    g.xs.push({ v: x, why: "edge" }, { v: x + w / 2, why: "centre" }, { v: x + w, why: "edge" });
    g.ys.push({ v: y, why: "edge" }, { v: y + h / 2, why: "centre" }, { v: y + h, why: "edge" });
    g.points.push({ p: [x + w / 2, y + h / 2], why: "centre" });
  }
  return g;
}

export function mergeGuides(...all: Guides[]): Guides {
  return { xs: all.flatMap((g) => g.xs), ys: all.flatMap((g) => g.ys), points: all.flatMap((g) => g.points) };
}

const lines = (g: Guides, o: SnapOpts): PaperLines => ({ xs: g.xs.map((x) => x.v), ys: g.ys.map((y) => y.v), grid: o.gridOn ? o.grid : 0, near: o.tol });
/** The lines that were taken, for the overlay. */
const taken = (g: Guides, s: { x: number; y: number }): Marker[] => [
  ...(s.x < 0 ? [] : [{ kind: "x" as const, ...g.xs[s.x] }]),
  ...(s.y < 0 ? [] : [{ kind: "y" as const, ...g.ys[s.y] }]),
];

/** A frame moved by (dx, dy), snapped: each axis on its own, to a guide, else (grid on) its corner to the grid. */
export function snapMove(r: Rect, dx: number, dy: number, guides: Guides, o: SnapOpts): { rect: Rect; markers: Marker[] } {
  const s = paperFrame([r[0] + dx, r[1] + dy, r[2], r[3]], lines(guides, o));
  const markers = taken(guides, s);
  if (o.gridOn && !markers.length) markers.push({ kind: "grid", at: [s.at[0], s.at[1]], why: "grid" });
  return { rect: s.at, markers };
}

/** The 8 handles, in the order PaperView draws them: 0 top left, then clockwise to 7, left. */
export const HANDLE_CURSORS = ["nwse-resize", "ns-resize", "nesw-resize", "ew-resize", "nwse-resize", "ns-resize", "nesw-resize", "ew-resize"];

/** Where they are on a frame (paper mm). */
export function handlePoints([x, y, w, h]: Rect): P[] {
  return [
    [x, y],
    [x + w / 2, y],
    [x + w, y],
    [x + w, y + h / 2],
    [x + w, y + h],
    [x + w / 2, y + h],
    [x, y + h],
    [x, y + h / 2],
  ];
}

/** A frame with handle `handle` dragged to `p`, snapped. It never gets smaller than MIN_SIZE or turns inside out. */
export function snapResize(r: Rect, handle: number, p: P, guides: Guides, o: SnapOpts): { rect: Rect; markers: Marker[] } {
  const s = paperHandle(r, handle, p, lines(guides, o));
  return { rect: s.at, markers: taken(guides, s) };
}

/** A point snapped: to a point first, else to lines on each axis, else to the grid. */
export function snapPoint(p: P, guides: Guides, o: SnapOpts, opts: { pointsOnly?: boolean } = {}): { p: P; marker: Marker | null; point: SnapPoint | null } {
  const best = guides.points[paperNearest(p, guides.points.map((s) => s.p), o.tol)];
  if (best) return { p: [best.p[0], best.p[1]], marker: { kind: "point", at: best.p, why: best.why }, point: best };
  if (opts.pointsOnly) return { p, marker: null, point: null };
  const s = paperPoint(p, lines(guides, o));
  const [x, y] = taken(guides, s);
  const marker: Marker | null = x && y ? { kind: "point", at: s.at, why: `${x.why} and ${y.why}` } : (x ?? (o.gridOn ? { kind: "grid", at: s.at, why: "grid" } : null));
  return { p: s.at, marker, point: null };
}

/** Keep a line horizontal, vertical or at 45° from `a` (Shift while drawing), the nearest of the eight. */
export const ortho = (a: P, p: P): P => paperStraight(a, p);

/** A frame moved by the arrow keys: 1 mm, 10 with Shift (the grid's spacing when the grid is on and Shift is held). */
export function nudge(r: Rect, key: string, shift: boolean, grid: number, gridOn: boolean): Rect | null {
  const step = shift ? (gridOn ? Math.max(grid, 1) : 10) : 1;
  const d: Record<string, P> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] };
  const m = d[key];
  if (!m) return null;
  return [round2(r[0] + m[0]), round2(r[1] + m[1]), r[2], r[3]];
}

/** Paper mm to 0.01 (what the display list is drawn to; it keeps saved numbers short). */
export const round2 = (v: number) => Math.round(v * 100) / 100;
export const roundRect = (r: Rect): Rect => [round2(r[0]), round2(r[1]), round2(r[2]), round2(r[3])];
export const roundP = (p: P): P => [round2(p[0]), round2(p[1])];

/** A frame from two corners (either order). */
export function rectOf(a: P, b: P): Rect {
  return [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1])];
}
