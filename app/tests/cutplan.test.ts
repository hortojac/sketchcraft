// Tools > Cut plan: the stock form's numbers, the command it sends, and the shapes of the cutting diagram.
import { expect, it } from "vitest";
import { bandOf, boardDiagram, formFromStock, linesByStock, lengthText, lengthWords, money, parsePrice, planCommand, sheetDiagram, stockCommand, stockTitle, stockUnits, toggleEdge, type BoardPlan, type Line, type SheetPlan, type Stock } from "../src/cutplan";
import { buildMenuActions } from "../src/menuactions";
import { MENUS } from "../src/menumodel";
import { EMPTY } from "../src/selection";

const STOCK: Stock = {
  kerf: 0.003,
  trim: 0,
  sheet: [2.44, 1.22],
  board_lengths: [2.44],
  lengths_by_size: {},
  currency: "$",
  materials: { "Birch ply": { grain: false, sheet_price: 60, board_price: 0, board_foot_price: 0 } },
};

/** What a material nobody has said more about sends. */
const PLAIN = { kind: "auto", over: [0, 0, 0], sheets: [], leftovers: [], density: 0, waste: 0 };

it("asks for the picked groups and components, or every part", () => {
  expect(planCommand(EMPTY)).toEqual({ cmd: "cut_plan" });
  expect(planCommand({ ...EMPTY, groups: [3], instances: [9], faces: [1] })).toEqual({ cmd: "cut_plan", ids: [3, 9] });
});

it("types lengths in millimetres, or inches for an imperial model", () => {
  expect(stockUnits("m")).toBe("mm");
  expect(stockUnits("mm")).toBe("mm");
  expect(stockUnits("ft")).toBe("in");
  expect(stockUnits("in")).toBe("in");
  expect(lengthText(2.44, "mm")).toBe("2440");
  expect(lengthText(2.4384, "in")).toBe("96");
  expect(lengthWords(0.018, "mm")).toBe("18 mm");
  expect(lengthWords(1.2192, "in")).toBe('48"');
  expect(money("$", 60)).toBe("$60.00");
});

it("shows the stock as a form and sends the form back as cut_stock", () => {
  const form = formFromStock(STOCK, "mm", ["Birch ply", "Maple"]);
  expect(form.sheet).toBe("2440 × 1220");
  expect(form.kerf).toBe("3");
  expect(Object.keys(form.materials)).toEqual(["Birch ply", "Maple"]);
  expect(form.materials["Birch ply"].sheetPrice).toBe("60");
  expect(form.materials["Maple"].sheetPrice).toBe("");
  form.materials["Maple"].boardFootPrice = "$9.5";
  form.materials["Maple"].grain = true;
  const made = stockCommand(form, "mm");
  expect(made).toEqual({
    cmd: {
      cmd: "cut_stock",
      kerf: 0.003,
      trim: 0,
      sheet: [2.44, 1.22],
      board_lengths: [2.44],
      currency: "$",
      materials: {
        "Birch ply": { sheet_price: 60, board_price: 0, board_foot_price: 0, grain: false, ...PLAIN },
        Maple: { sheet_price: 0, board_price: 0, board_foot_price: 9.5, grain: true, ...PLAIN },
      },
      bands: {},
    },
  });
  // inches
  const inch = formFromStock({ ...STOCK, board_lengths: [2.4384, 3.048] }, "in", []);
  expect(inch.boardLengths).toBe("96, 120");
  const sent = stockCommand(inch, "in") as { cmd: { board_lengths: number[] } };
  expect(sent.cmd.board_lengths[0]).toBeCloseTo(2.4384, 6);
  expect(sent.cmd.board_lengths[1]).toBeCloseTo(3.048, 6);
});

it("refuses what is not a length or a price, and says which", () => {
  const ok = formFromStock(STOCK, "mm", []);
  expect(stockCommand({ ...ok, kerf: "wide" }, "mm")).toEqual({ error: "kerf" });
  expect(stockCommand({ ...ok, kerf: "-2" }, "mm")).toEqual({ error: "kerf" });
  expect(stockCommand({ ...ok, trim: "x" }, "mm")).toEqual({ error: "trim" });
  expect(stockCommand({ ...ok, sheet: "2440" }, "mm")).toEqual({ error: "sheet" });
  expect(stockCommand({ ...ok, sheet: "2440 x 0" }, "mm")).toEqual({ error: "sheet" });
  expect(stockCommand({ ...ok, boardLengths: "" }, "mm")).toEqual({ error: "boards" });
  expect(stockCommand({ ...ok, materials: { A: { ...formFromStock(STOCK, "mm", ["A"]).materials.A, sheetPrice: "free" } } }, "mm")).toEqual({ error: "price" });
  // an empty kerf or trim is none
  expect((stockCommand({ ...ok, trim: "" }, "mm") as { cmd: { trim: number } }).cmd.trim).toBe(0);
  expect(parsePrice("")).toBe(0);
  expect(parsePrice("€12.5")).toBe(12.5);
  expect(parsePrice("1,5")).toBeNaN();
});

const SHEET: SheetPlan = {
  index: 1,
  material: "Birch ply",
  thickness: 0.018,
  size: [2.44, 1.22],
  grain: false,
  waste_pct: 40,
  parts: [
    { number: 1, id: 5, name: "Side", x: 0, y: 0, w: 0.72, h: 0.56, rotated: false },
    { number: 2, id: 6, name: "Shelf", x: 0.723, y: 0, w: 0.56, h: 0.3, rotated: true },
  ],
};

it("draws a sheet to scale inside the picture", () => {
  const d = sheetDiagram(SHEET, 724, "mm");
  // 724 wide with 4 px of border each side: 716 px for 2.44 m
  const k = 716 / 2.44;
  expect(d.width).toBe(724);
  expect(d.stock.w).toBeCloseTo(2.44 * k, 6);
  expect(d.height).toBeCloseTo(1.22 * k + 8, 6);
  expect(d.shapes).toHaveLength(2);
  expect(d.shapes[0]).toMatchObject({ number: 1, name: "Side", size: "720 mm × 560 mm", tint: 0 });
  expect(d.shapes[1].x).toBeCloseTo(4 + 0.723 * k, 6);
  // every part stays inside the sheet
  for (const s of d.shapes) expect(s.x + s.w).toBeLessThanOrEqual(d.stock.x + d.stock.w + 1e-9);
});

it("draws a board as a bar with its parts end to end", () => {
  const b: BoardPlan = { index: 2, material: "Maple", stock: "1×2", length: 2.44, cross: [0.019, 0.038], waste_pct: 10, board_feet: 1.33, parts: [{ number: 4, id: 1, name: "Stile", x: 0, length: 0.72 }, { number: 5, id: 2, name: "Rail", x: 0.723, length: 0.52 }] };
  const d = boardDiagram(b, 724, "in");
  expect(d.height).toBe(44);
  expect(d.shapes.map((s) => s.size)).toEqual(['28.375"', '20.5"']);
  expect(d.shapes[1].x).toBeGreaterThan(d.shapes[0].x + d.shapes[0].w);
});

it("names sheets and boards in a list", () => {
  const t = (id: string) => ({ "cut.sheet": "Sheet", "cut.board": "Board", "cut.noMaterial": "No material" })[id] ?? id;
  expect(stockTitle("sheet", 2, 5, "Birch ply", t)).toBe("Sheet 2 / 5 · Birch ply");
  expect(stockTitle("board", 1, 2, "", t, "2×4")).toBe("Board 1 / 2 · No material · 2×4");
});

it("is in the Tools menu and the menu actions", () => {
  const ids: string[] = [];
  const walk = (items: unknown[]) => {
    for (const i of items as { id?: string; items?: unknown[] }[]) {
      if (i.id) ids.push(i.id);
      if (i.items) walk(i.items);
    }
  };
  walk(MENUS as unknown as unknown[]);
  expect(ids).toContain("tools.cutplan");
  expect(typeof buildMenuActions).toBe("function");
});

it("takes other sheet sizes, leftovers, allowances and banding as they are typed, and shows them the same way", () => {
  const form = formFromStock({ ...STOCK, bands: { PVC: { thickness: 0.001, price: 1.5, reduce: true, over: 0.05 }, Oak: { thickness: 0.02, price: 0, reduce: false, over: 0.05 } } }, "mm", []);
  expect(form.bands).toEqual([{ name: "PVC", thickness: "1", price: "1.5", reduce: true }, { name: "Oak", thickness: "20", price: "", reduce: false }]);
  const typed = { sizes: "3050 × 1525 × 18 = 92; 1525x1525", leftovers: "800*500*18*2; 600 x 400 x 12", over: "10, 5", density: "650", waste: "", kind: "sheet" as const };
  const sent = { ...form, materials: { "Birch ply": { ...form.materials["Birch ply"], ...typed } }, bands: [form.bands[0]], gone: ["Oak"] };
  const made = stockCommand(sent, "mm") as unknown as { cmd: { materials: Record<string, (typeof STOCK)["materials"][string]>; bands: unknown } };
  expect(made.cmd.materials["Birch ply"]).toMatchObject({ kind: "sheet", over: [0.01, 0.005, 0], density: 650, sheets: [{ size: [3.05, 1.525], thickness: 0.018, price: 92 }, { size: [1.525, 1.525], price: 0 }], leftovers: [{ size: [0.8, 0.5, 0.018], count: 2 }, { size: [0.6, 0.4, 0.012], count: 1 }] });
  expect(made.cmd.bands).toEqual({ Oak: null, PVC: { thickness: 0.001, price: 1.5, reduce: true } });
  const again = formFromStock({ ...STOCK, materials: made.cmd.materials }, "mm", []).materials["Birch ply"];
  expect(again).toMatchObject({ sizes: "3050 × 1525 × 18 = 92; 1525 × 1525", leftovers: "800 × 500 × 18 × 2; 600 × 400 × 12 × 1", over: "10, 5", density: "650", waste: "" });
  // feet and pounds: a price by the foot and a density in lb/ft³ come back as they were typed
  const inch = { ...sent, kerf: "1/8", sheet: "96 x 48", boardLengths: "96", materials: { A: { ...again, sizes: "", leftovers: "30 x 20 x 0.75", over: "1/2", density: "40.5" } } };
  const us = stockCommand(inch, "in") as unknown as typeof made;
  expect(us.cmd.materials.A.leftovers![0].size[2]).toBeCloseTo(0.01905, 9);
  const back = formFromStock({ ...STOCK, materials: us.cmd.materials, bands: { PVC: { ...(us.cmd.bands as Record<string, { thickness: number; price: number; reduce: boolean }>).PVC, over: 0 } } }, "in", []);
  expect([back.materials.A.density, back.materials.A.leftovers, back.materials.A.over, back.bands[0].price]).toEqual(["40.5", "30 × 20 × 0.75 × 1", "0.5", "1.5"]);
});

it("says which of the new fields is wrong", () => {
  const ok = formFromStock({ ...STOCK, bands: { PVC: { thickness: 0.001, price: 0, reduce: true, over: 0 } } }, "mm", []);
  const bad = (patch: object) => stockCommand({ ...ok, materials: { A: { ...ok.materials["Birch ply"], ...patch } } }, "mm");
  expect(bad({ sizes: "3050" })).toEqual({ error: "sizes" });
  expect(bad({ sizes: "3050 x 1525 = 92 = 3" })).toEqual({ error: "sizes" });
  expect(bad({ sizes: "3050 x 1525 = cheap" })).toEqual({ error: "price" });
  expect(bad({ leftovers: "800 x 500" })).toEqual({ error: "leftovers" });
  expect(bad({ leftovers: "800 x 500 x 18 x 1.5" })).toEqual({ error: "leftovers" });
  expect(bad({ over: "1, 2, 3, 4" })).toEqual({ error: "over" });
  expect(bad({ over: "-1" })).toEqual({ error: "over" });
  expect(bad({ density: "heavy" })).toEqual({ error: "number" });
  expect(stockCommand({ ...ok, bands: [{ ...ok.bands[0], thickness: "thin" }] }, "mm")).toEqual({ error: "band" });
});

it("lists parts by material and stock, and bands an edge with the banding in hand", () => {
  const line = (over: Partial<Line>): Line => ({ material: "Ply", kind: "sheet", stock: "18 mm", name: "Shelf", qty: 2, numbers: [1, 2], ids: [5, 6], size: [1, 0.4, 0.018], cut: [1, 0.4, 0.018], edges: [null, null, null, null], turn: null, skip: false, weight: 3, board_feet: 0, ...over });
  const g = linesByStock([line({}), line({ name: "Glass", skip: true }), line({ stock: "12 mm", qty: 1 })]);
  expect(g.map((x) => [x.stock, x.lines.length, x.qty, x.weight])).toEqual([["18 mm", 2, 2, 3], ["12 mm", 1, 1, 3]]);
  expect(toggleEdge([null, "Oak", null, null], 0, "PVC")).toEqual(["PVC", "Oak", null, null]);
  expect(toggleEdge(["PVC", "Oak", null, null], 0, "PVC")).toEqual([null, "Oak", null, null]);
  expect(toggleEdge(["PVC", "Oak", null, null], 1, "PVC")).toEqual(["PVC", "PVC", null, null]);
  expect([bandOf(" New ", "PVC", ["Oak", "PVC"], "Band"), bandOf("", "PVC", ["Oak", "PVC"], "Band"), bandOf("", "gone", ["Oak"], "Band"), bandOf("", "", [], "Band")]).toEqual(["New", "PVC", "Oak", "Band"]);
});
