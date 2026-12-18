#!/usr/bin/env node
// Builds the warehouse: every recipe x variant runs on a fresh engine, is checked, and is written to dist/:
//   dist/<category>/<pack>/<model>[--variant].sketchcraft   the model, exactly the text the app saves
//   dist/<category>/<pack>/<model>[--variant].png           its thumbnail (a path-traced render by the engine)
//   dist/<category>/<pack>/<model>[--variant].view.json     the same model for the online viewer (/view/#src=<its url>)
//   dist/<category>/<pack>/<model>.steps.jsonl              SketchCraft AI training lines: {request, state, commands}
//   dist/index.json                                         categories > packs > models, with sizes and SHA-256s
//
//   MINIMODEL_WASM=<sketchcraft_web.wasm> node --experimental-strip-types warehouse/build.mjs [options]
//     --out <folder>     where to write (default warehouse/dist)
//     --only <id,id>     build just these models
//     --check            run and verify everything, write nothing
//     --no-thumbnails    skip the renders (faster)
// Exits 1 if any variant fails a check; nothing from a failing model is written.
import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { WAREHOUSE, loadRecipes, slug, variantStem } from "./lib/catalog.mjs";
import { extentOf } from "./lib/verify.mjs";
import { lintRecipe } from "./lib/lint.mjs";
import { buildVariant } from "./lib/variant.mjs";

const LICENSE = "CC0-1.0";
const EMPTY_STATE = "The model is empty.";
const INDEX_VERSION = 1;
const round = (v) => Math.round(v * 1000) / 1000;
const sha256 = (data) => createHash("sha256").update(data).digest("hex");

const args = process.argv.slice(2);
const flag = (name) => args.includes(`--${name}`);
const option = (name) => (args.includes(`--${name}`) ? args[args.indexOf(`--${name}`) + 1] : null);
const out = option("out") ?? join(WAREHOUSE, "dist");
const only = option("only")?.split(",");
const checkOnly = flag("check"), thumbnails = !flag("no-thumbnails") && !checkOnly;

const fileEntry = (dir, name, data) => {
  mkdirSync(join(out, dir), { recursive: true });
  writeFileSync(join(out, dir, name), data);
  return { name, path: `${dir}/${name}`, bytes: Buffer.byteLength(data), sha256: sha256(data) };
};
const toEntry = ({ name, path, bytes, sha256: hash }) => ({ file: name, path, bytes, sha256: hash });

let failures = 0;
const categories = new Map();

for (const entry of await loadRecipes()) {
  const { categoryDir, packDir, modelId, recipe } = entry;
  if (only && !only.includes(modelId)) continue;
  const lint = lintRecipe(entry);
  if (lint.length) { failures++; console.error(`FAIL ${modelId}: ${lint.join("; ")}`); continue; }
  const { meta, variants } = recipe;
  const dir = `${categoryDir}/${packDir}`;
  const built = [], steps = [];
  let failed = false;
  for (const name of Object.keys(variants)) {
    const result = await buildVariant(recipe, name, { thumbnail: thumbnails, view: !checkOnly });
    if (result.problems.length) { failed = true; failures++; console.error(`FAIL ${modelId} (${name}): ${result.problems.join("; ")}`); continue; }
    built.push({ name, ...result });
    for (const request of variants[name].requests) steps.push({ request, state: EMPTY_STATE, commands: result.commands });
  }
  if (failed) continue;
  const files = [];
  const variantEntries = built.map(({ name, params, commands, built: b }) => {
    const stem = variantStem(modelId, name);
    const size = extentOf(b.info.bounds).map(round);
    console.log(`ok   ${stem}: ${size.join(" x ")} m, ${b.info.faces} faces, ${commands.length} commands`);
    if (checkOnly) return null;
    const model = fileEntry(dir, `${stem}.sketchcraft`, b.text);
    const thumbnail = b.thumbnail ? fileEntry(dir, `${stem}.png`, b.thumbnail) : null;
    const view = fileEntry(dir, `${stem}.view.json`, b.view);
    files.push(model, view, ...(thumbnail ? [thumbnail] : []));
    return { variant: name, params, size, faces: b.info.faces, model: toEntry(model), ...(thumbnail ? { thumbnail: toEntry(thumbnail) } : {}), view: toEntry(view) };
  });
  if (checkOnly) continue;
  const stepsFile = fileEntry(dir, `${modelId}.steps.jsonl`, steps.map((s) => JSON.stringify(s)).join("\n") + "\n");
  const pack = categories.get(meta.category)?.get(meta.pack) ?? [];
  pack.push({ id: modelId, name: meta.name, description: meta.description, tags: meta.tags, params: meta.params, steps: toEntry(stepsFile), variants: variantEntries });
  if (!categories.has(meta.category)) categories.set(meta.category, new Map());
  categories.get(meta.category).set(meta.pack, pack);
}

// (models people shared, #298, are not here: they are the community feed, tools/community/feed.mjs, which the app and the
// site read live)
if (failures) { console.error(`${failures} problem(s); nothing indexed`); process.exit(1); }
if (!checkOnly) {
  const index = {
    version: INDEX_VERSION,
    license: LICENSE,
    categories: [...categories].map(([name, packs]) => ({
      id: slug(name), name,
      packs: [...packs].map(([packName, models]) => ({ id: slug(packName), name: packName, models })),
    })),
  };
  writeFileSync(join(out, "index.json"), JSON.stringify(index, null, 2) + "\n");
  console.log(`wrote ${join(out, "index.json")}`);
}
