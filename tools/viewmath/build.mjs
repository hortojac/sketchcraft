#!/usr/bin/env node
// Build viewmath/ (the 3D view's per-move maths, in Rust) as the WebAssembly module the window loads, and write it to
// app/src/viewmath.wasm.ts, and the same module as plain JavaScript in app/src/viewmath.plain.ts, for a web view whose
// policy blocks WebAssembly (macOS 10.15, #665). Both are checked in, so working on the interface needs no Rust; CI builds
// them again and fails when they differ.
//   node tools/viewmath/build.mjs           write it (after changing viewmath/src)
//   node tools/viewmath/build.mjs --check   only compare
// Needs the Rust version in rust-toolchain.toml with its wasm32-unknown-unknown target:
//   rustup target add wasm32-unknown-unknown --toolchain <version>
// and wasm2js (binaryen, pinned in package.json here):
//   npm ci --ignore-scripts --prefix tools/viewmath
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const version = /^channel *= *"(.+)"/m.exec(fs.readFileSync(path.join(ROOT, 'rust-toolchain.toml'), 'utf8'))[1];
const which = (tool) => execFileSync('rustup', ['which', '--toolchain', version, tool], { encoding: 'utf8' }).trim();
const target = path.join(process.env.CARGO_TARGET_DIR ?? path.join(ROOT, 'target'), 'viewmath');
const TRIPLE = 'wasm32-unknown-unknown';

// the exact compiler (a cargo from elsewhere on the PATH would give other bytes), and only what WebAssembly had from the
// start: the app's window on macOS 10.15 is Safari 13's (#665)
const env = { ...process.env, RUSTC: which('rustc'), RUSTFLAGS: '-C target-cpu=mvp -C link-arg=--export=__heap_base -C link-arg=-zstack-size=65536 -C strip=symbols' };
delete env.CARGO_ENCODED_RUSTFLAGS;
const profile = ['lto="fat"', 'codegen-units=1', 'panic="abort"'].flatMap((x) => ['--config', `profile.release.${x}`]);
execFileSync(which('cargo'), ['build', '--locked', '--release', '-p', 'sketchcraft-viewmath', '--lib', '--target', TRIPLE, '--target-dir', target, ...profile], { cwd: ROOT, env, stdio: 'inherit' });

const bin = path.join(ROOT, 'tools/viewmath/node_modules/binaryen/bin');
if (!fs.existsSync(bin)) {
  console.error('viewmath: binaryen is not installed. Run: npm ci --ignore-scripts --prefix tools/viewmath');
  process.exit(1);
}
const binaryen = (tool, ...args) => execFileSync(process.execPath, [path.join(bin, tool), ...args], { stdio: 'inherit' });
// Rust's own library (sin, cos) comes compiled, with two kinds of newer instructions: rewrite those as older ones. The
// second run does nothing but refuse a module that has any left.
const built = path.join(target, 'viewmath.wasm');
binaryen('wasm-opt', path.join(target, TRIPLE, 'release/viewmath.wasm'), '--enable-bulk-memory', '--enable-nontrapping-float-to-int', '--llvm-memory-copy-fill-lowering', '--llvm-nontrapping-fptoint-lowering', '-o', built);
binaryen('wasm-opt', built, '--quiet', '--mvp-features', '-o', path.join(target, 'viewmath.checked.wasm'));
const bytes = fs.readFileSync(built);

const module = new WebAssembly.Module(bytes);
const names = WebAssembly.Module.exports(module).map((e) => e.name);
// a table of functions is there only for std's panic messages, which need newer WebAssembly (see viewmath/src/lib.rs)
const sections = new Set();
for (let i = 8; i < bytes.length; ) {
  sections.add(bytes[i++]);
  let size = 0;
  for (let shift = 0, b = 0x80; b & 0x80; shift += 7) size |= ((b = bytes[i++]) & 0x7f) << shift;
  i += size;
}
const ELEMENTS = 9;
if (WebAssembly.Module.imports(module).length || sections.has(ELEMENTS)) {
  console.error('viewmath: something in viewmath/src can panic or call out, so the module would not load in older web views. Use `get` rather than `[i]`.');
  process.exit(1);
}

const plainFile = path.join(target, 'viewmath.plain.js');
binaryen('wasm2js', '-O2', built, '-o', plainFile);

const made = `// Made by tools/viewmath/build.mjs from viewmath/ (Rust ${version}). Don't edit it: change the Rust and run that again.\n`;
const files = {
  'app/src/viewmath.wasm.ts': `${made}export const VIEWMATH =\n  "${bytes.toString('base64')}";\n`,
  'app/src/viewmath.plain.ts': `${made}/* eslint-disable */\n// @ts-nocheck\n${fs.readFileSync(plainFile, 'utf8').trim()}\n`,
};
const check = process.argv.includes('--check');
let stale = 0;
for (const [name, text] of Object.entries(files)) {
  const at = path.join(ROOT, name);
  if (!check) fs.writeFileSync(at, text);
  else if (!fs.existsSync(at) || fs.readFileSync(at, 'utf8') !== text) {
    console.error(`viewmath: ${name} is not what viewmath/ builds. Run: node tools/viewmath/build.mjs`);
    stale++;
  }
}
if (stale) process.exit(1);
console.log(`viewmath: ${check ? 'up to date' : 'written'}, ${bytes.length} bytes of WebAssembly (${names.filter((n) => !/^(memory|__)/.test(n)).join(', ')})`);
