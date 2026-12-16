// The Scale tool's handles: where they are, and what pulling one does
import * as THREE from "three";
import { describe, expect, it } from "vitest";
import { anchorOf, axesOf, gripsOf, isCorner, pull, typedFactor, type Grip } from "../src/scalegrips";

const box = new THREE.Box3(new THREE.Vector3(0, 0, 0), new THREE.Vector3(2, 4, 6));
const grip = (x: number, y: number, z: number, b = box): Grip => gripsOf(b).find((g) => g.sign.join() === [x, y, z].join())!;
/** a ray from a camera out in front, through `p` */
const through = (x: number, y: number, z: number) => {
  const o = new THREE.Vector3(30, -40, 25);
  return new THREE.Ray(o, new THREE.Vector3(x, y, z).sub(o).normalize());
};

describe("the grips", () => {
  it("are 26 round a box, 8 round a flat one, none round nothing", () => {
    expect(gripsOf(box)).toHaveLength(26);
    expect(gripsOf(new THREE.Box3(new THREE.Vector3(0, 0, 1), new THREE.Vector3(2, 4, 1)))).toHaveLength(8);
    expect(gripsOf(new THREE.Box3())).toHaveLength(0);
  });
  it("a corner keeps the proportions, on a flat box too", () => {
    expect(isCorner(grip(1, 1, 1), box)).toBe(true);
    expect(isCorner(grip(1, 1, 0), box)).toBe(false);
    const flat = new THREE.Box3(new THREE.Vector3(0, 0, 1), new THREE.Vector3(2, 4, 1));
    expect(isCorner(grip(1, 1, 0, flat), flat)).toBe(true);
    expect(isCorner(grip(1, 0, 0, flat), flat)).toBe(false);
  });
  it("the opposite one stays put, or the middle", () => {
    expect(anchorOf(grip(1, 0, 0), box).toArray()).toEqual([0, 2, 3]);
    expect(anchorOf(grip(1, 1, 1), box).toArray()).toEqual([0, 0, 0]);
    expect(anchorOf(grip(1, 1, 1), box, true).toArray()).toEqual([1, 2, 3]);
  });
});

describe("pulling a grip", () => {
  it("a side stretches one way", () => {
    expect(pull(grip(1, 0, 0), box, through(4, 2, 3))!.factor).toEqual([2, 1, 1]);
  });
  it("an edge stretches two ways", () => {
    expect(pull(grip(1, 0, 1), box, through(3, 2, 12))!.factor).toEqual([1.5, 1, 2]);
  });
  it("a corner scales every way alike", () => {
    expect(pull(grip(1, 1, 1), box, through(4, 8, 12))!.factor).toEqual([2, 2, 2]);
  });
  it("Shift keeps the proportions, Option goes about the middle", () => {
    expect(pull(grip(1, 0, 0), box, through(4, 2, 3), { keep: true })!.factor).toEqual([2, 2, 2]);
    const p = pull(grip(1, 0, 0), box, through(3, 2, 3), { aboutCenter: true })!;
    expect(p.factor).toEqual([2, 1, 1]);
    expect(p.anchor.toArray()).toEqual([1, 2, 3]);
  });
  it("never flattens it or turns it inside out", () => {
    expect(pull(grip(1, 0, 0), box, through(-5, 2, 3))!.factor).toEqual([0.01, 1, 1]);
  });
  it("does nothing looking straight along the way it goes", () => {
    expect(pull(grip(1, 0, 0), box, new THREE.Ray(new THREE.Vector3(50, 2, 3), new THREE.Vector3(-1, 0, 0)))).toBeNull();
    expect(pull(grip(1, 0, 1), box, new THREE.Ray(new THREE.Vector3(1, 2, 50), new THREE.Vector3(0, 0, -1)))).toBeNull();
  });
});

describe("typed values", () => {
  const size: [number, number, number] = [2, 4, 6];
  it("one number goes to the axes being pulled", () => {
    expect(typedFactor(axesOf(grip(0, 0, 1), box), size, [3])).toEqual([1, 1, 3]);
    expect(typedFactor([true, true, true], size, [2])).toEqual([2, 2, 2]);
    expect(typedFactor([true, true, true], size, [-1])).toEqual([-1, -1, -1]);
  });
  it("one for each, or x, y, z", () => {
    expect(typedFactor([true, false, true], size, [2, 3])).toEqual([2, 1, 3]);
    expect(typedFactor([true, false, false], size, [1, 2, 3])).toEqual([1, 2, 3]);
  });
  it("a size", () => {
    expect(typedFactor([true, false, false], size, [5], true)).toEqual([2.5, 1, 1]);
  });
  it("refuses what doesn't fit", () => {
    expect(typedFactor([true, false, false], size, [])).toBeNull();
    expect(typedFactor([true, false, false], size, [0])).toBeNull();
    expect(typedFactor([true, true, true], size, [5], true)).toBeNull();
    expect(typedFactor([true, true, true], size, [2, 3])).toBeNull();
  });
});
