#!/usr/bin/env node
// The community plugin registry's bot, and the build of its part of the library (#594). A registry is a folder with
//   plugins/<id>.json     one entry per plugin (docs/PUBLISH-A-PLUGIN.md)
//   pictures/<id>-<n>.*   its pictures, 1 to 6, JPEG, PNG or WebP
//   reviewed.json         {"<id>": ["<sha256>", …]}: the exact versions a maintainer has read. Anything else is Community
//
//   node tools/plugins/check-community.mjs check <registry> [--base <registry before the change>] [--only id,id] [--report out.md]
//       Downloads each plugin (with --base: each whose entry, or picture, changed) and checks it, as the bot does on a pull request.
//   node tools/plugins/check-community.mjs build <registry> <out>
//       Checks all of them again and writes their zips and pictures, and community.json, into <out>. Then:
//       node tools/plugins/build-library.mjs <out> --community <out>/community.json
//
// The checks themselves are the engine's (`sketchcraft check-plugin`, core/src/plugcheck.rs), so what passes here installs in
// the app; SKETCHCRAFT_BIN names the program (default target/release/sketchcraft). What a plugin says about itself is
// only ever printed as plain text.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { loadProblems } from './load-plugin.mjs';
import { officialIds } from './build-library.mjs';

const here = path.dirname(new URL(import.meta.url).pathname);
const BIN = process.env.SKETCHCRAFT_BIN ?? path.resolve(here, '../../target/release/sketchcraft');
const MAX_ZIP = 8 << 20;
const MAX_PICTURE = 3 << 20;
const ID = /^[a-z0-9][a-z0-9-]{0,39}$/;
const PICTURE = /^([a-z0-9][a-z0-9-]{0,39})-([1-6])\.(jpg|jpeg|png|webp)$/;
/** where a GitHub release's files really are: the only places a download may be sent on to */
const FILES = new Set(['github.com', 'objects.githubusercontent.com', 'release-assets.githubusercontent.com']);

/** Download a release's zip: https, GitHub only at every step, no bigger than the app allows. */
async function download(url) {
  let at = new URL(url);
  for (let hop = 0; hop < 4; hop++) {
    if (at.protocol !== 'https:' || !FILES.has(at.hostname) || at.port || at.username) throw new Error(`it is sent on to ${at.hostname}, which isn't GitHub`);
    const r = await fetch(at, { redirect: 'manual', signal: AbortSignal.timeout(60_000), headers: { 'user-agent': 'sketchcraft-plugin-check' } });
    if (r.status >= 300 && r.status < 400 && r.headers.get('location')) {
      at = new URL(r.headers.get('location'), at);
      continue;
    }
    if (!r.ok) throw new Error(`GitHub answered ${r.status}`);
    const parts = [];
    let n = 0;
    for await (const p of r.body) {
      if ((n += p.length) > MAX_ZIP) throw new Error('it is over 8 MB');
      parts.push(p);
    }
    return Buffer.concat(parts);
  }
  throw new Error('it is sent on too many times');
}

const readJson = (f) => {
  try {
    return JSON.parse(fs.readFileSync(f, 'utf8'));
  } catch {
    return null;
  }
};
const list = (dir) => (fs.existsSync(dir) ? fs.readdirSync(dir).filter((f) => !f.startsWith('.')).sort() : []);
const plain = (file) => fs.lstatSync(file).isFile(); // a link could point anywhere
const same = (a, b) => fs.existsSync(a) && fs.existsSync(b) && plain(a) && plain(b) && fs.readFileSync(a).equals(fs.readFileSync(b));

const pictureKind = (b) => (b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff ? 'jpg' : b.subarray(0, 4).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47])) ? 'png' : b.toString('latin1', 0, 4) === 'RIFF' && b.toString('latin1', 8, 12) === 'WEBP' ? 'webp' : null);

/** The pictures of `id`, in order, and what is wrong with them. */
function picturesOf(registry, id) {
  const problems = [];
  const files = list(path.join(registry, 'pictures')).filter((f) => PICTURE.exec(f)?.[1] === id);
  for (const f of files) {
    const at = path.join(registry, 'pictures', f);
    if (!plain(at)) problems.push(`pictures/${f} isn't a plain file`);
    else if (fs.statSync(at).size > MAX_PICTURE) problems.push(`pictures/${f} is over 3 MB`);
    else if (pictureKind(fs.readFileSync(at)) !== path.extname(f).slice(1).replace('jpeg', 'jpg')) problems.push(`pictures/${f} isn't the kind of picture its name says`);
  }
  if (!files.length) problems.push(`it needs a picture: pictures/${id}-1.jpg (or .png, .webp)`);
  return { files, problems };
}

/**
 * Check one entry: { id, problems, notes, listing, zip, pictures }. `fetchZip` gets the release's zip (tests stand in for it).
 * @param {string} registry @param {string} file plugins/<file>
 */
export async function checkEntry(registry, file, { fetchZip = download, before = null } = {}) {
  const id = file.replace(/\.json$/, '');
  const out = { id, problems: [], notes: [], listing: null, zip: null, pictures: [] };
  const at = path.join(registry, 'plugins', file);
  if (!file.endsWith('.json') || !ID.test(id) || !plain(at)) return { ...out, problems: ['an entry is a file named plugins/<id>.json: lower-case letters, digits and dashes'] };
  if (fs.statSync(at).size > 10_000) return { ...out, problems: ['the entry is over 10 KB'] };
  const entry = readJson(at);
  if (!entry || typeof entry !== 'object' || Array.isArray(entry)) return { ...out, problems: ["the entry isn't valid JSON (a missing comma or quote?)"] };
  if (entry.id !== id) out.problems.push(`the file is ${file} but its "id" is ${JSON.stringify(entry.id ?? null).slice(0, 80)}: they have to be the same`);
  const pics = picturesOf(registry, id);
  out.pictures = pics.files;
  out.problems.push(...pics.problems);
  if (before?.repo && before.repo !== entry.repo) out.notes.push(`THE REPOSITORY CHANGED, from ${before.repo}: make sure its owner asked for this`);
  // the address is checked before anything is fetched from it: GitHub, a release, of the repository it names
  const url = String(entry.url ?? '');
  if (!/^https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/releases\/download\/[\w.+-]+\/[\w.+-]+\.zip$/.test(url)) return { ...out, problems: [...out.problems, '"url" has to be the .zip attached to a GitHub release (…/releases/download/<tag>/<file>.zip)'] };
  let zip;
  try {
    zip = await fetchZip(url);
  } catch (e) {
    return { ...out, problems: [...out.problems, `couldn't download the zip: ${e.message}`] };
  }
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'plugin-check-'));
  try {
    fs.writeFileSync(path.join(tmp, 'plugin.zip'), zip);
    const r = spawnSync(BIN, ['check-plugin', path.join(tmp, 'plugin.zip'), '--entry', at, '--taken', officialIds().join(','), '--main', path.join(tmp, 'main.js')], { encoding: 'utf8', timeout: 60_000, maxBuffer: 16 << 20 });
    if (r.status !== 0 && r.status !== 1) throw new Error(`the checker didn't run (${BIN}): ${r.error?.message ?? r.stderr}`);
    const report = JSON.parse(r.stdout);
    out.problems.push(...report.problems);
    out.notes.push(...report.notes);
    if (fs.existsSync(path.join(tmp, 'main.js')) && !report.problems.length) out.problems.push(...loadProblems(fs.readFileSync(path.join(tmp, 'main.js'), 'utf8'), report.commands ?? []));
    if (!out.problems.length) Object.assign(out, { listing: report.listing, zip });
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
  return out;
}

/** What is wrong with the registry as a whole: files that aren't entries or pictures of one, names that read the same. */
export function strays(registry) {
  const problems = [];
  const ids = list(path.join(registry, 'plugins')).map((f) => f.replace(/\.json$/, ''));
  for (const f of list(path.join(registry, 'pictures'))) if (!ids.includes(PICTURE.exec(f)?.[1])) problems.push(`pictures/${JSON.stringify(f).slice(1, -1)} belongs to no plugin: name it <id>-1.jpg`);
  const seen = new Map();
  for (const id of ids) {
    const k = id.replaceAll('-', '');
    if (seen.has(k)) problems.push(`"${id}" and "${seen.get(k)}" read as the same name`);
    seen.set(k, id);
  }
  return problems;
}

/** The entries a change touches: their own file or one of their pictures. */
export function changed(registry, base) {
  return list(path.join(registry, 'plugins')).filter((f) => {
    const id = f.replace(/\.json$/, '');
    const pics = (r) => list(path.join(r, 'pictures')).filter((p) => PICTURE.exec(p)?.[1] === id);
    const [now, was] = [pics(registry), pics(base)];
    return !same(path.join(registry, 'plugins', f), path.join(base, 'plugins', f)) || now.join() !== was.join() || now.some((p) => !same(path.join(registry, 'pictures', p), path.join(base, 'pictures', p)));
  });
}

/** Reviewed: a maintainer read the code of exactly this zip. */
export const tierOf = (registry, id, sha) => ((readJson(path.join(registry, 'reviewed.json')) ?? {})[id]?.includes?.(sha) ? 'reviewed' : 'community');

// what goes in the bot's comment came from a stranger: no links, mentions, HTML or code fences out of it
const quiet = (s) => String(s).replace(/[\p{C}]/gu, ' ').replace(/[&<>]/g, (c) => `&#${c.charCodeAt(0)};`).replace(/[[\]()*_`~|#!\\@]/g, (c) => `&#${c.charCodeAt(0)};`).replace(/:\/\//g, '&#58;//').slice(0, 400);

export function reportText(results, general = []) {
  const lines = ['## Plugin check', ''];
  for (const p of general) lines.push(`- ❌ ${quiet(p)}`);
  for (const r of results) {
    const l = r.listing;
    lines.push('', `### ${r.problems.length ? '❌' : '✅'} ${quiet(r.id)}${l ? ` ${quiet(l.version)}` : ''}`);
    for (const p of r.problems) lines.push(`- ❌ ${quiet(p)}`);
    if (l) {
      lines.push(`- ${quiet(l.name)} by ${quiet(l.author)}, ${quiet(l.license)}, ${Math.ceil(r.zip.length / 1024)} KB, needs SketchCraft ${quiet(l.requires)}`);
      lines.push(`- **Downloads from:** ${l.hosts.length ? l.hosts.map(quiet).join(', ') : 'nowhere'}`);
      lines.push(`- Commands: ${l.commands.map(quiet).join(', ')}`);
    }
    for (const n of r.notes) lines.push(`- ℹ️ ${quiet(n)}`);
  }
  if (!results.length && !general.length) lines.push('No plugin entries changed.');
  return lines.join('\n') + '\n';
}

/** Check everything again and write the zips, the pictures and community.json for build-library.mjs. */
export async function buildCommunity(registry, out, opts = {}) {
  const files = list(path.join(registry, 'plugins'));
  const results = [];
  for (const f of files) results.push(await checkEntry(registry, f, opts));
  const general = strays(registry);
  if (general.length || results.some((r) => r.problems.length)) return { results, general, entries: null };
  fs.mkdirSync(out, { recursive: true });
  const entries = results.map((r) => {
    fs.writeFileSync(path.join(out, `${r.id}.zip`), r.zip);
    for (const p of r.pictures) fs.copyFileSync(path.join(registry, 'pictures', p), path.join(out, p));
    const sha = readJson(path.join(registry, 'plugins', `${r.id}.json`)).sha256;
    return { ...r.listing, tier: tierOf(registry, r.id, sha), featured: false, pictures: r.pictures.map((p) => `https://trysketchcraft.com/plugins/${p}`) };
  });
  fs.writeFileSync(path.join(out, 'community.json'), JSON.stringify(entries, null, 1) + '\n');
  return { results, general, entries };
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const [mode, registry, ...rest] = process.argv.slice(2);
  const flag = (n) => (rest.includes(n) ? rest[rest.indexOf(n) + 1] : null);
  if (!registry || (mode !== 'check' && !(mode === 'build' && rest[0]))) {
    console.error('usage: node tools/plugins/check-community.mjs check <registry> [--base <registry>] [--only id,id] [--report out.md]\n       node tools/plugins/check-community.mjs build <registry> <out>');
    process.exit(2);
  }
  let results, general;
  if (mode === 'build') ({ results, general } = await buildCommunity(registry, path.resolve(rest[0])));
  else {
    const base = flag('--base');
    const only = flag('--only')?.split(',');
    const files = (base ? changed(registry, base) : list(path.join(registry, 'plugins'))).filter((f) => !only || only.includes(f.replace(/\.json$/, '')));
    general = strays(registry);
    results = [];
    for (const f of files) results.push(await checkEntry(registry, f, { before: base ? readJson(path.join(base, 'plugins', f)) : null }));
  }
  const text = reportText(results, general);
  if (flag('--report')) fs.writeFileSync(flag('--report'), text);
  console.log(text);
  process.exit(general.length || results.some((r) => r.problems.length) ? 1 : 0);
}
