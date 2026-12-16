// Moving the model inside a viewport (#628): what a drag does first, and movements waiting to be sent joined into one.
import { describe, expect, it } from "vitest";
import { firstTool, isPerspective, joinMoves } from "../src/paper/lookmoves";
import { viewName } from "../src/paper/pages";

describe("what a plain drag does", () => {
  const cam = (eye: number[], parallel = false) => ({ type: "view3d", eye, target: [0, 0, 0], fov: 40, parallel });
  it("pans flat views and orbits 3D ones", () => {
    expect(firstTool({ type: "plan" })).toBe("pan");
    expect(firstTool({ type: "elevation", dir: [0, -1, 0] })).toBe("pan");
    expect(firstTool(cam([0, -9, 0], true))).toBe("pan");
    expect(firstTool(cam([5, -9, 4], true))).toBe("orbit");
    expect(firstTool(cam([0, -9, 4]))).toBe("orbit");
  });
  it("knows which views have no scale", () => {
    expect(isPerspective(cam([5, -9, 4]))).toBe(true);
    expect(isPerspective(cam([5, -9, 4], true))).toBe(false);
    expect(isPerspective({ type: "plan" })).toBe(false);
  });
});

describe("movements waiting to be sent", () => {
  it("joins the same kind", () => {
    expect(joinMoves({ orbit: [1, 2] }, { orbit: [3, -1] })).toEqual({ orbit: [4, 1] });
    expect(joinMoves({ pan_mm: [1, 2] }, { pan_mm: [3, -1] })).toEqual({ pan_mm: [4, 1] });
    expect(joinMoves({ zoom: 2, at_mm: [5, 5] }, { zoom: 1.5, at_mm: [5, 5] })).toEqual({ zoom: 3, at_mm: [5, 5] });
  });
  it("keeps different kinds, and zooms about different points, in turn", () => {
    expect(joinMoves({ orbit: [1, 2] }, { pan_mm: [3, -1] })).toBeNull();
    expect(joinMoves({ zoom: 2, at_mm: [5, 5] }, { zoom: 2, at_mm: [9, 5] })).toBeNull();
  });
});

it("names a turned view Custom, and a panned plan still a plan", () => {
  const v = { id: 1, kind: "viewport" as const, sheet: 1, rect_mm: [0, 0, 1, 1] as [number, number, number, number], scale: 50, home: { view: { type: "plan" }, scale: 50 } };
  expect(viewName({ ...v, view: { type: "view3d" } })).toBe("Custom view");
  expect(viewName({ ...v, view: { type: "plan" } })).toBe("Plan");
});
