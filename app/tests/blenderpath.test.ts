// Locate Blender… (#397): the remembered path, the picker flow, and how an error reads.
import { beforeEach, expect, it, vi } from "vitest";
import { blenderArg, blenderProblem, blenderProblemOnOpen, blenderState, locateBlender, savedBlenderPath, saveBlenderPath } from "../src/blenderpath";
import en from "../src/locale-en";
import de from "../src/locale-de";
import es from "../src/locale-es";
import fr from "../src/locale-fr";
import it_ from "../src/locale-it";
import ja from "../src/locale-ja";
import pt from "../src/locale-pt";
import zh from "../src/locale-zh";

beforeEach(() => {
  const m = new Map<string, string>();
  vi.stubGlobal("localStorage", { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) });
});

it("remembers the path and hands it to the engine as `blender`", () => {
  expect(savedBlenderPath()).toBeNull();
  expect(blenderArg()).toEqual({});
  saveBlenderPath("  D:\\Tools\\Blender  ");
  expect(savedBlenderPath()).toBe("D:\\Tools\\Blender");
  expect(blenderArg()).toEqual({ blender: "D:\\Tools\\Blender" });
  saveBlenderPath(null);
  expect(savedBlenderPath()).toBeNull();
});

it("works without storage", () => {
  vi.stubGlobal("localStorage", {
    getItem: () => {
      throw new Error("blocked");
    },
    setItem: () => {
      throw new Error("blocked");
    },
    removeItem: () => {
      throw new Error("blocked");
    },
  });
  expect(savedBlenderPath()).toBeNull();
  expect(() => saveBlenderPath("x")).not.toThrow();
});

it("the picker flow: pick, save, look again; Cancel changes nothing", async () => {
  const found = { found: true, version: "Blender 4.2.1", path: "D:\\B\\blender.exe" };
  const reload = vi.fn(async (_p: string) => found);
  expect(await locateBlender(async () => null, reload)).toBeNull();
  expect(await locateBlender(async () => "   ", reload)).toBeNull();
  expect(reload).not.toHaveBeenCalled();
  expect(savedBlenderPath()).toBeNull();
  expect(await locateBlender(async () => "D:\\B", reload)).toBe(found);
  expect(reload).toHaveBeenCalledTimes(1);
  expect(reload).toHaveBeenCalledWith("D:\\B");
  expect(savedBlenderPath()).toBe("D:\\B");
});

it("a picked path that doesn't pass the check is not remembered, and the old one stays", async () => {
  saveBlenderPath("/good/blender");
  const bad = { found: false, error: "/usr/bin/yes doesn't look like Blender" };
  const st = await locateBlender(async () => "/usr/bin/yes", async () => bad);
  expect(st).toBe(bad);
  expect(savedBlenderPath()).toBe("/good/blender");
  saveBlenderPath(null);
  await locateBlender(async () => "/usr/bin/yes", async () => bad);
  expect(savedBlenderPath()).toBeNull();
});

it("reads blender_info: found, not found, found but won't run", () => {
  expect(blenderState({ ok: true, found: true, version: "Blender 4.2", path: "/b" })).toEqual({ found: true, version: "Blender 4.2", path: "/b", error: undefined });
  const bad = blenderState({ ok: true, found: false, path: "/b", error: "  /b doesn't look like Blender\n(it said: bad CPU type)  " });
  expect(bad.found).toBe(false);
  // the real reason is shown, tidied, not "isn't installed"
  expect(blenderProblem(bad, "Blender isn't installed")).toBe("/b doesn't look like Blender (it said: bad CPU type)");
  expect(blenderProblem(blenderState({ ok: true, found: false }), "Blender isn't installed")).toBe("Blender isn't installed");
  expect(blenderState({ ok: false, error: "boom" })).toEqual({ found: false, error: "boom" });
});

it("no Blender is no problem as the Render window opens, unless a picked one stopped working", () => {
  const none = blenderState({ ok: true, found: false, error: "Blender isn't installed" });
  expect(blenderProblemOnOpen(none, "missing")).toBeNull();
  expect(blenderProblemOnOpen(blenderState({ ok: true, found: true, version: "Blender 4.2", path: "/b" }), "missing")).toBeNull();
  // there but won't run, or the engine couldn't say: told at once
  expect(blenderProblemOnOpen(blenderState({ ok: true, found: false, path: "/b", error: "won't run" }), "missing")).toBe("won't run");
  expect(blenderProblemOnOpen(blenderState({ ok: false, error: "boom" }), "missing")).toBe("boom");
  saveBlenderPath("/gone/blender");
  expect(blenderProblemOnOpen(none, "missing")).toBe("Blender isn't installed");
});

it("every language has the new words", () => {
  for (const loc of [de, es, fr, it_, ja, pt, zh] as Record<string, string>[]) {
    for (const k of ["render.blender.locate", "render.blender.change", "render.blender.folder", "render.blender.folder.tip", "render.blender.at", "render.blender.located", "render.blender.missing", "render.blender.optional", "app.toastDismiss"]) {
      expect(loc[k], k).toBeTruthy();
      // "Blender: {path}" reads the same in several languages
      if (k !== "render.blender.at") expect(loc[k], k).not.toBe((en as Record<string, string>)[k]);
    }
    expect(loc["render.blender.at"]).toContain("{path}");
    expect(loc["render.blender.located"]).toContain("{version}");
  }
});
