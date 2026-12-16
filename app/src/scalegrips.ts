// The Scale tool's handles, as in SketchUp: a box round the selection with a grip on each corner (keeps the
// proportions), each edge's middle (stretches two ways) and each side's middle (stretches one way). No drawing or DOM
// here: where the grips are, and what pulling one does.
import * as THREE from "three";
import { closestOnLine } from "./inference";

export type Triple = [number, number, number];
export type Axes3 = [boolean, boolean, boolean];

export interface Grip {
  /** which side of the box it is on, along each axis: -1, 0 (the middle) or 1 */
  sign: Triple;
  at: THREE.Vector3;
}

/** the smallest a drag makes something (a typed factor may be smaller, or negative to mirror) */
export const MIN_FACTOR = 0.01;
/** thinner than this, the box is flat that way and has no grips to pull along it */
const FLAT = 1e-6;

const comp = (v: THREE.Vector3): Triple => [v.x, v.y, v.z];
const sizeOf = (box: THREE.Box3) => comp(box.getSize(new THREE.Vector3()));

/** The grips of a box: 26, or 8 when it is flat. */
export function gripsOf(box: THREE.Box3): Grip[] {
  if (box.isEmpty()) return [];
  const size = sizeOf(box);
  const c = box.getCenter(new THREE.Vector3());
  const ways = size.map((s) => (s > FLAT ? [-1, 0, 1] : [0]));
  const out: Grip[] = [];
  for (const x of ways[0]) for (const y of ways[1]) for (const z of ways[2]) {
    if (!x && !y && !z) continue;
    out.push({ sign: [x, y, z], at: new THREE.Vector3(c.x + (x * size[0]) / 2, c.y + (y * size[1]) / 2, c.z + (z * size[2]) / 2) });
  }
  return out;
}

/** A corner: it keeps the proportions. */
export function isCorner(grip: Grip, box: THREE.Box3): boolean {
  const free = sizeOf(box).map((s) => s > FLAT);
  return free.filter(Boolean).length > 1 && free.every((f, i) => !f || grip.sign[i] !== 0);
}

/** What stays put while `grip` is pulled: the opposite grip, or the box's middle. */
export function anchorOf(grip: Grip, box: THREE.Box3, aboutCenter = false): THREE.Vector3 {
  const c = box.getCenter(new THREE.Vector3());
  return aboutCenter ? c : c.multiplyScalar(2).sub(grip.at);
}

export interface Pull {
  anchor: THREE.Vector3;
  factor: Triple;
  /** the axes a typed factor goes to */
  axes: Axes3;
}

/** The axes `grip` scales: all of them from a corner, or with the proportions kept. */
export function axesOf(grip: Grip, box: THREE.Box3, keep = false): Axes3 {
  return keep || isCorner(grip, box) ? [true, true, true] : (grip.sign.map((s) => s !== 0) as Axes3);
}

/** What pulling `grip` to where `ray` points does; null when the view looks straight along the way it would go. */
export function pull(grip: Grip, box: THREE.Box3, ray: THREE.Ray, opts: { keep?: boolean; aboutCenter?: boolean } = {}): Pull | null {
  const anchor = anchorOf(grip, box, opts.aboutCenter);
  const axes = axesOf(grip, box, opts.keep);
  const arm = grip.at.clone().sub(anchor);
  const len = arm.length();
  if (len < FLAT) return null;
  const round = (f: number) => Math.max(MIN_FACTOR, Math.round(f * 100) / 100);
  if (axes.filter(Boolean).length !== 2) {
    // along the line from what stays put to the grip
    const dir = arm.divideScalar(len);
    if (Math.abs(dir.dot(ray.direction)) > 0.9999) return null;
    const f = round(closestOnLine(ray, anchor, dir).sub(anchor).dot(dir) / len);
    return { anchor, axes, factor: axes.map((a) => (a ? f : 1)) as Triple };
  }
  // two ways at once: in the plane of those two axes
  const normal = new THREE.Vector3(axes[0] ? 0 : 1, axes[1] ? 0 : 1, axes[2] ? 0 : 1);
  if (Math.abs(normal.dot(ray.direction)) < 0.02) return null;
  const q = ray.intersectPlane(new THREE.Plane().setFromNormalAndCoplanarPoint(normal, grip.at), new THREE.Vector3());
  if (!q) return null;
  const to = comp(q.sub(anchor));
  const from = comp(arm);
  return { anchor, axes, factor: axes.map((a, i) => (a ? round(to[i] / from[i]) : 1)) as Triple };
}

/**
 * The factor typed values mean: one number for every axis being scaled, or one for each of them, or three for x, y, z.
 * `lengths`: the values are sizes to end up with ("2m"), one for each axis being scaled. Null when they don't fit.
 */
export function typedFactor(axes: Axes3, size: Triple, values: number[], lengths = false): Triple | null {
  if (!values.length || values.some((v) => !Number.isFinite(v) || v === 0)) return null;
  const on = [0, 1, 2].filter((i) => axes[i]);
  const out: Triple = [1, 1, 1];
  if (lengths) {
    if (values.length !== on.length || on.some((i) => size[i] < FLAT)) return null;
    on.forEach((i, k) => (out[i] = values[k] / size[i]));
    return out;
  }
  if (values.length === 1) on.forEach((i) => (out[i] = values[0]));
  else if (values.length === on.length) on.forEach((i, k) => (out[i] = values[k]));
  else if (values.length === 3) return values as Triple;
  else return null;
  return out;
}
