// Where Blender is, when SketchCraft can't find it by itself (#397): the path the person picked is remembered on this
// computer and handed to blender_info / render_blender as `blender`.

const KEY = "sketchcraft.blenderPath";

export function savedBlenderPath(): string | null {
  try {
    return localStorage.getItem(KEY)?.trim() || null;
  } catch {
    return null;
  }
}

export function saveBlenderPath(path: string | null) {
  try {
    if (path?.trim()) localStorage.setItem(KEY, path.trim());
    else localStorage.removeItem(KEY);
  } catch {}
}

/** What blender_info says about this computer's Blender. */
export interface BlenderState {
  found: boolean;
  version?: string;
  path?: string;
  /** why it can't be used (not there, or there but wouldn't run), as the engine put it */
  error?: string;
  /** the engine looked and there is no Blender (not: one that won't run, or no answer) */
  missing?: true;
}

/** The `blender` argument for the engine's commands: the saved path, if there is one. */
export const blenderArg = (): { blender?: string } => {
  const p = savedBlenderPath();
  return p ? { blender: p } : {};
};

/** A blender_info reply as a state. */
export function blenderState(r: { ok: boolean; found?: unknown; version?: unknown; path?: unknown; error?: unknown }): BlenderState {
  if (!r.ok) return { found: false, error: typeof r.error === "string" ? r.error : undefined };
  return {
    found: !!r.found,
    version: typeof r.version === "string" ? r.version : undefined,
    path: typeof r.path === "string" ? r.path : undefined,
    error: typeof r.error === "string" ? r.error : undefined,
    missing: r.found || typeof r.path === "string" ? undefined : true,
  };
}

/** Locate Blender…: ask where it is and look at that path. It is remembered only once the engine says it works; a
 *  path that doesn't work is left unsaved (and the one saved before stays). Cancel changes nothing (null). */
export async function locateBlender(pick: () => Promise<string | null>, check: (path: string) => Promise<BlenderState>): Promise<BlenderState | null> {
  const picked = pick && (await pick());
  if (!picked?.trim()) return null;
  const st = await check(picked.trim());
  if (st.found) saveBlenderPath(picked);
  return st;
}

/** The words for a Blender that can't be used: the engine's own reason when it gave one. */
export function blenderProblem(state: BlenderState, fallback: string): string {
  return (state.error ?? "").replace(/\s+/g, " ").trim() || fallback;
}

/** What's wrong with Blender as the Render window opens, or null. No Blender on this computer isn't a problem until the
 *  person asks for it: SketchCraft renders by itself. A path they picked that stopped working is. */
export function blenderProblemOnOpen(state: BlenderState, fallback: string): string | null {
  if (state.found || (state.missing && !savedBlenderPath())) return null;
  return blenderProblem(state, fallback);
}
