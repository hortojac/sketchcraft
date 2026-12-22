import { describe, expect, it, vi } from "vitest";
import { watchLibrary } from "../src/librarywatch";

describe("the Library panel's own files", () => {
  it("reads the library again when the window gets focus back", () => {
    const win = new EventTarget();
    const doc = Object.assign(new EventTarget(), { hidden: false });
    const reload = vi.fn();
    const stop = watchLibrary(win, doc, reload);

    win.dispatchEvent(new Event("focus"));
    doc.dispatchEvent(new Event("visibilitychange"));
    expect(reload).toHaveBeenCalledTimes(2);

    doc.hidden = true;
    doc.dispatchEvent(new Event("visibilitychange"));
    expect(reload).toHaveBeenCalledTimes(2);

    doc.hidden = false;
    stop();
    win.dispatchEvent(new Event("focus"));
    doc.dispatchEvent(new Event("visibilitychange"));
    expect(reload).toHaveBeenCalledTimes(2);
  });
});
