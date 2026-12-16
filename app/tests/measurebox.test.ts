// The Value box's reading, kept outside the app's state
import { describe, expect, it } from "vitest";
import { reading, setReading, subscribeReading } from "../src/measurebox";

describe("the Value box's reading", () => {
  it("tells who listens when it changes, and only then", () => {
    let told = 0;
    const stop = subscribeReading(() => told++);
    setReading("Distance", "1 m");
    setReading("Distance", "1 m");
    expect([told, reading().label, reading().value]).toEqual([1, "Distance", "1 m"]);
    stop();
    setReading("", "");
    expect(told).toBe(1);
  });
});
