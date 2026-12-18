// A one-time note for people upgrading from 0.3.14: Trace a GIF, Shelf unit and Stud wall stopped being built in and
// are free downloads now. Shown once to someone who has used SketchCraft before, then remembered as dismissed (in
// the app's settings storage). A brand-new install never sees it: it never had them.
import { useState } from "react";
import { useLocale } from "./locale";
import { store } from "./skins";

export const NOTICE_KEY = "sketchcraft.pluginsMovedNotice";

/** Any setting this app saved before this run: the sign that it has been used on this computer. */
const HAD_SETTINGS = (() => {
  try {
    for (let i = 0; i < localStorage.length; i++) if (localStorage.key(i)?.startsWith("sketchcraft.")) return true;
  } catch {
    /* no storage: nothing to remember either */
  }
  return false;
})();

// a brand-new install has nothing to be told about: mark it seen now, so it doesn't turn up on the second launch
if (!HAD_SETTINGS) store.set(NOTICE_KEY, "seen");

/** Show the note? Only in the desktop app: the browser build (/try) never had these plugins built in, so it has
 *  nothing to tell (#509). Not under automation (test browsers), not once dismissed, and only where the app was used
 *  before. */
export function showMovedNotice(
  get: (k: string) => string | null = store.get,
  used: boolean = HAD_SETTINGS,
  automated = typeof navigator !== "undefined" && !!navigator.webdriver,
  desktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window,
): boolean {
  return desktop && !automated && used && get(NOTICE_KEY) !== "seen";
}

/** `onGet`: show the library, in the app (the website in front of it looked as if SketchCraft had quit). */
export function PluginsMovedNotice({ show = showMovedNotice(), onGet }: { show?: boolean; onGet: () => void }) {
  const { t } = useLocale();
  const [open, setOpen] = useState(show);
  if (!open) return null;
  const close = () => {
    store.set(NOTICE_KEY, "seen");
    setOpen(false);
  };
  return (
    <div className="update-card plugins-moved" role="status" data-testid="plugins-moved">
      <b>{t("plugins.moved.title")}</b>
      <p>{t("plugins.moved.body")}</p>
      <div className="row gap">
        <button
          className="btn small primary"
          data-testid="plugins-moved-get"
          onClick={() => {
            close();
            onGet();
          }}
        >
          {t("menu.getPlugins")}
        </button>
        <button className="btn small ghost" data-testid="plugins-moved-dismiss" onClick={close}>
          {t("plugins.moved.dismiss")}
        </button>
      </div>
    </div>
  );
}
