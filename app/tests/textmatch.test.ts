import { describe, expect, it } from "vitest";
import { matches } from "../src/textmatch";

describe("searching names", () => {
  it("finds a name by every typed word, in any order, without accents", () => {
    const name = "KEDE-012 kėdė ąžuolinė.sketchcraft";
    expect(matches(name, "kede azuoline")).toBe(true);
    expect(matches(name, "ąžuolinė KĖDĖ")).toBe(true);
    expect(matches(name, "kede-012")).toBe(true);
    expect(matches(name.normalize("NFD"), "  kėdė  ")).toBe(true);
    expect(matches(name, "kede sofa")).toBe(false);
    expect(matches(name, "")).toBe(true);
    expect(matches(name, "   ")).toBe(true);
  });
});
