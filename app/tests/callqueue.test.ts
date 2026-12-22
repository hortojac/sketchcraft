import { describe, expect, it } from "vitest";
import fs from "node:fs";
import path from "node:path";
import { callQueue, oneAtATime, waitForPass } from "../src/callqueue";

const never = () => new Promise<never>(() => {});

describe("callQueue", () => {
  it("runs calls one after another, in the order asked, even when one fails", async () => {
    const q = callQueue();
    const log: string[] = [];
    const a = q.inOrder(async () => (await new Promise((r) => setTimeout(r, 20)), log.push("a")));
    const b = q.inOrder(async () => void log.push("b")).then(() => 0);
    const c = q.inOrder(async () => Promise.reject(new Error("x"))).catch(() => log.push("c fails"));
    const d = q.inOrder(async () => void log.push("d"));
    await Promise.all([a, b, c, d]);
    expect(log).toEqual(["a", "b", "c fails", "d"]);
    expect(q.waiting).toBe(0);
  });
});

describe("oneAtATime (#551: the 700 ms model poll)", () => {
  it("does not start another while the last one has no answer yet", async () => {
    let started = 0;
    const poll = oneAtATime(() => (started++, never()));
    void poll();
    for (let i = 0; i < 50; i++) await poll(); // fifty more ticks: all skipped
    expect(started).toBe(1);
  });
  it("asks again after an answer, and after a failure", async () => {
    let n = 0;
    const poll = oneAtATime(async () => {
      if (++n === 2) throw new Error("engine said no");
      return n === 3;
    });
    expect(await poll()).toBe(false);
    await expect(poll()).rejects.toThrow();
    expect(await poll()).toBe(true);
  });
});

describe("the desktop poll stays out of the commands' line", () => {
  it("engine.ts asks `sync` directly, so a slow answer cannot hold up a click", () => {
    const src = fs.readFileSync(path.resolve(__dirname, "../src/engine.ts"), "utf8");
    expect(src).toMatch(/export const sync = \(\) => \(inTauri \? invoke<boolean>\("sync"\)/);
    expect(src).not.toMatch(/inOrder\(\(\) => invoke<boolean>\("sync"\)\)/);
  });
  it("a hung poll in the commands' line would block a click for good; a command still goes through behind a hung poll when it is not in the line", async () => {
    const q = callQueue();
    void q.inOrder(never); // what the old code did with a poll that never answered
    let clicked = false;
    void q.inOrder(async () => void (clicked = true));
    await new Promise((r) => setTimeout(r, 30));
    expect(clicked).toBe(false); // the old behaviour: dead clicks
    const free = callQueue();
    let clicked2 = false;
    void never(); // the poll runs outside `free`
    await free.inOrder(async () => void (clicked2 = true));
    expect(clicked2).toBe(true);
  });
});

describe("Stop during a progressive render", () => {
  it("releases the panel before the previous command replies and skips the cancelled pass", async () => {
    const queue = callQueue();
    const stop = new AbortController();
    let release!: () => void;
    const held = new Promise<void>((done) => { release = done; });
    void queue.inOrder(() => held);
    let started = false;
    const pending = waitForPass(stop.signal, queue.inOrder, async () => (started = true));
    stop.abort();
    expect(await pending).toBeUndefined();
    release();
    await queue.inOrder(async () => {});
    expect(started).toBe(false);
  });

  it("ignores late results without letting another command overtake native work", async () => {
    const queue = callQueue();
    const stop = new AbortController();
    let release!: () => void;
    const held = new Promise<void>((done) => { release = done; });
    const pending = waitForPass(stop.signal, queue.inOrder, async () => {
      stop.abort();
      await held;
      return "late image";
    });
    let next = false;
    const after = queue.inOrder(async () => (next = true));
    expect(await pending).toBeUndefined();
    expect(next).toBe(false);
    release();
    expect(await after).toBe(true);
  });
});
