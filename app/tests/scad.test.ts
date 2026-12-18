// OpenSCAD as the third Scripts language (#815): the TypeScript side — colouring, parameters, the plugin wrapper that
// hands the source to the engine's `scad` command, carrying a script in an object, and saving one as a plugin. The
// engine side (that real .scad builds the right solid) is in scripts.test.ts, against the browser engine.
import { describe, expect, it } from "vitest";
import { tokens } from "../src/scripts/highlight";
import { readParams } from "../src/scripts/params";
import { asPlugin, ATTR, carried, type Script } from "../src/scripts/run";
import { pluginFiles } from "../src/scripts/toplugin";
import { samples } from "../src/scripts/samples";

const scad = (code: string, more: Partial<Script> = {}): Script => ({ id: "s1", name: "Plate", lang: "openscad", code, object: true, ...more });

describe("OpenSCAD in Scripts (#815)", () => {
  it("colours OpenSCAD words, comments, strings and numbers", () => {
    const t = tokens('difference() { cube(2); } // note', "openscad");
    expect(t.map((x) => x.text).join("")).toBe("difference() { cube(2); } // note");
    expect(t.find((x) => x.text === "difference")?.kind).toBe("word");
    expect(t.find((x) => x.text === "cube")?.kind).toBe("word");
    expect(t.some((x) => x.kind === "comment" && x.text.includes("note"))).toBe(true);
    expect(t.find((x) => x.text === "2")?.kind).toBe("number");
  });

  it("reads OpenSCAD customizer parameters", () => {
    const p = readParams('width = 60;  // [20:120]\nname = "oak"; // [oak, ash]\n$fn = 48;\ncube(1);');
    expect(p.find((x) => x.name === "width")).toMatchObject({ value: 60, min: 20, max: 120 });
    expect(p.find((x) => x.name === "name")).toMatchObject({ value: "oak", options: ["oak", "ash"] });
  });

  it("wraps an OpenSCAD script as a plugin that calls the scad command with the source", () => {
    const code = asPlugin(scad("cube([2,3,4]);")).code;
    expect(code).toContain('cmd: "scad"');
    expect(code).toContain("cube([2,3,4]);");
  });

  it("carries an OpenSCAD script from an object", () => {
    const i = { id: 1, attrs: { [ATTR.id]: "a", [ATTR.name]: "Plate", [ATTR.lang]: "openscad", [ATTR.code]: "cube(1);" } } as never;
    expect(carried(i)).toMatchObject({ lang: "openscad", code: "cube(1);" });
  });

  it("saves an OpenSCAD script as a plugin that hands the source and the form's values to the engine", () => {
    const files = pluginFiles(scad("w = 5; // [1:9]\ncube(w);"), { name: "Plate", description: "", author: "", version: "1.0.0" }, "");
    expect(Object.keys(files)).toContain("main.js");
    expect(files["main.js"]).toContain('cmd: "scad"');
    expect(files["main.js"]).toContain("overrides");
    expect(JSON.parse(files["plugin.json"]).commands).toEqual([{ id: "run", label: "Plate" }]);
  });

  it("ships a valid OpenSCAD sample", () => {
    const s = samples().find((x) => x.lang === "openscad");
    expect(s).toBeTruthy();
    expect(asPlugin(s!).code).toContain('cmd: "scad"');
  });
});
