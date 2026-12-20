import { describe, expect, it } from "vitest";
import path from "node:path";
// @ts-expect-error plain .mjs release tool
import { render } from "../../tools/release/homebrew.mjs";

const templatesDir = path.resolve(__dirname, "../../packaging/homebrew");
const dmg = "a".repeat(64);
const cli = "b".repeat(64);
const args = { templatesDir, tag: "v0.3.24", repo: "jasonsutter87/sketchcraft", dmgSha256: dmg, cliSha256: cli };

describe("Homebrew rendering", () => {
  it("fills the cask with the version, DMG url and sha256", () => {
    const { cask } = render(args);
    expect(cask).toContain('version "0.3.24"');
    expect(cask).toContain(`sha256 "${dmg}"`);
    expect(cask).toContain('url "https://github.com/jasonsutter87/sketchcraft/releases/download/v0.3.24/SketchCraft_0.3.24_universal.dmg"');
    expect(cask).toContain("auto_updates true");
    expect(cask).not.toMatch(/@[A-Z0-9_]+@/);
  });
  it("fills the formula with the CLI zip url and sha256", () => {
    const { formula } = render(args);
    expect(formula).toContain("class SketchcraftCli < Formula");
    expect(formula).toContain('url "https://github.com/jasonsutter87/sketchcraft/releases/download/v0.3.24/sketchcraft-cli-macos-arm64.zip"');
    expect(formula).toContain(`sha256 "${cli}"`);
    expect(formula).toContain('version "0.3.24"');
    expect(formula).not.toMatch(/@[A-Z0-9_]+@/);
  });
  it("refuses a bad tag or sha256", () => {
    expect(() => render({ ...args, tag: "0.3.24" })).toThrow();
    expect(() => render({ ...args, tag: "v0.3.24-rc1" })).toThrow();
    expect(() => render({ ...args, dmgSha256: "xyz" })).toThrow();
  });
});
