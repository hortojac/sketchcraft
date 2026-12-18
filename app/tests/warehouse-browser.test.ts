// The warehouse (#688): the engine's index cleaned, searched, sizes in the person's units, and a model fetched only when asked.
import { beforeEach, describe, expect, it, vi } from "vitest";

const { exec } = vi.hoisted(() => ({ exec: vi.fn() }));
vi.mock("../src/engine", () => ({ exec, inTauri: false }));

import { cleanCategories, fetchModel, filterModels, loadWarehouse, pictureOf, sizeText, visiblePacks } from "../src/warehouse";
import english from "../src/locale-en";
import { decide, isModelChange } from "../src/group/filter";
import { fileLabel } from "../src/fixtures";

const variant = (id: string, size: unknown = [0.4, 0.4, 0.7]) => ({ variant: id, size, faces: 40 });
const model = (id: string, over: Record<string, unknown> = {}) => ({ id, name: id.replace("-", " "), description: "d", tags: ["street"], variants: [variant("small"), variant("default")], ...over });
const raw = () => [
  { id: "urban", name: "Urban", packs: [{ id: "street", name: "Street", models: [model("traffic-cone", { tags: ["cone", "traffic"] }), model("park-bench")] }] },
  { id: "interior-design", name: "Interior design", packs: [{ id: "bathroom", name: "Bathroom", models: [model("bathroom-vanity", { tags: ["sink"] })] }] },
];

beforeEach(() => exec.mockReset());

describe("cleaning the engine's index", () => {
  it("keeps whole models and puts each one's default size first", () => {
    const cats = cleanCategories(raw());
    expect(cats.map((c) => c.id)).toEqual(["urban", "interior-design"]);
    expect(cats[0].packs[0].models[0].variants.map((v) => v.id)).toEqual(["default", "small"]);
  });
  it("drops what is not whole, wrong or rubbish", () => {
    const bad = [
      { id: "a", name: "A", packs: [{ id: "p", name: "P", models: [model("x", { variants: [variant("default", [1, 2])] }), model("y", { variants: [variant("default", [0, 1, 1])] }), model("z", { name: "" }), "nope", null] }] },
      { id: "empty", name: "Empty", packs: [] },
      "text",
    ];
    expect(cleanCategories(bad)).toEqual([]);
    expect(cleanCategories(undefined)).toEqual([]);
    expect(cleanCategories({ not: "a list" })).toEqual([]);
  });
  it("cleans hidden characters and cuts long text again", () => {
    const cats = cleanCategories([{ id: "u", name: "U", packs: [{ id: "p", name: "P", models: [model("m", { name: "Cone‮​!", description: "d".repeat(900), tags: new Array(30).fill("t") })] }] }]);
    const m = cats[0].packs[0].models[0];
    expect(m.name).toBe("Cone!");
    expect(m.description.length).toBeLessThanOrEqual(400);
    expect(m.tags.length).toBe(12);
  });
  it("keeps a shared model's builder (#298), cleaned, and finds it by that name", () => {
    const cats = cleanCategories([{ id: "community", name: "Community", packs: [{ id: "shared-by-builders", name: "Shared by builders", models: [model("table-die", { by: "Jason‮ Sutter" }), model("plain"), model("blank", { by: "  " })] }] }]);
    const [die, plain, blank] = cats[0].packs[0].models;
    expect(die.by).toBe("Jason Sutter");
    expect("by" in plain).toBe(false);
    expect("by" in blank).toBe(false);
    expect(filterModels(cats[0].packs[0], "sutter").map((m) => m.id)).toEqual(["table-die"]);
  });
});

describe("loading", () => {
  it("returns the cleaned categories and whether they are from the kept copy", async () => {
    exec.mockResolvedValueOnce({ ok: true, categories: raw(), offline: true, error: "no network" });
    const w = await loadWarehouse();
    expect(exec).toHaveBeenCalledWith({ cmd: "warehouse" });
    expect([w.categories.length, w.offline, w.error]).toEqual([2, true, "no network"]);
  });
  it("is empty and offline when the engine has nothing", async () => {
    exec.mockResolvedValueOnce({ ok: false, error: "couldn't reach the warehouse" });
    const w = await loadWarehouse();
    expect(w.categories).toEqual([]);
    expect(w.offline).toBe(true);
    expect(w.error).toContain("couldn't reach");
  });
});

describe("search and browsing", () => {
  const cats = cleanCategories(raw());
  it("finds a model by a word of its name, its tags or its pack", () => {
    const street = cats[0].packs[0];
    expect(filterModels(street, "cone").map((m) => m.id)).toEqual(["traffic-cone"]);
    expect(filterModels(street, "TRAFFIC cone").map((m) => m.id)).toEqual(["traffic-cone"]);
    expect(filterModels(street, "street").length).toBe(2);
    expect(filterModels(street, "zzz")).toEqual([]);
    expect(filterModels(street, "  ").length).toBe(2);
  });
  it("shows packs of a category, or of all, with only their matches", () => {
    expect(visiblePacks(cats, null, "").map((x) => x.pack.id)).toEqual(["street", "bathroom"]);
    expect(visiblePacks(cats, "interior-design", "").map((x) => x.pack.id)).toEqual(["bathroom"]);
    expect(visiblePacks(cats, null, "sink").map((x) => [x.pack.id, x.models.map((m) => m.id)])).toEqual([["bathroom", ["bathroom-vanity"]]]);
    expect(visiblePacks(cats, "urban", "sink")).toEqual([]);
  });
});

describe("sizes", () => {
  it("are metric in the person's metric unit", () => {
    expect(sizeText([0.4, 0.4, 0.7], "cm")).toBe("40.0 × 40.0 × 70.0 cm");
    expect(sizeText([0.9, 0.55, 0.85], "m")).toBe("0.90 × 0.55 × 0.85 m");
  });
  it("are feet and inches with the metric size after, when the model is set to them", () => {
    const t = sizeText([0.4, 0.4, 0.7], "ft");
    expect(t).toMatch(/^1'.* × 1'.* × 2'.* \(40\.0 × 40\.0 × 70\.0 cm\)$/);
    expect(sizeText([2, 0.6, 2.5], "in")).toMatch(/\(2\.00 × 0\.60 × 2\.50 m\)$/);
  });
});

describe("pictures and files", () => {
  it("shows only data: images the engine sends, once per model and size", async () => {
    exec.mockResolvedValueOnce({ ok: true, data: "data:image/png;base64,AAAA" });
    expect(await pictureOf("cone", "default").picture).toBe("data:image/png;base64,AAAA");
    expect(await pictureOf("cone", "default").picture).toBe("data:image/png;base64,AAAA");
    expect(exec).toHaveBeenCalledTimes(1);
    expect(exec).toHaveBeenCalledWith({ cmd: "warehouse_picture", model: "cone", variant: "default" });
    exec.mockResolvedValueOnce({ ok: true, data: "https://evil.example/x.png" });
    expect(await pictureOf("cone", "small").picture).toBeNull();
    exec.mockResolvedValueOnce({ ok: true, data: "data:text/html;base64,AAAA" });
    expect(await pictureOf("cone", "large").picture).toBeNull();
    exec.mockResolvedValueOnce({ ok: false, error: "no" });
    expect(await pictureOf("cone", "tiny").picture).toBeNull();
  });
  it("fetches a model through the engine (which checks its fingerprint) and returns its path", async () => {
    exec.mockResolvedValueOnce({ ok: true, path: "/data/Warehouse/models/abc/cone.sketchcraft" });
    expect(await fetchModel("traffic-cone", "default")).toEqual({ path: "/data/Warehouse/models/abc/cone.sketchcraft" });
    expect(exec).toHaveBeenCalledWith({ cmd: "warehouse_get", model: "traffic-cone", variant: "default" });
  });
  it("says it couldn't, in clean words, when the engine refuses", async () => {
    exec.mockResolvedValueOnce({ ok: false, error: "the download doesn't match​ the fingerprint" });
    expect(await fetchModel("traffic-cone", "default")).toEqual({ error: "the download doesn't match the fingerprint" });
    exec.mockResolvedValueOnce({ ok: true });
    expect(await fetchModel("traffic-cone", "default")).toMatchObject({ error: expect.any(String) });
  });
});

describe("in a room", () => {
  it("never leaves the machine it was asked on, and a guest can't insert a file", () => {
    for (const c of ["warehouse", "warehouse_get", "warehouse_picture"]) {
      expect(isModelChange({ cmd: c }), c).toBe(false);
      expect(decide("guest", { cmd: c, model: "x", variant: "y" }), c).toEqual({ route: "local" });
    }
    expect(decide("guest", { cmd: "insert_file", path: "/data/Warehouse/x.sketchcraft" })).toEqual({ route: "refuse", why: "file" });
    expect(decide("host", { cmd: "insert_file", path: "/data/Warehouse/x.sketchcraft", at: [0, 0, 0] })).toEqual({ route: "share", how: "snapshot" });
  });
});

describe("words", () => {
  it("are in English for every key the window uses", () => {
    for (const k of ["wh.title", "wh.note", "wh.search", "wh.loading", "wh.none", "wh.offline", "wh.unreachable", "wh.insert", "wh.sizes", "wh.standard", "wh.placeIt", "wh.cantGet", "wh.open", "wh.openTip", "menu.warehouse", "palette.d.warehouse"]) {
      expect(Object.hasOwn(english, k), k).toBe(true);
    }
  });
});

describe("the name shown while placing a file", () => {
  it("is the file's name without its folders and extension", () => {
    expect(fileLabel("/data/Warehouse/models/abc123/bathroom-vanity--double.sketchcraft")).toBe("bathroom vanity double");
    expect(fileLabel("C:\\Users\\me\\Library\\Park_bench.skp")).toBe("Park bench");
    expect(fileLabel("")).toBe("");
  });
});
