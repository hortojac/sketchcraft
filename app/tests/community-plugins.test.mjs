// Community plugins, the whole way (#594): an author's release and entry, the bot's checks, the built library, and the app
// listing and installing from it. Only the download is stood in for; the checker, the library builder and the engine are real.
import { spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterAll, beforeEach, describe, expect, it } from "vitest";
import { bin, defaults, loadPlugin, startEngine } from "./pluginharness";
process.env.SKETCHCRAFT_BIN ??= bin;
const { buildCommunity, changed, checkEntry, reportText, strays } = await import("../../tools/plugins/check-community.mjs");
const { build, zip } = await import("../../tools/plugins/build-library.mjs");
const { loadProblems } = await import("../../tools/plugins/load-plugin.mjs");

const root = path.resolve(__dirname, "../..");
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "community-"));
afterAll(() => fs.rmSync(tmp, { recursive: true, force: true }));
const JPG = Buffer.from([0xff, 0xd8, 0xff, 0xe0, 1, 2, 3]);
const sha = (b) => crypto.createHash("sha256").update(b).digest("hex");
const MAIN = `sketchcraft.command("go", async (ctx) => ctx.toast("hi"));`;

let reg = "";
let zips = {};
const fetchZip = async (url) => zips[url] ?? Promise.reject(new Error("GitHub answered 404"));
beforeEach(() => {
  reg = fs.mkdtempSync(path.join(tmp, "reg-"));
  fs.cpSync(path.join(root, "tools/plugins/registry"), reg, { recursive: true });
  zips = {};
});
/** an author's release, its entry and its picture */
function publish(id, { manifest = {}, main = MAIN, entry = {} } = {}, into = reg) {
  const m = { name: id, version: "1.0.0", requires: "0.3.15", description: "Does it.", commands: [{ id: "go", label: "Go" }], ...manifest };
  const z = zip([["plugin.json", Buffer.from(JSON.stringify(m))], ["main.js", Buffer.from(main)]]);
  const repo = `https://github.com/ada/${id}`;
  const url = `${repo}/releases/download/v${m.version}/${id}.zip`;
  zips[url] = z;
  fs.writeFileSync(path.join(into, `plugins/${id}.json`), JSON.stringify({ id, author: "Ada", summary: "Does it.", repo, license: "MIT", version: m.version, url, sha256: sha(z), ...entry }));
  fs.writeFileSync(path.join(into, `pictures/${id}-1.jpg`), JPG);
  return sha(z);
}

describe("loading a stranger's main.js", () => {
  const go = [{ id: "go", tool: false }];
  it("says when it doesn't load, or doesn't add what plugin.json names", () => {
    expect(loadProblems(MAIN, go)).toEqual([]);
    expect(loadProblems(`sketchcraft.tool("go", {})`, [{ id: "go", tool: true }])).toEqual([]);
    expect(loadProblems(MAIN, [...go, { id: "more", tool: false }])[0]).toContain(`names the command "more"`);
    expect(loadProblems("const = 5", go)[0]).toContain("didn't load");
    expect(loadProblems("fetch('https://x.example')", go)[0]).toContain("fetch is not defined");
    expect(loadProblems("for(;;);", go)[0]).toContain("didn't load");
  });
  it("hands main.js nothing that leads out of its context", () => {
    const escape = (from) => `{ let P = null; try { P = (${from}).constructor.constructor("return process")(); } catch {} if (P) throw new Error("reached " + P.version); } ${MAIN}`;
    for (const from of [
      "sketchcraft.command",
      "globalThis",
      "typeof __a === 'undefined' ? {} : __a",
      "typeof __add === 'undefined' ? {} : __add",
      "(() => { try { (function f() { f(); })(); } catch (e) { return e; } })()",
      "(() => { try { null.x; } catch (e) { return e; } })()",
      "(() => { Error.prepareStackTrace = (e, s) => s; const s = new Error().stack; return s.map((c) => c.getThis() || c.getFunction()).find((x) => x && x !== globalThis) ?? {}; })()",
      "(() => { Error.prepareStackTrace = (e, s) => s; return new Error().stack; })()",
    ]) expect([from, loadProblems(escape(from), go)]).toEqual([from, []]);
    // a name that runs code as it is turned into text can't see who asked for it
    expect(loadProblems(`sketchcraft.command({ toString() { return arguments.callee.caller ? "x" : "go"; } });`, go)[0]).toContain("may not be accessed");
    // what it does to the language's own objects doesn't change the answer, or stop the checker
    expect(loadProblems(`JSON.stringify = () => "[["; Array.prototype.push = () => {}; ${MAIN}`, go)).toEqual([]);
    expect(Array.isArray(loadProblems(`Array.prototype.toJSON = () => 5; ${MAIN}`, go))).toBe(true);
    expect(loadProblems(`import("node:http").catch((e) => { throw e; }); ${MAIN}`, go)).toEqual([]);
  });
  it("gives code that gets out of its context no files, no programs and no environment", () => {
    const out = (s) => loadProblems(`const P = __outside(); ${s}`.replace("__outside()", `(() => { try { return sketchcraft.command.constructor("return process")(); } catch { return null; } })()`), go);
    expect(out("if (P) throw new Error('reached ' + P.version); " + MAIN)).toEqual([]);
    // and were it to get out, Node itself refuses: the same flags, asked directly
    const r = spawnSync(process.execPath, ["--permission", "--no-warnings", "-e", `const t=(f)=>{try{f();return "yes"}catch(e){return e.code}};console.log(t(()=>require("fs").readFileSync("/etc/hosts")),t(()=>require("child_process").execSync("id")),Object.keys(process.env).filter((k)=>k!=="__CF_USER_TEXT_ENCODING").length)`], { env: {}, encoding: "utf8" });
    expect(r.stdout.trim()).toBe("ERR_ACCESS_DENIED ERR_ACCESS_DENIED 0");
  });
});

describe.skipIf(!bin)("the registry", () => {
  it("takes a good plugin all the way into the app", async () => {
    const read = publish("post-maker");
    publish("fence-maker", { manifest: { network: ["tile.openstreetmap.org"] } });
    fs.writeFileSync(path.join(reg, "reviewed.json"), JSON.stringify({ "post-maker": [read] }));
    const out = path.join(reg, "out");
    const done = await buildCommunity(reg, out, { fetchZip });
    expect(reportText(done.results, done.general)).not.toContain("❌");
    const index = build(out, { community: JSON.parse(fs.readFileSync(path.join(out, "community.json"), "utf8")) });
    expect(index.plugins.slice(-2).map((p) => [p.id, p.tier])).toEqual([["fence-maker", "community"], ["post-maker", "reviewed"]]);

    process.env.SKETCHCRAFT_PLUGIN_LIBRARY = out;
    // the Plugins folder is the one beside the model: without this it would be the person's own
    const doc = process.env.SKETCHCRAFT_DOC;
    process.env.SKETCHCRAFT_DOC = path.join(reg, "home/live.sketchcraft");
    const engine = startEngine();
    try {
      const lib = await engine.run({ cmd: "plugin_library" });
      expect(lib.skipped).toBe(0);
      expect(lib.plugins).toHaveLength(index.plugins.length);
      const fence = lib.plugins.find((p) => p.id === "fence-maker");
      expect(fence).toMatchObject({ author: "Ada", tier: "community", hosts: ["tile.openstreetmap.org"], pictures: ["https://trysketchcraft.com/plugins/fence-maker-1.jpg"] });
      const r = await engine.run({ cmd: "plugin_library_install", id: "fence-maker" });
      expect(r).toMatchObject({ ok: true, id: "fence-maker", tier: "community" });
      expect(fs.existsSync(path.join(reg, "home/Plugins/fence-maker/main.js"))).toBe(true);
    } finally {
      engine.stop();
      delete process.env.SKETCHCRAFT_PLUGIN_LIBRARY;
      if (doc === undefined) delete process.env.SKETCHCRAFT_DOC;
      else process.env.SKETCHCRAFT_DOC = doc;
    }
  });

  const problems = async (id) => (await checkEntry(reg, `${id}.json`, { fetchZip })).problems.join("; ");
  it("says what is wrong", async () => {
    publish("scatter");
    expect(await problems("scatter")).toContain("the name is taken");
    publish("a-b", { entry: { sha256: "0".repeat(64) } });
    expect(await problems("a-b")).toContain("the zip's SHA-256 is");
    publish("a-c", { main: "nothing()" });
    expect(await problems("a-c")).toContain("main.js didn't load");
    publish("a-d", { entry: { url: "https://github.com.evil.example/a/b/releases/download/v1/x.zip" } });
    expect(await problems("a-d")).toContain("attached to a GitHub release");
    publish("a-e", { entry: { url: "https://github.com/ada/a-e/releases/download/v9/a-e.zip" } });
    expect(await problems("a-e")).toContain("GitHub answered 404");
    publish("a-f");
    fs.rmSync(path.join(reg, "pictures/a-f-1.jpg"));
    expect(await problems("a-f")).toContain("needs a picture");
    fs.writeFileSync(path.join(reg, "pictures/a-f-1.png"), "<svg onload=alert(1)>");
    expect(await problems("a-f")).toContain("isn't the kind of picture");
    fs.writeFileSync(path.join(reg, "plugins/a-g.json"), "{ nope");
    expect(await problems("a-g")).toContain("isn't valid JSON");
  });

  it("checks only what a change touches, and says when a plugin moves to another repository", async () => {
    publish("one");
    publish("two");
    const base = fs.mkdtempSync(path.join(tmp, "base-"));
    fs.cpSync(reg, base, { recursive: true });
    expect(changed(reg, base)).toEqual([]);
    publish("two", { manifest: { version: "1.1.0" } });
    publish("three");
    expect(changed(reg, base)).toEqual(["three.json", "two.json"]);
    fs.writeFileSync(path.join(reg, "pictures/one-1.jpg"), Buffer.concat([JPG, JPG]));
    expect(changed(reg, base)).toContain("one.json");
    const r = await checkEntry(reg, "two.json", { fetchZip, before: { repo: "https://github.com/eve/two" } });
    expect(r.problems).toEqual([]);
    expect(r.notes[0]).toContain("THE REPOSITORY CHANGED");
  });

  it("finds pictures of nothing and names that read the same", () => {
    publish("post-maker");
    publish("postmaker");
    fs.writeFileSync(path.join(reg, "pictures/x.svg"), "");
    expect(strays(reg).join("; ")).toMatch(/x\.svg belongs to no plugin.*read as the same name/);
  });

  it("prints a stranger's words as plain text", () => {
    const text = reportText([{ id: "a", problems: ["<img src=x> [click](https://evil.example) @jasonsutter87 `x`"], notes: [], listing: null }]);
    expect(text).not.toMatch(/<img|\]\(|https:\/\/|@jason|`/);
  });

  it("refuses to build when one plugin has a problem", async () => {
    publish("good");
    publish("bad", { main: "nothing()" });
    const out = path.join(reg, "out");
    expect((await buildCommunity(reg, out, { fetchZip })).entries).toBeNull();
    expect(fs.existsSync(out)).toBe(false);
  });
});

describe.skipIf(!bin)("the template", () => {
  it("builds its posts in the real engine", async () => {
    const engine = startEngine();
    try {
      const p = loadPlugin("../../tools/plugins/template", engine);
      await p.commands.posts(p.ctx([defaults]));
      expect(p.toasts).toEqual(["5 posts"]);
      const parts = await engine.run({ cmd: "parts" });
      expect(parts.parts).toHaveLength(5);
      expect(parts.parts[0]).toMatchObject({ name: "Post" });
    } finally {
      engine.stop();
    }
  });
  it("passes its own tests and makes a release the bot accepts", async () => {
    const dir = fs.mkdtempSync(path.join(tmp, "tpl-"));
    fs.cpSync(path.join(root, "tools/plugins/template"), dir, { recursive: true });
    expect(spawnSync(process.execPath, ["--test"], { cwd: dir }).status).toBe(0);
    expect(spawnSync(process.execPath, ["release.mjs"], { cwd: dir, env: { ...process.env, GITHUB_REPOSITORY: "ada/my-plugin", CHANGES: "First." } }).status).toBe(0);
    const entry = JSON.parse(/```json\n([\s\S]+?)\n```/.exec(fs.readFileSync(path.join(dir, "dist/notes.md"), "utf8"))[1]);
    zips[entry.url] = fs.readFileSync(path.join(dir, "dist/my-plugin.zip"));
    fs.writeFileSync(path.join(reg, "plugins/my-plugin.json"), JSON.stringify(entry));
    fs.writeFileSync(path.join(reg, "pictures/my-plugin-1.jpg"), JPG);
    expect((await checkEntry(reg, "my-plugin.json", { fetchZip })).problems).toEqual([]);
  });
});
