// Scripts (#786): values from the top of a script, its colouring, the saved list, and what a run does to the model
// (the last against the browser engine, when its file is there).
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it, vi } from "vitest";
import { tokens } from "../src/scripts/highlight";
import { readParams, stepOf, writeParam } from "../src/scripts/params";
import { asPlugin, ATTR, carried, objectBuild, objectOf, readError, takesBack, type Script } from "../src/scripts/run";
import { BLANK, samples } from "../src/scripts/samples";
import { clampHeight, readList } from "../src/scripts/list";
import { nextVersion, pluginFiles } from "../src/scripts/toplugin";
import { runRuby } from "./support/ruby";
import { WasmEngine } from "../src/wasmengine";

const script = (code = "", more: Partial<Script> = {}): Script => ({ id: "s1", name: "Box", lang: "javascript", code, object: true, ...more });

describe("values at the top of a script", () => {
  it("reads numbers, ranges, choices and switches in each language's way of writing them", () => {
    const js = readParams('// a stair\nconst steps = 14;   // [10:18]\nlet turnPerStep=24 // [15:0.5:36] degrees\nvar wood = "oak"; // [oak, ash, "pine"]\nconst rail = true;\nconst free = -1.5;');
    expect(js.map(({ name, value, min, max, step, options }) => ({ name, value, min, max, step, options }))).toEqual([
      { name: "steps", value: 14, min: 10, max: 18, step: undefined, options: undefined },
      { name: "turnPerStep", value: 24, min: 15, max: 36, step: 0.5, options: undefined },
      { name: "wood", value: "oak", min: undefined, max: undefined, step: undefined, options: ["oak", "ash", "pine"] },
      { name: "rail", value: true, min: undefined, max: undefined, step: undefined, options: undefined },
      { name: "free", value: -1.5, min: undefined, max: undefined, step: undefined, options: undefined },
    ]);
    expect(js[1].label).toBe("Turn per step");
    expect(readParams("slat_count = 9  # [3:20]\n")[0]).toMatchObject({ label: "Slat count", value: 9, min: 3, max: 20 });
  });
  it("stops at the first line of real code, and skips comments and blank lines", () => {
    expect(readParams("/* two\n lines */\n\nconst a = 1;\nconst b = a * 2;\nconst c = 3;").map((p) => p.name)).toEqual(["a"]);
    expect(readParams("run();\nconst a = 1;")).toEqual([]);
    expect(readParams("a == 1\n")).toEqual([]);
  });
  it("ignores a range that isn't one, and uses the last of a name given twice", () => {
    expect(readParams("a = 5 // [9:2]")[0].min).toBeUndefined();
    expect(readParams("a = 1\na = 2")).toMatchObject([{ name: "a", value: 2, line: 1 }]);
  });
  it("writes a value into its own line and leaves everything else as it is", () => {
    const code = 'const steps = 14;   // [10:18]\r\nconst wood = \'oak\'; // [oak, ash]\nrun(steps, "steps = 14");';
    expect(writeParam(code, "steps", 12)).toBe(code.replace("steps = 14;", "steps = 12;"));
    expect(writeParam(code, "wood", "ash")).toBe(code.replace("'oak'", "'ash'"));
    expect(writeParam(code, "steps", 99)).toContain("steps = 18;");
    for (const bad of [NaN, Infinity, "12", true]) expect(writeParam(code, "steps", bad)).toBe(code);
    expect(writeParam(code, "nothing", 1)).toBe(code);
  });
  it("can't be made to write code through a value", () => {
    const code = 'const wood = "oak";';
    for (const bad of ['"; evil(); "', "a\nb", "a\\"]) expect(writeParam(code, "wood", bad)).toBe(code);
  });
  it("rounds away floating point dust, and picks a step that suits the range", () => {
    expect(writeParam("a = 0.1 // [0:0.1:1]", "a", 0.1 + 0.2)).toContain("a = 0.3 ");
    expect(stepOf(readParams("a = 5 // [1:9]")[0])).toBe(1);
    expect(stepOf(readParams("a = 0.5 // [0:1]")[0])).toBe(0.01);
  });
});

describe("colouring", () => {
  it("never loses or adds a character", () => {
    for (const s of [...samples(), script("const a = `x\n${1}` /* open")]) expect(tokens(s.code, s.lang).map((t) => t.text).join("")).toBe(s.code);
  });
  it("knows comments, text, numbers and words", () => {
    expect(tokens('const a = 12; // "no"', "javascript").filter((t) => t.kind).map((t) => [t.kind, t.text])).toEqual([["word", "const"], ["number", "12"], ["comment", '// "no"']]);
    expect(tokens('x = "a # b" # c', "ruby").filter((t) => t.kind).map((t) => t.kind)).toEqual(["string", "comment"]);
  });
});

describe("the saved list", () => {
  it("keeps whole scripts only", () => {
    expect(readList(null)).toBeNull();
    expect(readList("{")).toBeNull();
    expect(readList("[]")).toEqual([]);
    const good = script("x");
    expect(readList(JSON.stringify([good, good, null, 3, { id: "b" }, { ...good, id: "c", lang: "python" }]))).toEqual([good]);
    // every supported language survives a reload, OpenSCAD included (#846/#49)
    const scad = script("cube(1);", { lang: "openscad", id: "scad" });
    const rb = script("1", { lang: "ruby", id: "rb" });
    expect(readList(JSON.stringify([scad, rb]))).toEqual([scad, rb]);
  });
  it("keeps the dock's height within the window", () => {
    expect(clampHeight(5000, 1000)).toBe(700);
    expect(clampHeight(10, 1000)).toBe(170);
  });
});

describe("errors", () => {
  it("says the script's own line", () => {
    expect(readError("@12@no face 3", undefined, "x\n".repeat(20))).toEqual({ text: "no face 3", line: 12 });
    expect(readError("Uncaught SyntaxError: bad", 4, "a\nb\nc\nd")).toEqual({ text: "SyntaxError: bad", line: 3 });
    expect(readError("SyntaxError: no end", 40, "a\nb")).toEqual({ text: "SyntaxError: no end", line: 2 });
    expect(readError("stopped", undefined, "a").line).toBeUndefined();
  });
});

const ENGINE = path.join(__dirname, "../public/engine/sketchcraft_web.wasm");
describe.skipIf(!fs.existsSync(ENGINE))("a script's object, in the engine", () => {
  type R = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
  async function setup() {
    const e = await WasmEngine.create(await WebAssembly.compile(new Uint8Array(fs.readFileSync(ENGINE))));
    const ui = (c: object) => e.exec(c as Record<string, unknown>) as Promise<R>;
    const plugin = (c: object) => e.exec(c as Record<string, unknown>, "plugin", "script") as Promise<R>;
    const scene = () => ui({ cmd: "info" });
    /** run a script the way the app does: its real wrapper, with `sketchcraft` stood in, inside one batch */
    async function go(s: Script, picked: number[] = [], built?: number) {
      const kept = attrs;
      const placed = ((await scene()).instances as R[]).map((i) => ({ ...i, attrs: kept.get(i.id) })) as never[];
      const old = objectOf(s, placed, picked, built);
      const b = objectBuild(s, old, placed, async (c) => {
        const r = await plugin(c);
        if (c.cmd === "set_attrs" && r.ok) kept.set(c.id as number, r.attrs);
        return r as never;
      });
      await ui({ cmd: "begin_batch" });
      let error = "", shown = "";
      let begun: Promise<void> | null = null;
      let command: (ctx: object) => Promise<void> = async () => {};
      new Function("sketchcraft", asPlugin(s).code)({ command: (_: string, f: typeof command) => (command = f) });
      await command({ selection: {}, units: "m", run: async (c: object) => (await (begun ??= b.before()), plugin(c)), show: (r: R) => (shown = r.text) }).catch((x: Error) => (error = x.message));
      if (begun) await b.settle(!!error);
      const end = await ui({ cmd: "end_batch" });
      if (takesBack({ failed: !!error, empty: b.out.empty, rebuilt: !!old, changed: end.changed ?? 0 })) await ui({ cmd: "undo" });
      return { error: readError(error, undefined, s.code), shown, component: b.out.component, empty: b.out.empty, changed: end.changed ?? 0 };
    }
    const attrs = new Map<number, Record<string, string>>();
    return { ui, scene, go, attrs };
  }
  const box = (n: number) => script(`const size = ${n}; // [1:9]\nawait run({ cmd: "rect", from: [0, 0, 0], to: [size, size, 0] });`);

  it("builds one component that carries its script, in one undo step", async () => {
    const { scene, go, attrs, ui } = await setup();
    await go(box(2));
    const { instances, groups } = await scene();
    expect([instances.length, groups.length, instances[0].name]).toEqual([1, 0, "Box"]);
    expect(carried({ attrs: attrs.get(instances[0].id) } as never)).toEqual({ ...box(2), id: "s1" });
    await ui({ cmd: "undo" });
    expect((await scene()).instances).toEqual([]);
  });

  it("rebuilds in place: the object stays where it was moved, and its copies follow", async () => {
    const { scene, go, ui } = await setup();
    const first = await go(box(2));
    const [{ id }] = (await scene()).instances;
    await ui({ cmd: "move", ids: [id], by: [10, 0, 0] });
    await ui({ cmd: "place", component: first.component, at: [20, 0, 0] });
    await go(box(3), [], first.component);
    const now = await scene();
    expect(now.instances.length).toBe(2);
    expect(now.bounds).toMatchObject({ min: [10, 0, 0], max: [23, 3, 0] });
    await ui({ cmd: "undo" });
    expect((await scene()).bounds.max).toEqual([22, 2, 0]);
  });

  it("stays where the script draws it, away from the middle too, turn after turn", async () => {
    const { scene, go, ui } = await setup();
    const far = (n: number) => script(`const size = ${n}; // [1:9]\nawait run({ cmd: "rect", from: [60, -7, 2], to: [60 + size, 1, 2] });`);
    const first = await go(far(1));
    for (const n of [2, 3]) {
      await go(far(n), [], first.component);
      expect((await scene()).bounds).toMatchObject({ min: [60, -7, 2], max: [60 + n, 1, 2] });
    }
    await ui({ cmd: "move", ids: [(await scene()).instances[0].id], by: [0, 10, 0] });
    await go(far(4), [], first.component);
    expect((await scene()).bounds).toMatchObject({ min: [60, 3, 2], max: [64, 11, 2] });
  });

  it("leaves the object alone when the script fails part way, and says the line", async () => {
    const { scene, go, ui } = await setup();
    const first = await go(box(2));
    const bad = script('await run({ cmd: "begin_group", name: "half" });\nawait run({ cmd: "rect", from: [0, 0, 0], to: [9, 9, 0] });\nawait run({ cmd: "pushpull", face: 999, distance: 1 });');
    const r = await go(bad, [], first.component);
    expect(r.error.line).toBe(3);
    const now = await scene();
    expect([now.instances.length, now.groups.length, now.bounds.max, now.editing, now.active_group]).toEqual([1, 0, [2, 2, 0], null, null]);
    await ui({ cmd: "undo" });
    expect((await scene()).instances).toEqual([]);
  });

  it("packs a plugin and installs it, and an install's own list of files is not taken for a download", async () => {
    const { ui } = await setup();
    const files = pluginFiles(box(2), { name: "Box maker", description: "", author: "", version: "1.0.0" }, "");
    const zip = await ui({ cmd: "pack_plugin", files });
    const look = await ui({ cmd: "install_plugin", data: zip.data, preview: true });
    expect(look).toMatchObject({ ok: true, name: "Box maker", commands: ["Box maker"], installed: null });
    expect([look.files.length, look.downloads]).toEqual([2, undefined]);
    expect(await ui({ cmd: "install_plugin", data: zip.data })).toMatchObject({ ok: true, id: "box-maker" });
    expect((await ui({ cmd: "pack_plugin", files, path: "/downloads/box.zip" })).downloads).toMatchObject([{ name: "box.zip" }]);
  });

  it("makes nothing of a script that only reads, and adds no undo step", async () => {
    const { scene, go } = await setup();
    const r = await go(script('const { faces } = await run({ cmd: "info" });\nprint(faces, "faces");'));
    expect(r).toMatchObject({ empty: true, changed: 0, shown: "0 faces" });
    expect((await scene()).instances).toEqual([]);
  });

  it("runs the samples and what a new script starts as", async () => {
    for (const s of [...samples().filter((x) => x.lang === "javascript" || x.lang === "openscad"), script(BLANK)]) {
      const { go, scene } = await setup();
      const r = await go(s);
      expect(r.error.text, s.name).toBe("");
      if (s.object) expect((await scene()).instances.length, s.name).toBe(1);
    }
  });

  it("runs an OpenSCAD script through the engine, building its solid where the script draws it", async () => {
    const { scene, go } = await setup();
    const r = await go(script("cube([2, 3, 4]);", { lang: "openscad" }));
    expect(r.error.text).toBe("");
    const now = await scene();
    expect(now.instances.length).toBe(1);
    expect(now.bounds).toMatchObject({ min: [0, 0, 0], max: [2, 3, 4] });
  });

  it("reports an OpenSCAD syntax error on its own line", async () => {
    const { go } = await setup();
    const r = await go(script("cube(1);\ntranslate([0, 0, 0) cube(1);", { lang: "openscad" }));
    expect(r.error.line).toBe(2);
  });
});

it("finds the object to replace: the picked one, then the last built, then any it made", () => {
  const at = (id: number, component: number, by = "s1") => ({ id, component, attrs: { [ATTR.id]: by } }) as never;
  const list = [at(1, 10), at(2, 11), at(3, 12, "other"), { id: 4, component: 13 } as never];
  expect(objectOf(script(), list, [2], 10)?.id).toBe(2);
  expect(objectOf(script(), list, [3], 11)?.id).toBe(2);
  expect(objectOf(script(), list, [], undefined)?.id).toBe(1);
  expect(objectOf(script("", { id: "new" }), list, [4], undefined)).toBeUndefined();
});
it("takes only a whole script from an object", () => {
  const i = (attrs?: object) => ({ id: 1, attrs }) as never;
  for (const bad of [undefined, {}, { [ATTR.id]: "a", [ATTR.lang]: "javascript" }, { [ATTR.id]: "a", [ATTR.lang]: "sh", [ATTR.code]: "x" }, { [ATTR.id]: "a", [ATTR.lang]: "javascript", [ATTR.code]: " ".repeat(5e6) }]) expect(carried(i(bad))).toBeNull();
});

// (the Ruby one compiles the whole SketchUp layer)
describe("a script saved as a plugin", { timeout: 120_000 }, () => {
  type Ctx = Record<string, unknown>;
  const about = { name: "Box maker", description: "Makes a box.", author: "Sam", version: "1.0.0" };
  /** run the plugin's main.js with an engine stood in: what it asked, ran, showed and threw */
  async function go(s: Script, answers: Record<string, unknown> | null, refuse = "", name = about.name) {
    const ran: Ctx[] = [];
    const seen = { ran, asked: null as Ctx | null, shown: "", error: "" };
    let open: number | null = null;
    let command: (ctx: Ctx) => Promise<void> = async () => {};
    new Function("sketchcraft", pluginFiles(s, { ...about, name }, "0.3.21")["main.js"])({ command: (_: string, f: typeof command) => (command = f) });
    const run = async (c: Ctx) => {
      ran.push(c);
      if (c.cmd === refuse) return { ok: false, error: "no" };
      if (c.cmd === "begin_group") return { ok: true, group: (open = 7) };
      if (c.cmd === "end_group") open = null;
      if (c.cmd === "info") return { ok: true, active_group: open };
      if (c.cmd === "entities") return { ok: true, faces: ran.some((x) => x.cmd === "rect") ? [{ id: 1 }] : [] };
      return { ok: true };
    };
    await command({ selection: {}, units: "m", run, ask: async (f: Ctx) => ((seen.asked = f), answers), show: (r: Ctx) => (seen.shown = String(r.text)) }).catch((e: Error) => (seen.error = e.message));
    return seen;
  }
  const names = (r: { ran: Ctx[] }) => r.ran.map((c) => c.cmd);

  it("says who made it, its version, and the SketchCraft it was made with", () => {
    const files = pluginFiles(script(BLANK), about, "0.3.21");
    expect(Object.keys(files)).toEqual(["plugin.json", "main.js"]);
    expect(JSON.parse(files["plugin.json"])).toEqual({ ...about, requires: "0.3.21", commands: [{ id: "run", label: "Box maker" }] });
    expect(JSON.parse(pluginFiles(script("", { lang: "ruby" }), { ...about, author: " ", description: "" }, "dev")["plugin.json"])).toEqual({ name: "Box maker", version: "1.0.0", ruby: true, entry: ["script.rb"], commands: [] });
  });

  it("asks for the script's values and builds with the answers, as one object", async () => {
    const code = 'const size = 2; // [1:9]\nconst wood = "oak"; // [oak, ash]\nconst lid = true;\nawait run({ cmd: "rect", to: [size, wood, lid] });\nprint(size);';
    const r = await go(script(code), { size: 5, wood: "ash", lid: false });
    expect(r.asked).toEqual({ title: "Box maker", fields: [
      { id: "size", label: "Size", type: "number", value: 2, min: 1, max: 9 },
      { id: "wood", label: "Wood", type: "choice", value: "oak", options: ["oak", "ash"] },
      { id: "lid", label: "Lid", type: "check", value: true },
    ] });
    expect(r).toMatchObject({ error: "", shown: "5" });
    expect(r.ran.find((c) => c.cmd === "rect")?.to).toEqual([5, "ash", false]);
    expect(names(r).slice(-2)).toEqual(["end_group", "make_component"]);
  });

  it("does nothing when the form is cancelled, and leaves nothing when the script fails or makes nothing", async () => {
    expect(names(await go(script(BLANK), null))).toEqual([]);
    const bad = await go(script(BLANK), { size: 1 }, "pushpull");
    expect(bad.error).toBe("no");
    expect(names(bad).at(-1)).toBe("delete");
    expect(names(bad)).not.toContain("make_component");
    expect(names(await go(script("print(1)"), {})).at(-1)).toBe("delete");
  });

  it("makes no object of a script that changes the model, and asks nothing when there are no values", async () => {
    const r = await go(script('await run({ cmd: "rect" });', { object: false }), null);
    expect([names(r), r.asked]).toEqual([["rect"], null]);
  });

  it("can't be broken by a name, and keeps the rest of the code as it was", async () => {
    const name = 'A "b" \'c\' ${d} #{e} \\';
    expect((await go(script(BLANK), { size: 1 }, "", name)).error).toBe("");
    const main = pluginFiles(script(BLANK), about, "0.3.21")["main.js"];
    expect(main).toContain(BLANK.replace("size = 1;", "size = __values.size;").trimEnd());
    expect(pluginFiles(script("", { lang: "ruby" }), { ...about, name }, "0.3.21")["script.rb"]).toContain("add_item('A \"b\" \\'c\\' ${d} #{e} \\\\')");
  });

  it("makes a Ruby script an extension that asks with an input box", () => {
    const louvre = samples().find((x) => x.lang === "ruby")!;
    const files = { "script.rb": pluginFiles(louvre, about, "0.3.21")["script.rb"] };
    expect(runRuby({ files, item: "Box maker" }).need).toMatchObject({ title: "Box maker", prompts: ["Slats", "Width", "Gap"], defaults: ["9", "900", "90"] });
    const faces = (answers: (string[] | null)[]) => runRuby({ files, item: "Box maker", answers });
    const done = faces([["4", "900", "90"]]);
    expect(done.error).toBeUndefined();
    expect(done.journal.filter((c) => c.op === "face" || c.cmd === "polygon" || c.op === "add_face").length).toBe(4);
    expect(faces([null]).journal).toEqual([]);
  });

  it("counts versions up", () => {
    expect(["1.0.0", "1.2.9", "2", ""].map(nextVersion)).toEqual(["1.0.1", "1.2.10", "1.0.0", "1.0.0"]);
  });
});

describe("a script from someone's file (security round 0.3.22)", () => {
  it("gets an id of its own, so it never counts as one the person ran", async () => {
    vi.doMock("../src/engine", () => ({ onModelReplaced: () => {} }));
    const { addScript, markRan, removeScript, scriptsState, setBuilt } = await import("../src/scripts/store");
    for (const id of ["constructor", "__proto__", "toString", "sample-stair"]) {
      const mine = addScript({ name: "mine" })!;
      markRan(mine.id);
      setBuilt(mine.id, 7);
      removeScript(mine.id);
      expect(scriptsState().ran.has(mine.id) || scriptsState().built.has(mine.id)).toBe(false);
      for (const given of [id, mine.id]) {
        const made = addScript({ id: given, name: "theirs", code: "const width = 1;" })!;
        expect(made.id).not.toBe(given);
        expect(made.from).toBe(given);
        expect(scriptsState().ran.has(made.id)).toBe(false);
      }
    }
  });

  it("is read in a moment, however long a line in it is", () => {
    for (const code of [`a = 1${" ".repeat(400_000)}x`, `a = ${"1".repeat(400_000)}x`, `a = 1; // [${"1".repeat(400_000)}`]) {
      const start = performance.now();
      expect(readParams(code)).toEqual([]);
      expect(writeParam(code, "a", 2)).toBe(code);
      expect(performance.now() - start).toBeLessThan(200);
    }
  });
});
