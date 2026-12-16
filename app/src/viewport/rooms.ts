// Room mode's small pure helpers: the grid a room snaps to, its inside size and area in the document's units, and its labels.
// The engine decides what a room really is (snapping to walls, sharing, refusing overlaps); this is only what the tool shows.
import { formatLength } from "../units";

const INCH = 0.0254;

/** Imperial documents count in feet and inches, everything else in metres. */
export const isImperial = (units: string) => units === "ft" || units === "in";

/** The grid a dragged room corner snaps to: 0.1 m, or 6 in in feet and inches (metres). */
export function gridStep(units: string): number {
  return isImperial(units) ? 6 * INCH : 0.1;
}

/** A coordinate snapped to the grid (never -0). */
export function snapGrid(v: number, step: number): number {
  const s = Math.round(v / step) * step;
  return Math.abs(s) < 1e-12 ? 0 : Math.round(s * 1e9) / 1e9;
}

/** An area in square metres, as the document counts it: m² for metric, ft² for feet and inches. */
export function areaText(areaM2: number, units: string): string {
  if (isImperial(units)) {
    const ft2 = areaM2 / (12 * INCH) ** 2;
    return `${ft2 >= 100 ? Math.round(ft2) : ft2.toFixed(1)} ft²`;
  }
  return `${areaM2 >= 100 ? Math.round(areaM2) : areaM2.toFixed(1)} m²`;
}

export type Rect = [number, number, number, number];

/** The label of a finished room: "Kitchen · 10.6 m²". */
export function roomLabel(name: string, areaM2: number, units: string): string {
  return `${name} · ${areaText(areaM2, units)}`;
}

/** The label while dragging: "3.80 m × 2.80 m · 10.6 m²". */
export function dragLabel(width: number, depth: number, units: string): string {
  return `${formatLength(width, units)} × ${formatLength(depth, units)} · ${areaText(width * depth, units)}`;
}

/** What a room drag does where it overlaps a room: join it (default), or with Alt / Option held, cut from it. */
export type RoomMode = "combine" | "subtract";

export const roomMode = (alt: boolean): RoomMode => (alt ? "subtract" : "combine");

/** The locale key of the mode's label template ("Combine with {name}" / "Subtract from {name}"). */
export const roomModeKey = (mode: RoomMode): string => (mode === "subtract" ? "room.subtract_from" : "room.combine_with");

/** The floating label's mode text: the template with the room's name filled in. */
export const modeLabel = (_mode: RoomMode, name: string, template: string): string => template.replace("{name}", () => String(name));

export type Pt = [number, number];

const distinct = (v: number[]): number[] => [...new Set(v.map((x) => Math.round(x * 1e9) / 1e9))].sort((a, b) => a - b);

/** Is the point inside the polygon (ray casting)? */
function inPoly(p: Pt[], q: Pt): boolean {
  let inside = false;
  for (let i = 0, j = p.length - 1; i < p.length; j = i++) {
    const [a, b] = [p[j], p[i]];
    if (a[1] > q[1] !== b[1] > q[1] && q[0] < ((b[0] - a[0]) * (q[1] - a[1])) / (b[1] - a[1]) + a[0]) inside = !inside;
  }
  return inside;
}

/** An axis-aligned polygon as the grid cells (rectangles) it covers: a fill that needs no triangulation. */
export function fillRects(p: Pt[]): Rect[] {
  const xs = distinct(p.map((q) => q[0]));
  const ys = distinct(p.map((q) => q[1]));
  const out: Rect[] = [];
  for (let i = 0; i + 1 < xs.length; i++)
    for (let j = 0; j + 1 < ys.length; j++) if (inPoly(p, [(xs[i] + xs[i + 1]) / 2, (ys[j] + ys[j + 1]) / 2])) out.push([xs[i], ys[j], xs[i + 1], ys[j + 1]]);
  return out;
}

/** Where a Room tool corner goes, and why: on a corner already there, in line with one, or on the grid. */
export type RoomSnap = { x: number; y: number; kind: "corner" | "inline" | "grid" };

/**
 * Snap a point on the ground for the Room tool. A corner already in the model (`corners`, ground points) within
 * `cornerPx` on screen wins; else the point lines up with a corner along x and/or y (within `linePx` on screen, so
 * a room's side lands on a neighbour's wall line); else it goes to the grid. `screen` maps a ground point to pixels.
 */
export function snapRoomPoint(q: { x: number; y: number }, corners: [number, number][], screen: (x: number, y: number) => { x: number; y: number }, step: number, cornerPx = 12, linePx = 8): RoomSnap {
  const at = screen(q.x, q.y);
  let best: [number, number] | null = null;
  let bestD = cornerPx;
  for (const c of corners) {
    const s = screen(c[0], c[1]);
    const d = Math.hypot(s.x - at.x, s.y - at.y);
    if (d < bestD) {
      bestD = d;
      best = c;
    }
  }
  if (best) return { x: best[0], y: best[1], kind: "corner" };
  // in line: the corner whose x (or y) is nearest on screen, measured where the pointer is
  let x: number | null = null;
  let y: number | null = null;
  let dx = linePx;
  let dy = linePx;
  for (const c of corners) {
    const sx = screen(c[0], q.y);
    const ex = Math.hypot(sx.x - at.x, sx.y - at.y);
    if (ex < dx) {
      dx = ex;
      x = c[0];
    }
    const sy = screen(q.x, c[1]);
    const ey = Math.hypot(sy.x - at.x, sy.y - at.y);
    if (ey < dy) {
      dy = ey;
      y = c[1];
    }
  }
  if (x != null || y != null) return { x: x ?? snapGrid(q.x, step), y: y ?? snapGrid(q.y, step), kind: "inline" };
  return { x: snapGrid(q.x, step), y: snapGrid(q.y, step), kind: "grid" };
}

/** The corners on the ground (z near `groundZ`) among a scene's edge ends, each once. */
export function groundCorners(edges: ArrayLike<number>, groundZ = 0): [number, number][] {
  const seen = new Set<string>();
  const out: [number, number][] = [];
  for (let i = 0; i + 2 < edges.length; i += 3) {
    if (Math.abs(edges[i + 2] - groundZ) > 0.05) continue;
    const k = `${Math.round(edges[i] * 1e4)},${Math.round(edges[i + 1] * 1e4)}`;
    if (!seen.has(k)) {
      seen.add(k);
      out.push([edges[i], edges[i + 1]]);
    }
  }
  return out;
}
