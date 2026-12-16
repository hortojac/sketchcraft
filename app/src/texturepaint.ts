// Texture Paint: the brush's settings, the picture a stroke is shown on while it is dragged, and how a finished drag
// becomes ONE `texture_paint_stroke` command. The engine paints the real picture; `Painter` only keeps a copy of the
// pixels to draw the stroke as it grows. Which texels a dab reaches is the engine's own maths (viewmath/src/brush.rs).

import { Triangle, Vector3 } from "three";
import type { Scene } from "./engine";
import { clampRadius, extendStroke, thin, type P3 } from "./vertexpaint";
import { brushTexels, PAINT_TRI } from "./viewmath";

export { extendStroke, thin, type P3 };

/** RGBA bytes that can back an ImageData */
export type Pixels = Uint8ClampedArray<ArrayBuffer>;

export interface TPaintSettings {
  /** brush radius in metres on the model; 0 picks one from the size of the model */
  radius: number;
  /** brush radius on the picture (the UV editor), in tiles of the picture's width */
  uvRadius: number;
  /** 0..1: 1 is a hard disc, 0 a fully soft brush */
  hardness: number;
  /** 0..1: how far a texel under the middle of the brush moves toward the colour */
  opacity: number;
}

export const DEFAULT_TPAINT: TPaintSettings = { radius: 0, uvRadius: 0.03, hardness: 0.5, opacity: 1 };

export const MIN_UV_RADIUS = 0.002;
export const MAX_UV_RADIUS = 0.5;

export function clampUvRadius(r: number): number {
  if (!Number.isFinite(r)) return DEFAULT_TPAINT.uvRadius;
  return Math.min(MAX_UV_RADIUS, Math.max(MIN_UV_RADIUS, r));
}

export function clamp01(v: number, fallback: number): number {
  return Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : fallback;
}

/** [ makes the picture brush smaller, ] bigger (a quarter each press). */
export function stepUvRadius(current: number, dir: -1 | 1): number {
  return clampUvRadius(dir > 0 ? current * 1.25 : current / 1.25);
}

// ----- the picture a stroke is shown on ----------------------------------------------------------------------------

/** The triangles of the scene that wear material `name`, for painting a `w` x `h` picture: PAINT_TRI numbers each. */
export function trisOf(s: Pick<Scene, "positions" | "uvs" | "triTex" | "textures">, name: string, w: number, h: number): Float64Array {
  const idx = s.textures.indexOf(name);
  if (idx < 0 || !s.triTex || !s.uvs?.length) return new Float64Array();
  const worn: number[] = [];
  for (let t = 0; t < s.triTex.length; t++) if (s.triTex[t] === idx) worn.push(t);
  const out = new Float64Array(worn.length * PAINT_TRI);
  worn.forEach((t, i) => {
    out.set(s.positions.subarray(t * 9, t * 9 + 9), i * PAINT_TRI);
    for (let k = 0; k < 3; k++) {
      // (the picture's top row is v = 1)
      out[i * PAINT_TRI + 9 + k * 2] = s.uvs[t * 6 + k * 2] * w;
      out[i * PAINT_TRI + 10 + k * 2] = (1 - s.uvs[t * 6 + k * 2 + 1]) * h;
    }
  });
  return out;
}

/** What a stroke paints with. */
export interface TBrush {
  color: [number, number, number];
  opacity: number;
  hardness: number;
  erase: boolean;
  /** the colour erasing goes back to (0..1) */
  base: [number, number, number];
}

/**
 * A copy of a picture's pixels that a stroke is shown on. Dabs raise a per-texel weight (the strongest dab wins, never a
 * sum, as in the engine) and the shown pixel is the original moved toward the brush colour by that weight, so the
 * preview does not depend on the order the dabs came in.
 */
export class Painter {
  readonly w: number;
  readonly h: number;
  readonly orig: Pixels;
  readonly cur: Pixels;
  readonly weights: Float32Array;
  /** the box of texels changed since the last `takeDirty` */
  private dirty: [number, number, number, number] | null = null;
  readonly brush: TBrush;

  constructor(rgba: Pixels, w: number, h: number, brush: TBrush) {
    this.w = w;
    this.h = h;
    this.orig = rgba;
    this.cur = new Uint8ClampedArray(rgba);
    this.weights = new Float32Array(w * h);
    this.brush = brush;
  }

  private readonly raise = (i: number, f: number) => {
    if (f <= this.weights[i]) return;
    this.weights[i] = f;
    const b = this.brush;
    const t = b.erase ? b.base : b.color;
    const k = Math.min(1, Math.max(0, f * b.opacity));
    for (let c = 0; c < 3; c++) {
      const o = this.orig[i * 4 + c];
      this.cur[i * 4 + c] = Math.round(o + (Math.min(1, Math.max(0, t[c])) * 255 - o) * k);
    }
    const x = i % this.w;
    const y = (i - x) / this.w;
    const d = this.dirty;
    if (!d) this.dirty = [x, y, x, y];
    else {
      if (x < d[0]) d[0] = x;
      if (y < d[1]) d[1] = y;
      if (x > d[2]) d[2] = x;
      if (y > d[3]) d[3] = y;
    }
  };

  /** The box (x, y, w, h) of texels changed since the last call. */
  takeDirty(): [number, number, number, number] | null {
    const d = this.dirty;
    this.dirty = null;
    return d ? [d[0], d[1], d[2] - d[0] + 1, d[3] - d[1] + 1] : null;
  }

  /** Dabs at points on the model (world metres, radius in metres) over the triangles of `trisOf`. */
  dab3D(tris: Float64Array, points: P3[], radius: number): void {
    if (tris.length) brushTexels(tris, points, radius, this.brush.hardness, this.w, this.h, this.raise);
  }

  /** Dabs straight on the picture: points in tiles (v up), radius in tiles of the picture's width. */
  dab2D(points: [number, number][], radius: number): void {
    brushTexels(null, points, radius, this.brush.hardness, this.w, this.h, this.raise);
  }
}

// ----- the commands ------------------------------------------------------------------------------------------------

const r6 = (n: number) => Math.round(n * 1e6) / 1e6;
const col = (c: [number, number, number]) => c.map((x) => r6(Math.min(1, Math.max(0, x))));

/** The command for a finished stroke on the model; null when there is nothing to send. */
export function stroke3DCommand(o: { material: string; points: P3[]; radius: number; color: [number, number, number]; settings: TPaintSettings; erase: boolean }): Record<string, unknown> | null {
  if (!o.points.length) return null;
  const c: Record<string, unknown> = {
    cmd: "texture_paint_stroke",
    material: o.material,
    points: thin(o.points).map((p) => [r6(p[0]), r6(p[1]), r6(p[2])]),
    radius: r6(clampRadius(o.radius)),
    hardness: r6(clamp01(o.settings.hardness, 0.5)),
    opacity: r6(clamp01(o.settings.opacity, 1)),
  };
  if (o.erase) c.erase = true;
  else c.color = col(o.color);
  return c;
}

/** The command for a finished stroke on the picture (the UV editor). */
export function stroke2DCommand(o: { material: string; points: [number, number][]; radius: number; color: [number, number, number]; settings: TPaintSettings; erase: boolean }): Record<string, unknown> | null {
  if (!o.points.length) return null;
  const c: Record<string, unknown> = {
    cmd: "texture_paint_stroke",
    material: o.material,
    uv_points: thinUv(o.points).map((p) => [r6(p[0]), r6(p[1])]),
    uv_radius: r6(clampUvRadius(o.radius)),
    hardness: r6(clamp01(o.settings.hardness, 0.5)),
    opacity: r6(clamp01(o.settings.opacity, 1)),
  };
  if (o.erase) c.erase = true;
  else c.color = col(o.color);
  return c;
}

function thinUv(points: [number, number][], max = 1500): [number, number][] {
  if (points.length <= max) return points;
  return Array.from({ length: max }, (_, i) => points[Math.round((i * (points.length - 1)) / (max - 1))]);
}

/** Add a sample to a stroke drawn on the picture: points are laid along the line every `radius * 0.3` (tiles). */
export function extendUvStroke(points: [number, number][], to: [number, number], radius: number): [number, number][] {
  const step = Math.max(radius * 0.3, 1e-9);
  const last = points[points.length - 1];
  if (!last) {
    points.push(to);
    return [to];
  }
  const d = Math.hypot(to[0] - last[0], to[1] - last[1]);
  if (d < step) return [];
  const n = Math.floor(d / step);
  const added: [number, number][] = [];
  for (let i = 1; i <= n; i++) {
    const t = (i * step) / d;
    added.push([last[0] + (to[0] - last[0]) * t, last[1] + (to[1] - last[1]) * t]);
  }
  points.push(...added);
  return added;
}

// ----- picking up a colour ----------------------------------------------------------------------------------------

/** The texture coordinate (tiles, v up) under point `q` of scene triangle `tri`. */
export function uvAt(s: Pick<Scene, "positions" | "uvs">, tri: number, q: P3): [number, number] | null {
  if (!s.uvs?.length) return null;
  const [a, b, c] = [0, 3, 6].map((k) => new Vector3().fromArray(s.positions, tri * 9 + k));
  const bc = Triangle.getBarycoord(new Vector3(...q), a, b, c, new Vector3());
  if (!bc) return null;
  const u = (k: number) => bc.x * s.uvs[tri * 6 + k] + bc.y * s.uvs[tri * 6 + 2 + k] + bc.z * s.uvs[tri * 6 + 4 + k];
  return [u(0), u(1)];
}

/** The colour (0..1) of a picture's pixels at a texture coordinate (tiles repeat). */
export function sampleRgba(rgba: ArrayLike<number>, w: number, h: number, uv: [number, number]): [number, number, number] {
  const fu = uv[0] - Math.floor(uv[0]);
  const fv = uv[1] - Math.floor(uv[1]);
  const x = Math.min(w - 1, Math.max(0, Math.floor(fu * w)));
  const y = Math.min(h - 1, Math.max(0, Math.floor((1 - fv) * h)));
  const i = (y * w + x) * 4;
  return [rgba[i] / 255, rgba[i + 1] / 255, rgba[i + 2] / 255];
}

/** Decode a data URL into pixels (browser only). */
export function decodePixels(data: string): Promise<{ rgba: Pixels; w: number; h: number }> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => {
      const c = document.createElement("canvas");
      c.width = img.naturalWidth;
      c.height = img.naturalHeight;
      const g = c.getContext("2d", { willReadFrequently: true });
      if (!g) return reject(new Error("no canvas"));
      g.drawImage(img, 0, 0);
      resolve({ rgba: g.getImageData(0, 0, c.width, c.height).data, w: c.width, h: c.height });
    };
    img.onerror = () => reject(new Error("the picture could not be read"));
    img.src = data;
  });
}

/** The picture material the selection wears: the first selected face's (or a selected group's face's) that has a picture. */
export function paintMaterialOf(scene: Pick<Scene, "faces" | "materials">, sel: { faces: number[]; groups: number[] }): string | null {
  const textured = new Set(scene.materials.filter((m) => m.texture).map((m) => m.name));
  const groups = new Set(sel.groups);
  const faces = new Set(sel.faces);
  for (const f of scene.faces) {
    if (!f.material || !textured.has(f.material)) continue;
    if (faces.has(f.id) || (f.group != null && groups.has(f.group))) return f.material;
  }
  return null;
}
