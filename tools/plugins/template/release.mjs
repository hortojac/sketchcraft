// Makes dist/<id>.zip (what people install) and dist/notes.md (the release page, with the entry for the community list).
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";

const p = JSON.parse(fs.readFileSync("plugin.json", "utf8"));
const pkg = fs.existsSync("community.json") ? JSON.parse(fs.readFileSync("community.json", "utf8")) : {};
// the id SketchCraft gives a plugin: its name in lower case, with dashes
const id = p.name.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-/, "").slice(0, 40).replace(/-+$/, "");
const repo = `https://github.com/${process.env.GITHUB_REPOSITORY ?? "you/your-plugin"}`;

fs.rmSync("dist", { recursive: true, force: true });
fs.mkdirSync("dist");
// plugin.json, main.js, and any pictures or data beside them; not the tests or the tools
const files = fs.readdirSync(".").filter((f) => ["plugin.json", "main.js"].includes(f) || /\.(svg|png|gif|jpe?g|txt)$/.test(f) || /^(LICENSE|README)/.test(f));
execFileSync("zip", ["-X", "-q", `dist/${id}.zip`, ...files]);
const sha256 = createHash("sha256").update(fs.readFileSync(`dist/${id}.zip`)).digest("hex");

const entry = {
  id,
  author: p.author,
  summary: p.description.slice(0, 160),
  tags: pkg.tags ?? ["Utilities"],
  repo,
  license: pkg.license ?? "MIT",
  version: p.version,
  url: `${repo}/releases/download/v${p.version}/${id}.zip`,
  sha256,
  changes: process.env.CHANGES || "First version.",
};
fs.writeFileSync("dist/notes.md", `${entry.changes}

To install it: download \`${id}.zip\`, then in SketchCraft **File › Plugins ▸ Manage plugins… › Install from file…**.

To put it in the community list, this is \`plugins/${id}.json\`:

\`\`\`json
${JSON.stringify(entry, null, 2)}
\`\`\`
`);
console.log(`dist/${id}.zip  ${sha256}`);
