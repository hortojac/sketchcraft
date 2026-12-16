// A one-id "picked" store with a React hook: what is picked, and who is told when it changes. A dimension (#445) and a
// guide line (#732) are notes in the model, not geometry, so they are not in the selection (`Sel`); each has its own.
import { useSyncExternalStore } from "react";

export function createPickStore() {
  let picked: number | null = null;
  const listeners = new Set<() => void>();
  const subscribe = (f: () => void) => {
    listeners.add(f);
    return () => void listeners.delete(f);
  };
  const get = () => picked;
  return {
    get,
    subscribe,
    pick(id: number | null) {
      if (picked === id) return;
      picked = id;
      listeners.forEach((f) => f());
    },
    /** the picked id, kept up to date */
    use: (): number | null => useSyncExternalStore(subscribe, get),
  };
}
