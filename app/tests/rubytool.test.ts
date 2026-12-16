// A Ruby tool in use: the app's session (rubytool.ts) over the real Ruby layer, run in Node.
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it, vi } from "vitest";
import { rubyTool, type RubyToolEnv } from "../src/rubytool";
import type { OpenRuby, RubyModel, RubyOpts, RubyRun } from "../src/ruby";
import type { ToolPoint, ToolView } from "../src/pluginhost";
import type { Plugin } from "../src/plugins";
import { openRuby } from "./support/ruby";

vi.setConfig({ testTimeout: 120_000 });

const files = { box_tool: fs.readFileSync(path.resolve(__dirname, "../../tools/ruby-tests/ext/box_tool.rb"), "utf8") };
const open = async (_p: Plugin, o: RubyOpts): Promise<OpenRuby> => {
  const r = openRuby({ files, ...o, item: LABELS[o.item!] });
  return { first: r.first as unknown as RubyRun, send: async (m) => r.send(m) as unknown as RubyRun, stop: () => {} };
};
const LABELS = ["Box by two corners", "Count on click"];
const at = (x: number, y = 0): ToolView => ({ ...view, x: 500 + x, y: 400 - y });
const view: ToolView = { eye: [0, 0, 10], target: [0, 0, 0], up: [0, 1, 0], fov: 90, height: null, w: 1000, h: 800, x: 0, y: 0 };
const pt = (x: number, y: number): ToolPoint => ({ point: [x * 0.0254, y * 0.0254, 0], snap: "ground", face: null, normal: [0, 0, 1], shift: false, alt: false });
const wait = async (pred: () => boolean) => {
  for (let i = 0; i < 3000 && !pred(); i++) await new Promise((r) => setTimeout(r, 10));
  expect(pred()).toBe(true);
};

async function start(item: number, over: Partial<RubyToolEnv> = {}, opts: Partial<RubyOpts> = {}) {
  const runs: RubyRun[] = [];
  const seen = { last: null as Parameters<RubyToolEnv["shown"]>[0] | null, shown: 0, failed: "", ended: false, rev: 1 };
  const o: RubyOpts = { item, runId: "t", model: { faces: [], groups: [] }, answers: [], ...opts };
  const plugin = { id: "box-tool", name: "Box" } as Plugin;
  const first = await open(plugin, o);
  expect(first.first.error).toBeUndefined();
  const session = rubyTool(plugin, first, o, 1, {
    model: async () => ({ faces: [], groups: [] }),
    apply: async (r) => (r.journal.length && runs.push(r), true),
    ask: async () => ["24"],
    shown: (w) => ((seen.last = w), seen.shown++),
    failed: (w) => (seen.failed = w),
    ended: () => (seen.ended = true),
    revision: () => seen.rev,
    open,
    ...over,
  });
  return { session, runs, seen };
}

describe("a Ruby tool in use", () => {
  it("shows its hint, its drawing in the model and its Measurements value as the mouse moves", async () => {
    const { session, seen } = await start(0);
    expect(seen.last!.hint).toBe("Click the first corner");
    session.click(pt(0, 0), at(0));
    session.move(pt(40, 20), at(40, 20));
    await wait(() => seen.last?.measure?.value === "40");
    // the rectangle's four sides and the corner's cross
    const p = seen.last!.preview as unknown as { from: number[]; to: number[]; color: string }[];
    expect(p).toHaveLength(6);
    expect(p[0].color).toBe("#ff0000");
    expect(p[0].to[0]).toBeCloseTo(40 * 0.0254);
    // 10 pixels across, 10 m away, in a view 800 high with a 90 degree lens: 20 m tall, so 0.25 m
    expect(Math.abs(p[4].to[0] - p[4].from[0])).toBeCloseTo(0.25, 5);
    expect(seen.last!.measure).toEqual({ label: "Width", value: "40" });
    expect(seen.last!.hint).toBe("Click the opposite corner");
  });

  it("a form opened in the middle of a click gets its answer, and the click is done once", async () => {
    const asked: unknown[] = [];
    const { session, runs, seen } = await start(0, { ask: async (n) => (asked.push(n), [String(24 * asked.length)]) });
    for (const x of [0, 100]) {
      session.click(pt(x, 0), at(x));
      session.click(pt(x + 40, 20), at(x + 40, 20));
    }
    await wait(() => runs.length === 2);
    expect(seen.failed).toBe("");
    expect(asked).toHaveLength(2);
    const cmds = runs.map((r) => r.journal.map((c) => c.cmd));
    expect(cmds[0].filter((c) => c === "pushpull")).toHaveLength(1);
    expect(cmds[1]).toEqual(cmds[0]);
    // the second box has names of its own: played back, the script gives the same names to the same things
    const names = runs.map((r) => JSON.stringify(r.journal).match(/rbt_\d+/g)!);
    expect(names[0].some((n) => names[1].includes(n))).toBe(false);
    // what it keeps: the height, and a count in the model
    expect(JSON.parse(runs[0].defaults!)).toEqual({ "SCBox/height": 24 });
    expect(JSON.parse(runs[1].attrs!)).toEqual({ SCBox: { count: 2 } });
    expect((asked[1] as { defaults: string[] }).defaults).toEqual(["24"]);
  });

  it("a cancelled form answers false, and the tool carries on", async () => {
    const { session, runs, seen } = await start(0, { ask: async () => null });
    session.click(pt(0, 0), at(0));
    session.click(pt(40, 20), at(40, 20));
    await wait(() => seen.last?.hint === "Click the first corner" && seen.shown > 3);
    expect(runs).toHaveLength(0);
    expect(seen.failed).toBe("");
    expect(seen.ended).toBe(false);
  });

  it("starts from what it kept the last time", async () => {
    let def: string[] = [];
    const { session, runs } = await start(0, { ask: async (n) => ((def = n.defaults), ["5"]) }, { saved: { attrs: '{"SCBox":{"count":4}}', defaults: '{"SCBox/height":36}' } });
    session.click(pt(0, 0), at(0));
    session.click(pt(40, 20), at(40, 20));
    await wait(() => runs.length === 1);
    expect(def).toEqual(["36"]);
    expect(JSON.stringify(runs[0].journal)).toContain("Box 5");
  });

  it("reads the model again after a change, without counting what it made twice", async () => {
    const tri: RubyModel = {
      faces: [{ id: 9, normal: [0, 0, 1], outer: [[0, 0, 0], [1, 0, 0], [1, 1, 0]], inner: [], group: null, material: null }, { id: 12, normal: [0, 0, 1], outer: [[0, 0, 0], [1, 0, 0], [1, 1, 0]], inner: [], group: 4, material: null }],
      groups: [{ id: 3, name: "Outer" }, { id: 4, name: "In it", parent: 3 }],
    };
    const { session, seen } = await start(1, { model: async () => tri, apply: async (r) => (r.journal.length && (seen.rev = 2), true) });
    session.click(pt(0, 0), at(0));
    await wait(() => seen.last?.hint === "0 faces, 0 groups");
    session.click(pt(90, 90), { ...view, x: 300 });
    await wait(() => seen.last?.hint === "1 faces, 1 groups");
    expect(seen.failed).toBe("");
  });

  it("Esc goes to the tool once something has begun, and then leaves it", async () => {
    const { session, seen } = await start(0);
    const key = (k: string) => session.key!({ key: k } as KeyboardEvent, true);
    expect(key("Escape")).toBe(false);
    session.click(pt(0, 0), at(0));
    expect(key("Escape")).toBe(true);
    await wait(() => seen.last?.hint === "Click the first corner" && seen.shown > 2);
    expect(key("Escape")).toBe(false);
    // the app's own shortcuts stay the app's
    expect(key("m")).toBe(false);
    expect(key("ArrowUp")).toBe(true);
  });
});
