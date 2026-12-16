import { describe, expect, it } from "vitest";
import { formatLength, parseLength, parseLengths } from "../src/units";

const INCH = 0.0254;
const close = (a: number, b: number) => expect(a).toBeCloseTo(b, 9);

describe("parseLength", () => {
  it("reads a bare number in the current unit", () => {
    close(parseLength("2.5", "m"), 2.5);
    close(parseLength("250", "cm"), 2.5);
    close(parseLength("2500", "mm"), 2.5);
    close(parseLength("96", "in"), 96 * INCH);
    close(parseLength("8", "ft"), 8 * 12 * INCH);
  });
  it("reads explicit units whatever the current one is", () => {
    close(parseLength("2.5m", "ft"), 2.5);
    close(parseLength("250cm", "m"), 2.5);
    close(parseLength("2500mm", "in"), 2.5);
    close(parseLength('96"', "m"), 96 * INCH);
    close(parseLength("96in", "m"), 96 * INCH);
    close(parseLength("96 inches", "m"), 96 * INCH);
  });
  it("reads feet and inches", () => {
    close(parseLength("8'", "m"), 8 * 12 * INCH);
    close(parseLength("8ft", "m"), 8 * 12 * INCH);
    close(parseLength("10'6\"", "m"), (10 * 12 + 6) * INCH);
    close(parseLength("10' 6 1/2\"", "m"), (10 * 12 + 6.5) * INCH);
    close(parseLength("10ft 6in", "m"), (10 * 12 + 6) * INCH);
    close(parseLength("-3'", "m"), -36 * INCH);
    close(parseLength("-3' 2\"", "m"), -(36 + 2) * INCH);
  });
  it("reads fractions", () => {
    close(parseLength("1/2", "in"), 0.5 * INCH);
    close(parseLength("6 1/2", "in"), 6.5 * INCH);
    close(parseLength("-6 1/2", "in"), -6.5 * INCH);
  });
  it("ignores case and surrounding space", () => {
    close(parseLength("  250CM ", "m"), 2.5);
    close(parseLength("8FT", "m"), 8 * 12 * INCH);
  });
  it("gives NaN for what is not a length", () => {
    for (const bad of ["", "  ", "abc", "5 parsecs", "1/", "--3", "3..4m", "m", "'", "10'x"]) expect(parseLength(bad, "m"), JSON.stringify(bad)).toBeNaN();
  });
  it("falls back to meters for an unknown current unit", () => {
    close(parseLength("3", "furlongs"), 3);
  });
});

describe("parseLengths", () => {
  it("splits on commas and semicolons", () => {
    expect(parseLengths("8,12", "m")).toEqual([8, 12]);
    expect(parseLengths("8; 12", "m")).toEqual([8, 12]);
    expect(parseLengths("4,6", "cm").map((x) => Math.round(x * 1000))).toEqual([40, 60]);
  });
  it("splits on spaces only where a new number follows a unit mark", () => {
    const [a, b] = parseLengths("8' 12'", "m");
    close(a, 96 * INCH);
    close(b, 144 * INCH);
    const [c, d] = parseLengths("10'6\" 12'", "m");
    close(c, 126 * INCH);
    close(d, 144 * INCH);
  });
  // found by the Sprint 0 tests: "10' 6 1/2\"" used to come back as two lengths (10' and 6 1/2")
  it("keeps feet, a space and inches together as one length", () => {
    const [a, ...rest] = parseLengths("10' 6 1/2\"", "m");
    expect(rest).toHaveLength(0);
    close(a, (10 * 12 + 6.5) * INCH);
    // two such lengths, and plain feet pairs, still split into two
    const two = parseLengths("10' 6 1/2\" 12' 3\"", "m");
    expect(two).toHaveLength(2);
    close(two[1], (12 * 12 + 3) * INCH);
    expect(parseLengths("8' 12'", "m")).toHaveLength(2);
    expect(parseLengths("2m 3m", "m")).toEqual([2, 3]);
  });
  it("drops what does not parse", () => {
    expect(parseLengths("8, x, 12", "m")).toEqual([8, 12]);
    expect(parseLengths("", "m")).toEqual([]);
  });
});

describe("a leading or trailing decimal point (#252)", () => {
  it("reads .12 as 0.12", () => {
    expect(parseLength(".12", "m")).toBeCloseTo(0.12);
    expect(parseLength("-.5", "m")).toBeCloseTo(-0.5);
    expect(parseLength("12.", "m")).toBeCloseTo(12);
    expect(parseLength(".5m", "ft")).toBeCloseTo(0.5);
    expect(parseLength('.5"', "m")).toBeCloseTo(0.5 * INCH);
    expect(parseLength(".5'", "m")).toBeCloseTo(6 * INCH);
    expect(parseLength("6 .5", "m")).toBeNaN();
  });
  it("splits lists that start a length with a point", () => {
    expect(parseLengths(".5,.25", "m").map((x) => +x.toFixed(4))).toEqual([0.5, 0.25]);
    expect(parseLengths("2m .5m", "m").map((x) => +x.toFixed(4))).toEqual([2, 0.5]);
  });
});

describe("formatLength", () => {
  it("formats each unit", () => {
    expect(formatLength(2.5, "m")).toBe("2.50 m");
    expect(formatLength(2.5, "cm")).toBe("250.0 cm");
    expect(formatLength(2.5, "mm")).toBe("2500 mm");
    expect(formatLength(96 * INCH, "in")).toBe('96"');
    expect(formatLength((10 * 12 + 6.5) * INCH, "ft")).toBe(`10' 6 1/2"`);
    expect(formatLength(6 * INCH, "ft")).toBe('6"');
    expect(formatLength(12 * INCH, "ft")).toBe(`1' 0"`);
    expect(formatLength(-(10 * 12 + 6) * INCH, "ft")).toBe(`-10' 6"`);
    expect(formatLength(0, "ft")).toBe('0"');
  });
  it("uses meters for an unknown unit", () => {
    expect(formatLength(1, "parsec")).toBe("1.00 m");
  });
  it("rounds to eighths of an inch", () => {
    expect(formatLength(0.3 * INCH, "in")).toBe('1/4"');
    expect(formatLength(1.06 * INCH, "in")).toBe('1"');
  });
  it("parses back what it formats (to the precision it shows)", () => {
    for (const m of [0.0254, 0.3048, 2.4384, 3.2004, 10.668]) {
      const text = formatLength(m, "ft");
      expect(Math.abs(parseLength(text, "ft") - m)).toBeLessThan(INCH / 8 + 1e-9);
    }
  });
});

describe("parseLength on pasted junk", () => {
  it("is not NaN-slow on thousands of spaces", () => {
    for (const n of [300, 5000, 10_000]) {
      const t0 = performance.now();
      expect(parseLength("1'" + " ".repeat(n) + "x", "m")).toBeNaN();
      expect(parseLength("1'" + " ".repeat(n) + "x", "ft")).toBeNaN();
      expect(parseLength("1 ".repeat(n) + "x", "m")).toBeNaN();
      expect(parseLength("1" + " ".repeat(n) + "2/3" + " ".repeat(n) + "x", "m")).toBeNaN();
      expect(performance.now() - t0).toBeLessThan(50);
    }
  });
  it("still reads lengths with odd spacing", () => {
    close(parseLength("10'   6 1/2\"", "m"), (10 * 12 + 6.5) * 0.0254);
    close(parseLength("  2.5   m ", "ft"), 2.5);
    close(parseLength("6   1/2 in", "m"), 6.5 * 0.0254);
  });
});

describe("small lengths (#476)", () => {
  it("reads a decimal under a millimeter", () => {
    close(parseLength("0.8mm", "m"), 0.0008);
    close(parseLength(".8mm", "m"), 0.0008);
    close(parseLength("-0.8 mm", "m"), -0.0008);
    close(parseLength("0.8", "mm"), 0.0008);
    close(parseLength("0.05cm", "m"), 0.0005);
  });
  it("reads a decimal comma but keeps comma-separated lists", () => {
    expect(parseLengths("0,8", "mm")[0]).toBeCloseTo(0.0008, 9);
    expect(parseLengths("0,8mm", "m")[0]).toBeCloseTo(0.0008, 9);
    expect(parseLengths("-0,8", "mm")[0]).toBeCloseTo(-0.0008, 9);
    expect(parseLengths("2,5m", "m")).toEqual([2, 5]);
    expect(parseLengths(",8mm", "m")[0]).toBeCloseTo(0.0008, 9);
    expect(parseLengths("8,12", "m")).toEqual([8, 12]);
    expect(parseLengths("8m,12m", "m")).toEqual([8, 12]);
    expect(parseLengths("1.5,0.8mm", "m")).toHaveLength(2);
  });
  it("stays quick on a very long value", () => {
    const t0 = performance.now();
    expect(parseLengths("1,5" + " ".repeat(100000) + "x", "m")).toEqual([]);
    expect(parseLengths("1,5" + " ".repeat(150) + "x", "m").length).toBeLessThan(3);
    expect(performance.now() - t0).toBeLessThan(50);
  });
  it("shows a fraction of a millimeter and keeps whole labels as they were", () => {
    expect(formatLength(0.0008, "mm")).toBe("0.8 mm");
    expect(formatLength(0.00125, "mm")).toBe("1.25 mm");
    expect(formatLength(0.005, "mm")).toBe("5 mm");
    expect(formatLength(0.5, "mm")).toBe("500 mm");
    expect(formatLength(0, "mm")).toBe("0 mm");
    expect(formatLength(0.0008, "cm")).toBe("0.08 cm");
    expect(formatLength(0.25, "cm")).toBe("25.0 cm");
    expect(formatLength(0.0008, "m")).toBe("0.0008 m");
    expect(formatLength(2.5, "m")).toBe("2.50 m");
    expect(formatLength(0, "m")).toBe("0.00 m");
  });
});

describe("read and worded by the shared Rust (#729)", () => {
  it("reads a fraction over ten as that fraction", () => {
    // 15/16" used to come out as 1 5/16"
    close(parseLength('15/16"', "m"), (15 / 16) * INCH);
    close(parseLength("11/16", "in"), (11 / 16) * INCH);
    close(parseLength("2 15/16", "in"), (2 + 15 / 16) * INCH);
    close(parseLength("-1/2", "in"), -0.5 * INCH);
    expect(parseLength("1/0", "in")).toBeNaN();
  });
  it("keeps ft and in together in a list, as it does ' and \"", () => {
    expect(parseLengths("10ft 6in", "m")).toHaveLength(1);
    close(parseLengths("10ft 6in", "m")[0], 126 * INCH);
    expect(parseLengths("10ft 6ft", "m")).toHaveLength(2);
  });
  it("reads the marks a Mac or a phone makes of ' and \", and spaces that don't break", () => {
    close(parseLength("10’ 6”", "m"), 126 * INCH);
    close(parseLength("10′6″", "m"), 126 * INCH);
    close(parseLength("2.5 m", "ft"), 2.5);
    expect(parseLength("２m", "m")).toBeNaN();
  });
  it("rounds halves as before, at any size", () => {
    expect(formatLength(1.005, "m")).toBe((1.005).toFixed(2) + " m");
    expect(formatLength(-0.125, "m")).toBe("-0.13 m");
    expect(formatLength(1234567.891, "m")).toBe("1234567.89 m");
    expect(formatLength(NaN, "m")).toBe("NaN m");
  });
});
