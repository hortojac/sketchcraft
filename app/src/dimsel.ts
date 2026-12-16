// Which model dimensions are picked (#445, widened so a rubber-band and Delete reach them). A dimension is a note, not
// geometry, so it is not in the selection (`Sel`): clicking its number picks just that one, a box drag adds every
// dimension it covers, and Delete removes the picked ones together with the selection. Entity Info edits the dimension
// when exactly one is picked. Picking a guide, or a plain click that replaces the selection, lets go of them.
import { useSyncExternalStore } from "react";

let picked: number[] = [];
/** the selection a rubber-band picked them along with, if it did: any other selection lets go of them */
let along: unknown = null;
const listeners = new Set<() => void>();
const subscribe = (f: () => void) => {
  listeners.add(f);
  return () => void listeners.delete(f);
};
const same = (a: number[], b: number[]) => a.length === b.length && a.every((x, i) => x === b[i]);

/** The picked dimension ids (a stable array between changes, for useSyncExternalStore). */
export const pickedDimensions = (): number[] => picked;

/** Pick exactly these dimensions (deduped); [] clears. `withSel`: the selection a rubber-band made at the same time. */
export function pickDimensions(ids: number[], withSel: unknown = null) {
  const next = [...new Set(ids)];
  along = next.length ? withSel : null;
  if (same(picked, next)) return;
  picked = next;
  listeners.forEach((f) => f());
}

/** Pick just one dimension, or clear with null. */
export const pickDimension = (id: number | null) => pickDimensions(id == null ? [] : [id]);

export const subscribeDimension = subscribe;

/**
 * The selection changed to `sel`: picked dimensions stay only beside the selection the rubber-band that picked them
 * made. Anything else that selects (the Outliner, Select All, an agent, Undo, another document) lets go of them, so
 * Delete never takes a dimension picked earlier.
 */
export function selectionChanged(sel: unknown, empty: boolean) {
  if (!picked.length || empty || sel === along) return;
  pickDimensions([]);
}

/** The picked dimension ids, kept up to date. */
export const usePickedDimensions = (): number[] => useSyncExternalStore(subscribe, pickedDimensions);
