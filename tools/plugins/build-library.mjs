#!/usr/bin/env node
// Builds the plugin library the app's Manage plugins › Browse reads (#590, #594): for every plugin folder in
// core/plugins listed in tools/plugins/library.json, a zip (every file at the top, the way Install from file takes it)
// named by the plugin's id, its pictures, and index.json with each plugin's version, requires, tier, size and SHA-256.
//
//   node tools/plugins/build-library.mjs <out folder> [--community entries.json]
//
// The zips are the same bytes every run for the same files (fixed dates, sorted names), so a plugin's SHA-256 only
// changes when the plugin does. --community adds entries the community registry has checked (#594): each with its
// zip already in <out folder> (its size and SHA-256 are worked out here, never taken on trust).
// The website publishes <out folder> as trysketchcraft.com/plugins/.
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import crypto from 'node:crypto';

const BASE = 'https://trysketchcraft.com/plugins/';
const here = path.dirname(new URL(import.meta.url).pathname);
const root = path.resolve(here, '../..');
const PLUGINS = path.join(root, 'core/plugins');
const TIERS = ['official', 'reviewed', 'community'];

/** The id the app gives a plugin: its name, lower case, each run of other characters one dash, at most 40 long
 * (core/src/plugins.rs `slug`). */
export function slug(s) {
  let out = '';
  for (const ch of s.trim().toLowerCase()) {
    if (/^[a-z0-9]$/.test(ch)) out += ch;
    else if (out && !out.endsWith('-')) out += '-';
  }
  return out.slice(0, 40).replace(/-+$/, '');
}

const CRC = new Uint32Array(256).map((_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = (buf) => {
  let c = 0xffffffff;
  for (const b of buf) c = CRC[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};

/** A zip of `files` ([name, bytes], sorted by name), deflated, every date 1980-01-01: the same bytes every time. */
export function zip(files) {
  const local = [], central = [];
  let offset = 0;
  for (const [name, data] of [...files].sort((a, b) => (a[0] < b[0] ? -1 : 1))) {
    const n = Buffer.from(name, 'utf8');
    const packed = zlib.deflateRawSync(data, { level: 9 });
    const crc = crc32(data);
    const head = Buffer.alloc(30);
    head.writeUInt32LE(0x04034b50, 0); head.writeUInt16LE(20, 4); head.writeUInt16LE(0x0800, 6); head.writeUInt16LE(8, 8);
    head.writeUInt16LE(0, 10); head.writeUInt16LE(0x21, 12); head.writeUInt32LE(crc, 14);
    head.writeUInt32LE(packed.length, 18); head.writeUInt32LE(data.length, 22); head.writeUInt16LE(n.length, 26); head.writeUInt16LE(0, 28);
    local.push(head, n, packed);
    const c = Buffer.alloc(46);
    c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 4); c.writeUInt16LE(20, 6); c.writeUInt16LE(0x0800, 8); c.writeUInt16LE(8, 10);
    c.writeUInt16LE(0, 12); c.writeUInt16LE(0x21, 14); c.writeUInt32LE(crc, 16); c.writeUInt32LE(packed.length, 20); c.writeUInt32LE(data.length, 24);
    c.writeUInt16LE(n.length, 28); c.writeUInt32LE(offset, 42);
    central.push(c, n);
    offset += 30 + n.length + packed.length;
  }
  const dir = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(files.length, 8); end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(dir.length, 12); end.writeUInt32LE(offset, 16);
  return Buffer.concat([...local, dir, end]);
}

const sha256 = (b) => crypto.createHash('sha256').update(b).digest('hex');

/** The ids of our own plugins in the library: names nobody else's may have. */
export function officialIds() {
  const meta = JSON.parse(fs.readFileSync(path.join(here, 'library.json'), 'utf8'));
  return Object.keys(meta.plugins).map((dir) => slug(JSON.parse(fs.readFileSync(path.join(PLUGINS, dir, 'plugin.json'), 'utf8')).name));
}

/** The library: zips and pictures written to `out`, and the index (also written there, as index.json). */
export function build(out, { community = [] } = {}) {
  const meta = JSON.parse(fs.readFileSync(path.join(here, 'library.json'), 'utf8'));
  fs.mkdirSync(out, { recursive: true });
  const plugins = [];
  for (const dir of Object.keys(meta.plugins)) {
    const folder = path.join(PLUGINS, dir);
    const manifest = JSON.parse(fs.readFileSync(path.join(folder, 'plugin.json'), 'utf8'));
    const id = slug(manifest.name);
    const files = fs.readdirSync(folder).filter((f) => !f.startsWith('.') && fs.statSync(path.join(folder, f)).isFile()).map((f) => [f, fs.readFileSync(path.join(folder, f))]);
    const bytes = zip(files);
    fs.writeFileSync(path.join(out, `${id}.zip`), bytes);
    const pictures = fs.readdirSync(path.join(here, 'pictures')).filter((f) => f.startsWith(`${id}-`)).sort();
    for (const p of pictures) fs.copyFileSync(path.join(here, 'pictures', p), path.join(out, p));
    const m = meta.plugins[dir];
    plugins.push({
      id, name: manifest.name, version: manifest.version, requires: manifest.requires ?? null, author: 'SketchCraft', tier: 'official',
      summary: m.summary, description: manifest.description ?? '', tags: m.tags ?? [], featured: !!m.featured,
      commands: (manifest.commands ?? []).map((c) => c.label), hosts: manifest.network ?? [],
      url: `${BASE}${id}.zip`, size: bytes.length, sha256: sha256(bytes), pictures: pictures.map((p) => BASE + p),
    });
  }
  for (const e of community) {
    if (plugins.some((p) => p.id === e.id)) throw new Error(`two plugins called ${e.id}`);
    const zipName = `${e.id}.zip`;
    const bytes = fs.readFileSync(path.join(out, zipName));
    plugins.push({ ...e, tier: TIERS.includes(e.tier) && e.tier !== 'official' ? e.tier : 'community', url: BASE + zipName, size: bytes.length, sha256: sha256(bytes) });
  }
  const index = { library: 1, plugins };
  fs.writeFileSync(path.join(out, 'index.json'), JSON.stringify(index, null, 1) + '\n');
  return index;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const [out, flag, file] = process.argv.slice(2);
  if (!out) {
    console.error('usage: node tools/plugins/build-library.mjs <out folder> [--community entries.json]');
    process.exit(2);
  }
  const community = flag === '--community' ? JSON.parse(fs.readFileSync(file, 'utf8')) : [];
  const index = build(path.resolve(out), { community });
  console.log(`${index.plugins.length} plugins → ${path.resolve(out)}/index.json`);
}
