// See-through materials (#797): the triangles that aren't solid are left out of the model's own mesh and drawn after it, in
// one mesh whose corners say how solid they are. They hide nothing behind them and throw no shadow.
import * as THREE from "three";
import { smoothNormals } from "./edges";

/** Which triangles are see-through: null when none is. `drawn` says which to leave alone. */
export function clearTriangles(solid: ArrayLike<number> | undefined, count: number, drawn: (tri: number) => boolean): Uint8Array | null {
  if (!solid || solid.length !== count) return null;
  const out = new Uint8Array(count);
  let any = false;
  for (let t = 0; t < count; t++) if (solid[t] < 1 && !drawn(t)) any = !!(out[t] = 1);
  return any ? out : null;
}

/** The mesh of those triangles; `colors` are per corner, `dim` is what X-ray takes off. */
export function clearMesh(positions: ArrayLike<number>, colors: ArrayLike<number>, solid: ArrayLike<number>, clear: Uint8Array, dim: number, look: Pick<THREE.MeshLambertMaterialParameters, "clippingPlanes" | "polygonOffset" | "polygonOffsetFactor" | "polygonOffsetUnits">): THREE.Mesh {
  let n = 0;
  for (const c of clear) n += c;
  const pos = new Float32Array(n * 9);
  const rgba = new Float32Array(n * 12);
  let at = 0;
  for (let t = 0; t < clear.length; t++) {
    if (!clear[t]) continue;
    for (let k = 0; k < 9; k++) pos[at * 9 + k] = positions[t * 9 + k];
    for (let c = 0; c < 3; c++) rgba.set([colors[t * 9 + c * 3], colors[t * 9 + c * 3 + 1], colors[t * 9 + c * 3 + 2], solid[t] * dim], at * 12 + c * 4);
    at++;
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.BufferAttribute(pos, 3));
  g.setAttribute("color", new THREE.BufferAttribute(rgba, 4));
  g.setAttribute("normal", new THREE.BufferAttribute(smoothNormals(pos), 3));
  const mesh = new THREE.Mesh(g, new THREE.MeshLambertMaterial({ ...look, vertexColors: true, transparent: true, depthWrite: false, side: THREE.DoubleSide }));
  mesh.renderOrder = 4;
  mesh.name = "see-through";
  return mesh;
}
