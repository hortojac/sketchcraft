#!/usr/bin/env node
// Measuring furniture from one photo and one known size (#357), as a person does it: a photo of a chest of drawers (36 x 18 x
// 30 in), the lines dragged onto its edges, "36in" typed for its width, and its height, depth and a drawer read off
// the photo within a few percent. Done puts them in the model as dimensions, and the Tape Measure reads the same.
//   node tools/ui-tests/run.mjs photo-measure
import fs from 'node:fs';
import path from 'node:path';
import { launch, PAGE, pageExec } from '../demos/lib.mjs';
import { CHEST, chestPhoto, chestPixel } from '../demos/setups.mjs';

if (!process.env.SKETCHCRAFT_DOC) {
  console.error('Set SKETCHCRAFT_DOC to a scratch model path (and run the bridge with the same); tools/ui-tests/run.mjs does.');
  process.exit(2);
}
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (ok, what, more = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${!ok && more ? ` (${more})` : ''}`);
  if (!ok) failed++;
};
const photo = await chestPhoto();
const b = await launch();
const ctx = await b.newContext({ locale: 'en-US', viewport: { width: 1500, height: 950 } });
await ctx.addInitScript(() => localStorage.setItem('sketchcraft.help', 'off'));
const p = await ctx.newPage();
const problems = [];
p.on('pageerror', (e) => problems.push(String(e)));
await p.goto(PAGE);
await p.waitForSelector('.viewport canvas', { state: 'attached' });
await wait(600);
await pageExec(p, { cmd: 'units', units: 'in' });
await p.reload();
await p.waitForSelector('.viewport canvas', { state: 'attached' });
await wait(600);
const shot = async (name) => {
  if (!process.env.SHOT_DIR) return;
  fs.mkdirSync(process.env.SHOT_DIR, { recursive: true });
  await p.screenshot({ path: path.join(process.env.SHOT_DIR, `photo-measure-${name}.png`) });
};

await p.getByRole('tab', { name: 'Previz', exact: true }).click(); // Match photo is under its scenes
await wait(500);
await p.locator('.photo-actions input[type=file]').setInputFiles(photo);
await p.waitForSelector('.matchphoto image');
await wait(300);

// the photo on the screen, and a hand that is up to a pixel of the photo off
const im = await p.locator('.matchphoto svg > image').first().boundingBox();
let n = 0;
const at = (q) => {
  const [x, y] = chestPixel(q);
  n++;
  return [im.x + ((x + Math.sin(n * 2.1)) / CHEST.width) * im.width, im.y + ((y + Math.sin(n * 3.7)) / CHEST.height) * im.height];
};
const drag = async (handle, q, mid) => {
  const h = await handle.boundingBox();
  const [x, y] = at(q);
  await p.mouse.move(h.x + h.width / 2, h.y + h.height / 2);
  await p.mouse.down();
  await p.mouse.move(x - 5, y - 5);
  await p.mouse.move(x, y);
  if (mid) await mid();
  await p.mouse.up();
};
const svg = p.locator('.matchphoto svg');
const ends = (color) => svg.locator(`circle[r="7"][stroke="${color}"]`);
const line = async (handles, i, from, to, mid) => {
  await drag(handles.nth(i * 2), from, mid);
  await drag(handles.nth(i * 2 + 1), to);
};
const { w, d, h } = CHEST;
await line(ends('#e5484d'), 0, [0, 0, 0], [-w, 0, 0], async () => {
  check((await svg.locator('.mp-loupe').count()) === 1, 'while a handle is dragged, a magnifier shows the photo under it');
  await shot('magnifier');
});
check((await svg.locator('.mp-loupe').count()) === 0, 'and goes when it is let go');
await line(ends('#e5484d'), 1, [0, 0, h], [-w, 0, h]);
await line(ends('#30a46c'), 0, [0, 0, 0], [0, d, 0]);
await line(ends('#30a46c'), 1, [0, 0, h], [0, d, h]);
await p.getByRole('button', { name: /Add blue lines/ }).click();
await line(ends('#3e63dd'), 0, [0, 0, 0], [0, 0, h]);
await line(ends('#3e63dd'), 1, [-w, 0, 0], [-w, 0, h]);
await drag(svg.locator('circle[fill="#f5d90a"]'), [0, 0, 0]);

// the one size that is known: the top is 36 in wide
check((await p.getByRole('button', { name: /Measure another size/ }).count()) === 0, 'without a known size there is nothing to measure by');
const known = p.getByRole('textbox', { name: 'Known size' });
await known.fill('wide');
check((await known.getAttribute('aria-invalid')) === 'true', 'a size that is no length is marked');
await line(svg.locator('[data-size="known"] circle'), 0, [0, 0, h], [-w, 0, h]);
await known.fill('36in');

const add = p.getByRole('button', { name: /Measure another size/ });
const measure = async (i, from, to, face) => {
  await add.click();
  await line(svg.locator(`[data-size="${i}"] circle`), 0, from, to);
  if (face) await p.getByRole('combobox', { name: `Face: ${'ABC'[i]}` }).selectOption(face);
};
await measure(0, [0, 0, 0], [0, 0, h]);
await measure(1, [0, 0, 15], [0, d, 15], 'side');
await measure(2, [-2, 0, 2], [-2, 0, 10]);
// 29 7/8" as a number
const inches = (s) => s.replace(/"/g, '').trim().split(/\s+/).reduce((t, x) => t + (x.includes('/') ? x.split('/')[0] / x.split('/')[1] : Number(x)), 0);
const read = async (i) => inches(await p.locator('.mp-row output').nth(i).innerText());
const near = async (i, real, what) => {
  const got = await read(i);
  check(Math.abs(got / real - 1) < 0.04, `${what} reads ${got} in, really ${real}`);
  return got;
};
const height = await near(0, h, 'its height');
await near(1, d, 'its depth');
await near(2, 8, 'a drawer front');
await shot('measured');

// the wrong face says so
await p.getByRole('combobox', { name: 'Face: Known size' }).selectOption('flat');
await wait(100);
check((await read(0)) !== height, 'the known size on another face gives other sizes');
await p.getByRole('combobox', { name: 'Face: Known size' }).selectOption('front');
check((await read(0)) === height, 'and back');

await p.locator('.mp-panel').getByRole('button', { name: 'Done' }).click();
await p.waitForSelector('.matchphoto', { state: 'detached' });
await wait(900);
const info = await pageExec(p, { cmd: 'info' });
check((info.views ?? []).length === 1, 'the photo is a scene to model over');
const labels = await p.evaluate(() => [...document.querySelectorAll('.viewport *')].map((e) => (e.childElementCount === 0 ? e.textContent.trim() : '')).filter((t) => /^[\d\s/]+"$/.test(t)));
check(labels.length === 3 && Math.abs(inches(labels[0]) - height) < 0.2, 'and the three sizes are dimensions in the model', JSON.stringify(labels));
await shot('model');
await pageExec(p, { cmd: 'undo' });
const after = await pageExec(p, { cmd: 'info' });
check((after.views ?? []).length === 0, 'all of it is one undo');

check(problems.length === 0, 'no errors on the page', problems.join(' | '));
await b.close();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
