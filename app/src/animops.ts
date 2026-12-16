// Keying, as the Key menu, the Time slider, the keys (S, Shift+W/E/R) and the Channel Box's right-click run it (#412).
// Each one is a few engine commands; the engine holds the keys (core/src/anim.rs) and works out every pose.

import { exec, type Reply } from "./engine";
import { ALL_CHANNELS, CAMERA, keyAt, snap, type AnimData, type AnimKey, type ChannelId, type Interp } from "./anim";

type Run = (cmd: Record<string, unknown>) => Promise<Reply>;

/** what Set Key keys: everything, or one kind of channel (the Key menu's Key Translate, Rotate and Scale) */
export type KeyKind = "all" | "translate" | "rotate" | "scale";
export const KIND_CHANNELS: Record<KeyKind, ChannelId[] | null> = { all: null, translate: ["px", "py", "pz"], rotate: ["rx", "ry", "rz"], scale: ["sx", "sy", "sz"] };

/** Key these objects at `time` (seconds) on the channels given: every channel as the animation holds it there. */
export async function setKeys(run: Run, ids: number[], time: number, fps: number, channels?: ChannelId[] | null): Promise<Reply> {
  return run({ cmd: "anim_key", ids, time: snap(time, fps), ...(channels?.length ? { channels } : {}) });
}

/** Key the camera at `time` (seconds) where the view is now. */
export async function keyCamera(run: Run, view: { eye: number[]; target: number[]; fov: number }, time: number, fps: number): Promise<Reply> {
  return run({ cmd: "anim_key", ids: [CAMERA], time: snap(time, fps), eye: view.eye, target: view.target, fov: view.fov });
}

/** Delete the keys these objects have at `time` (all channels, or the ones given). */
export async function deleteKeysAt(run: Run, ids: number[], time: number, channels?: ChannelId[] | null): Promise<Reply> {
  return run({ cmd: "anim_clear", ids, time, ...(channels?.length ? { channels } : {}) });
}

/** Take away every key of a channel (Break Connection: the channel goes back to its resting value). */
export async function breakChannel(run: Run, ids: number[], channels: ChannelId[]): Promise<Reply> {
  return run({ cmd: "anim_clear", ids, channels });
}

/** keys copied: per object, per channel, the key */
export type KeyClip = { items: { id: number; keys: Partial<Record<ChannelId, AnimKey>> }[] };
let clip: KeyClip | null = null;
export const clipboardKeys = () => clip;

/** Copy the keys the objects have at `time`. Returns how many keys were copied. */
export function copyKeys(anim: AnimData | null | undefined, ids: number[], time: number): number {
  const items: KeyClip["items"] = [];
  let n = 0;
  for (const id of ids) {
    const tr = anim?.tracks[String(id)];
    const keys: Partial<Record<ChannelId, AnimKey>> = {};
    for (const c of ALL_CHANNELS) {
      const k = keyAt(tr, c, time);
      if (k) (keys[c] = k, n++);
    }
    if (Object.keys(keys).length) items.push({ id, keys });
  }
  clip = n ? { items } : null;
  return n;
}

/** Paste the copied keys at `time`: onto the objects picked (in the order they were copied), else onto the ones they came from. */
export async function pasteKeys(ids: number[], time: number, fps: number): Promise<number> {
  if (!clip) return 0;
  const at = snap(time, fps);
  const b = await exec({ cmd: "begin_batch" });
  let n = 0;
  for (const [i, item] of clip.items.entries()) {
    const to = ids.length === clip.items.length ? ids[i] : item.id;
    for (const [c, k] of Object.entries(item.keys) as [ChannelId, AnimKey][]) {
      const r = await exec({ cmd: "anim_key", ids: [to], time: at, values: { [c]: k.v }, interp: k.interp, ease: k.ease ?? "none" });
      if (r.ok) n++;
    }
  }
  if (b.ok) await exec(typeof b.batch === "number" ? { cmd: "end_batch", id: b.batch } : { cmd: "end_batch" });
  return n;
}

/** Change the curve of the keys the objects have at `time` (all channels, or the ones given). Returns how many. */
export async function setTangent(anim: AnimData | null | undefined, ids: number[], time: number, interp: Interp, channels?: ChannelId[]): Promise<number> {
  const b = await exec({ cmd: "begin_batch" });
  let n = 0;
  for (const id of ids) {
    const tr = anim?.tracks[String(id)];
    for (const c of channels ?? ALL_CHANNELS) {
      if (c === "vis") continue;
      const k = keyAt(tr, c, time);
      if (!k) continue;
      const r = await exec({ cmd: "anim_key", ids: [id], time: k.t, values: { [c]: k.v }, interp });
      if (r.ok) n++;
    }
  }
  if (b.ok) await exec(typeof b.batch === "number" ? { cmd: "end_batch", id: b.batch } : { cmd: "end_batch" });
  return n;
}

/** Move a key (all the keys an object has at that time, when `ch` is null) to another time. One undo step. */
export async function moveKey(anim: AnimData | null | undefined, id: number, ch: ChannelId | null, from: number, to: number): Promise<void> {
  const track = anim?.tracks[String(id)];
  if (!track || Math.abs(from - to) < 1e-3 || to < 0) return;
  const chans = ch ? [ch] : ALL_CHANNELS.filter((c) => keyAt(track, c, from));
  const b = await exec({ cmd: "begin_batch" });
  for (const c of chans) {
    const k = keyAt(track, c, from);
    if (!k) continue;
    await exec({ cmd: "anim_clear", ids: [id], channels: [c], time: from });
    await exec({ cmd: "anim_key", ids: [id], time: to, values: { [c]: k.v }, interp: k.interp, ease: k.ease ?? "none" });
  }
  if (b.ok) await exec(typeof b.batch === "number" ? { cmd: "end_batch", id: b.batch } : { cmd: "end_batch" });
}

/** Set one key's value, curve or ease. */
export async function editKey(run: Run, id: number, ch: ChannelId, t: number, patch: { v?: number; interp?: Interp; ease?: string }): Promise<Reply> {
  return run({ cmd: "anim_key", ids: [id], time: t, values: { [ch]: patch.v ?? 0 }, ...(patch.interp ? { interp: patch.interp } : {}), ...(patch.ease ? { ease: patch.ease } : {}) });
}

/** Put a key at another time and value (the Graph Editor's drag): its curve and ease go with it. One undo step. */
export async function relocateKey(anim: AnimData | null | undefined, id: number, ch: ChannelId, from: number, to: number, v: number): Promise<void> {
  const k = keyAt(anim?.tracks[String(id)], ch, from);
  if (!k || to < 0) return;
  const b = await exec({ cmd: "begin_batch" });
  if (Math.abs(from - to) >= 1e-3) await exec({ cmd: "anim_clear", ids: [id], channels: [ch], time: from });
  await exec({ cmd: "anim_key", ids: [id], time: to, values: { [ch]: v }, interp: k.interp, ease: k.ease ?? "none" });
  if (b.ok) await exec(typeof b.batch === "number" ? { cmd: "end_batch", id: b.batch } : { cmd: "end_batch" });
}
