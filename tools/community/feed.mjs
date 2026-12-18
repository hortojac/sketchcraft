#!/usr/bin/env node
// The community feed (#298): every model people shared and we merged, as a small warehouse index of its own that the app
// and the website read live (core/src/warehouse.rs, trysketchcraft's Warehouse page). Run by
// .github/workflows/community-feed.yml on each merge, which publishes the folder to the `community-feed` branch.
//   node tools/community/feed.mjs SKETCHCRAFT_PROGRAM OUT_FOLDER
// Each submission is read again (warehouse/lib/community.mjs), opened by the engine, drawn and written exactly as shared:
//   OUT/index.json                                                  {version, license, categories: [Community > Shared by builders]}
//   OUT/community/shared-by-builders/<id>.sketchcraft               the file as shared (its SHA-256 is the one agreed to)
//   OUT/community/shared-by-builders/<id>.png                       its picture
//   OUT/community/shared-by-builders/<id>.view.json                 the same model for the online viewer
// A submission that fails is left out and said, and the run then exits 1, so the workflow publishes nothing and the last
// good feed stays up.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import fs from 'node:fs';
import path from 'node:path';
import { CATEGORY, PACK, fingerprint, loadCommunity } from '../../warehouse/lib/community.mjs';
import { quoted } from './check-pr.mjs';

/** how long one model may take to open, draw and export before it is left out */
const PER_MODEL_MS = 5 * 60_000;

const THUMB = { width: 480, height: 360, samples: 32, fov: 40, background: '#f3f4f6', direction: [0.55, -0.75, 0.45], margin: 1.15 };
const slug = (s) => s.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
const round = (v) => Math.round(v * 1000) / 1000;

/** the engine, one JSON command a line; a command it never answers (it stopped, or it took past the model's time) is an
 *  error, and closing stops it */
function engine(program, until) {
  const child = spawn(program, ['serve'], { stdio: ['pipe', 'pipe', 'inherit'] });
  const lines = createInterface({ input: child.stdout });
  const waiting = [];
  const fail = (why) => { for (const w of waiting.splice(0)) w.reject(new Error(why)); };
  lines.on('line', (l) => {
    const w = waiting.shift();
    try { w?.resolve(JSON.parse(l)); } catch { w?.reject(new Error('the engine said something that is not JSON')); }
  });
  child.on('exit', () => fail('the engine stopped'));
  child.on('error', (e) => fail(`the engine didn't start (${e.message})`));
  const timer = setTimeout(() => { fail('it took too long'); child.kill('SIGKILL'); }, Math.max(0, until - Date.now()));
  return {
    exec: (cmd) => new Promise((resolve, reject) => { waiting.push({ resolve, reject }); child.stdin.write(`${JSON.stringify(cmd)}\n`); }),
    close: () => { clearTimeout(timer); child.stdin.end(); child.kill(); },
  };
}

function camera({ min, max }) {
  const target = min.map((lo, i) => (lo + max[i]) / 2);
  const radius = Math.hypot(...max.map((hi, i) => (hi - min[i]) / 2));
  const distance = (radius / Math.sin((THUMB.fov / 2) * (Math.PI / 180))) * THUMB.margin;
  const length = Math.hypot(...THUMB.direction);
  return { eye: target.map((t, i) => t + (THUMB.direction[i] / length) * distance), target, fov: THUMB.fov };
}

/** Every submission, read without letting one odd entry (a stray file, a folder that can't be read) stop the rest. */
function submissionsIn() {
  try {
    return loadCommunity();
  } catch (e) {
    return [{ id: '(the community folder)', problems: [`couldn't be read: ${e.message}`] }];
  }
}

export async function buildFeed(program, out, submissions = submissionsIn()) {
  const dir = `${slug(CATEGORY)}/${slug(PACK)}`;
  fs.rmSync(out, { recursive: true, force: true });
  fs.mkdirSync(path.join(out, dir), { recursive: true });
  const entry = (name, data) => {
    fs.writeFileSync(path.join(out, dir, name), data);
    return { file: name, path: `${dir}/${name}`, bytes: data.length, sha256: fingerprint(data) };
  };
  const models = [], problems = [];
  const scratch = fs.mkdtempSync(path.join(out, '.work-'));
  for (const sub of submissions) {
    if (sub.problems) { problems.push(`${sub.id}: ${sub.problems.join('; ')}`); continue; }
    const e = engine(program, Date.now() + PER_MODEL_MS);
    try {
      const opened = await e.exec({ cmd: 'open', data: sub.text });
      const info = opened.ok ? await e.exec({ cmd: 'info' }) : opened;
      if (!opened.ok || !info.bounds) { problems.push(`${sub.id}: ${opened.error ?? info.error ?? 'nothing in it'}`); continue; }
      const png = path.join(scratch, `${sub.id}.png`), view = path.join(scratch, `${sub.id}.view.json`);
      const shot = await e.exec({ cmd: 'photoreal', out: png, samples: THUMB.samples, width: THUMB.width, height: THUMB.height, background: THUMB.background, camera: camera(info.bounds) });
      const web = await e.exec({ cmd: 'export_web', path: view, file_only: true });
      if (!shot.ok || !web.ok) { problems.push(`${sub.id}: ${shot.error ?? web.error}`); continue; }
      const size = info.bounds.max.map((hi, i) => round(hi - info.bounds.min[i]));
      const model = entry(`${sub.id}.sketchcraft`, Buffer.from(sub.text, 'utf8'));
      const thumbnail = entry(`${sub.id}.png`, fs.readFileSync(png));
      const viewer = entry(`${sub.id}.view.json`, fs.readFileSync(view));
      models.push({ id: sub.id, name: sub.title, description: sub.description, by: sub.by, tags: ['community'], variants: [{ variant: 'default', size, faces: info.faces ?? 0, model, thumbnail, view: viewer }] });
      // (a stranger's words in the log are JSON with no #, so they can't pass for a workflow command)
      console.log(`ok   ${sub.id}: ${size.join(' x ')} m, by ${quoted(sub.by)}`);
    } catch (err) {
      problems.push(`${sub.id}: ${err.message}`);
    } finally {
      e.close();
    }
  }
  fs.rmSync(scratch, { recursive: true, force: true });
  const categories = models.length ? [{ id: slug(CATEGORY), name: CATEGORY, packs: [{ id: slug(PACK), name: PACK, models }] }] : [];
  fs.writeFileSync(path.join(out, 'index.json'), `${JSON.stringify({ version: 1, license: 'CC0-1.0', categories }, null, 1)}\n`);
  return { models: models.length, problems };
}

if (process.argv[1] && fs.realpathSync(process.argv[1]) === fs.realpathSync(new URL(import.meta.url).pathname)) {
  const [program, out] = process.argv.slice(2);
  if (!program || !out) { console.error('usage: node tools/community/feed.mjs SKETCHCRAFT_PROGRAM OUT_FOLDER'); process.exit(2); }
  const { models, problems } = await buildFeed(program, out);
  for (const p of problems) console.log(`LEFT OUT ${quoted(p)}`);
  console.log(`${models} model(s) in the feed`);
  // anything left out stops the run before it publishes: the last good feed stays up, and the failed run says why
  if (problems.length) process.exit(1);
}
