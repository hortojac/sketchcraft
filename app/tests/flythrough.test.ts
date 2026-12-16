// The Flythrough download (#615) against the real engine (see pluginharness.ts; skipped without one): the camera keyed
// through saved views in the order picked, along a drawn path (looking ahead, or at something), and its sample.
import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { bin, defaults, loadPlugin, startEngine, type Engine, type Reply } from "./pluginharness";

describe.skipIf(!bin)("Flythrough", () => {
  let engine: Engine;
  beforeAll(() => {
    engine = startEngine();
  });
  afterAll(() => engine.stop());
  beforeEach(async () => void (await engine.run({ cmd: "new" })));

  const go = async (command: string, answers: Record<string, unknown> | null = {}, selection: Record<string, number[]> = {}) => {
    const p = loadPlugin("flythrough", engine);
    let form: Reply | undefined;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    await p.commands[command](p.ctx([(f: any) => ((form = f), answers && { ...defaults(f), ...answers })], selection));
    return { said: p.toasts.at(-1) ?? "", form };
  };
  const cam = async (time: number) => (await engine.run({ cmd: "anim_eval", time })).camera as { eye: number[]; target: number[]; fov: number } | null;
  const view = (name: string, eye: number[], fov = 45) => engine.run({ cmd: "save_view", name, eye, target: [0, 0, 1], fov });

  it("moves through the saved views, in the order they are in, easing between", async () => {
    await view("A", [0, -10, 2]);
    await view("B", [10, 0, 2], 60);
    await view("C", [0, 10, 8]);
    const { said, form } = await go("flythrough-views", { seconds: 3 });
    expect(form!.fields.slice(0, 4).map((f: Reply) => f.value)).toEqual(["A", "B", "C", "(none)"]);
    expect(said).toBe("The camera moves through 3 views in 6 s. Play on the time bar looks through the camera; Render… › Render video… makes the .mp4.");
    expect(await cam(0)).toEqual({ eye: [0, -10, 2], target: [0, 0, 1], fov: 45 });
    expect(await cam(3)).toEqual({ eye: [10, 0, 2], target: [0, 0, 1], fov: 60 });
    expect((await cam(6))!.eye).toEqual([0, 10, 8]);
    // sets off gently: less than a sixth of the way after a quarter of the time
    expect((await cam(0.75))!.eye[0]).toBeGreaterThan(0);
    expect((await cam(0.75))!.eye[0]).toBeLessThan(10 / 5);
    expect((await engine.run({ cmd: "anim_info" })).end).toBeCloseTo(6, 9);
  });

  it("goes in another order, rests at each, comes back, and replaces an earlier flight", async () => {
    await view("A", [0, -10, 2]);
    await view("B", [10, 0, 2]);
    await go("flythrough-views", { seconds: 9 });
    const { said } = await go("flythrough-views", { view1: "B", view2: "A", view3: "B", seconds: 2, hold: 1 });
    expect(said).toContain("through 3 views in 7 s, resting 1 s at each.");
    for (const [t, x] of [[0, 10], [0.5, 10], [1, 10], [3, 0], [3.7, 0], [4, 0], [6, 10], [7, 10]]) expect((await cam(t))!.eye[0]).toBeCloseTo(x, 6);
    expect((await engine.run({ cmd: "anim_info" })).camera.ex).toHaveLength(6);
  });

  it("needs two saved views, and does nothing when the form is cancelled", async () => {
    expect((await go("flythrough-views")).said).toContain("there are none yet");
    await view("A", [0, -10, 2]);
    expect((await go("flythrough-views")).said).toContain("there is only one");
    await view("B", [1, -10, 2]);
    await go("flythrough-views", null);
    expect(await cam(0)).toBeNull();
  });

  it("follows a path at an even speed, above it, looking ahead round its corner", async () => {
    const line = await engine.run({ cmd: "line", points: [[0, 0, 0], [20, 0, 0], [20, 20, 0]] });
    const { said } = await go("flythrough-path", { speed: 2, height: 1.5, fov: 70 }, { edges: line.edges });
    expect(said).toContain("in 20 s.");
    const [start, mid, corner, end] = [await cam(0), await cam(5), await cam(10), await cam(20)];
    expect(start!.eye).toEqual([0, 0, 1.5]);
    expect(start!.fov).toBe(70);
    expect(mid!.eye[0]).toBeCloseTo(10, 6);
    expect(mid!.target[0]).toBeGreaterThan(12);
    // the corner is cut a little, and it is already looking round it
    expect(corner!.eye[0]).toBeLessThan(20);
    expect(corner!.eye[1]).toBeGreaterThan(0);
    expect(corner!.target[1]).toBeGreaterThan(corner!.eye[1] + 1);
    expect(end!.eye[0]).toBeCloseTo(20, 6);
    expect(end!.eye[1]).toBeCloseTo(20, 6);
    expect(end!.target[1]).toBeGreaterThan(21);
  });

  it("circles a loop looking at what is picked, and the loop joins up", async () => {
    const g = await engine.run({ cmd: "begin_group", name: "Statue" });
    const f = await engine.run({ cmd: "polygon", points: [[4, 4, 0], [4, 6, 0], [6, 6, 0], [6, 4, 0]] });
    await engine.run({ cmd: "pushpull", face: f.face, distance: 3 });
    await engine.run({ cmd: "end_group" });
    const line = await engine.run({ cmd: "line", points: [[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 0], [0, 0, 0]] });
    await go("flythrough-path", { speed: 4 }, { edges: line.edges, groups: [g.group] });
    const info = await engine.run({ cmd: "anim_info" });
    expect(info.end).toBeCloseTo(10 - 1 / 24, 6);
    const [a, b, half] = [await cam(0), await cam(10), await cam(5)];
    a!.eye.forEach((v, i) => expect(b!.eye[i]).toBeCloseTo(v, 6));
    expect(half!.target[0]).toBeCloseTo(5, 6);
    expect(half!.target[1]).toBeCloseTo(5, 6);
    expect(Math.abs(half!.target[2])).toBeCloseTo(1.5, 6);
    expect((await go("flythrough-path")).said).toContain("Pick the path first");
  });

  it("keeps what else is animated, and the range covers both", async () => {
    const g = await engine.run({ cmd: "begin_group", name: "Door" });
    await engine.run({ cmd: "polygon", points: [[0, 0, 0], [1, 0, 0], [1, 1, 0]] });
    await engine.run({ cmd: "end_group" });
    await engine.run({ cmd: "anim_key", ids: [g.group], time: 12, rotation: [0, 0, 90] });
    await view("A", [0, -10, 2]);
    await view("B", [10, 0, 2]);
    await go("flythrough-views", { seconds: 2 });
    const info = await engine.run({ cmd: "anim_info" });
    expect(info.end).toBeCloseTo(12, 6);
    expect(info.tracks).toHaveLength(1);
  });

  it("its sample is a courtyard with three views and a camera moving between them", async () => {
    const { said } = await go("flythrough-sample");
    expect(said).toContain("The camera moves through 3 views in 8 s.");
    expect((await engine.run({ cmd: "info" })).views).toHaveLength(3);
    expect((await cam(4))!.eye).toEqual([4.4, -4.6, 1.7]);
  });
});
