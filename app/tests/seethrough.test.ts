import { describe, expect, it } from "vitest";
import { clearMesh, clearTriangles } from "../src/viewport/seethrough";

describe("see-through materials", () => {
  it("takes only the see-through triangles", () => {
    expect(clearTriangles([], 2, () => false)).toBeNull(); // an empty list: all solid
    expect(clearTriangles([1, 1], 2, () => false)).toBeNull();
    expect([...clearTriangles([1, 0.5], 2, () => false)!]).toEqual([0, 1]);
    expect(clearTriangles([1, 0.5], 2, () => true)).toBeNull();
    const pos = Array.from({ length: 18 }, (_, i) => i * i);
    const m = clearMesh(pos, new Array(18).fill(0.25), [1, 0.5], new Uint8Array([0, 1]), 0.5, {});
    expect([...m.geometry.getAttribute("position").array]).toEqual(pos.slice(9));
    expect([...m.geometry.getAttribute("color").array].slice(0, 4)).toEqual([0.25, 0.25, 0.25, 0.25]);
  });
});
