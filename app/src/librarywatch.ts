// The Library panel's folder can change while the window is in the background: read it again on the way back.

/** Calls `reload` when the window gets focus back or is shown again; returns how to stop. */
export function watchLibrary(win: EventTarget, doc: EventTarget & { hidden: boolean }, reload: () => void): () => void {
  const check = () => {
    if (!doc.hidden) reload();
  };
  win.addEventListener("focus", check);
  doc.addEventListener("visibilitychange", check);
  return () => {
    win.removeEventListener("focus", check);
    doc.removeEventListener("visibilitychange", check);
  };
}
