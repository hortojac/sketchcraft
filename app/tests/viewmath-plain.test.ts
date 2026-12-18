// The plain JavaScript copy of the view's maths (for a web view that blocks WebAssembly) gives the same answers
import { afterAll, describe, expect, it, vi } from "vitest";
import { OrthographicCamera } from "three";
import type { Scene } from "../src/engine";
import { forgetRecent, guideAt, infer, type InferEnv } from "../src/inference";
import { arcThrough, boxOnScreen, brushTexels, dimOffsetAt, dimSpans, dragPin, facePlane, hitPlane, lengthLabel, loadViewMath, mapInPicture, openingSpot, paperFrame, paperHandle, paperNearest, paperPoint, paperStraight, pictureOp, pinsFor, poseAfter, smoothCage, splinePoints, splitTransform, titleBlock, turnBetween, typedLength, typedLengths, type Frame, type P3 } from "../src/viewmath";

const pts: P3[] = [[0, 0, 0], [4, 3, 0], [8, 0, 1], [9.5, -2.25, 3]];
const wall: P3[] = [[0, -0.1, 0], [6, -0.1, 0], [6, -0.1, 2.7], [0, -0.1, 2.7]];
/** A cursor going over a small scene, from above: what it snaps to at each place. */
function snaps() {
  const camera = new OrthographicCamera(-4, 4, 3, -3, 0.1, 100);
  camera.position.set(0, 0, 10);
  camera.updateMatrixWorld();
  const circle = Array.from({ length: 12 }, (_, i) => [0, 1].map((k) => [Math.cos(((i + k) * Math.PI) / 6) - 2, Math.sin(((i + k) * Math.PI) / 6) - 1, 0]));
  const scene = {
    edges: new Float32Array([0.5, 0.5, 0, 3.5, 0.5, 0, 3.5, 0.5, 0, 3.5, 2.5, 0, ...circle.flat(2)]),
    edgeList: circle.map(([a, b]) => ({ curve: 1, a, b })),
    guides: [{ id: 7, p: [0, -2, 0], dir: [1, 0.5, 0] }, { id: 8, p: [-1, 2, 0], dir: null }],
  } as unknown as Scene;
  const env: InferEnv = { camera, rect: { left: 0, top: 0, width: 800, height: 600 } as DOMRect, scene, pick: () => null, groundZ: 0 };
  forgetRecent();
  return Array.from({ length: 600 }, (_, i) => {
    const e = { clientX: (i * 37) % 800, clientY: (i * 53) % 600 };
    const { p, label, along } = infer(env, e);
    return [label, p.toArray(), along?.toArray(), guideAt(env, e)];
  });
}
const texels = (tris: Float64Array | null, dabs: number[][]) => {
  const out: [number, number][] = [];
  brushTexels(tris, dabs, 0.4, 0.5, 16, 16, (at, weight) => out.push([at, weight]));
  return out;
};
/** A picture on a leaning face: its pins, each dragged, and what the engine is told. */
function lay() {
  const frame: Frame = { tile: [2, 1], normal: [0.8, -0.6, 0], points: [[[0, 0, 0], [3, 4, 0], [3, 4, 2], [0, 0, 3]]], picture: [[[0.1, 0.2], [4, 1], [3.5, 3.2], [-0.5, 3]]] };
  const plane = facePlane(frame)!;
  const pins = pinsFor(plane, frame)!;
  const drags = (["move", "red", "green", "blue", "yellow"] as const).map((k) => dragPin(k, pins, [0, 0], [0.3, -0.2]));
  const ops = (["flipH", "flipV", "rot90", "rot180", "rot270"] as const).map((op) => pictureOp(op, pins)!);
  return [plane, pins, ...[...drags, ...ops].map((m) => [m, mapInPicture(plane, m)]), hitPlane(plane, [5, -5, 1], [-1, 1, 0.1]), boxOnScreen(100, 100, [[10, 20], [210, 30], [190, 140], [0, 120]])];
}
/** Frames, handles and points on a sheet, with the grid on. */
function onPaper() {
  const l = { xs: [0, 10, 210, 410, 420], ys: [0, 10, 148.5, 287, 297], grid: 5, near: 2 };
  const frames = [[9, 20, 100, 60], [160.5, 88, 100, 60], [33.3, 44.4, 55, 66]].map((r) => paperFrame(r as [number, number, number, number], l));
  const handles = Array.from({ length: 8 }, (_, i) => paperHandle([20, 20, 100, 60], i, [11.2 + 30 * i, 147], l));
  return [frames, handles, paperPoint([61.2, 288], l), paperNearest([5, 5], [[0, 0], [5, 6], [4.5, 5]], 2), paperStraight([1, 2], [9, 8.5])];
}
const answers = () => [
  snaps(),
  splinePoints(pts, false, 12),
  splinePoints(pts, true, 7),
  // more than the memory it starts with
  splinePoints(Array.from({ length: 60 }, (_, i): P3 => [i, Math.sin(i), i % 3]), false, 256),
  splinePoints([[1, 1, 0], [1, 1, 0]], false, 12),
  openingSpot("window", wall, [0, -1, 0], [2, -0.1, 1.7], 1, 1.2, 0.9),
  openingSpot("door", wall, [0, -1, 0], [5.9, -0.1, 1], 0.9, 2.1, 1),
  openingSpot("door", wall, [0, -1, 0], [3, -0.1, 1], 7, 2.1, 0),
  openingSpot("window", wall, [0, -1, 0], [3, -0.1, 1], 1, 2.5, 0.9),
  openingSpot("door", wall, [0, 0, 1], [3, -0.1, 1], 1, 2, 0),
  ["m", "cm", "mm", "ft", "in"].map((u) => [0, 0.0008, -2.345678, 12345.6789].map((m) => lengthLabel(m, u))),
  ["10' 6 1/2\"", "15/16", "0.8mm", "x"].map((t) => typedLength(t, "in")),
  typedLengths("8' 12' 3\"", "m"),
  Array.from(smoothCage([[0, 0, 0], [2, 0, 0], [2, 1, 0.3], [0, 1, 1]], [[0, 1, 2, 3]], [[0, 1]], 2)),
  texels(new Float64Array([0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 16, 16, 16, 0, 0]), [[0.3, 0.3, 0.1]]),
  texels(null, [[0.4, 0.6], [1, 1]]),
  arcThrough([0, 0], [10, -7], [20, 1]),
  dimSpans([[0, 0], [10, 3], [20, 0]], "baseline", -5.5),
  dimOffsetAt([[0, 0], [10, 3]], "aligned", [4, 40]),
  titleBlock(210, 297),
  turnBetween([10, -20, 300], [1e5, 45, 0]),
  splitTransform([0, 2, 0, 0, -1, 0, 0.5, 0, 0, 0, 1, 0, 5, 6, 7, 1]),
  poseAfter({ position: [1, 2, 3], rotation: [10, 20, 30], scale: [1, 2, 1], pivot: [0, 1, 0] }, { cmd: "rotate", center: [4, 4, 4], axis: [1, 1, 0], angle: 33 }),
  lay(),
  onPaper(),
];

describe("the view's maths without WebAssembly", () => {
  afterAll(() => vi.unstubAllGlobals());
  it("is the same, to the last bit", async () => {
    const want = answers();
    expect(want[3]).toHaveLength(59 * 256 + 1);
    const labels = new Set((want[0] as unknown[][]).map((s) => s[0]));
    for (const l of ["Endpoint", "On Edge", "On Guide", "From Point", "On Ground"]) expect(labels).toContain(l);
    await loadViewMath(true);
    expect(answers()).toEqual(want);
  });
  it("is what runs when the web view refuses WebAssembly", async () => {
    vi.resetModules();
    vi.stubGlobal("WebAssembly", { instantiate: () => Promise.reject(new Error("Refused to create a WebAssembly object")) });
    const fresh = await import("../src/viewmath");
    await fresh.loadViewMath();
    expect(fresh.splinePoints(pts, false, 12)).toHaveLength(37);
  });
});
