// Runs your command with a stand-in for SketchCraft, so you can check what it asks the engine to do.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

const manifest = JSON.parse(fs.readFileSync(new URL("../plugin.json", import.meta.url)));
const commands = {}, tools = {};
new Function("sketchcraft", fs.readFileSync(new URL("../main.js", import.meta.url), "utf8"))({
  command: (id, fn) => (commands[id] = fn),
  tool: (id, handlers) => (tools[id] = handlers),
});

/** Run a command: `answers` is what the person types in its form (null: they cancelled). */
async function run(id, answers) {
  const sent = [], toasts = [];
  await commands[id]({
    selection: { faces: [], edges: [], groups: [], instances: [] },
    units: "m",
    ask: async () => answers,
    run: async (cmd) => (sent.push(cmd), { ok: true, face: 1 }),
    toast: (t) => toasts.push(t),
    show: () => {},
  });
  return { sent, toasts };
}

test("every command in plugin.json is in main.js", () => {
  for (const c of manifest.commands) assert.ok((c.tool ? tools : commands)[c.id], c.id);
});

test("posts are spaced along the red axis", async () => {
  const { sent } = await run("posts", { count: 3, spacing: 2, height: 1 });
  const posts = sent.filter((c) => c.cmd === "polygon");
  assert.deepEqual(posts.map((c) => c.points[0]), [[0, 0, 0], [2, 0, 0], [4, 0, 0]]);
});

test("cancelling builds nothing", async () => {
  assert.equal((await run("posts", null)).sent.length, 0);
});
