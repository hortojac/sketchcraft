// The sums behind moving tool sets and panels (#627): what is kept, where a drop goes, and the grid that makes room.
import { describe, expect, it } from "vitest";
import { cleanStore, columns, docked, isMoved, moved, NOWHERE, reachable, slot, split, target, tracks, type Unit } from "../src/arrange";

const set = (id: string): Unit => ({ kind: "set", id });
const left: Unit = { kind: "panel", id: "left", home: "left" };
const GROUPS = [["select"], ["line", "arc"], ["push"], ["move", "rotate"]];

describe("moving tool sets and panels", () => {
  it("leaves an untouched layout exactly as it is", () => {
    const s = split(GROUPS, ["plugin:a:b"], NOWHERE);
    expect(s).toEqual({ bar: GROUPS, plugins: ["plugin:a:b"], sets: [] });
    expect(isMoved(NOWHERE)).toBe(false);
  });

  it("takes a set off the bar and puts it back", () => {
    const a = moved(NOWHERE, set("line"), { at: "left", n: 0 });
    const s = split(GROUPS, [], a);
    expect(s.bar).toEqual([["select"], ["push"], ["move", "rotate"]]);
    expect(s.sets).toEqual([{ id: "line", tools: ["line", "arc"], place: { at: "left", n: 0 } }]);
    expect(moved(a, set("line"), null)).toEqual(NOWHERE);
    expect(NOWHERE.sets).toEqual({});
  });

  it("a set whose tools were taken off in Customize isn't drawn, and the plugins' buttons are a set too", () => {
    const a = moved(moved(NOWHERE, set("walls"), { at: "left", n: 0 }), set("plugins"), { at: "top", n: 0 });
    const s = split(GROUPS, ["plugin:a:b"], a);
    expect(s.sets.map((x) => x.id)).toEqual(["plugins"]);
    expect(s.plugins).toEqual([]);
    expect(s.bar).toEqual(GROUPS);
  });

  it("keeps docked sets in the order they are put in", () => {
    let a = moved(NOWHERE, set("line"), { at: "left", n: 0 });
    a = moved(a, set("push"), { at: "left", n: 99 });
    a = moved(a, set("move"), { at: "left", n: 1 });
    const order = () => docked(split(GROUPS, [], a).sets, "left").map((s) => s.id);
    expect(order()).toEqual(["line", "move", "push"]);
    a = moved(a, set("push"), { at: "left", n: 0 });
    expect(order()).toEqual(["push", "line", "move"]);
    a = moved(a, set("line"), { at: "float", x: 5, y: 6 });
    expect(order()).toEqual(["push", "move"]);
  });

  it("a panel docked at its own side is simply not moved", () => {
    const a = moved(NOWHERE, left, { at: "right", n: 0 });
    expect(a.panels).toEqual({ left: { at: "right", n: 0 } });
    expect(isMoved(moved(a, left, { at: "left", n: 0 }))).toBe(false);
    // the Vertical layout has that panel on the right: there, left is the move
    const v: Unit = { kind: "panel", id: "left", home: "right" };
    expect(moved(NOWHERE, v, { at: "left", n: 0 }).panels).toEqual({ left: { at: "left", n: 0 } });
    expect(isMoved(moved(NOWHERE, v, { at: "right", n: 0 }))).toBe(false);
  });

  it("says where a drop goes", () => {
    const area = { left: 100, top: 50, right: 1100, bottom: 850 };
    const bar = { left: 400, top: 790, right: 800, bottom: 840 };
    const all = ["left", "right", "top", "bottom"] as const;
    expect(target(600, 400, area, all, bar)).toBe("float");
    expect(target(110, 400, area, all, bar)).toBe("left");
    expect(target(80, 400, area, all, bar)).toBe("left"); // just past it
    expect(target(1090, 400, area, all, bar)).toBe("right");
    expect(target(600, 60, area, all, bar)).toBe("top");
    expect(target(300, 845, area, all, bar)).toBe("bottom");
    expect(target(600, 820, area, all, bar)).toBe("home"); // the bar wins over the edge it is at
    expect(target(120, 52, area, all, bar)).toBe("top"); // a corner: the nearer
    expect(target(600, 60, area, ["left", "right"], null)).toBe("float"); // a panel doesn't go there
    expect(target(110, 400, area, [], null)).toBe("float"); // nothing to dock at
    expect(target(5, 400, area, all, null)).toBe("float"); // far outside
  });

  it("finds the slot among what is docked", () => {
    const mids = [{ x: 10, y: 100 }, { x: 10, y: 300 }];
    expect([50, 200, 400].map((y) => slot(0, y, "left", mids))).toEqual([0, 1, 2]);
    expect(slot(5, 0, "top", [{ x: 10, y: 0 }])).toBe(0);
    expect(slot(5, 0, "top", [])).toBe(0);
  });

  it("uses as few columns as the height allows", () => {
    expect(columns([Array(10).fill("a")], 400, 35, 14)).toBe(1);
    expect(columns([Array(10).fill("a")], 200, 35, 14)).toBe(2);
    expect(columns([Array(100).fill("a")], 100, 35, 14)).toBe(6);
  });

  it("gives every panel and dock a track of its own", () => {
    const panels = [
      { id: "left" as const, home: "left" as const, width: "248px", shown: true },
      { id: "right" as const, home: "right" as const, width: "272px", shown: true },
    ];
    expect(tracks(panels, NOWHERE, "52px")).toEqual({ columns: "248px 0 auto minmax(0, 1fr) auto 0 272px", rows: "52px auto minmax(0, 1fr) auto", left: 1, right: 7 });
    const both = tracks(panels, moved(NOWHERE, left, { at: "right", n: 0 }), "52px");
    expect([both.columns, both.left]).toEqual(["0 0 auto minmax(0, 1fr) auto 248px 272px", 6]);
    const floating = tracks(panels, moved(NOWHERE, left, { at: "float", x: 1, y: 1 }), "52px");
    expect(floating.columns).toBe("0 0 auto minmax(0, 1fr) auto 0 272px");
    expect(tracks([{ ...panels[0], shown: false }, panels[1]], NOWHERE, "52px").columns).toMatch(/^0 0 /);
  });

  it("keeps floating things in reach", () => {
    expect(reachable(5000, -20, 1400, 900)).toEqual({ x: 1340, y: 0 });
  });

  it("reads back only what is well formed", () => {
    expect(cleanStore(null)).toEqual({ locked: false, at: {} });
    expect(cleanStore("x")).toEqual({ locked: false, at: {} });
    const s = cleanStore({
      locked: true,
      at: {
        "floating/model": { sets: { line: { at: "left", n: 1 }, push: { at: "nowhere" }, move: { at: "float", x: "1", y: 2 }, rect: { at: "float", x: 3, y: 4 } }, panels: { left: { at: "top", n: 0 }, right: { at: "float", x: 1, y: 2, w: 300, h: 400 } } },
        "web/model": { sets: {}, panels: {} },
        bad: 7,
      },
    });
    expect(s).toEqual({ locked: true, at: { "floating/model": { sets: { line: { at: "left", n: 1 }, rect: { at: "float", x: 3, y: 4 } }, panels: { right: { at: "float", x: 1, y: 2, w: 300, h: 400 } } } } });
  });
});
