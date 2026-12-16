import { describe, expect, it } from "vitest";
import { frameTicks, keyedAfter, splitTransform, turnBetween, type Edit } from "../src/animkey";

describe("the animation rotation maths", () => {
  it("takes a component's transform apart: place, turn and size", () => {
    // turned 90 degrees about Z, twice as long along its own X
    const t = splitTransform([0, 2, 0, 0, -1, 0, 0, 0, 0, 0, 1, 0, 5, 6, 7, 1]);
    expect(t.position).toEqual([5, 6, 7]);
    expect(t.scale).toEqual([2, 1, 1]);
    [0, 0, 90].forEach((v, i) => expect(t.rotation[i]).toBeCloseTo(v, 9));
  });
  it("keys an animated object where an edit on top of its pose puts it", () => {
    const at = (e: Edit) => keyedAfter({ position: [1, 0, 0], rotation: [0, 0, 20], scale: [1, 1, 1], pivot: [2, 0, 0] }, e);
    expect(at({ cmd: "move", by: [0, 1, 2] })).toMatchObject({ px: 1, py: 1, pz: 2, rz: expect.closeTo(20, 9) });
    // the pivot is at 3, 0: a quarter turn about the origin takes it to 0, 3
    expect(at({ cmd: "rotate", center: [0, 0, 0], axis: [0, 0, 2], angle: 90 })).toMatchObject({ px: expect.closeTo(-2, 9), py: expect.closeTo(3, 9), rz: expect.closeTo(110, 9) });
    expect(at({ cmd: "scale", center: [0, 0, 0], factor: [2, 1, 3] })).toMatchObject({ px: 4, py: 0, sx: 2, sy: 1, sz: 3 });
  });
  it("the turn between two orientations is the one that was applied", () => {
    const t = turnBetween([0, 0, 20], [0, 0, 50]);
    expect(Math.abs(t.angle)).toBeCloseTo(30, 5);
    expect(Math.abs(t.axis[2])).toBeCloseTo(1, 5);
  });
});

describe("the Time slider ticks", () => {
  it("puts a labelled tick every 12 frames", () => {
    expect(frameTicks(96)).toEqual({ step: 1, label: 12 });
    expect(frameTicks(2000).step).toBeGreaterThan(1);
    expect(frameTicks(2000).label % 12).toBe(0);
  });
});
