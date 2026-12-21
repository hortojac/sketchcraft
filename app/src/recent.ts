import { samePath } from "./filestamp";
import { isModelPath } from "./modelpath";

const RECENT = "sketchcraft.recent";
export const MAX_RECENT = 30;

export interface RecentFile {
  path: string;
  /** when it was last opened or saved (ms since 1970) */
  at: number;
}

function validFiles(value: unknown): RecentFile[] {
  const files: RecentFile[] = [];
  if (Array.isArray(value)) {
    for (const entry of value) {
      if (typeof entry?.path !== "string" || !isModelPath(entry.path) || !Number.isSafeInteger(entry.at) || entry.at < 0) continue;
      if (!files.some((r) => samePath(r.path, entry.path))) files.push({ path: entry.path, at: entry.at });
      if (files.length === MAX_RECENT) break;
    }
  }
  return files;
}

export function recentFiles(store?: Pick<Storage, "getItem">): RecentFile[] {
  try {
    return validFiles(JSON.parse((store ?? globalThis.localStorage)?.getItem(RECENT) ?? "[]"));
  } catch {
    return [];
  }
}

type Snapshot = (files?: RecentFile[]) => Promise<RecentFile[] | null>;

/** Serialize startup, Explorer opens and menu changes. A missing snapshot inherits the old
 * webview list. An explicitly cleared snapshot wins even if the webview hasn't flushed yet. */
export function recentHistory(snapshot: Snapshot | undefined, show: (files: RecentFile[]) => void, store?: Pick<Storage, "getItem" | "setItem">) {
  let files: RecentFile[] = [];
  let queue: Promise<void> | undefined;
  function load() {
    return queue ??= (async () => {
      const saved = await snapshot?.().catch(() => null);
      files = saved == null ? recentFiles(store) : validFiles(saved);
      show(files);
    })();
  }
  function update(file?: RecentFile) {
    return queue = load().then(async () => {
      files = file ? validFiles([file, ...files]) : [];
      try {
        (store ?? globalThis.localStorage)?.setItem(RECENT, JSON.stringify(files));
      } catch { /* the native snapshot also works without web storage */ }
      await snapshot?.(files).catch(() => { /* a history failure must not fail the open */ });
      show(files);
    });
  }
  return {
    load,
    add: (path: string, at = Date.now()) => isModelPath(path) ? update({ path, at }) : Promise.resolve(),
    clear: () => update(),
  };
}
