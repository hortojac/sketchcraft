// Components drawn as instances (#33). The engine sends a component that is placed many times as its geometry once (in its
// own coordinates) and a transform for each placement (core/src/scene.rs `plan_instancing`); the placements are left out of
// the scene's lists of triangles and lines. The viewport draws the groups with THREE.InstancedMesh.
//
// Everything else that reads a scene (snapping, selection, export of what is drawn, tests) reads `positions`, `triFace`,
// `edges` and the rest as always, and wants every placement in them. So on a scene with groups those names are getters
// that expand the groups into the lists the first time they are read (`expandInstanced`); the lists without the groups are
// `scene.rest`. No window or DOM here, so tests can use it.

/** What one component placed many times draws, and where. */
export interface InstancedGroup {
  /** the component */
  def: number;
  /** triangles in the component's own coordinates: 9 numbers each; colours, back colours (3 a triangle), roughness and metalness (2) */
  positions: Float32Array;
  colors: Float32Array;
  backColors: Float32Array;
  pbr: Float32Array;
  /** line segments (6 numbers each): the lines, and the soft ones */
  edges: Float32Array;
  softEdges: Float32Array;
  /** each placement's id (what picking and selection call it) and its transform: 16 numbers each, column-major */
  ids: Uint32Array;
  mats: Float32Array;
}

/** The scene's lists of triangles and lines: all of them, or (`Scene.rest`) the ones the groups don't draw. */
export interface SceneLists {
  positions: Float32Array;
  colors: Float32Array;
  backColors: Float32Array;
  pbr?: Float32Array;
  /** how solid each triangle looks, 0 to 1; empty when everything is solid (a group has nothing see-through in it) */
  solid?: Float32Array;
  triFace: Uint32Array;
  triTex: Int32Array;
  uvs: Float32Array;
  vcolors?: Float32Array;
  triUv?: Uint8Array;
  edges: Float32Array;
  edgeIds: Uint32Array;
  edgeStyle?: Uint16Array;
  softEdges: Float32Array;
}

const NAMES = ["positions", "colors", "backColors", "pbr", "solid", "triFace", "triTex", "uvs", "vcolors", "triUv", "edges", "edgeIds", "edgeStyle", "softEdges"] as const;
const PARTS = ["positions", "colors", "backColors", "pbr", "edges", "softEdges", "ids", "mats"] as const;

/** The most triangles and line segments the placements may expand to (the engine draws no model past 2 million triangles). */
export const MAX_INSTANCED_TRIANGLES = 2_000_000;
export const MAX_INSTANCED_SEGMENTS = 8_000_000;

/** Throw unless each group has a matrix for each placement and the placements do not multiply into more than can be drawn. */
export function checkInstanced(groups: InstancedGroup[]): void {
  let tris = 0;
  let segs = 0;
  for (const g of groups) {
    if (!g.ids || !g.mats || !g.positions || !g.edges || !g.softEdges) throw new Error("the engine's scene has a component that is cut short");
    if (g.mats.length !== 16 * g.ids.length) throw new Error("the engine's scene has placements that do not match their transforms");
    // each triangle of the component has a colour, a back colour (3 numbers) and roughness and metalness (2), as the scene's own
    const n = g.positions.length / 9;
    if (!g.colors || !g.backColors || !g.pbr) throw new Error("the engine's scene has a component that is cut short");
    if (g.colors.length !== 3 * n || g.backColors.length !== 3 * n || g.pbr.length !== 2 * n) throw new Error("the engine's scene has a component whose colours do not match its triangles");
    tris += (g.positions.length / 9) * g.ids.length;
    segs += ((g.edges.length + g.softEdges.length) / 6) * g.ids.length;
    if (tris > MAX_INSTANCED_TRIANGLES || segs > MAX_INSTANCED_SEGMENTS) throw new Error("the engine's scene has more copies of components than can be drawn");
  }
}

/** how many times the groups were expanded (the dev page and tests read it: drawing and orbiting must not) */
export const expansions = { count: 0, /** where the last one was asked for (development: find what reads a flat list) */ last: "" };

/** transform `n` points (3 numbers each) of `src` by the column-major matrix at `at` of `mats`, into `out` from `to` */
function put(out: Float32Array, to: number, src: Float32Array, mats: Float32Array, at: number) {
  const m = at * 16;
  const [a, b, c, e, f, g, i, j, k] = [mats[m], mats[m + 1], mats[m + 2], mats[m + 4], mats[m + 5], mats[m + 6], mats[m + 8], mats[m + 9], mats[m + 10]];
  const tx = mats[m + 12];
  const ty = mats[m + 13];
  const tz = mats[m + 14];
  for (let p = 0; p < src.length; p += 3) {
    const x = src[p];
    const y = src[p + 1];
    const z = src[p + 2];
    out[to + p] = a * x + e * y + i * z + tx;
    out[to + p + 1] = b * x + f * y + j * z + ty;
    out[to + p + 2] = c * x + g * y + k * z + tz;
  }
}

/**
 * Every list of `rest` with the groups' triangles and lines put after them, placement by placement. The lists that are
 * empty in `rest` (pictures, painted vertices, own line styles: nothing in a group has any) stay empty.
 */
export function expandInstanced(rest: SceneLists, groups: InstancedGroup[]): SceneLists {
  let tris = 0;
  let segs = 0;
  let soft = 0;
  for (const g of groups) {
    tris += (g.positions.length / 9) * g.ids.length;
    segs += (g.edges.length / 6) * g.ids.length;
    soft += (g.softEdges.length / 6) * g.ids.length;
  }
  const r0 = rest.triFace.length;
  const e0 = rest.edgeIds.length;
  const out: SceneLists = {
    positions: new Float32Array(rest.positions.length + tris * 9),
    colors: new Float32Array(rest.colors.length + tris * 3),
    backColors: new Float32Array(rest.backColors.length + tris * 3),
    pbr: rest.pbr ? new Float32Array(rest.pbr.length + tris * 2) : undefined,
    solid: rest.solid?.length ? new Float32Array(r0 + tris).fill(1) : rest.solid,
    triFace: new Uint32Array(r0 + tris),
    triTex: new Int32Array(r0 + tris).fill(-1),
    uvs: new Float32Array(rest.uvs.length ? rest.uvs.length + tris * 6 : 0),
    vcolors: rest.vcolors?.length ? new Float32Array(rest.vcolors.length + tris * 9).fill(1) : rest.vcolors,
    triUv: rest.triUv?.length ? new Uint8Array(r0 + tris) : rest.triUv,
    edges: new Float32Array(rest.edges.length + segs * 6),
    edgeIds: new Uint32Array(e0 + segs),
    edgeStyle: rest.edgeStyle?.length ? new Uint16Array(e0 + segs) : rest.edgeStyle,
    softEdges: new Float32Array(rest.softEdges.length + soft * 6),
  };
  out.positions.set(rest.positions);
  out.colors.set(rest.colors);
  out.backColors.set(rest.backColors);
  if (out.pbr && rest.pbr) out.pbr.set(rest.pbr);
  if (out.solid && rest.solid?.length) out.solid.set(rest.solid);
  out.triFace.set(rest.triFace);
  out.triTex.set(rest.triTex);
  out.uvs.set(rest.uvs);
  if (out.vcolors && rest.vcolors?.length) out.vcolors.set(rest.vcolors);
  if (out.triUv && rest.triUv?.length) out.triUv.set(rest.triUv);
  out.edges.set(rest.edges);
  out.edgeIds.set(rest.edgeIds);
  if (out.edgeStyle && rest.edgeStyle?.length) out.edgeStyle.set(rest.edgeStyle);
  out.softEdges.set(rest.softEdges);
  let tp = rest.positions.length;
  let tc = rest.colors.length;
  let tt = r0;
  let tpb = rest.pbr?.length ?? 0;
  let ep = rest.edges.length;
  let ei = e0;
  let sp = rest.softEdges.length;
  for (const g of groups) {
    const nt = g.positions.length / 9;
    const ne = g.edges.length / 6;
    for (let k = 0; k < g.ids.length; k++) {
      put(out.positions, tp, g.positions, g.mats, k);
      out.colors.set(g.colors, tc);
      out.backColors.set(g.backColors, tc);
      if (out.pbr) out.pbr.set(g.pbr, tpb);
      out.triFace.fill(g.ids[k], tt, tt + nt);
      put(out.edges, ep, g.edges, g.mats, k);
      out.edgeIds.fill(g.ids[k], ei, ei + ne);
      put(out.softEdges, sp, g.softEdges, g.mats, k);
      tp += nt * 9;
      tc += nt * 3;
      tpb += nt * 2;
      tt += nt;
      ep += ne * 6;
      ei += ne;
      sp += (g.softEdges.length / 6) * 6;
    }
  }
  return out;
}

/**
 * Read the groups the engine sent (arrays named `ig0.positions` ... on `scene`, and the header's `instanced` list) into
 * `scene.instanced`, keep the scene's own lists as `scene.rest`, and make the lists' names getters that expand the groups
 * the first time one is read. A scene with no groups is left alone.
 */
export function attachInstanced(scene: Record<string, unknown>) {
  const head = scene.instanced as { def: number }[] | undefined;
  if (!Array.isArray(head) || !head.length) {
    delete scene.instanced;
    return;
  }
  const groups: InstancedGroup[] = head.map((h, k) => {
    const g: Record<string, unknown> = { def: h.def };
    for (const p of PARTS) {
      g[p] = scene[`ig${k}.${p}`];
      delete scene[`ig${k}.${p}`];
    }
    return g as unknown as InstancedGroup;
  });
  checkInstanced(groups);
  const rest = {} as Record<string, unknown>;
  for (const n of NAMES) rest[n] = scene[n];
  scene.instanced = groups;
  // (not enumerable: the lists are read one at a time by name; a walk over the scene's keys, as React's development build
  // does to compare props, would expand them)
  Object.defineProperty(scene, "rest", { value: rest, enumerable: false, configurable: true, writable: true });
  let expanded: SceneLists | null = null;
  const all = () => {
    if (!expanded) {
      expansions.count++;
      if (import.meta.env?.DEV) expansions.last = new Error().stack ?? "";
      expanded = expandInstanced(rest as unknown as SceneLists, groups);
    }
    return expanded;
  };
  for (const n of NAMES) {
    Object.defineProperty(scene, n, {
      enumerable: false,
      configurable: true,
      get: () => (all() as unknown as Record<string, unknown>)[n],
      set: (v) => Object.defineProperty(scene, n, { value: v, enumerable: false, configurable: true, writable: true }),
    });
  }
}

/** the triangles of the placements in `ids` (9 numbers each, world space): what a highlight draws, without expanding every placement */
export function instancedTriangles(groups: InstancedGroup[], ids: Set<number>, out: number[]) {
  for (const g of groups) {
    for (let k = 0; k < g.ids.length; k++) {
      if (!ids.has(g.ids[k])) continue;
      const one = new Float32Array(g.positions.length);
      put(one, 0, g.positions, g.mats, k);
      for (let i = 0; i < one.length; i++) out.push(one[i]);
    }
  }
}

/** the ids of every placement the groups draw */
export function instancedIds(groups: InstancedGroup[]): Set<number> {
  const s = new Set<number>();
  for (const g of groups) for (const id of g.ids) s.add(id);
  return s;
}

const views = new WeakMap<object, object>();
/**
 * The scene as it is without the groups: a scene whose lists (`positions`, `triFace`, ...) are the ones the groups don't draw,
 * and everything else the same. It shares the scene's own data, so it costs nothing; the lists are not getters.
 */
export function restView<T extends { rest?: SceneLists }>(scene: T): T {
  let v = views.get(scene) as T | undefined;
  if (!v) {
    v = Object.create(scene) as T;
    for (const [k, val] of Object.entries(scene.rest ?? {})) Object.defineProperty(v, k, { value: val, enumerable: false, configurable: true, writable: true });
    views.set(scene, v);
  }
  return v;
}

/** a group's own box (in the component's coordinates) of its triangles and lines: [x0, y0, z0, x1, y1, z1], or null when it draws nothing */
export function localBox(g: InstancedGroup): [number, number, number, number, number, number] | null {
  const b: [number, number, number, number, number, number] = [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity];
  for (const list of [g.positions, g.edges, g.softEdges]) {
    for (let i = 0; i < list.length; i += 3) {
      for (let a = 0; a < 3; a++) {
        b[a] = Math.min(b[a], list[i + a]);
        b[a + 3] = Math.max(b[a + 3], list[i + a]);
      }
    }
  }
  return Number.isFinite(b[0]) ? b : null;
}

/** the box around the placements in `ids` (all of them: none), world space: from each one's box corners; null when there is none */
export function instancedBounds(groups: InstancedGroup[], ids?: Set<number>): [number, number, number, number, number, number] | null {
  const out: [number, number, number, number, number, number] = [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity];
  const corner = new Float32Array(3);
  const w = new Float32Array(3);
  for (const g of groups) {
    const lb = localBox(g);
    if (!lb) continue;
    for (let k = 0; k < g.ids.length; k++) {
      if (ids && !ids.has(g.ids[k])) continue;
      for (let c = 0; c < 8; c++) {
        corner[0] = c & 1 ? lb[3] : lb[0];
        corner[1] = c & 2 ? lb[4] : lb[1];
        corner[2] = c & 4 ? lb[5] : lb[2];
        put(w, 0, corner, g.mats, k);
        for (let a = 0; a < 3; a++) {
          out[a] = Math.min(out[a], w[a]);
          out[a + 3] = Math.max(out[a + 3], w[a]);
        }
      }
    }
  }
  return Number.isFinite(out[0]) ? out : null;
}

/** A copy of the scene with every list a plain, enumerable property (every placement expanded), for tests that read the scene whole. */
export function plainScene<T extends object>(scene: T): T {
  const s = scene as T & { instanced?: unknown[] };
  if (!s.instanced?.length) return scene;
  const o: Record<string, unknown> = { ...(scene as Record<string, unknown>) };
  for (const n of NAMES) o[n] = (scene as Record<string, unknown>)[n];
  delete o.instanced;
  return o as T;
}
