import { describe, expect, it } from "vitest";
import { smoothCage } from "../src/viewmath";

// a unit cube
const points = [0, 1, 2, 3, 4, 5, 6, 7].map((i) => [i & 1, (i >> 1) & 1, i >> 2]);
const faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];

describe("the SubD preview", () => {
  it("has two triangles a quad, four times as many quads each level", () => {
    expect(smoothCage(points, faces, [], 1)).toHaveLength(24 * 18);
    expect(smoothCage(points, faces, [], 3)).toHaveLength(24 * 16 * 18);
  });
  it("rounds the corners, but not where the edges are creased", () => {
    const low = (creased: number[][]) => Math.min(...smoothCage(points, faces, creased, 2));
    expect(low([])).toBeGreaterThan(0);
    const all = faces.flatMap((f) => f.map((a, k) => [a, f[(k + 1) % 4]]));
    expect(low(all)).toBe(0);
  });
  it("is empty for a cage without faces or with a corner that isn't there", () => {
    expect(smoothCage(points, [], [], 2)).toHaveLength(0);
    expect(smoothCage(points, [[0, 1, 9]], [], 2)).toHaveLength(0);
  });
});
