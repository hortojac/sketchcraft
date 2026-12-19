import type { Reply } from "./engine";
import { type DocFile, replyStamp, UNKNOWN } from "./filestamp";
import { isModelPath } from "./modelpath";

export interface FileChange {
  path: string;
  found: string;
  current: () => boolean;
}

/** One check at a time. Dismissing a version never changes what Save may write over. */
export function fileWatch(doc: DocFile, available: () => boolean, exec: (cmd: Record<string, unknown>) => Promise<Reply>, show: (change: FileChange | null) => void) {
  let busy = false;
  /** the version found last: sent as `seen`, so the engine needn't read it all again */
  let last: FileChange | null = null;
  let ignored: FileChange | null = null;

  function keep(change: FileChange) {
    if (!change.current()) return;
    ignored = change;
    show(null);
  }

  async function check() {
    const { gen, path, stamp } = doc;
    if (busy || !available() || !doc.enabled || !isModelPath(path) || path.includes("://") || !stamp || stamp === UNKNOWN) return;
    const current = () => gen === doc.gen && path === doc.path && stamp === doc.stamp;
    const is = (c: FileChange | null, found: unknown) => !!c?.current() && c.found === found;
    busy = true;
    try {
      const r = await exec({ cmd: "file_status", path, stamp, seen: last?.current() ? last.found : undefined });
      if (!current() || !available()) return;
      const updated = r.ok && r.status === "unchanged" && replyStamp(r);
      if (updated) doc.refreshStamp(updated);
      if (r.ok && r.status === "changed" && typeof r.found === "string") {
        if (!is(last, r.found)) last = { path, found: r.found, current };
        show(is(ignored, r.found) ? null : last);
      } else show(null);
    } catch {
      // A background check can wait until next time.
      if (current()) show(null);
    } finally {
      busy = false;
    }
  }

  return { check, keep };
}
