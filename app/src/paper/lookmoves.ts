// What a drag does inside a viewport (#628), and movements joined while the engine draws the last one. Pure, so it is
// unit tested (app/tests/look.test.ts); look.tsx uses it.

/** What a viewport shows of the model, as the engine gives and takes it. */
export interface Look {
  view: { type?: string; [k: string]: unknown };
  anchor: [number, number, number];
  scale: number;
}
export type LookTool = "orbit" | "pan" | "zoom";

/** Degrees of orbit per screen pixel of a drag. */
export const ORBIT_PER_PX = 0.4;
/** A movement of the view, as `viewport_look` takes it. */
export interface Move {
  orbit?: [number, number];
  pan_mm?: [number, number];
  zoom?: number;
  at_mm?: [number, number];
}

/** Two movements waiting to be sent, as one. Null: they can't be (a zoom about another point), send them in turn. */
export function joinMoves(a: Move, b: Move): Move | null {
  const kind = (m: Move) => (m.orbit ? "orbit" : m.pan_mm ? "pan" : "zoom");
  if (kind(a) !== kind(b)) return null;
  if (a.orbit && b.orbit) return { orbit: [a.orbit[0] + b.orbit[0], a.orbit[1] + b.orbit[1]] };
  if (a.pan_mm && b.pan_mm) return { pan_mm: [a.pan_mm[0] + b.pan_mm[0], a.pan_mm[1] + b.pan_mm[1]] };
  if (a.at_mm?.[0] !== b.at_mm?.[0] || a.at_mm?.[1] !== b.at_mm?.[1]) return null;
  return { zoom: (a.zoom ?? 1) * (b.zoom ?? 1), at_mm: b.at_mm };
}

/** Perspective has no scale; every other view is drawn to one. */
export const isPerspective = (v: Look["view"] | undefined) => v?.type === "view3d" && !v.parallel;

/** What a plain drag does first: a 3D view orbits; a plan, elevation, section or straight-on view pans. */
export function firstTool(v: Look["view"] | undefined): LookTool {
  if (v?.type !== "view3d") return "pan";
  const e = v.eye as number[];
  const t = v.target as number[];
  const d = [e[0] - t[0], e[1] - t[1], e[2] - t[2]].map(Math.abs);
  const along = Math.max(...d);
  return d.filter((x) => x > along * 1e-3).length < 2 ? "pan" : "orbit";
}
