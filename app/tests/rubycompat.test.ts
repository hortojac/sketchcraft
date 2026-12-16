// Real extensions, run through SketchCraft's Ruby layer. Their code is not in this repository (licenses differ, and
// some are encrypted): point the variables below at a folder you downloaded each into, and the matching test runs;
// without them the tests are skipped. See docs/guide/12-ruby-extensions.md for where to get each one.
//   SC_EXT_CLEANUP=/path/to/cleanup/src and SC_EXT_TT_LIB2=/path/to/tt-library-2 (CleanUp³ loads TT_Lib²; both)
//   SC_EXT_SOLID_INSPECTOR2=/path/to/solid-inspector/src   (the folder that holds tt_solid_inspector2.rb)
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it, vi } from "vitest";
import { runRuby } from "./support/ruby";

vi.setConfig({ testTimeout: 300_000 });

/** every .rb under dir, by path relative to dir (the way an .rbz unpacks) */
function rubyFiles(dir: string): Record<string, string> {
  const out: Record<string, string> = {};
  const walk = (d: string) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (/\.rb$/i.test(e.name)) out[path.relative(dir, p)] = fs.readFileSync(p, "utf8");
    }
  };
  walk(dir);
  return out;
}

const si2 = process.env.SC_EXT_SOLID_INSPECTOR2;

describe.skipIf(!si2)("Solid Inspector² (real, MIT)", () => {
  it("loads, registers its menu and starts its tool", () => {
    const files = rubyFiles(si2!);
    const r = runRuby({ files, entry: ["tt_solid_inspector2"] });
    expect(r.error, r.out).toBeUndefined();
    expect(r.menu.some((m) => /inspect/i.test(m))).toBe(true);
  });

  // a 1 m cube in a group, its top left off: a hole SI² must report
  const q = (z: number, ...p: number[][]) => p;
  void q;
  const face = (id: number, normal: number[], outer: number[][]) => ({ id, normal, outer, inner: [], group: 10, material: null });
  const openBox = {
    groups: [{ id: 10, name: "Box", kind: "group" }],
    faces: [
      face(1, [0, 0, -1], [[0, 0, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0]]),
      face(2, [0, -1, 0], [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]]),
      face(3, [1, 0, 0], [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]]),
      face(4, [0, 1, 0], [[1, 1, 0], [0, 1, 0], [0, 1, 1], [1, 1, 1]]),
      face(5, [-1, 0, 0], [[0, 1, 0], [0, 0, 0], [0, 0, 1], [0, 1, 1]]),
    ],
  };

  it("inspects a group by a click and lists its surface borders", () => {
    const files = rubyFiles(si2!);
    const r = runRuby({
      files,
      entry: ["tt_solid_inspector2"],
      item: "Solid Inspector²",
      model: openBox,
      events: [{ type: "mouse_move", x: 5, y: 5, at: [0.5, 0.5, 0.5], pick: [10] }, { type: "lbutton_up", x: 5, y: 5, at: [0.5, 0.5, 0.5], pick: [10] }],
    });
    expect(r.error, r.out).toBeUndefined();
    expect(r.dialogs.length).toBeGreaterThan(0);
    const calls = r.dialogs.flatMap((d) => d.scripts).filter((s) => s.startsWith("list_errors"));
    expect(calls.length, r.out).toBeGreaterThan(0);
    expect(calls[calls.length - 1], r.out).toMatch(/Surface Border|Hole|border/i);
  });
});

const [cleanup, ttlib] = [process.env.SC_EXT_CLEANUP, process.env.SC_EXT_TT_LIB2];

describe.skipIf(!cleanup || !ttlib)("CleanUp³ with TT_Lib² (real, MIT)", () => {
  const files = () => {
    const lib = Object.entries(rubyFiles(ttlib!)).filter(([n]) => /^TT_Lib2(\.rb$|\/)/.test(n));
    return { ...Object.fromEntries(lib), ...rubyFiles(cleanup!) };
  };
  // a 2 m square cut in two, and a stray line beside it
  const at: Record<number, number[]> = { 1: [0, 0, 0], 2: [1, 0, 0], 3: [2, 0, 0], 4: [2, 2, 0], 5: [1, 2, 0], 6: [0, 2, 0], 7: [5, 0, 0], 8: [6, 0, 0] };
  const edge = (id: number, a: number, b: number) => ({ id, a, b, from: at[a], to: at[b], group: null });
  const face = (id: number, ...c: number[]) => ({ id, normal: [0, 0, 1], outer: c.map((v) => at[v]), inner: [], corners: [c], group: null, material: null });
  const model = { faces: [face(30, 1, 2, 5, 6), face(31, 2, 3, 4, 5)], edges: [edge(20, 1, 2), edge(21, 2, 3), edge(22, 3, 4), edge(23, 4, 5), edge(24, 5, 6), edge(25, 6, 1), edge(26, 2, 5), edge(27, 7, 8)], groups: [], materials: [], tags: [] };
  const run = (item: string) => runRuby({ files: files(), entry: ["tt_cleanup"], item, model });

  it("merges flat faces and takes the corner that is left out", () => {
    const r = run("Merge Faces");
    expect(r.error, r.out).toBeUndefined();
    expect(r.out).toMatch(/1 faces? merged/);
    expect(r.journal).toEqual([{ cmd: "delete", ids: [26] }, { cmd: "dissolve", ids: [2, 5] }]);
  });
  it("erases stray edges only", () => {
    const r = run("Erase Stray Edges");
    expect(r.error, r.out).toBeUndefined();
    expect(r.journal).toEqual([{ cmd: "delete", ids: [27] }]);
  });
  it("asks its options in a form", () => {
    const r = run("Clean…");
    expect(r.error, r.out).toBeUndefined();
    expect((r.need as { prompts: string[] }).prompts).toContain("Merge Coplanar Faces");
  });
});
