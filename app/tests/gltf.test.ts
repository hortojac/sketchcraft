import { expect, it } from "vitest";
import { isGltf, isModelPath } from "../src/modelpath";

it("routes both glTF containers to import without making them save targets", () => {
  for (const path of ["Gallery.gltf", "C:\\Art\\Gallery.GLB", "a.b.GlTf"]) {
    expect(isGltf(path)).toBe(true);
    expect(isModelPath(path)).toBe(false);
  }
  for (const path of ["model.glb.obj", "gltf", "model.gltf.sketchcraft"]) expect(isGltf(path)).toBe(false);
});
