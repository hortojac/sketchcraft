// Renders the Homebrew cask (the desktop app) and formula (the CLI) for one release, from the templates in
// packaging/homebrew/. Run by .github/workflows/homebrew.yml; the output goes to the tap repo.
//   node tools/release/homebrew.mjs <repo-root> <tag> <repo owner/name> <dmg-sha256> <cli-sha256> <out-dir>
//   writes <out-dir>/Casks/sketchcraft.rb and <out-dir>/Formula/sketchcraft-cli.rb
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const TAG_RE = /^v[0-9]+\.[0-9]+\.[0-9]+$/;
const SHA_RE = /^[0-9a-f]{64}$/;

export function render({ templatesDir, tag, repo, dmgSha256, cliSha256 }) {
  if (!TAG_RE.test(tag)) throw new Error(`'${tag}' isn't a release tag like v0.3.24`);
  if (!/^[\w.-]+\/[\w.-]+$/.test(repo)) throw new Error(`'${repo}' isn't owner/name`);
  for (const [n, s] of [["dmg", dmgSha256], ["cli", cliSha256]]) {
    if (!SHA_RE.test(s)) throw new Error(`the ${n} sha256 isn't 64 lowercase hex digits`);
  }
  const version = tag.slice(1);
  const base = `https://github.com/${repo}/releases/download/${tag}`;
  const vars = {
    VERSION: version,
    DMG_SHA256: dmgSha256,
    DMG_URL: `${base}/SketchCraft_${version}_universal.dmg`,
    CLI_SHA256: cliSha256,
    CLI_URL: `${base}/sketchcraft-cli-macos-arm64.zip`,
  };
  const fill = (file) =>
    fs.readFileSync(path.join(templatesDir, file), "utf8").replace(/@([A-Z0-9_]+)@/g, (_, k) => {
      if (!(k in vars)) throw new Error(`${file}: unknown placeholder @${k}@`);
      return vars[k];
    });
  return { cask: fill("sketchcraft.rb"), formula: fill("sketchcraft-cli.rb") };
}

const here = path.dirname(fileURLToPath(import.meta.url));
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [root, tag, repo, dmgSha256, cliSha256, out] = process.argv.slice(2);
  try {
    const { cask, formula } = render({ templatesDir: path.join(root || path.join(here, "../.."), "packaging/homebrew"), tag, repo, dmgSha256, cliSha256 });
    fs.mkdirSync(path.join(out, "Casks"), { recursive: true });
    fs.mkdirSync(path.join(out, "Formula"), { recursive: true });
    fs.writeFileSync(path.join(out, "Casks/sketchcraft.rb"), cask);
    fs.writeFileSync(path.join(out, "Formula/sketchcraft-cli.rb"), formula);
    console.log(`rendered the cask and formula for ${tag}`);
  } catch (e) {
    console.error(`::error::${e.message}`);
    process.exit(1);
  }
}
