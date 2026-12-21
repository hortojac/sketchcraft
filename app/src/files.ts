// File pickers: native dialogs in the desktop app; in a browser, the path typed into the
// app's own text box (the browser's prompt() is unstyled and blocks the page).
import { open, save } from "@tauri-apps/plugin-dialog";
import { ask } from "./ask";
import { inWasm, onMobileApp } from "./engine";
import { pickSaveAndroid } from "./androidsave";

const inTauri = "__TAURI_INTERNALS__" in window;

/** A typed path, trimmed; nothing typed is the same as Cancel. */
const nonEmpty = (v: string | null) => v?.trim() || null;

export async function pickOpen(): Promise<string | null> {
  if (!inTauri) return nonEmpty(await ask("Open which file?", "", "The full path on this computer: .sketchcraft, .skp, .layout, .dwg, .dxf, .ifc, .gltf, .glb, .fbx, .obj, .stl, .3mf, or a .ply / .las / .xyz / .pts scan."));
  const r = await open({
    multiple: false,
    filters: [
      { name: "Models, drawings and scans", extensions: ["sketchcraft", "skp", "layout", "dwg", "dxf", "ifc", "gltf", "glb", "fbx", "obj", "stl", "3mf", "ply", "las", "xyz", "pts"] },
      { name: "SketchCraft", extensions: ["sketchcraft"] },
      { name: "SketchUp", extensions: ["skp"] },
      { name: "SketchUp LayOut", extensions: ["layout"] },
      { name: "AutoCAD (DWG, DXF)", extensions: ["dwg", "dxf"] },
      { name: "IFC (Revit, ArchiCAD, BIM)", extensions: ["ifc"] },
      { name: "glTF 2.0", extensions: ["gltf", "glb"] },
      { name: "FBX (binary)", extensions: ["fbx"] },
      { name: "OBJ", extensions: ["obj"] },
      { name: "STL and 3MF (3D printing)", extensions: ["stl", "3mf"] },
      { name: "Point clouds (PLY, LAS, XYZ, PTS, TXT)", extensions: ["ply", "las", "laz", "xyz", "pts", "txt"] },
    ],
  });
  return typeof r === "string" ? r : null;
}

export async function pickSave(defaultName: string, ext: string, label: string, also: { ext: string; label: string }[] = []): Promise<string | null> {
  // the /try page: the engine writes into its own downloads folder and the browser downloads the file (engine.ts)
  if (inWasm) return `/downloads/${defaultName.split("/").pop() || `model.${ext}`}`;
  if (!inTauri) return nonEmpty(await ask("Save to which path?", defaultName, `The full path on this computer, ending in .${ext}.`));
  // Android: the picker answers with a content:// URI the engine cannot write; stage the file and copy it there (androidsave.ts)
  if (onMobileApp) return pickSaveAndroid(defaultName, ext, label, (o) => save(o));
  const r = await save({ defaultPath: defaultName, filters: [{ name: label, extensions: [ext] }, ...also.map((a) => ({ name: a.label, extensions: [a.ext] }))] });
  return r ?? null;
}

const KEY = "sketchcraft.currentFile";

/** A path that ⌘S may write to: a SketchCraft model file, never something else the storage was made to name. */
export { isModelPath } from "./modelpath";
import { isModelPath } from "./modelpath";

export function rememberedFile(): string | null {
  try {
    const p = localStorage.getItem(KEY);
    return isModelPath(p) ? p : null;
  } catch {
    return null;
  }
}

export function rememberFile(path: string | null) {
  try {
    if (path) localStorage.setItem(KEY, path);
    else localStorage.removeItem(KEY);
  } catch {
    /* storage unavailable: the title just won't persist */
  }
}


/** Where Blender is (#397): its program, or the folder it's in. The native dialog picks one or the other, so the
 *  render window offers both; in a browser the path is typed. */
/** A folder to put several files in (the frames of a video). */
export async function pickFolder(title: string): Promise<string | null> {
  if (!inTauri) return nonEmpty(await ask(title, "", "The full path of a folder on this computer."));
  const r = await open({ multiple: false, directory: true, title });
  return typeof r === "string" ? r : null;
}

/** A scan made elsewhere (a textured .obj). */
export async function pickScan(title: string): Promise<string | null> {
  if (!inTauri) return nonEmpty(await ask(title, "", "The full path on this computer, ending in .obj."));
  const r = await open({ multiple: false, title, filters: [{ name: "OBJ", extensions: ["obj"] }] });
  return typeof r === "string" ? r : null;
}

export async function pickBlender(kind: "file" | "folder"): Promise<string | null> {
  if (!inTauri) return nonEmpty(await ask("Where is Blender?", "", "The full path of blender.exe (or Blender.app, or the blender program), or of the folder it's in."));
  const r = await open({ multiple: false, directory: kind === "folder", title: kind === "folder" ? "The folder Blender is in" : "Blender (blender.exe)" });
  return typeof r === "string" ? r : null;
}
