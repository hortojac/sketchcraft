// What the Channel Box fields mean (#412), and the keys to set after a move, turn or stretch somebody made. The engine does
// every curve and pose (`anim_eval`, `anim_curve`); the maths of turns is viewmath/src/turn.rs, which it uses too.

import type { ObjectChannel } from "./anim";
import { poseAfter, type Edit, type P3, type Pose } from "./viewmath";

export { splitTransform, turnBetween, type Edit } from "./viewmath";
export type V3 = P3;

/** the animation's channels as a Record, from a pose `anim_eval` gave */
export const poseValues = (p: { position: number[]; rotation: number[]; scale: number[]; visible: boolean }): Record<ObjectChannel, number> => ({ ...moved(p), vis: p.visible ? 1 : 0 });

const moved = (p: { position: number[]; rotation: number[]; scale: number[] }) => ({
  px: p.position[0], py: p.position[1], pz: p.position[2],
  rx: p.rotation[0], ry: p.rotation[1], rz: p.rotation[2],
  sx: p.scale[0], sy: p.scale[1], sz: p.scale[2],
});

/** The channel values of an animated object after an edit made on top of its pose (a key at the playhead holds the result). */
export const keyedAfter = (now: Pose & { pivot: V3 }, e: Edit): Partial<Record<ObjectChannel, number>> => moved(poseAfter(now, e));

/** the tick spacing in frames: every frame while there is room, and the label step (a multiple of 12) */
export function frameTicks(span: number): { step: number; label: number } {
  let step = 1;
  while (span / step > 120) step *= 2;
  let label = 12;
  while (span / label > 14) label *= 2;
  return { step, label: Math.max(label, step) };
}
