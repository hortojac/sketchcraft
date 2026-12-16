#!/usr/bin/env node
// Build the photo scan helper (photoscan.swift) with the Mac's own compiler, for both kinds of Mac.
//   node tools/photoscan/build.mjs          into app/src-tauri/bin (the app's bundle takes it from there), and beside the
//                                           programs in target/ so that a development build finds it
// Anywhere but on a Mac there is nothing to build. Needs Xcode or its Command Line Tools.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

if (process.platform !== 'darwin') process.exit(0);
const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const run = (cmd, ...args) => execFileSync(cmd, args, { stdio: ['ignore', 'inherit', 'inherit'] });
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'photoscan-'));
try {
  const parts = ['arm64', 'x86_64'].map((arch) => {
    const out = path.join(tmp, arch);
    run('xcrun', 'swiftc', '-O', '-target', `${arch}-apple-macos13.0`, path.join(here, 'photoscan.swift'), '-o', out);
    return out;
  });
  const both = path.join(tmp, 'photoscan');
  run('lipo', '-create', ...parts, '-output', both);
  // signed for this computer, as the app itself is until a release signs both
  run('codesign', '--force', '--sign', '-', both);
  const to = [path.join(root, 'app/src-tauri/bin'), ...['debug', 'release'].map((d) => path.join(root, 'target', d)).filter((d) => fs.existsSync(d))];
  for (const dir of to) {
    fs.mkdirSync(dir, { recursive: true });
    // a new file each time: macOS remembers the signature of the old one
    fs.rmSync(path.join(dir, 'photoscan'), { force: true });
    fs.copyFileSync(both, path.join(dir, 'photoscan'));
  }
  console.log(`photoscan: ${Math.round(fs.statSync(both).size / 1024)} KB`);
} finally {
  fs.rmSync(tmp, { recursive: true, force: true });
}
