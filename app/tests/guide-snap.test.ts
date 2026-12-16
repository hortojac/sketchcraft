// Snapping near guide lines (#732): a crossing of two guides, of a guide and an edge, or of a guide and a drawing axis
// locks the cursor like an endpoint, ahead of riding either single line.
import { beforeEach, describe, expect, it } from "vitest";
import * as THREE from "three";
import { AXES, forgetRecent, infer, type InferEnv } from "../src/inference";
import { crossingsOf } from "../src/viewmath";
import type { Scene } from "../src/engine";

const W = 1000, H = 800;
const guideLine = (id: number, p: [number, number, number], dir: [number, number, number]) => ({ id, p, dir });
// a rectangle on the ground, away from the origin
const corners: [number, number, number][] = [[2, 2, 0], [6, 2, 0], [6, 5, 0], [2, 5, 0]];
const edges: number[] = [];
for (let i = 0; i < 4; i++) edges.push(...corners[i], ...corners[(i + 1) % 4]);

function env(guides: ReturnType<typeof guideLine>[], withEdges = false): InferEnv {
  const camera = new THREE.PerspectiveCamera(40, W / H, 0.05, 2000);
  camera.up.set(0, 0, 1);
  camera.position.set(4, -8, 10);
  camera.lookAt(4, 3.5, 0);
  camera.updateMatrixWorld();
  const scene = { edges: withEdges ? edges : [], edgeList: [], guides, axes: null } as unknown as Scene;
  return { camera, rect: { left: 0, top: 0, width: W, height: H } as DOMRect, scene, pick: () => null, groundZ: 0 };
}
/** the mouse position over a world point, moved by (dx, dy) pixels */
function at(E: InferEnv, x: number, y: number, dx = 0, dy = 0) {
  const q = new THREE.Vector3(x, y, 0).project(E.camera);
  return { clientX: (q.x * 0.5 + 0.5) * W + dx, clientY: (-q.y * 0.5 + 0.5) * H + dy };
}

const guideCrossings = (s: Scene) => crossingsOf(s, [0, 0, 0], AXES.map((v) => v.toArray())).map(([x, y]) => ({ x, y }));

describe("guide crossings (#732)", () => {
  beforeEach(() => forgetRecent());

  it("two guides: a few pixels from the crossing locks the exact crossing, not one of the lines", () => {
    const E = env([guideLine(1, [3, 0, 0], [0, 1, 0]), guideLine(2, [0, 4, 0], [1, 0, 0])]);
    for (const [dx, dy] of [[0, 0], [5, 3], [-6, 4], [3, -8]]) {
      const s = infer(E, at(E, 3, 4, dx, dy));
      expect(s.kind, `${dx},${dy}`).toBe("intersection");
      expect(s.label).toBe("Intersection");
      expect(s.p.x).toBeCloseTo(3, 9);
      expect(s.p.y).toBeCloseTo(4, 9);
      expect(s.p.z).toBeCloseTo(0, 9);
    }
  });

  it("far from the crossing it still rides a single guide along its length", () => {
    const E = env([guideLine(1, [3, 0, 0], [0, 1, 0]), guideLine(2, [0, 4, 0], [1, 0, 0])]);
    const s = infer(E, at(E, 3, 7, 3, 0));
    expect(s.kind).toBe("on-guide");
    expect(s.p.x).toBeCloseTo(3, 6);
    // and the guide's catch is a little wider than an edge's
    expect(infer(E, at(E, 3, 7, 9, 0)).kind).toBe("on-guide");
  });

  it("is as firm as an endpoint: the same radius, and the nearer of the two wins", () => {
    const E = env([guideLine(1, [3, 0, 0], [0, 1, 0]), guideLine(2, [0, 3.2, 0], [1, 0, 0])], true);
    // the corner (2, 2) is an endpoint, the crossing (3, 3.2) is not near it
    expect(infer(E, at(E, 2, 2, 4, 4)).kind).toBe("endpoint");
    expect(infer(E, at(E, 3, 3.2, 4, 4)).kind).toBe("intersection");
  });

  it("a guide crossing an edge", () => {
    const E = env([guideLine(1, [4, 0, 0], [0, 1, 0])], true); // x = 4 crosses the side y = 2 (and y = 5)
    const s = infer(E, at(E, 4, 2, 5, 3));
    expect(s.kind).toBe("intersection");
    expect(s.p.x).toBeCloseTo(4, 9);
    expect(s.p.y).toBeCloseTo(2, 9);
    // not past the end of the edge: x = 9 misses the rectangle
    expect(guideCrossings(env([guideLine(1, [9, 0, 0], [0, 1, 0])], true).scene).some((p) => Math.abs(p.y - 2) < 1e-9 && p.x === 9)).toBe(false);
  });

  it("a guide crossing a drawing axis", () => {
    const E = env([guideLine(1, [0, 3, 0], [1, 1, 0])]);
    const crossings = guideCrossings(E.scene);
    expect(crossings.some((p) => Math.abs(p.x) < 1e-9 && Math.abs(p.y - 3) < 1e-9)).toBe(true); // on the green axis
    const s = infer(E, at(E, 0, 3, 5, -4));
    expect(s.kind).toBe("intersection");
    expect(s.p.x).toBeCloseTo(0, 9);
    expect(s.p.y).toBeCloseTo(3, 9);
  });

  it("guide points cross nothing, and parallel guides do not meet", () => {
    const E = env([guideLine(1, [0, 3, 0], [1, 0, 0]), guideLine(2, [0, 5, 0], [1, 0, 0]), { id: 3, p: [3, 4, 0], dir: null } as never]);
    expect(guideCrossings(E.scene).filter((p) => p.x > 0.5)).toEqual([]);
  });
});
