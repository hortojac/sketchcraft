// Open the model in RenderCraft (File > Open in RenderCraft, and the Render window): one click writes the model as it is
// now and shows it there, from the current view. Clicked again while that window is open, the window takes the new
// version in. When RenderCraft isn't on this computer (or is too old to follow a model), the person is asked once, and
// then it is downloaded, checked and opened. The files, the download and the launch are the desktop side's
// (src-tauri/src/rendercraft.rs).
import { invoke } from "@tauri-apps/api/core";

export interface View {
  eye: number[];
  target: number[];
  fov: number;
}

/** What the flow needs from the app; tests pass their own. */
export interface Io {
  view: View | null;
  say: (text: string, bad?: boolean) => void;
  confirm: (title: string, hint: string, ok: string) => Promise<boolean>;
  t: (id: string) => string;
  invoke?: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
}

const why = (e: unknown) => (e instanceof Error ? e.message : String(e)).replace(/\s+/g, " ").trim();

let busy = false;

/** The one click. Resolves once the model is in RenderCraft (or it was called off, or the reason was shown). */
export async function openInRenderCraft(io: Io): Promise<void> {
  if (busy) return;
  busy = true;
  const call = io.invoke ?? invoke;
  const { t } = io;
  const open = () => call<string>("rendercraft_open", { view: io.view && { name: t("rc.view"), eye: io.view.eye, target: io.view.target, fov: io.view.fov } });
  const done = (did: string) => io.say(t(did === "updated" ? "rc.updated" : "rc.opened"));
  try {
    try {
      return done(await open());
    } catch (e) {
      const missing = why(e) === "rendercraft-missing";
      if (!missing && why(e) !== "rendercraft-old") throw e;
      if (!(await io.confirm(t(missing ? "rc.getQ" : "rc.newQ"), t(missing ? "rc.getBody" : "rc.newBody"), t(missing ? "rc.get" : "rc.new")))) return;
    }
    io.say(t("rc.getting"));
    await call("rendercraft_install");
    done(await open());
  } catch (e) {
    // (a release that still can't follow a model: nothing newer to get)
    const reason = why(e) === "rendercraft-old" ? t("rc.tooOld") : why(e);
    io.say(t("rc.failed").replace("{why}", () => reason), true);
  } finally {
    busy = false;
  }
}
