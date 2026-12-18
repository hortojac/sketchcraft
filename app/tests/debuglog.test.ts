import { beforeEach, describe, expect, it, vi } from "vitest";
import { codeReader } from "../src/debug/code";
import { clean, clearDebug, commands, followCommand, problem, problems, Ring, startDebugLog, waiting } from "../src/debug/log";
import { report } from "../src/debug/report";

const about = { version: "1.2.3", platform: "test", language: "en", window: "1 x 1", graphics: "none", model: "none" };
beforeEach(clearDebug);

describe("what the debugger remembers", () => {
  it("never grows past its limits, in entries or in characters, and drops the oldest", () => {
    const r = new Ring(10, 1000);
    const e = (text: string) => ({ at: 0, last: 0, count: 1, severity: "info" as const, subsystem: "app" as const, text });
    for (let i = 0; i < 50; i++) r.push(e(`n${i}`));
    expect(r.list.map((x) => x.text)).toEqual(Array.from({ length: r.list.length }, (_, i) => `n${50 - r.list.length + i}`));
    expect(r.list.length).toBeLessThanOrEqual(10);
    expect(r.dropped + r.list.length).toBe(50);
    for (let i = 0; i < 50; i++) r.push(e("x".repeat(400)));
    expect(r.list.length).toBe(2);
  });

  it("follows a command to its answer: id, time, how many things it carried, never what they were", async () => {
    const points = Array.from({ length: 5000 }, () => [1.2345, 2, 3]);
    let answer!: (r: { ok: boolean; error?: string }) => void;
    const given = new Promise<{ ok: boolean; error?: string }>((r) => (answer = r));
    const got = followCommand({ cmd: "line", points }, given);
    expect(got).toBe(given);
    expect([...waiting.values()].map((w) => w.name)).toEqual(["line"]);
    answer({ ok: true });
    await got;
    await Promise.resolve();
    expect(waiting.size).toBe(0);
    expect(commands.list[0]).toMatchObject({ text: "line", items: 5000, severity: "info", subsystem: "engine" });
    expect(commands.list[0].ms).toBeGreaterThanOrEqual(0);
    expect(JSON.stringify(commands.list)).not.toContain("1.2345");
    expect(problems.list).toEqual([]);
  });

  it("keeps a failed command's problem with what ran before it, however many commands follow", async () => {
    await followCommand({ cmd: "rect" }, Promise.resolve({ ok: true }));
    await followCommand({ cmd: "pushpull" }, Promise.resolve({ ok: false, error: "no face 7" }), "Wall maker");
    await followCommand({ cmd: "fillet" }, Promise.reject(new Error("engine gone"))).catch(() => {});
    for (let i = 0; i < 3000; i++) await followCommand({ cmd: "info" }, Promise.resolve({ ok: true }));
    await Promise.resolve();
    expect(commands.list.length).toBeLessThanOrEqual(1000);
    expect(problems.list.map((p) => [p.subsystem, p.text])).toEqual([["plugin", "pushpull (Wall maker): no face 7"], ["engine", "fillet: engine gone"]]);
    expect(problems.list[0].before!.some((b) => b.includes("rect"))).toBe(true);
    const id = problems.list[0].command;
    expect(id).toBeGreaterThan(0);
  });

  it("makes one entry of the same error over and over, and of an error and the message that shows it", async () => {
    for (let i = 0; i < 500; i++) problem("error", "window", "cannot draw");
    expect(problems.list.map((p) => [p.text, p.count])).toEqual([["cannot draw", 500]]);
    await followCommand({ cmd: "weld" }, Promise.resolve({ ok: false, error: "pick two lines" }));
    await Promise.resolve();
    problem("warning", "app", "pick two lines");
    expect(problems.list.length).toBe(2);
    expect(problems.list[1].count).toBe(1);
  });

  it("notes the window's errors and the console's, and the console still works", () => {
    const real = { error: vi.fn(), warn: vi.fn() };
    const w = Object.assign(new EventTarget(), { console: { ...real } });
    startDebugLog(w as never);
    w.console.error("broke", { secret: "model" });
    w.console.warn("careful");
    w.dispatchEvent(Object.assign(new Event("error"), { error: new Error("boom"), message: "boom" }));
    w.dispatchEvent(Object.assign(new Event("unhandledrejection"), { reason: "lost" }));
    expect(real.error).toHaveBeenCalledWith("broke", { secret: "model" });
    expect(real.warn).toHaveBeenCalledOnce();
    expect(problems.list.map((p) => [p.severity, p.text.split("\n")[0]])).toEqual([["error", "broke [Object]"], ["warning", "careful"], ["error", "Error: boom"], ["error", "lost"]]);
  });
});

describe("what it leaves out", () => {
  it("takes out file paths and email addresses, and keeps the kind of file", () => {
    for (const [raw, want] of [
      ["can't open /Users/pat/My House/plan B.skp: not found", "can't open ‹file.skp›: not found"],
      ['can\'t read "/Volumes/Work, 2026/a.sketchcraft" (denied)', 'can\'t read "‹file.sketchcraft›" (denied)'],
      ["C:\\Users\\Pat Doe\\house.dxf: no entities", "‹file.dxf›: no entities"],
      ["open D:/Jobs/x.obj", "open ‹file.obj›"],
      ["\\\\server\\share\\x.png", "‹file.png›"],
      ["file:///home/pat/x.ply", "‹file.ply›"],
      ["~/Desktop/x.gif", "‹file.gif›"],
      ["write to pat@example.com", "write to ‹email›"],
      ["Opened Smith (divorce) ….layout: 1 page in the Layout workspace", "Opened ‹file.layout›: 1 page in the Layout workspace"],
      ["can't open /Users/jason/House (Smith family).sketchcraft", "can't open ‹file.sketchcraft›"],
      ["/Users/jason/Bob's house/plan, v2.skp", "‹file.skp›"],
      ["asset://localhost/Users/jason/secret.skp", "‹file.skp›"],
      ["/srv/jason/secret.skp", "‹file.skp›"],
      ["~jason/secret.skp", "‹file.skp›"],
      ["can't write /home/pat/Smith house: no room", "can't write ‹file›"],
      ["copy /Users/pat/Smith House.skp to /Users/pat/ClientJones/notes", "copy ‹file.skp› to ‹file›"],
      ["/Users/pat/a.ts then /Users/pat/Secret Client/b", "‹file.ts› then ‹file›"],
      // made-up keys only: an obvious fake value, and the pattern-shaped ones built from fragments, so nothing in the
      // source looks like a real secret to a scanner
      [`token ${["gho_", "abcdefghijklmnop1234"].join("")}`, "token ‹key›"],
      ["server said: Authorization: Bearer AWSFAKEKEY_as9hdfhas9df89asd7f98", "server said: Authorization: Bearer ‹key›"],
      [`bad token ${["eyJhbGciOi", "eyJzdWIiOiJ", "Qssw5c-x7p"].join(".")}`, "bad token ‹jwt›"],
      ["GET https://api.example.com/v1?api_key=AWSFAKEKEY_as9hdfhas9df89asd7f98&page=2 failed", "GET https://api.example.com/v1?api_key=‹key›&page=2 failed"],
    ])
      expect(clean(raw)).toBe(want);
    expect(clean("    at run (http://127.0.0.1:8098/@fs/Users/pat/app/src/x.ts:3:4)")).not.toContain("pat");
    for (const same of ["1/2 and 3/4", "see https://example.com/a/b", "no face 7 (a:b)"]) expect(clean(same)).toBe(same);
    expect(clean("x".repeat(1e6)).length).toBeLessThan(700);
  });
});

describe("the bug report", () => {
  it("has the problems and the commands, newest first, and fits a GitHub issue", async () => {
    await followCommand({ cmd: "rect" }, Promise.resolve({ ok: true }));
    problem("error", "script", "line 3: ``` no such name");
    const r = report(about);
    expect(r).toContain("SketchCraft 1.2.3");
    expect(r).toMatch(/ERROR script/);
    expect(r).toMatch(/before it: #\d+ rect/);
    expect(r.match(/```/g)!.length % 2).toBe(0);
    for (let i = 0; i < 300; i++) problem("error", "window", `${i} ${"y".repeat(590)}`);
    expect(report(about).length).toBeLessThan(65_536);
  });
});

describe("the code", () => {
  const CODE = ["ArrowUp", "ArrowUp", "ArrowDown", "ArrowDown", "ArrowLeft", "ArrowRight", "ArrowLeft", "ArrowRight", "b", "a"];
  const type = (keys: string[], step = 100) => {
    const read = codeReader();
    return keys.map((k, i) => read(k, i * step));
  };
  it("opens on the whole code and keeps only its B and A from the tools", () => {
    const r = type(CODE);
    expect(r.map((x) => x.done)).toEqual([...Array(9).fill(false), true]);
    expect(r.map((x) => x.mine)).toEqual([...Array(8).fill(false), true, true]);
  });
  it("takes an extra key up first, capital letters, and nothing that is not the code", () => {
    expect(type(["ArrowUp", "ArrowUp", ...CODE]).at(-1)!.done).toBe(true);
    expect(type([...CODE.slice(0, 8), "B", "A"]).at(-1)!.done).toBe(true);
    expect(type(["b", "a"]).some((x) => x.mine || x.done)).toBe(false);
    expect(type([...CODE.slice(0, 8), "a", "b"]).some((x) => x.mine || x.done)).toBe(false);
    expect(type(CODE, 2500).some((x) => x.mine || x.done)).toBe(false);
  });
});
