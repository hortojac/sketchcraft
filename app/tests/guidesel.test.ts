// A guide and dimensions are never picked at once, so Delete takes the kind that is shown picked (#732, #445)
import { expect, it } from "vitest";
import { pickDimension, pickDimensions, pickedDimensions } from "../src/dimsel";
import { pickGuide, pickedGuide } from "../src/guidesel";

it("picking a guide lets go of dimensions, and the other way round", () => {
  pickDimensions([4, 5]);
  pickGuide(7);
  expect([pickedDimensions(), pickedGuide()]).toEqual([[], 7]);
  pickDimensions([4, 5]);
  expect([pickedDimensions(), pickedGuide()]).toEqual([[4, 5], null]);
  pickGuide(null);
  expect(pickedDimensions()).toEqual([4, 5]);
  pickDimension(null);
  expect(pickedDimensions()).toEqual([]);
});
