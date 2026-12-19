// The browser autosave's slot rotation (#817): a bad autosave must never strand the only copy, so copies rotate
// across a few slots and the oldest is the one dropped. placeCopy is pure, so the rotation is tested without IndexedDB.
import { describe, expect, it } from "vitest";
import { AUTOSAVE_SLOTS, placeCopy, type LogEntry } from "../src/autosave";

/** write `count` copies in a row from an empty log, returning the log after each write */
function sequence(count: number, slots = AUTOSAVE_SLOTS): LogEntry[][] {
  let log: LogEntry[] = [];
  const steps: LogEntry[][] = [];
  for (let at = 1; at <= count; at++) {
    log = placeCopy(log, at, slots).log;
    steps.push(log);
  }
  return steps;
}

describe("autosave slot rotation", () => {
  it("fills the free slots in order before reusing any", () => {
    const steps = sequence(AUTOSAVE_SLOTS);
    expect(steps.map((l) => l[l.length - 1].slot)).toEqual([0, 1, 2]);
    // every copy so far is still kept
    expect(steps[AUTOSAVE_SLOTS - 1]).toHaveLength(AUTOSAVE_SLOTS);
  });

  it("once full, reuses the oldest copy's slot and drops the oldest", () => {
    const after = placeCopy(
      [
        { at: 1, slot: 0 },
        { at: 2, slot: 1 },
        { at: 3, slot: 2 },
      ],
      4,
    );
    expect(after.slot).toBe(0); // the slot of the oldest (at 1)
    expect(after.log).toEqual([
      { at: 2, slot: 1 },
      { at: 3, slot: 2 },
      { at: 4, slot: 0 },
    ]);
  });

  it("keeps the last N copies and no more, newest last, over a long run", () => {
    const steps = sequence(20);
    for (const log of steps) {
      expect(log.length).toBeLessThanOrEqual(AUTOSAVE_SLOTS);
      expect(new Set(log.map((e) => e.slot)).size).toBe(log.length); // one entry per slot
      expect([...log].map((e) => e.at)).toEqual([...log].map((e) => e.at).sort((a, b) => a - b)); // oldest first
    }
    const last = steps[steps.length - 1];
    expect(last.map((e) => e.at)).toEqual([18, 19, 20]); // exactly the last three writes survive
  });

  it("a brand-new slot count of one still rotates (degenerate, but safe)", () => {
    const steps = sequence(3, 1);
    expect(steps.every((l) => l.length === 1)).toBe(true);
    expect(steps[steps.length - 1][0].at).toBe(3);
  });
});
