// The sizes the Match Photo window shows while lines are dragged (#357): viewmath/src/photo.rs, carried across.
import { describe, expect, it } from "vitest";
import { photoSizes, type PhotoLine } from "../src/viewmath";

// a box 2 wide, 1 deep and 1.5 tall seen from 5 m, its near bottom corner at the origin, focal 1000 px
const eye = [2.2, -4.2, 1.6];
const norm = (v: number[]) => v.map((x) => x / Math.hypot(...v));
const cross = (a: number[], b: number[]) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const dot = (a: number[], b: number[]) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const back = norm(eye.map((e, i) => e - [0, 0, 0.7][i]));
const right = norm(cross([0, 0, 1], back));
const up = cross(back, right);
const shot = (p: number[]): [number, number] => {
  const d = p.map((x, i) => x - eye[i]);
  return [800 + (1000 * dot(d, right)) / -dot(d, back), 600 - (1000 * dot(d, up)) / -dot(d, back)];
};
const line = (a: number[], b: number[]): PhotoLine => [...shot(a), ...shot(b)];
const photo = {
  width: 1600,
  height: 1200,
  red: [line([0, 0, 0], [-2, 0, 0]), line([0, 0, 1.5], [-2, 0, 1.5])] as [PhotoLine, PhotoLine],
  green: [line([0, 0, 0], [0, 1, 0]), line([0, 0, 1.5], [0, 1, 1.5])] as [PhotoLine, PhotoLine],
  origin: shot([0, 0, 0]),
  distance: 15,
};

describe("sizes on a matched photo", () => {
  const lines = [
    { line: line([0, 0, 0], [0, 0, 1.5]), face: "front" as const },
    { line: line([0, 0.2, 1], [0, 0.8, 1]), face: "side" as const },
  ];
  it("come from one that is known", () => {
    const s = photoSizes({ ...photo, known: { line: photo.red[1], face: "front", length: 2 } }, lines);
    if (typeof s === "string") throw new Error(s);
    expect(s.distance).toBeCloseTo(Math.hypot(...eye), 6);
    expect(s.lengths[0]).toBeCloseTo(1.5, 6);
    expect(s.lengths[1]).toBeCloseTo(0.6, 6);
  });
  it("use the upright lines when there are some", () => {
    const blue: [PhotoLine, PhotoLine] = [line([0, 0, 0], [0, 0, 1.5]), line([-2, 0, 0], [-2, 0, 1.5])];
    const at = (b: [PhotoLine, PhotoLine] | null, red = photo.red) => {
      const s = photoSizes({ ...photo, red, blue: b, known: { line: photo.red[1], face: "front", length: 2 } }, lines);
      return typeof s === "string" ? NaN : s.lengths[1];
    };
    expect(at(blue)).toBeCloseTo(0.6, 6);
    // a red line drawn off: the uprights pull the answer back
    const [p, q] = photo.red;
    const off: [PhotoLine, PhotoLine] = [[p[0], p[1], p[2], p[3] + 4], q];
    expect(Math.abs(at(blue, off) - 0.6)).toBeLessThan(Math.abs(at(null, off) - 0.6));
  });
  it("follow the distance when none is", () => {
    const s = photoSizes({ ...photo, known: null }, lines);
    expect(typeof s === "string" ? s : s.lengths[0] / 1.5).toBeCloseTo(15 / Math.hypot(...eye), 6);
  });
  it("say what is wrong", () => {
    const flat: [PhotoLine, PhotoLine] = [[0, 100, 900, 100], [0, 200, 900, 200]];
    expect(photoSizes({ ...photo, red: flat, known: null }, [])).toBe("parallel");
    expect(photoSizes({ ...photo, green: photo.red, known: null }, [])).toBe("flat");
    expect(photoSizes({ ...photo, known: { line: [5, 5, 5, 5], face: "front", length: 1 } }, [])).toBe("offFace");
    expect(photoSizes({ ...photo, known: null }, [{ line: [5, 5, 5, 5], face: "flat" }])).toMatchObject({ lengths: [0] });
  });
});
