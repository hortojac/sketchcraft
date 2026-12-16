// Object animation (#412): the keys the engine holds (core/src/anim.rs) as the scene carries them, and the small
// calculations the dope sheet needs. The engine does all the curve maths; nothing here works out a pose.

export type Interp = "linear" | "stepped" | "auto" | "flat";
export type Ease = "none" | "in" | "out" | "in_out";
export type ObjectChannel = "px" | "py" | "pz" | "rx" | "ry" | "rz" | "sx" | "sy" | "sz" | "vis";
export type ChannelId = ObjectChannel | CameraChannel;
/** the camera's: where it stands, what it looks at (m), how wide it sees (degrees) */
export type CameraChannel = "ex" | "ey" | "ez" | "tx" | "ty" | "tz" | "fov";

export interface AnimKey {
  t: number;
  v: number;
  interp: Interp;
  ease?: Ease;
}

export interface AnimData {
  fps: number;
  start?: number | null;
  end?: number | null;
  /** by group or component id; the camera's under CAMERA */
  tracks: Record<string, { channels: Partial<Record<ChannelId, AnimKey[]>> }>;
}

/** the id the camera's keys go by (no object has it) */
export const CAMERA = 0;
export const CAMERA_CHANNELS: CameraChannel[] = ["ex", "ey", "ez", "tx", "ty", "tz", "fov"];
/** an object's channels */
export const CHANNELS: ObjectChannel[] = ["px", "py", "pz", "rx", "ry", "rz", "sx", "sy", "sz", "vis"];
/** every channel there is, an object's or the camera's */
export const ALL_CHANNELS: ChannelId[] = [...CHANNELS, ...CAMERA_CHANNELS];

// @deprecate 12-31-2026 reason: tombstone pass #404 found no reference in app/, tests, tools or plugins; remove in 0.3.19
// /** the channels in the order the dope sheet lists them, by what they change */
// export const CHANNEL_GROUPS: { id: "position" | "rotation" | "scale" | "visibility"; label: string; channels: ChannelId[] }[] = [
//   { id: "position", label: "anim.pos", channels: ["px", "py", "pz"] },
//   { id: "rotation", label: "anim.rot", channels: ["rx", "ry", "rz"] },
//   { id: "scale", label: "anim.scale", channels: ["sx", "sy", "sz"] },
//   { id: "visibility", label: "anim.vis", channels: ["vis"] },
// ];

export const INTERPS: Interp[] = ["auto", "linear", "stepped", "flat"];
export const EASES: Ease[] = ["none", "in", "out", "in_out"];

/** what an object's unkeyed channel holds */
export const rest = (c: ChannelId): number => (c === "vis" || c[0] === "s" ? 1 : 0);

/** the least time (seconds) between two keys the sheet treats as different: a thousandth of a second */
const SAME = 1e-3;
export const sameTime = (a: number, b: number) => Math.abs(a - b) < SAME;

/** Has the model animation worth showing (a key anywhere)? */
export function hasKeys(a: AnimData | null | undefined): boolean {
  if (!a) return false;
  return Object.values(a.tracks).some((t) => Object.values(t.channels).some((k) => (k?.length ?? 0) > 0));
}

/**
 * Is the animation part of the timeline panel? When the plugin is installed and on, or when the model already holds
 * keys, so a model somebody sends still plays without the plugin.
 */
export const animShown = (scene: { anim?: AnimData | null } | null | undefined, pluginOn: boolean): boolean => pluginOn || hasKeys(scene?.anim);

/** Does the camera have keys? */
export const cameraKeyed = (a: AnimData | null | undefined): boolean => Object.values(a?.tracks[CAMERA]?.channels ?? {}).some((k) => (k?.length ?? 0) > 0);

/** The range played, as the engine works it out: the set start and end, or the first and last key (at least a frame long). */
export function animRange(a: AnimData | null | undefined): [number, number] {
  const fps = Math.max(1, a?.fps ?? 24);
  let lo = Infinity;
  let hi = -Infinity;
  for (const t of Object.values(a?.tracks ?? {})) {
    for (const ks of Object.values(t.channels)) {
      for (const k of ks ?? []) {
        lo = Math.min(lo, k.t);
        hi = Math.max(hi, k.t);
      }
    }
  }
  if (!isFinite(lo)) {
    lo = 0;
    hi = 0;
  }
  const s = a?.start ?? lo;
  const e = Math.max(a?.end ?? hi, s);
  return [s, Math.max(e, s + 1 / fps)];
}

/** the frame a time falls on */
export const toFrame = (t: number, fps: number) => Math.round(t * fps);
export const fromFrame = (f: number, fps: number) => f / fps;
/** snapped to a whole frame */
export const snap = (t: number, fps: number) => fromFrame(toFrame(t, fps), fps);

/** every distinct time an object has a key, in order (all channels, or one) */
export function keyTimes(track: { channels: Partial<Record<ChannelId, AnimKey[]>> } | undefined, channel?: ChannelId): number[] {
  const out: number[] = [];
  for (const [c, ks] of Object.entries(track?.channels ?? {})) {
    if (channel && c !== channel) continue;
    for (const k of ks ?? []) if (!out.some((t) => sameTime(t, k.t))) out.push(k.t);
  }
  return out.sort((a, b) => a - b);
}

/** the key of a channel at a time, if it has one */
export const keyAt = (track: { channels: Partial<Record<ChannelId, AnimKey[]>> } | undefined, channel: ChannelId, t: number): AnimKey | undefined =>
  track?.channels[channel]?.find((k) => sameTime(k.t, t));

/** the next or the previous time any of these tracks has a key, from `t` */
export function neighbourKey(a: AnimData | null | undefined, ids: string[], t: number, dir: 1 | -1): number | null {
  const all = new Set<number>();
  for (const id of ids) for (const k of keyTimes(a?.tracks[id])) all.add(k);
  const times = [...all].sort((x, y) => x - y);
  const found = dir > 0 ? times.find((x) => x > t + SAME) : [...times].reverse().find((x) => x < t - SAME);
  return found ?? null;
}

/** The time a click or drag at `x` pixels in a lane `width` wide stands for, over `0..span` seconds, snapped to a frame. */
export const timeAt = (x: number, width: number, span: number, fps: number): number => snap(Math.max(0, Math.min(span, (x / Math.max(1, width)) * span)), fps);

/** The ruler's tick spacing in seconds for a lane showing `span` seconds. */
export function tickEvery(span: number): number {
  for (const s of [0.25, 0.5, 1, 2, 5, 10, 30, 60, 300]) if (span / s <= 12) return s;
  return 600;
}
