import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
// @ts-expect-error plain .mjs from the warehouse (no types)
import { fingerprint, loadCommunity, readSubmission } from "../../warehouse/lib/community.mjs";

// The models people shared (#298) are read again by the warehouse build before they are listed with their names.
const roots: string[] = [];
afterEach(() => roots.splice(0).forEach((r) => fs.rmSync(r, { recursive: true, force: true })));
const CONSENT = "I made this model myself, or I have the right to share it. I put it in the public domain (CC0 1.0).";
const MODEL = '{"version":1}';
function folder(id: string, over: Record<string, unknown> = {}, text = MODEL) {
  const root = roots[0] ?? (roots.push(fs.mkdtempSync(path.join(os.tmpdir(), "community-"))), roots[0]);
  const dir = path.join(root, id);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, "model.sketchcraft"), text);
  const sha256 = fingerprint(text);
  fs.writeFileSync(path.join(dir, "submission.json"), JSON.stringify({ version: 1, title: "Table die", by: "Jason Sutter", description: "A die.", license: "CC0-1.0", consent: CONSENT, sha256, ...over }));
  return root;
}

describe("shared models for the warehouse", () => {
  it("reads a whole submission with its builder's name", () => {
    const root = folder("table-die-7dd14a55");
    expect(loadCommunity(root)).toEqual([{ id: "table-die-7dd14a55", title: "Table die", by: "Jason Sutter", description: "A die.", text: MODEL }]);
  });
  it("refuses a file changed after it was shared, and other licences", () => {
    const root = folder("a", { sha256: "0".repeat(64) });
    folder("b", { license: "MIT" });
    const [a, b] = loadCommunity(root);
    expect(a.problems).toContain("the model doesn't match its fingerprint");
    expect(b.problems).toContain("the license isn't CC0-1.0");
  });
  it("refuses hidden characters in a name, a missing name and long text", () => {
    const root = folder("a", { by: "Jason‮ Sutter" });
    folder("b", { by: "" });
    folder("c", { title: "t".repeat(81) });
    const [a, b, c] = loadCommunity(root);
    expect(a.problems).toContain("no usable name to credit");
    expect(b.problems).toContain("no usable name to credit");
    expect(c.problems).toContain("no usable title");
  });
  it("refuses links, other files and folder names that aren't plain", () => {
    const root = folder("a");
    fs.rmSync(path.join(root, "a", "model.sketchcraft"), { recursive: false, force: true });
    fs.symlinkSync("/etc/hosts", path.join(root, "a", "model.sketchcraft"));
    folder("b");
    fs.writeFileSync(path.join(root, "b", "run.sh"), "x");
    expect(loadCommunity(root)[0].problems[0]).toMatch(/is a link/);
    expect(loadCommunity(root)[1].problems).toContain("other files in it: run.sh");
    expect(readSubmission(root, "../etc").problems).toEqual(["the folder's name isn't a plain id"]);
  });
  it("a stray file where a folder belongs is left out, and the rest stand", () => {
    const root = folder("a");
    fs.writeFileSync(path.join(root, "abc"), "x");
    const [a, abc] = loadCommunity(root);
    expect(a.problems).toBeUndefined();
    expect(abc.problems[0]).toMatch(/couldn't be read/);
  });
  it("the real folder's submissions are all whole", () => {
    for (const s of loadCommunity()) expect(s.problems, s.id).toBeUndefined();
  });
});
