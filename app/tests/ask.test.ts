// Enter in a question with buttons (ask.tsx): the first, safe answer, unless the person moved the focus to another button.
import { describe, expect, it } from "vitest";
import { enterTakesFirst } from "../src/ask";

const inQuestion = (tagName: string) => ({ tagName, closest: (sel: string) => (sel === ".sheet.ask" ? {} : null) });
const elsewhere = (tagName: string) => ({ tagName, closest: () => null });

describe("Enter in a question with buttons", () => {
  it("takes the first answer when nothing in particular has the focus", () => {
    expect(enterTakesFirst(null)).toBe(true);
    expect(enterTakesFirst({ tagName: "BODY", closest: () => null })).toBe(true);
    // a button outside the question (the menu that opened it) doesn't get the key either
    expect(enterTakesFirst(elsewhere("BUTTON"))).toBe(true);
  });

  it("leaves the key to a button of the question that has the focus", () => {
    expect(enterTakesFirst(inQuestion("BUTTON"))).toBe(false);
    expect(enterTakesFirst(inQuestion("DIV"))).toBe(true);
  });
});
