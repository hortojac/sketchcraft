import { describe, expect, it } from "vitest";
import fs from "node:fs";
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

describe("Homebrew workflow hardening", () => {
  const wf = fs.readFileSync(path.resolve(__dirname, "../../.github/workflows/homebrew.yml"), "utf8");
  const stepOf = (name: string) => {
    const parts = wf.split(/\n      - /);
    const hit = parts.find((p) => p.startsWith(`name: ${name}`) || p.startsWith(`uses:`) && name === "checkout" && p.includes("actions/checkout"));
    expect(hit, name).toBeTruthy();
    return hit as string;
  };
  it("keeps the tap token out of the job env and only in the gate and push steps", () => {
    const jobHead = wf.slice(wf.indexOf("    env:"), wf.indexOf("    steps:"));
    expect(jobHead).not.toContain("HOMEBREW_TAP_TOKEN");
    const withToken = wf.split(/\n      - /).filter((p) => p.includes("secrets.HOMEBREW_TAP_TOKEN"));
    expect(withToken).toHaveLength(2);
    expect(stepOf("Is the tap set up, and is this a stable release?")).toContain("HOMEBREW_TAP_TOKEN");
    expect(stepOf("Push to the tap")).toContain("HOMEBREW_TAP_TOKEN");
    // never in a URL or written to the clone's config
    expect(wf).not.toMatch(/x-access-token:\$\{TAP_TOKEN\}@/);
  });
  it("renders from the tag being published, not a branch, and keeps the checkout pinned and credential-free", () => {
    const co = stepOf("checkout");
    expect(co).toMatch(/uses: actions\/checkout@[0-9a-f]{40}/);
    expect(co).toContain("persist-credentials: false");
    expect(co).toContain("refs/tags/");
    expect(co).not.toContain("ref: develop");
  });
  it("cross-checks SHA256SUMS.txt, skips prereleases and drafts, and refuses a rollback", () => {
    expect(wf).toContain("SHA256SUMS.txt");
    expect(wf).toContain("isPrerelease,isDraft");
    expect(wf).toMatch(/older than the cask's current version/);
  });
  it("pins every action by SHA", () => {
    for (const m of wf.matchAll(/^\s+(?:- )?uses: (\S+)/gm)) expect(m[1]).toMatch(/@[0-9a-f]{40}$/);
  });
});
