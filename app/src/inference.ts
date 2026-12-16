// Inference ("snapping"): what the cursor means in 3D. The rules are Rust (viewmath/src/snap.rs, #729); this file hands
// them the camera, the cursor and what is under it, and puts the answer in three.js terms with its label.
import * as THREE from "three";
import type { FaceInfo, Scene } from "./engine";
import { closestAlong, forgetRested, guideUnder, snap, type P3, type SnapView } from "./viewmath";

export type Axis = 0 | 1 | 2;

/** what it can snap to, in the order of viewmath/src/snap.rs's Kind */
const KINDS = ["endpoint", "intersection", "center", "origin", "midpoint", "guide-point", "scan-point", "axis", "parallel", "on-edge", "extension", "on-guide", "face", "ground", "plane"] as const;
/** what the label says, in the order of snap.rs's Word */
const WORDS = ["", "Endpoint", "Intersection", "Center", "Origin", "Midpoint", "Guide Point", "Scan Point", "On Edge", "On Guide", "Edge Extension", "Parallel to Edge", "From Point", "From Points", "On Face", "On Ground"];

export interface Snap {
  p: THREE.Vector3;
  /** a hovered point this one lines up with (draw a dotted line from it) */
  from?: THREE.Vector3;
  /** a second hovered point it lines up with, along `axis2`: `p` is where the two lines cross */
  from2?: THREE.Vector3;
  kind: (typeof KINDS)[number];
  label: string;
  axis?: Axis;
  axis2?: Axis;
  /** direction of the edge or guide we're on */
  along?: THREE.Vector3;
  face?: FaceInfo;
  /** the plane this point lies in (face normal, or up for the ground) */
  normal: THREE.Vector3;
  /** the edge a "parallel" or "extension" snap follows (#520), to show it */
  ref?: [THREE.Vector3, THREE.Vector3];
}

export const forgetRecent = () => forgetRested();

/** Drop remembered points the model no longer has (#516). Run when the scene changes. */
export const pruneRecent = (s: Scene) => forgetRested(s, originOf(s), AXES.map(arr));

export const AXIS_COLORS = [0xe5484d, 0x30a46c, 0x3e63dd];
const AXIS_NAMES = ["Red", "Green", "Blue"];
/** the drawing axes (red, green, blue); the Axes tool turns them */
export const AXES = [new THREE.Vector3(1, 0, 0), new THREE.Vector3(0, 1, 0), new THREE.Vector3(0, 0, 1)];

/** Point the drawing axes along red x and green y (blue follows). */
export function setDrawingAxes(x: THREE.Vector3, y: THREE.Vector3) {
  AXES[0].copy(x).normalize();
  AXES[1].copy(y).normalize();
  AXES[2].copy(AXES[0]).cross(AXES[1]).normalize();
}
const originOf = (s: Scene): ArrayLike<number> => s.axes?.[0] ?? [0, 0, 0];
const arr = (v: THREE.Vector3): P3 => [v.x, v.y, v.z];

/** a guide line is drawn (and picked) this far (m) each way from its point; a guide point as a cross this size */
export const GUIDE_HALF_LENGTH = 500;
const GUIDE_CROSS_HALF = 0.15;

/** A guide as line segments (flat x y z pairs): a long line, or the little cross of a guide point. */
export function guideSegments(g: { p: ArrayLike<number>; dir: ArrayLike<number> | null }): THREE.Vector3[] {
  const p = V(g.p);
  if (g.dir) return [p.clone().addScaledVector(V(g.dir), -GUIDE_HALF_LENGTH), p.clone().addScaledVector(V(g.dir), GUIDE_HALF_LENGTH)];
  const h = GUIDE_CROSS_HALF;
  return [p.clone().add(new THREE.Vector3(-h, 0, 0)), p.clone().add(new THREE.Vector3(h, 0, 0)), p.clone().add(new THREE.Vector3(0, -h, 0)), p.clone().add(new THREE.Vector3(0, h, 0))];
}

/** The guide under the cursor (its id), the nearest within a few pixels: for Select and the Eraser (#732). */
export function guideAt(env: InferEnv, e: { clientX: number; clientY: number }): number | null {
  const guides = env.scene.guides ?? [];
  return guides.length ? (guides[guideUnder(env.scene, viewOf(env, e), GUIDE_HALF_LENGTH)]?.id ?? null) : null;
}

export interface Pick {
  face: FaceInfo | null;
  owner: number;
  point: THREE.Vector3;
  distance: number;
  /** the scene triangle that was hit (not for the edit mesh) */
  tri?: number;
  /** a see-through picture (a reference image, a traced GIF's board) under the cursor, at the hit or right behind
   *  it in the same plane (the tracing drawn on it): what you draw there stays on it */
  sheet?: { origin: THREE.Vector3; normal: THREE.Vector3 };
}

export interface InferEnv {
  camera: THREE.Camera;
  rect: DOMRect;
  scene: Scene;
  pick: (e: { clientX: number; clientY: number }) => Pick | null;
  groundZ: number;
  /** the point-cloud point under the cursor, if any (snapping to scans) */
  cloudPoint?: (e: { clientX: number; clientY: number }) => THREE.Vector3 | null;
}

export interface InferOpts {
  anchor?: THREE.Vector3 | null;
  lock?: Axis | null;
  /** keep the result on this plane (second corner of a rectangle...) */
  plane?: { origin: THREE.Vector3; normal: THREE.Vector3 } | null;
}

export function rayFrom(env: { camera: THREE.Camera; rect: DOMRect }, e: { clientX: number; clientY: number }): THREE.Ray {
  const ndc = new THREE.Vector2(((e.clientX - env.rect.left) / env.rect.width) * 2 - 1, -((e.clientY - env.rect.top) / env.rect.height) * 2 + 1);
  const rc = new THREE.Raycaster();
  rc.setFromCamera(ndc, env.camera);
  return rc.ray;
}

const clip = new THREE.Matrix4();
function viewOf(env: InferEnv, e: { clientX: number; clientY: number }): SnapView {
  const { camera, rect } = env;
  const ray = rayFrom(env, e);
  return {
    matrix: clip.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse).elements,
    size: [rect.width, rect.height],
    cursor: [e.clientX - rect.left, e.clientY - rect.top],
    ray: [arr(ray.origin), arr(ray.direction)],
    origin: originOf(env.scene),
    axes: AXES.map(arr),
  };
}

/** Closest point on the infinite line (o, d) to the ray. */
export function closestOnLine(ray: THREE.Ray, o: THREE.Vector3, d: THREE.Vector3): THREE.Vector3 {
  return o.clone().addScaledVector(d, closestAlong(ray.origin, ray.direction, o, d));
}

export function infer(env: InferEnv, e: { clientX: number; clientY: number }, opts: InferOpts = {}): Snap {
  const hit = env.pick(e);
  const { cloudPoint } = env;
  const plane = (p: { origin: THREE.Vector3; normal: THREE.Vector3 } | null | undefined): [P3, P3] | null => (p ? [arr(p.origin), arr(p.normal)] : null);
  const s = snap(env.scene, viewOf(env, e), {
    ground: env.groundZ,
    anchor: opts.anchor && arr(opts.anchor),
    lock: opts.lock,
    plane: plane(opts.plane),
    hit: hit && { at: arr(hit.point), distance: hit.distance, normal: hit.face?.normal ?? null, sheet: plane(hit.sheet) },
    scan: cloudPoint && (() => {
      const q = cloudPoint(e);
      return q && arr(q);
    }),
  });
  if (!s) return { p: new THREE.Vector3(), kind: "ground", label: "", normal: new THREE.Vector3(0, 0, 1) };
  const out: Snap = {
    p: V(s.p),
    kind: KINDS[s.kind],
    label: [s.named == null ? "" : `On ${AXIS_NAMES[s.named]} Axis`, WORDS[s.word]].filter(Boolean).join(" · "),
    normal: V(s.normal),
  };
  if (s.axis != null) out.axis = s.axis as Axis;
  if (s.axis2 != null) out.axis2 = s.axis2 as Axis;
  if (s.from) out.from = V(s.from);
  if (s.from2) out.from2 = V(s.from2);
  if (s.along) out.along = V(s.along);
  if (s.edge) out.ref = [V(s.edge[0]), V(s.edge[1])];
  if (s.face && hit?.face) out.face = hit.face;
  return out;
}

export const V = (a: ArrayLike<number>) => new THREE.Vector3(a[0], a[1], a[2]);
