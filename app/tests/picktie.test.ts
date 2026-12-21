// #598: hits at the same depth (a triangle drawn flat on a grouped rectangle) resolve the same way every time.
import { describe, expect, it } from "vitest";
import { edgeHidden, pickAmongTies } from "../src/viewport/picktie";

const rect = (distance: number) => ({ distance, inOpen: false, area: 12 });
const tri = (distance: number) => ({ distance, inOpen: true, area: 1.5 });

describe("pickAmongTies", () => {
  it("takes the open context's face over a grouped one at the same depth, whichever the ray met first", () => {
    expect(pickAmongTies([rect(5), tri(5 + 1e-7)])).toBe(1);
    expect(pickAmongTies([tri(5), rect(5 + 1e-7)])).toBe(0);
  });
  it("takes the smaller face when both are in the same context", () => {
    const big = { distance: 8, inOpen: true, area: 20 };
    const small = { distance: 8 + 1e-6, inOpen: true, area: 2 };
    expect(pickAmongTies([big, small])).toBe(1);
  });
  it("keeps the nearest hit when the next is really behind it", () => {
    expect(pickAmongTies([rect(5), tri(5.01)])).toBe(0);
  });
  it("has nothing to pick from no hits", () => {
    expect(pickAmongTies([])).toBe(-1);
  });
});

// #884: an edge behind a solid face is not pickable (X-Ray off)
describe("edgeHidden", () => {
  it("hides the far edge of a box seen from afar, which the old 2% + 15 cm slack let through", () => {
    expect(edgeHidden(101, 100)).toBe(true);
    expect(edgeHidden(10.5, 9.5)).toBe(true);
  });
  it("keeps an edge on the face that is hit", () => {
    expect(edgeHidden(5, 5)).toBe(false);
    expect(edgeHidden(5 + 1e-6, 5)).toBe(false);
    expect(edgeHidden(5, 6)).toBe(false);
  });
});
