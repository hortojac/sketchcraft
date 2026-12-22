// Scripts (#786): reading the saved list, and the dock's size. Pure, so it can be tested on its own.
import type { Script } from "./run";

export const DOCK_DEFAULT_HEIGHT = 300;
export const DOCK_MIN_HEIGHT = 170;
export const DOCK_MAX_SHARE = 0.7;
/** The most scripts kept, and the longest one. */
export const MAX_SCRIPTS = 300;
export const MAX_CODE = 500_000;

/** The saved list, taking only whole scripts (a hand edit or another version may hold anything). Null: nothing saved yet. */
export function readList(raw: string | null): Script[] | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw ?? "null");
  } catch {
    return null;
  }
  if (!Array.isArray(parsed)) return null;
  const seen = new Set<string>();
  const out: Script[] = [];
  for (const x of parsed as Partial<Script>[]) {
    if (!x || typeof x.id !== "string" || !x.id || seen.has(x.id) || typeof x.code !== "string" || (x.lang !== "javascript" && x.lang !== "ruby" && x.lang !== "openscad")) continue;
    seen.add(x.id);
    const p = x.plugin;
    const plugin = p && [p.description, p.author, p.version].every((v) => typeof v === "string") ? { plugin: { description: p.description.slice(0, 300), author: p.author.slice(0, 80), version: p.version.slice(0, 20) } } : {};
    out.push({ id: x.id, name: typeof x.name === "string" ? x.name.slice(0, 80) : "", lang: x.lang, code: x.code.slice(0, MAX_CODE), object: x.object !== false, ...(typeof x.from === "string" ? { from: x.from.slice(0, 60) } : {}), ...plugin });
    if (out.length >= MAX_SCRIPTS) break;
  }
  return out;
}

export const clampHeight = (h: number, windowHeight: number): number => Math.round(Math.max(DOCK_MIN_HEIGHT, Math.min(h, Math.max(DOCK_MIN_HEIGHT, windowHeight * DOCK_MAX_SHARE))));
