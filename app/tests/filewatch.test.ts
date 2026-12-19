import { describe, expect, it, vi } from "vitest";
import type { Reply } from "../src/engine";
import { DocFile, UNKNOWN } from "../src/filestamp";
import { fileWatch, type FileChange } from "../src/filewatch";

const path = "Office.sketchcraft";
const changed = (found: string) => ({ ok: true, status: "changed", found });
const updated = { ok: true, status: "unchanged", stamp: "touched" };

function setup() {
  const doc = new DocFile(true, null);
  doc.replace(path, "opened");
  const exec = vi.fn<(cmd: Record<string, unknown>) => Promise<Reply>>().mockResolvedValue(changed("second"));
  const show = vi.fn<(change: FileChange | null) => void>();
  const available = vi.fn(() => true);
  const watch = fileWatch(doc, available, exec, show);
  return { doc, exec, show, available, ...watch };
}

describe("checking the open file", () => {
  it("runs once for overlapping checks and drops a reply for a previous document at the same path", async () => {
    const { check, doc, exec, show } = setup();
    const first = check();
    const second = check();
    doc.replace(path, "opened");
    await Promise.all([first, second]);
    expect(exec).toHaveBeenCalledTimes(1);
    expect(show).not.toHaveBeenCalled();
    await check();
    expect(exec).toHaveBeenCalledTimes(2);
  });

  it("ignores only that version for that document, even if another check was already running", async () => {
    const { check, keep, doc, exec, show } = setup();
    doc.autosaveHeld = true;
    await check();
    // still shown while nobody answered, without reading the file again
    await check();
    expect(exec).toHaveBeenLastCalledWith({ cmd: "file_status", path, stamp: "opened", seen: "second" });
    expect(show.mock.calls[1][0]).toBe(show.mock.calls[0][0]);
    const next = check();
    keep(show.mock.calls[0][0]!);
    await next;
    expect(show).toHaveBeenLastCalledWith(null);
    await check();
    expect(exec).toHaveBeenLastCalledWith({ cmd: "file_status", path, stamp: "opened", seen: "second" });
    expect(show).toHaveBeenLastCalledWith(null);
    expect(doc.expectFor(path)).toBe("opened");
    expect(doc.autosaveHeld).toBe(true);
    exec.mockResolvedValueOnce(changed("third"));
    await check();
    expect(show).toHaveBeenLastCalledWith(expect.objectContaining({ found: "third" }));
    doc.replace(path, "opened");
    await check();
    expect(show).toHaveBeenLastCalledWith(expect.objectContaining({ found: "second" }));
  });

  it("adopts a metadata change without resuming autosave or losing a newer save", async () => {
    const { check, doc, exec } = setup();
    doc.autosaveHeld = true;
    exec.mockResolvedValue(updated);
    await check();
    expect(doc.expectFor(path)).toBe("touched");
    expect(doc.autosaveHeld).toBe(true);
    const late = check();
    doc.saved(doc.gen, path, "saved");
    await late;
    expect(doc.stamp).toBe("saved");
  });

  it("skips unknown stamps, other formats, URLs, disabled files and unavailable windows", async () => {
    const { check, doc, exec, available } = setup();
    for (const name of [null, "Office.layout", "https://example.com/Office.sketchcraft"]) {
      doc.replace(name, "opened");
      await check();
    }
    for (const stamp of [null, UNKNOWN]) {
      doc.replace(path, stamp);
      await check();
    }
    doc.replace(path, "opened");
    doc.enabled = false;
    await check();
    doc.enabled = true;
    available.mockReturnValue(false);
    await check();
    expect(exec).not.toHaveBeenCalled();
  });

  it("drops replies after a path change or entering a room and stays quiet on a failed read", async () => {
    const { check, doc, exec, show, available } = setup();
    const first = check();
    doc.path = "Other.sketchcraft";
    await first;
    const second = check();
    available.mockReturnValue(false);
    await second;
    expect(show).not.toHaveBeenCalled();
    available.mockReturnValue(true);
    for (const status of ["missing", "unavailable"]) {
      exec.mockResolvedValueOnce({ ok: true, status });
      await check();
      expect(show).toHaveBeenLastCalledWith(null);
    }
  });
});
