// A guide and dimensions are never picked at once, so Delete takes the kind that is shown picked (#732, #445)
import { expect, it } from "vitest";
import { pickDimension, pickDimensions, pickedDimensions, selectionChanged } from "../src/dimsel";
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

it("dimensions stay picked only beside the selection the rubber-band made with them", () => {
  const boxed = { groups: [1] };
  pickDimensions([4], boxed);
  selectionChanged(boxed, false);
  expect(pickedDimensions()).toEqual([4]);
  // another selection (the Outliner, Select All, an agent, Undo): they are let go
  selectionChanged({ groups: [2] }, false);
  expect(pickedDimensions()).toEqual([]);
  // a dimension clicked alone survives the selection being cleared
  pickDimension(9);
  selectionChanged({}, true);
  expect(pickedDimensions()).toEqual([9]);
  // but not a selection made afterwards
  selectionChanged({ groups: [3] }, false);
  expect(pickedDimensions()).toEqual([]);
});
