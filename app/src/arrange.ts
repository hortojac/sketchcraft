// Where the tool sets and side panels are (#627): the sums behind arranger.tsx, with no window in them so they can be
// tested. A tool set is one group of the tool bar, known by its first tool ("main" is the bar with whatever is still on
// it). Nothing moved means nothing kept: an untouched layout is drawn exactly as it always was.

export type Edge = "left" | "right" | "top" | "bottom";
/** floating at x, y (window px), or docked at an edge of the model, `n`th of what is there */
export type Place = { at: "float"; x: number; y: number; w?: number; h?: number } | { at: Edge; n: number };
export type PanelId = "left" | "right";
export interface Arrangement {
  /** by the set's id */
  sets: Record<string, Place>;
  /** a panel floating, or docked at the side it isn't usually on */
  panels: Partial<Record<PanelId, Place>>;
}
/** what is being moved: a tool set (or the whole bar, "main"), or a side panel */
export type Unit = { kind: "set"; id: string } | { kind: "panel"; id: PanelId; /** the side it is usually on */ home: Edge };

export const MAIN = "main";
/** the buttons plugins add, as a set */
export const PLUGIN_SET = "plugins";
export const EDGES: Edge[] = ["left", "right", "top", "bottom"];
export const NOWHERE: Arrangement = { sets: {}, panels: {} };
export const isMoved = (a: Arrangement) => Object.keys(a.sets).length > 0 || Object.keys(a.panels).length > 0;
export const sideways = (e: Edge) => e === "top" || e === "bottom";

const finite = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v) && Math.abs(v) < 1e5;

function cleanPlace(raw: unknown, edges: readonly Edge[]): Place | null {
  if (!raw || typeof raw !== "object") return null;
  const p = raw as Record<string, unknown>;
  if (p.at === "float") return finite(p.x) && finite(p.y) ? { at: "float", x: p.x, y: p.y, ...(finite(p.w) && finite(p.h) ? { w: p.w, h: p.h } : {}) } : null;
  return edges.includes(p.at as Edge) ? { at: p.at as Edge, n: finite(p.n) ? p.n : 0 } : null;
}

/** Arrangements read back from storage, by layout and workspace: only well-formed ones (a bad value must never stop the app starting). */
export function cleanStore(raw: unknown): { locked: boolean; at: Record<string, Arrangement> } {
  const out = { locked: false, at: {} as Record<string, Arrangement> };
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return out;
  const r = raw as Record<string, unknown>;
  out.locked = r.locked === true;
  for (const [key, v] of Object.entries((r.at as Record<string, unknown>) ?? {}).slice(0, 100)) {
    if (!v || typeof v !== "object") continue;
    const a: Arrangement = { sets: {}, panels: {} };
    for (const [id, p] of Object.entries((v as Arrangement).sets ?? {}).slice(0, 60)) {
      const c = cleanPlace(p, EDGES);
      if (c) a.sets[id] = c;
    }
    for (const id of ["left", "right"] as const) {
      const c = cleanPlace((v as Arrangement).panels?.[id], ["left", "right"]);
      if (c) a.panels[id] = c;
    }
    if (isMoved(a)) out.at[key] = a;
  }
  return out;
}

export interface ToolSet {
  id: string;
  tools: string[];
  place: Place;
}

/** The tool bar's groups, sorted into what is still on it and the sets moved off it. A set whose tools are gone isn't drawn. */
export function split(groups: string[][], plugins: string[], a: Arrangement): { bar: string[][]; plugins: string[]; sets: ToolSet[] } {
  const sets: ToolSet[] = [];
  const bar: string[][] = [];
  for (const g of groups) {
    const place = g[0] !== undefined ? a.sets[g[0]] : undefined;
    if (place && g[0] !== MAIN) sets.push({ id: g[0], tools: g, place });
    else if (g.length) bar.push(g);
  }
  const pl = plugins.length ? a.sets[PLUGIN_SET] : undefined;
  if (pl) sets.push({ id: PLUGIN_SET, tools: plugins, place: pl });
  return { bar, plugins: pl ? [] : plugins, sets };
}

/** What is docked at an edge, in order. */
export const docked = <T extends { place: Place }>(sets: T[], edge: Edge): T[] => sets.filter((s) => s.place.at === edge).sort((a, b) => (a.place as { n: number }).n - (b.place as { n: number }).n);

/** The arrangement after `unit` goes to `to` (null: back where it belongs). Docked sets are numbered again from 0. */
export function moved(a: Arrangement, unit: Unit, to: Place | null): Arrangement {
  if (unit.kind === "panel") {
    const panels = { ...a.panels };
    // a panel docked at its own side is simply not moved
    if (!to || to.at === unit.home) delete panels[unit.id];
    else panels[unit.id] = to;
    return { ...a, panels };
  }
  const sets = { ...a.sets };
  delete sets[unit.id];
  if (to && to.at !== "float") {
    const there = Object.entries(sets)
      .filter(([, p]) => p.at === to.at)
      .sort(([, p], [, q]) => (p as { n: number }).n - (q as { n: number }).n)
      .map(([id]) => id);
    there.splice(Math.max(0, Math.min(there.length, Math.round(to.n))), 0, unit.id);
    there.forEach((id, n) => (sets[id] = { at: to.at as Edge, n }));
  } else if (to) sets[unit.id] = to;
  return { ...a, sets };
}

export interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}
const inside = (x: number, y: number, r: Rect, by = 0) => x >= r.left - by && x <= r.right + by && y >= r.top - by && y <= r.bottom + by;

/** how near an edge (px) a drop docks there */
export const NEAR = 60;

/**
 * Where letting go at (x, y) puts the thing: "home" over the tool bar it came from, an edge near one, else floating.
 * `area` is the model with its docks; `edges` the ones it may dock at; a tie (a corner) goes to the nearest edge.
 */
export function target(x: number, y: number, area: Rect, edges: readonly Edge[], home: Rect | null): "home" | Edge | "float" {
  if (home && inside(x, y, home, 6)) return "home";
  if (!inside(x, y, area, NEAR)) return "float";
  const d: Record<Edge, number> = { left: x - area.left, right: area.right - x, top: y - area.top, bottom: area.bottom - y };
  const best = [...edges].sort((a, b) => d[a] - d[b])[0];
  return best && d[best] < NEAR ? best : "float";
}

/** The place in a dock's order for something let go at (x, y): before the first set whose middle is past it. */
export function slot(x: number, y: number, edge: Edge, middles: { x: number; y: number }[]): number {
  const i = middles.findIndex((m) => (sideways(edge) ? x < m.x : y < m.y));
  return i < 0 ? middles.length : i;
}

/** Floating things stay reachable: always at least a handle's worth inside the window. */
export const reachable = (x: number, y: number, vw: number, vh: number) => ({ x: Math.round(Math.max(0, Math.min(x, vw - 60))), y: Math.round(Math.max(0, Math.min(y, vh - 40))) });

/** How many columns of buttons a dock down a side needs so its tools fit its height (a column of sets never wraps by itself). */
export function columns(sets: string[][], height: number, button: number, gap: number): number {
  for (let c = 1; c < 6; c++) if (sets.reduce((h, g) => h + Math.ceil(g.length / c) * button + gap, 0) <= height) return c;
  return 6;
}

/**
 * The app's columns and rows when something has been moved: panels, docks and the model each have their own track, so a dock takes
 * room instead of covering the model. `width` gives a panel's usual width; a panel that isn't shown, or floats, has none.
 */
export function tracks(panels: { id: PanelId; home: Edge; width: string; shown: boolean }[], a: Arrangement, header: string) {
  const at = (p: { id: PanelId; home: Edge }) => a.panels[p.id]?.at ?? p.home;
  const w = (id: PanelId, side: Edge) => panels.find((p) => p.id === id && p.shown && at(p) === side)?.width ?? "0";
  const col = (id: PanelId) => {
    const p = panels.find((q) => q.id === id);
    return (p && at(p) === "right" ? 6 : 1) + (id === "right" ? 1 : 0);
  };
  return {
    columns: `${w("left", "left")} ${w("right", "left")} auto minmax(0, 1fr) auto ${w("left", "right")} ${w("right", "right")}`,
    rows: `${header} auto minmax(0, 1fr) auto`,
    left: col("left"),
    right: col("right"),
  };
}
