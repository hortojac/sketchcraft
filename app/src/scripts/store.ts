// Scripts (#786): the person's scripts and the dock's settings, kept on this computer. A script that built an object also
// travels with it in the model (run.ts ATTR), so it is there when the file is opened somewhere else.
import { useSyncExternalStore } from "react";
import { onModelReplaced } from "../engine";
import { DOCK_DEFAULT_HEIGHT, DOCK_MIN_HEIGHT, MAX_SCRIPTS, readList } from "./list";
import type { Script } from "./run";
import { BLANK, samples } from "./samples";

const LIST_KEY = "sketchcraft.scripts";
const OPEN_KEY = "sketchcraft.scripts.open";
const HEIGHT_KEY = "sketchcraft.scripts.height";

const read = (k: string): string | null => {
  try {
    return localStorage.getItem(k);
  } catch {
    return null;
  }
};
const write = (k: string, v: string): boolean => {
  try {
    localStorage.setItem(k, v);
    return true;
  } catch {
    return false;
  }
};

interface State {
  open: boolean;
  height: number;
  list: Script[];
  current: string | null;
  /** the last change couldn't be kept (no room, or a private window) */
  unsaved: boolean;
  /** the component each script last built in this model (not saved: ids are the model's) */
  built: Record<string, number>;
  /** the scripts the person has run themselves since the app started: only these run again when a value changes */
  ran: Record<string, true>;
}
const first = readList(read(LIST_KEY)) ?? samples();
const storedHeight = Number(read(HEIGHT_KEY));
let state: State = { open: read(OPEN_KEY) === "1", height: storedHeight >= DOCK_MIN_HEIGHT ? storedHeight : DOCK_DEFAULT_HEIGHT, list: first, current: first[0]?.id ?? null, unsaved: false, built: {}, ran: {} };
const watchers = new Set<() => void>();
const set = (next: Partial<State>) => {
  state = { ...state, ...next };
  watchers.forEach((cb) => cb());
};
const setList = (list: Script[], more: Partial<State> = {}) => set({ ...more, list, unsaved: !write(LIST_KEY, JSON.stringify(list)) });

export const scriptsState = (): State => state;
export const useScripts = (): State => useSyncExternalStore((cb) => (watchers.add(cb), () => void watchers.delete(cb)), () => state);
export const setDockOpen = (open: boolean) => (write(OPEN_KEY, open ? "1" : "0"), set({ open }));
export const setDockHeight = (height: number) => (write(HEIGHT_KEY, String(height)), set({ height }));
export const pickScript = (id: string) => set({ current: id });
export const currentScript = (s: State = state): Script | undefined => s.list.find((x) => x.id === s.current);
export const editScript = (id: string, change: Partial<Omit<Script, "id">>) => setList(state.list.map((s) => (s.id === id ? { ...s, ...change } : s)));
/** who made the last script saved as a plugin (the same person, most likely) */
export const lastAuthor = (): string => [...state.list].reverse().find((s) => s.plugin?.author)?.plugin?.author ?? "";
export const setBuilt = (id: string, component: number | undefined) => component !== undefined && set({ built: { ...state.built, [id]: component } });

export const markRan = (id: string) => set({ ran: { ...state.ran, [id]: true } });

const newId = () => `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
/** Add a script and show it. With an id that is free it keeps it (one that came with an object). */
export function addScript(s: Partial<Script> & { name: string }): Script | null {
  if (state.list.length >= MAX_SCRIPTS) return null;
  const free = s.id && !state.list.some((x) => x.id === s.id);
  const made: Script = { lang: "javascript", code: BLANK, object: true, ...s, id: free ? s.id! : newId() };
  setList([...state.list, made], { current: made.id });
  return made;
}
export function removeScript(id: string) {
  const at = state.list.findIndex((s) => s.id === id);
  const list = state.list.filter((s) => s.id !== id);
  setList(list, state.current === id ? { current: (list[at] ?? list[at - 1])?.id ?? null } : {});
}
// the ids of what scripts built belong to the model they built it in
onModelReplaced(() => set({ built: {} }));
