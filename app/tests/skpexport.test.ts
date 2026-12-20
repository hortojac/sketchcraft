import { describe, expect, it } from "vitest";
import { translate } from "../src/locale";
import { LANGUAGE_IDS } from "../src/languages";
import { skpWarning } from "../src/skpexport";

const pt = (key: string) => translate("pt", key);
const compatible = { geometry: {}, changed: {}, omitted: {} };

describe("SKP copy warning", () => {
  it("skips confirmation for a compatible file", () => {
    expect(skpWarning(compatible, pt)).toBe("");
    expect(skpWarning({ ...compatible, omitted: { scenes: 0 } }, pt)).toBe("");
  });

  it("lists only affected features and recommends keeping the native project", () => {
    const text = skpWarning({ geometry: { stairs: 2 }, changed: { uv: 1 }, omitted: { sceneStyles: 3 } }, pt);
    expect(text).toContain(pt("build.stairs") + " × 2");
    expect(text).toContain(pt("skp.uv") + " × 1");
    expect(text).toContain(pt("wsstrip.scenes") + " · " + pt("classictray.styles") + " × 3");
    expect(text).not.toContain(pt("vp.m.dimensions"));
    expect(text).toContain(".sketchcraft");
    expect(pt("skp.native")).toContain("recomendado");
  });

  it("translates every section and never suppresses an absent report", () => {
    for (const lang of LANGUAGE_IDS) {
      const tr = (key: string) => translate(lang, key);
      expect(skpWarning(undefined, tr)).toContain(".sketchcraft");
      const text = skpWarning({ geometry: { wall: 1 }, changed: {}, omitted: { guides: 2 } }, tr);
      expect(text).not.toContain("skp.");
      expect(text).not.toContain(tr("skp.changed"));
    }
  });
});
