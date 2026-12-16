#!/usr/bin/env node
// Stands in for the photo scan helper in tests (SKETCHCRAFT_PHOTOSCAN): says the same lines, and its "scan" is a chest of
// drawers on four legs with uneven surfaces and no bottom, lying the way a real one does (y up, turned, at a size of its own).
import fs from 'node:fs';
import path from 'node:path';

const [, , photos, out] = process.argv;
if (photos === '--check') process.exit(0);
const boxes = [[[-0.4, -0.225, 0.12], [0.4, 0.225, 0.9]], [[-0.42, -0.24, 0.9], [0.42, 0.24, 0.93]]];
for (const x of [-1, 1]) for (const y of [-1, 1]) boxes.push([[x * 0.36 - 0.025, y * 0.185 - 0.025, 0], [x * 0.36 + 0.025, y * 0.185 + 0.025, 0.12]]);
const v = [], f = [], K = 20;
for (const [lo, hi] of boxes) for (let a = 0; a < 3; a++) for (const side of [0, 1]) {
  if (a === 2 && !side && lo[2] === 0) continue; // no photo sees under the feet
  const [b, c] = [(a + 1) % 3, (a + 2) % 3], first = v.length + 1;
  for (let i = 0; i <= K; i++) for (let j = 0; j <= K; j++) {
    const p = [0, 0, 0];
    p[a] = side ? hi[a] : lo[a];
    p[b] = lo[b] + ((hi[b] - lo[b]) * i) / K;
    p[c] = lo[c] + ((hi[c] - lo[c]) * j) / K;
    const n = p.map((q, k) => q + Math.sin(p[0] * 91 + p[1] * 47 + p[2] * 69 + k * 2) * 0.0015);
    const [co, si] = [Math.cos(0.6), Math.sin(0.6)], [x, y, z] = [n[0] * co - n[1] * si, n[0] * si + n[1] * co, n[2]];
    v.push([x, z, -y].map((q) => (q * 0.7).toFixed(5)));
  }
  for (let i = 0; i < K; i++) for (let j = 0; j < K; j++) {
    const q = [first + i * (K + 1) + j, first + (i + 1) * (K + 1) + j, first + (i + 1) * (K + 1) + j + 1, first + i * (K + 1) + j + 1];
    f.push(side ? q : q.reverse());
  }
}
console.log('skipped photo 3: blurry');
let done = 0;
const t = setInterval(() => {
  done += 0.1;
  console.log(`progress ${done.toFixed(3)}`);
  if (done < 1) return;
  clearInterval(t);
  fs.writeFileSync(path.join(out, 'scan.obj'), v.map((p) => `v ${p.join(' ')}`).join('\n') + '\n' + f.map((q) => `f ${q.join(' ')}`).join('\n') + '\n');
  console.log(`done ${out}`);
}, Number(process.env.PRETEND_STEP ?? 300));
