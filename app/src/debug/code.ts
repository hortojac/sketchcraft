// ↑↑↓↓←→←→BA
const CODE = ["arrowup", "arrowup", "arrowdown", "arrowdown", "arrowleft", "arrowright", "arrowleft", "arrowright", "b", "a"];
/** How long between two keys before it starts again. */
const PAUSE = 2000;

/** Feeds on keys and says when the code is complete. `mine`: the key is one of the code's letters, so no tool should get it. */
export function codeReader() {
  let keys: string[] = [];
  let last = -Infinity;
  return (key: string, at: number): { done: boolean; mine: boolean } => {
    if (at - last > PAUSE) keys = [];
    last = at;
    keys = [...keys, key.toLowerCase()].slice(-CODE.length);
    // the most of the code that the last keys are the start of
    let n = Math.min(keys.length, CODE.length);
    while (n > 0 && !keys.slice(-n).every((k, i) => k === CODE[i])) n--;
    keys = keys.slice(keys.length - n);
    const done = n === CODE.length;
    if (done) keys = [];
    return { done, mine: n > 8 };
  };
}

/** Calls `open` when the code is typed (not in a text field). Listens before the app does: B and A are tools' keys. */
export function listenForCode(open: () => void, typing: (t: EventTarget | null) => boolean, w: Window = window) {
  const read = codeReader();
  const on = (e: KeyboardEvent) => {
    if (e.repeat || e.metaKey || e.ctrlKey || e.altKey || e.key === "Shift" || typing(e.target)) return;
    const { done, mine } = read(e.key, e.timeStamp);
    if (mine) {
      e.preventDefault();
      e.stopImmediatePropagation();
    }
    if (done) open();
  };
  w.addEventListener("keydown", on, true);
  return () => w.removeEventListener("keydown", on, true);
}
