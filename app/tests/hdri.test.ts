import { describe, expect, it } from "vitest";
import * as THREE from "three";
import { HDRI_MAX_BYTES, readHdriFile } from "../src/hdri";
import { checkHdrSize, hdriRotation } from "../src/viewport/hdri";

describe("reading an HDRI file for the engine", () => {
  it("turns the bytes into a base64 data URL the engine's `hdri` command takes", async () => {
    const bytes = new Uint8Array(100_000).map((_, i) => i % 251);
    const url = await readHdriFile(new File([bytes], "sky.hdr"));
    expect(url.startsWith("data:application/octet-stream;base64,")).toBe(true);
    const back = Uint8Array.from(atob(url.split(",")[1]), (c) => c.charCodeAt(0));
    expect(back).toEqual(bytes);
  });

  it("refuses a file over the engine's size limit before reading it", async () => {
    const big = { size: HDRI_MAX_BYTES + 1, arrayBuffer: () => Promise.reject(new Error("should not be read")) } as unknown as File;
    await expect(readHdriFile(big)).rejects.toThrow(/over 16 MB/);
  });
});

describe("laying the HDRI in the 3D view", () => {
  // three turns the picture as an object: where a direction of the picture's own world (Y up) ends up in the model's (Z up)
  const placed = (degrees: number, pic: [number, number, number]) => new THREE.Vector3(...pic).applyEuler(hdriRotation(degrees));
  const near = (v: THREE.Vector3, x: number, y: number, z: number) => expect(v.distanceTo(new THREE.Vector3(x, y, z))).toBeLessThan(1e-6);

  it("puts the top of the picture overhead and its middle toward +X", () => {
    near(placed(0, [0, 1, 0]), 0, 0, 1);
    near(placed(0, [1, 0, 0]), 1, 0, 0);
  });

  it("turns counter-clockwise seen from above, like the engine's renders", () => {
    near(placed(90, [1, 0, 0]), 0, 1, 0);
    near(placed(90, [0, 1, 0]), 0, 0, 1);
  });
});

describe("an HDRI's size is looked at before the window makes room for it", () => {
  const head = (text: string) => () => checkHdrSize(new TextEncoder().encode(text));
  it("takes what the engine takes and nothing larger", () => {
    expect(head("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2048 +X 4096\n")).not.toThrow();
    expect(head("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 14500 +X 14500\n")).toThrow();
    expect(head("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 0 +X 4096\n")).toThrow();
    // a second size, or none
    expect(head("#?RADIANCE\n-Y 14500 +X 14500\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 4\n")).toThrow();
    expect(head("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n")).toThrow();
    expect(head(`#?RADIANCE\n${"#\n".repeat(40000)}FORMAT=32-bit_rle_rgbe\n\n-Y 14500 +X 14500\n`)).toThrow();
  });
});
