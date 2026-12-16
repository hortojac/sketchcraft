// Reading the scene the engine sends as bytes (core/src/scene.rs `Bulk::encode`). Apart from the engine's bridge so the page
// an export writes (viewer.ts), which has no engine, reads a scene with the very same code.
import type { EdgeDraft, EdgeInfo, FaceInfo, Scene, ScenePatch, Vec3 } from "./engine";
import { attachInstanced } from "./instanced";
import { spliceList, type Ops } from "./scenedelta";

/**
 * Read a scene the engine sent as bytes (core/src/scene.rs `Bulk::encode`, #332): "SCN1", the header's length (u32), the
 * header (JSON: the scene without its big arrays, and a table of those), then the arrays as little-endian numbers, each
 * on a multiple of 8 bytes counted from the first multiple of 8 after the header. The big arrays become typed arrays
 * over the same buffer: no copying, and no parsing of millions of numbers as text. The model's faces and edges
 * (`faces`, `edgeList`) come as columns (see `Bulk::encode`) and are made into the same lists of objects the JSON holds;
 * `pickLists: false` (a page that only looks, which never picks) leaves them empty, so a hostile file's columns can't make
 * millions of objects.
 */
export function decodeScene(buf: ArrayBuffer, prev?: Scene, { pickLists = true }: { pickLists?: boolean } = {}): Scene {
  const dv = new DataView(buf);
  if (buf.byteLength < 8 || dv.getUint32(0, false) !== 0x53434e31) throw new Error("the engine's scene is not in a form this page knows");
  const hlen = dv.getUint32(4, true);
  if (hlen > buf.byteLength - 8) throw new Error("the engine's scene is cut short");
  const head = JSON.parse(new TextDecoder().decode(new Uint8Array(buf, 8, hlen))) as { scene: Record<string, unknown>; arrays: { name: string; type: string; offset: number; length: number }[]; materials: string[]; drafts: [number, EdgeDraft][] };
  const base = Math.ceil((8 + hlen) / 8) * 8;
  const scene = head.scene;
  // maps keyed by a name from the model (a tag "constructor" or "__proto__"): looked up as data, never as Object's own members
  for (const k of NAMED_MAPS) if (scene[k] && typeof scene[k] === "object") scene[k] = Object.assign(Object.create(null), scene[k]);
  const col: Record<string, ArrayLike<number>> = {};
  for (const a of head.arrays) {
    const at = base + a.offset;
    const list =
      a.type === "f32" ? new Float32Array(buf, at, a.length)
      : a.type === "f64" ? new Float64Array(buf, at, a.length)
      : a.type === "u32" ? new Uint32Array(buf, at, a.length)
      : a.type === "i32" ? new Int32Array(buf, at, a.length)
      : a.type === "u16" ? new Uint16Array(buf, at, a.length)
      : new Uint8Array(buf, at, a.length);
    if (a.name.includes(":")) col[a.name] = list;
    else scene[a.name] = list;
  }
  const none = (v: number) => (v < 0 ? null : v);
  const faceId = pickLists ? (col["faces:id"] ?? []) : [];
  const { "faces:normal": fn, "faces:start": fs, "faces:outer": fo, "faces:group": fg, "faces:area": fa, "faces:material": fm, "faces:hidden": fh } = col;
  // the columns say how many faces there are and where each one's corners are: they must agree before they are walked
  const nf = faceId.length;
  if (nf > 0) {
    const short = (c: ArrayLike<number> | undefined, n: number) => !c || c.length < n;
    if (short(fs, nf + 1) || short(fo, 0) || short(fn, nf * 3) || short(fg, nf) || short(fa, nf) || short(fm, nf) || short(fh, nf)) throw new Error("the engine's scene has faces that do not add up");
    if (fs[0] !== 0 || fs[nf] * 3 > fo.length) throw new Error("the engine's scene has faces that do not add up");
    for (let i = 0; i < nf; i++) if (!(fs[i + 1] >= fs[i])) throw new Error("the engine's scene has faces that do not add up");
    for (let i = 0; i < nf; i++) if (fm[i] >= head.materials.length) throw new Error("the engine's scene names a material that is not there");
  }
  const faces: FaceInfo[] = new Array(faceId.length);
  for (let i = 0; i < faceId.length; i++) {
    const outer: Vec3[] = [];
    for (let k = fs[i]; k < fs[i + 1]; k++) outer.push([fo[k * 3], fo[k * 3 + 1], fo[k * 3 + 2]]);
    faces[i] = { id: faceId[i], normal: [fn[i * 3], fn[i * 3 + 1], fn[i * 3 + 2]], outer, group: none(fg[i]), area: fa[i], material: fm[i] < 0 ? null : head.materials[fm[i]], hidden: fh[i] === 1 };
  }
  scene.faces = faces;
  const edgeId = pickLists ? (col["edges:id"] ?? []) : [];
  const { "edges:ab": ea, "edges:v": ev, "edges:group": eg, "edges:curve": ec, "edges:flags": ef } = col;
  const ne = edgeId.length;
  if (ne > 0 && [[ea, 6], [ev, 2], [eg, 1], [ec, 1], [ef, 1]].some(([c, k]) => !c || (c as ArrayLike<number>).length < ne * (k as number))) throw new Error("the engine's scene has lines that do not add up");
  const edgeList: EdgeInfo[] = new Array(edgeId.length);
  for (let i = 0; i < edgeId.length; i++) {
    edgeList[i] = { seam: (ef[i] & 2) !== 0, draft: null, id: edgeId[i], a: [ea[i * 6], ea[i * 6 + 1], ea[i * 6 + 2]], b: [ea[i * 6 + 3], ea[i * 6 + 4], ea[i * 6 + 5]], va: ev[i * 2], vb: ev[i * 2 + 1], soft: (ef[i] & 1) !== 0, group: none(eg[i]), curve: none(ec[i]) };
  }
  for (const [i, d] of pickLists ? head.drafts : []) {
    if (!Number.isInteger(i) || i < 0 || i >= edgeList.length) throw new Error("the engine's scene has a line style for a line that is not there");
    edgeList[i].draft = d;
  }
  scene.edgeList = edgeList;
  if (scene.delta) return applyDelta(prev, scene);
  if (scene.same) return applySame(prev, scene);
  attachInstanced(scene);
  return scene as unknown as Scene;
}

/** the scene's maps keyed by names the model chose (tags), which must not reach Object.prototype's members */
const NAMED_MAPS = ["tags", "tagColors", "tagStyles"];

type Typed = Float32Array | Uint32Array | Int32Array | Uint16Array;
/** the faces or edges of `prev` less the ones with ids in `remove`, with `rows` (sorted by id) put in where they belong */
function mergeRows<T extends { id: number }>(prev: T[], remove: Set<number>, rows: T[]): T[] {
  if (!remove.size && !rows.length) return prev;
  const out: T[] = [];
  let r = 0;
  for (const x of prev) {
    if (remove.has(x.id)) continue;
    while (r < rows.length && rows[r].id < x.id) out.push(rows[r++]);
    out.push(x);
  }
  while (r < rows.length) out.push(rows[r++]);
  return out;
}

/** What a "same drawing" scene carries (core/src/scene.rs `context_head`, live.rs `decorate`): taken onto the scene before it, or dropped when it is not there. */
const SAME_KEYS = ["activeGroup", "editing", "editTransform", "axes", "doc", "laid_out", "anim_at", "read_only", "undo_origin", "redo_origin", "notice", "notice_repair"];

/** The scene after the engine said the drawing did not change (only the open group moved): the one held, with the small things the engine sent (#559). */
function applySame(prev: Scene | undefined, d: Record<string, unknown>): Scene {
  if (!prev || prev.srev !== d.base) throw new Error("the scene this follows is not the one held");
  // (the descriptors, not a spread: on a scene with instanced groups the lists and `rest` are not enumerable, and a spread would drop them)
  const out = Object.defineProperties({}, Object.getOwnPropertyDescriptors(prev)) as Record<string, unknown>;
  for (const k of SAME_KEYS) {
    if (k in d) out[k] = d[k];
    else delete out[k];
  }
  out.srev = d.srev;
  out.patch = undefined;
  out.same = true;
  out.sameBase = d.base;
  return out as unknown as Scene;
}

/** The scene after a delta (core/src/scene.rs `delta`, #34): `d` is what was decoded (the small rest of the scene whole, the inserted data in the lists' own names, the changed faces and edges), `prev` the scene it follows. */
function applyDelta(prev: Scene | undefined, d: Record<string, unknown>): Scene {
  const delta = d.delta as { base: number; tris: Ops; edges: Ops; soft: Ops; removeFaces: number[]; removeEdges: number[] };
  if (!prev || prev.instanced || prev.srev !== delta.base) throw new Error("the scene this follows is not the one held");
  const added = { positions: d.positions, colors: d.colors, backColors: d.backColors, pbr: d.pbr, triFace: d.triFace, triTex: d.triTex, edges: d.edges, edgeIds: d.edgeIds, softEdges: d.softEdges } as unknown as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
  const own = new Set(["positions", "colors", "backColors", "pbr", "triFace", "triTex", "edges", "edgeIds", "softEdges", "delta", "faces", "edgeList"]);
  const out: Record<string, unknown> = { ...(prev as unknown as Record<string, unknown>) };
  for (const [k, v] of Object.entries(d)) if (!own.has(k)) out[k] = v;
  const tri = (name: keyof Scene, stride: number, a: Typed) => spliceList(prev[name] as Typed, stride, delta.tris, a);
  out.positions = tri("positions", 9, added.positions);
  out.colors = tri("colors", 3, added.colors);
  out.backColors = tri("backColors", 3, added.backColors);
  out.pbr = tri("pbr", 2, added.pbr);
  out.triFace = tri("triFace", 1, added.triFace);
  out.triTex = tri("triTex", 1, added.triTex);
  out.edges = spliceList(prev.edges, 6, delta.edges, added.edges as Float32Array);
  out.edgeIds = spliceList(prev.edgeIds, 1, delta.edges, added.edgeIds as Uint32Array);
  out.softEdges = spliceList(prev.softEdges, 6, delta.soft, added.softEdges as Float32Array);
  out.faces = mergeRows(prev.faces, new Set(delta.removeFaces), d.faces as FaceInfo[]);
  out.edgeList = mergeRows(prev.edgeList, new Set(delta.removeEdges), d.edgeList as EdgeInfo[]);
  // the scene before may have been a "nothing drawn changed" one: this one isn't. Left on, a viewport that missed the one
  // between kept its old meshes under the new number, and the next delta didn't fit them (the window went down)
  delete out.same;
  delete out.sameBase;
  out.patch = { baseRev: delta.base, tris: delta.tris, edges: delta.edges, soft: delta.soft, added: { positions: added.positions, colors: added.colors, backColors: added.backColors, pbr: added.pbr, triFace: added.triFace, edges: added.edges, softEdges: added.softEdges } } satisfies ScenePatch;
  return out as unknown as Scene;
}
