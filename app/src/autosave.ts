// Autosave (#521). In the browser (/try) the model lives only in the tab, so a reload or a closed tab lost it: every
// few minutes, when the model changed, a copy goes to the browser's own storage (IndexedDB), and the next visit offers
// it back. On the desktop the model is already kept as you work (and backed up every five minutes), but your own file
// changes only when you save: autosave saves it for you every few minutes, when it has a name.

export const AUTOSAVE_MINUTES = [0, 1, 2, 5, 10, 15, 30] as const;
const KEY = "sketchcraft.autosaveMinutes";

/** minutes between autosaves; 0 is off. The browser saves every 2 by default (nothing else keeps the model there). */
export function loadAutosaveMinutes(inBrowser: boolean): number {
  try {
    const v = Number(localStorage.getItem(KEY));
    if (localStorage.getItem(KEY) != null && (AUTOSAVE_MINUTES as readonly number[]).includes(v)) return v;
  } catch {}
  return inBrowser ? 2 : 0;
}

export function saveAutosaveMinutes(m: number) {
  try {
    localStorage.setItem(KEY, String(m));
  } catch {}
}

/** what the browser keeps: the model's text, when, and a word for it */
export interface BrowserCopy {
  text: string;
  at: number;
}

const DB = "sketchcraft";
const STORE = "autosave";
/** older versions kept one copy here; it is still read back, so an upgrade never loses the last copy */
const LAST = "last";
/** the replay log: `{ at, slot }` per kept copy, oldest first (see `placeCopy`) */
const LOG = "log";
/** how many copies the browser keeps. One autosave can be a bad model (a serialise hiccup, a truncated write); with
 *  several slots in rotation the copy before it is still there, so a bad autosave can never strand the only copy (#817). */
export const AUTOSAVE_SLOTS = 3;
const slotKey = (i: number) => `slot:${i}`;

/** one entry of the replay log: when a copy was written, and which slot holds it */
export interface LogEntry {
  at: number;
  slot: number;
}

/** Where the next copy goes and the log after it is written: a free slot while there is one, else the slot of the
 *  oldest copy (the least recent is the one to drop). The log keeps one entry per live slot, oldest first. Pure, so the
 *  rotation is tested without a database. (#817) */
export function placeCopy(log: readonly LogEntry[], at: number, slots = AUTOSAVE_SLOTS): { slot: number; log: LogEntry[] } {
  const used = new Set(log.map((e) => e.slot));
  let slot = 0;
  while (slot < slots && used.has(slot)) slot++;
  if (slot >= slots) slot = log[0]?.slot ?? 0; // every slot taken: reuse the oldest copy's
  return { slot, log: [...log.filter((e) => e.slot !== slot), { at, slot }] };
}

function db(): Promise<IDBDatabase | null> {
  return new Promise((ok) => {
    try {
      const r = indexedDB.open(DB, 1);
      r.onupgradeneeded = () => r.result.createObjectStore(STORE);
      r.onsuccess = () => ok(r.result);
      r.onerror = () => ok(null);
    } catch {
      ok(null);
    }
  });
}

async function tx<T>(mode: IDBTransactionMode, f: (s: IDBObjectStore) => IDBRequest<T>): Promise<T | null> {
  const d = await db();
  if (!d) return null;
  return new Promise((ok) => {
    try {
      const r = f(d.transaction(STORE, mode).objectStore(STORE));
      r.onsuccess = () => ok(r.result ?? null);
      r.onerror = () => ok(null);
    } catch {
      ok(null);
    }
  });
}

const readLog = () => tx<LogEntry[]>("readonly", (s) => s.get(LOG)).then((l) => (Array.isArray(l) ? l.filter((e) => e && typeof e.at === "number" && typeof e.slot === "number") : []));
const okCopy = (v: BrowserCopy | undefined | null): v is BrowserCopy => !!v && typeof v.text === "string";

/** Every kept copy, newest first: what the restore falls back through when the newest will not open. Ends with the
 *  pre-rotation `last` copy, so nothing an older version wrote is lost. */
export async function browserCopyHistory(): Promise<BrowserCopy[]> {
  const out: BrowserCopy[] = [];
  const log = await readLog();
  for (const e of [...log].reverse()) {
    const c = await tx<BrowserCopy | undefined>("readonly", (s) => s.get(slotKey(e.slot)));
    if (okCopy(c)) out.push(c);
  }
  const old = await tx<BrowserCopy | undefined>("readonly", (s) => s.get(LAST));
  if (okCopy(old)) out.push(old);
  return out;
}

/** The newest copy kept (or the pre-rotation one), or null when there is none. */
export const readBrowserCopy = () => browserCopyHistory().then((h) => h[0] ?? null);

/** Keep `text` as the newest copy, rotating across the slots so the copies before it stay. Returns null if nothing
 *  could be written (and then the kept copies are left exactly as they were, never half-replaced). */
export async function writeBrowserCopy(text: string, at = Date.now()): Promise<unknown> {
  const { slot, log } = placeCopy(await readLog(), at);
  const put = await tx("readwrite", (s) => s.put({ text, at } satisfies BrowserCopy, slotKey(slot)));
  if (put === null) return null; // out of room or write refused: the log still points at the copies already kept
  return tx("readwrite", (s) => s.put(log, LOG));
}

/** Drop every kept copy (all slots, the log and the pre-rotation copy). */
export async function forgetBrowserCopy(): Promise<void> {
  await tx("readwrite", (s) => s.delete(LOG));
  await tx("readwrite", (s) => s.delete(LAST));
  for (let i = 0; i < AUTOSAVE_SLOTS; i++) await tx("readwrite", (s) => s.delete(slotKey(i)));
}

/** a copy worth offering back: a real model (an empty one is a few hundred bytes with no faces or edges) */
export function worthKeeping(faces: number, edges: number): boolean {
  return faces + edges > 0;
}
