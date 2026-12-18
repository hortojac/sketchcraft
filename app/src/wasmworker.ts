// The worker that holds SketchCraft's WebAssembly engine on the /try page (wasmengine.ts), so long commands (a render,
// a big import) don't freeze the page. Messages: {id, op: "exec" | "scene" | "scene_bin" | "version", cmd?, as?, plugin?} in,
// {id, result} or {id, error} out; files a save or an export wrote ride along with an exec's result.
import { WasmEngine } from "./wasmengine.ts";

// the page's lib has no worker types: the few this file uses
declare const self: { location: Location; onmessage: ((ev: MessageEvent) => void) | null; postMessage: (msg: unknown, transfer?: Transferable[]) => void };

let engine: Promise<WasmEngine> | null = null;
const load = () =>
  (engine ??= (async () => {
    const url = new URL(`${import.meta.env.BASE_URL}engine/sketchcraft_web.wasm`, self.location.href);
    let module: WebAssembly.Module;
    try {
      module = await WebAssembly.compileStreaming(fetch(url));
    } catch {
      // a server that doesn't say application/wasm
      module = await WebAssembly.compile(await (await fetch(url)).arrayBuffer());
    }
    return WasmEngine.create(module, (line) => console.debug("[engine]", line));
  })());

self.onmessage = async (ev: MessageEvent<{ id: number; op: "exec" | "scene" | "scene_bin" | "version" | "snapshot"; since?: number; cmd?: Record<string, unknown>; as?: "ui" | "plugin"; plugin?: string | null }>) => {
  const { id, op } = ev.data;
  try {
    const e = await load();
    if (op === "exec") {
      const r = await e.exec(ev.data.cmd ?? {}, ev.data.as ?? "ui", ev.data.plugin ?? null);
      self.postMessage({ id, result: r }, (r.downloads ?? []).map((f) => f.data.buffer as ArrayBuffer));
    } else if (op === "scene_bin") {
      // handed over, not copied
      const bytes = e.sceneBytes(ev.data.since ?? 0);
      self.postMessage({ id, result: bytes }, [bytes]);
    } else if (op === "snapshot") self.postMessage({ id, result: await e.snapshot() });
    else if (op === "scene") self.postMessage({ id, result: e.scene() });
    else self.postMessage({ id, result: e.version() });
  } catch (err) {
    self.postMessage({ id, error: String(err) });
  }
};
