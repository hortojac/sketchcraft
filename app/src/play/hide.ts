// Play mode (#413): spawn points and trigger volumes are for the person building the model, not for the person playing
// it, so the view leaves them out while Play runs. This makes the picture the view is given, without those groups'
// triangles and lines. It is a copy: the model, and the scene everything else reads, are as they were.
import type { Scene } from "../engine";

/** per-triangle lists and how many numbers each triangle has in them */
const PER_TRI: [keyof Scene, number][] = [
  ["positions", 9],
  ["colors", 3],
  ["backColors", 3],
  ["triFace", 1],
  ["triTex", 1],
  ["pbr", 2],
  ["solid", 1],
  ["uvs", 6],
  ["triUv", 1],
  ["vcolors", 9],
];

function keep<T extends Float32Array | Int32Array | Uint32Array | Uint8Array | Uint16Array>(a: T, stride: number, n: number, ok: Uint8Array): T {
  if (!a || a.length !== n * stride) return a; // not one per triangle (an empty list, or a different shape): left as it is
  let m = 0;
  for (let i = 0; i < n; i++) m += ok[i];
  const out = new (a.constructor as { new (n: number): T })(m * stride);
  let w = 0;
  for (let i = 0; i < n; i++)
    if (ok[i]) {
      for (let k = 0; k < stride; k++) out[w * stride + k] = a[i * stride + k];
      w++;
    }
  return out;
}

/** `scene` less the triangles and edges of faces in these groups; the same scene when there are none to leave out */
export function withoutGroups(scene: Scene, groups: Set<number>): Scene {
  if (!groups.size || scene.instanced?.length) return scene; // (instanced scenes keep their markers drawn: rare, and not worth the copy)
  const faceGroup = new Map<number, number>();
  for (const f of scene.faces) if (f.group != null && groups.has(f.group)) faceGroup.set(f.id, f.group);
  if (!faceGroup.size) return scene;
  const n = scene.triFace.length;
  const ok = new Uint8Array(n);
  for (let i = 0; i < n; i++) ok[i] = faceGroup.has(scene.triFace[i]) ? 0 : 1;
  const out = Object.create(scene) as Record<string, unknown>;
  for (const [k, stride] of PER_TRI) {
    const a = scene[k] as Float32Array | undefined;
    if (a) out[k] = keep(a, stride, n, ok);
  }
  // the lines of those groups' edges
  const edgeGroup = new Map<number, number | null>();
  for (const e of scene.edgeList) edgeGroup.set(e.id, e.group);
  const ne = scene.edgeIds.length;
  if (scene.edges.length === ne * 6) {
    const eok = new Uint8Array(ne);
    for (let i = 0; i < ne; i++) {
      const g = edgeGroup.get(scene.edgeIds[i]);
      eok[i] = g != null && groups.has(g) ? 0 : 1;
    }
    out.edges = keep(scene.edges, 6, ne, eok);
    out.edgeIds = keep(scene.edgeIds, 1, ne, eok);
    if (scene.edgeStyle) out.edgeStyle = keep(scene.edgeStyle, 1, ne, eok);
  }
  // no delta from the picture before: this one is built whole
  out.srev = undefined;
  out.patch = undefined;
  return out as unknown as Scene;
}
