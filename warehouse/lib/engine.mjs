// Runs a model's commands on a fresh SketchCraft engine (the WebAssembly build, in this Node process) and hands back what
// the checks and the writer need. Reuses the minimodel session, so the commands face the same agent allowlist the
// training data does. Needs MINIMODEL_WASM (path to sketchcraft_web.wasm) and `node --experimental-strip-types`.
import { readFileSync } from "node:fs";
import { WasmSession } from "../../tools/minimodel/lib/wasm_session.mjs";

export const THUMBNAIL = { width: 480, height: 360, samples: 32, fov: 40, background: "#f3f4f6", direction: [0.55, -0.75, 0.45], margin: 1.15 };

/** the camera for a thumbnail: front-right and above, far enough back that the whole bounding sphere fits */
export function thumbnailCamera({ min, max }) {
  const target = min.map((lo, i) => (lo + max[i]) / 2);
  const radius = Math.hypot(...max.map((hi, i) => (hi - min[i]) / 2));
  const distance = (radius / Math.sin((THUMBNAIL.fov / 2) * (Math.PI / 180))) * THUMBNAIL.margin;
  const length = Math.hypot(...THUMBNAIL.direction);
  return { eye: target.map((t, i) => t + (THUMBNAIL.direction[i] / length) * distance), target, fov: THUMBNAIL.fov };
}

/** the files a command wrote (the web engine hands them back as `downloads`; older builds said `files`), as bytes */
const written = (reply) => (reply.downloads ?? reply.files ?? []).map((f) => ({ ...f, data: f.data instanceof Uint8Array ? f.data : Uint8Array.from(Object.values(f.data ?? {})) }));

/** where the engine writes an export before it is read back (the wasm engine's downloads folder) */
const VIEW_PATH = "/downloads/view.json";

/**
 * @returns {{run, info, text, doc, thumbnail, view}} the run result, the model's info, the saved text (and parsed), a PNG
 * (Uint8Array) when `thumbnail` is set, and the online viewer's model JSON (Uint8Array, File > Export > Web page > Model
 * file only) when `view` is set; both only when the run worked.
 */
export async function runCommands(commands, { thumbnail = false, view = false } = {}) {
  return inSession((session) => session.run(commands), { thumbnail, view });
}

async function inSession(make, { thumbnail, view }) {
  if (!process.env.MINIMODEL_WASM) throw new Error("set MINIMODEL_WASM to the path of sketchcraft_web.wasm (see warehouse/README.md)");
  const session = await new WasmSession().init();
  try {
    const run = await make(session);
    const { info } = await session.inspect();
    // the saved document, exactly the text the app writes for Save
    const text = run.ok ? readFileSync(session.docPath, "utf8") : "";
    let png = null;
    if (thumbnail && run.ok) {
      const { width, height, samples, background } = THUMBNAIL;
      const reply = await session.e.exec({ cmd: "photoreal", out: "/downloads/thumbnail.png", samples, width, height, background, camera: thumbnailCamera(info.bounds) }, "ui");
      const [file] = written(reply);
      if (reply.ok !== true || !file) throw new Error(`thumbnail render failed: ${reply.error ?? "no picture"}`);
      png = file.data;
    }
    let viewJson = null;
    if (view && run.ok) {
      const reply = await session.e.exec({ cmd: "export_web", path: VIEW_PATH, file_only: true }, "ui");
      const [file] = written(reply);
      if (reply.ok !== true || !file) throw new Error(`viewer file export failed: ${reply.error ?? "no file"}`);
      viewJson = file.data;
    }
    return { run, info, text, doc: text ? JSON.parse(text) : null, thumbnail: png, view: viewJson };
  } finally {
    session.close();
  }
}
