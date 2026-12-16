// The animation's shared state (#412): where the playhead is, whether it plays, Auto key, the key picked in a window.
// The Time slider, the Channel Box, the Dope Sheet and the Graph Editor all read and set it; `AnimDriver`
// (animdriver.tsx) is the one place that turns it into `anim_show` requests and play ticks. A tiny external store,
// so a window and the slider stay in step without passing props through the app.

import { useSyncExternalStore } from "react";
import type { ChannelId } from "./anim";

/** a key picked in the Dope Sheet, the Graph Editor or the Channel Box: an object, a channel (null: all of its keys at that time) and a time */
export type Picked = { id: string; ch: ChannelId | null; t: number };

export interface AnimState {
  /** the playhead, in seconds */
  time: number;
  playing: boolean;
  /** playing backwards */
  reverse: boolean;
  loop: boolean;
  autoKey: boolean;
  /** playing and scrubbing look through the keyed camera */
  camView: boolean;
  picked: Picked | null;
  /** the Dope Sheet and Graph Editor windows */
  sheet: boolean;
  graph: boolean;
  /** the Time slider's own extent in frames (Start and End at its ends); null: from the animation */
  viewStart: number | null;
  viewEnd: number | null;
}

let state: AnimState = { time: 0, playing: false, reverse: false, loop: true, autoKey: false, camView: true, picked: null, sheet: false, graph: false, viewStart: null, viewEnd: null };
const subs = new Set<() => void>();

export const animState = () => state;
export function setAnim(patch: Partial<AnimState>) {
  state = { ...state, ...patch };
  subs.forEach((f) => f());
}
export function useAnim(): AnimState {
  return useSyncExternalStore(
    (f) => (subs.add(f), () => void subs.delete(f)),
    () => state,
  );
}

/** What the driver offers the rest of the UI. Set while the driver is mounted; a no-op before. */
export interface AnimActions {
  /** put the playhead on a time (seconds) and show the pose there (display only) */
  goto: (t: number, keepPlaying?: boolean) => void;
  /** go back to the model as it is drawn */
  stop: () => void;
  /** key the camera at the playhead, where the view is now */
  keyCamera: () => void;
}
export const animActions: AnimActions = { goto: () => {}, stop: () => {}, keyCamera: () => {} };

/** one value of the state (a component that reads only that re-renders only when it changes) */
export function useAnimPick<T>(pick: (s: AnimState) => T): T {
  return useSyncExternalStore(
    (f) => (subs.add(f), () => void subs.delete(f)),
    () => pick(state),
  );
}
