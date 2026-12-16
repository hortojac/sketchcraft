#!/usr/bin/env node
// Photo scan (#591) as a person does it: choose a folder of photos, make the scan, type one real size, stand it another way
// and back, keep only the flat faces, and Cancel takes everything back. The program that reads the photos is a stand-in
// (tools/photoscan/pretend.mjs), since the real one needs a Mac and minutes.
//   node tools/ui-tests/run.mjs photo-scan
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { launch, PAGE, pageExec } from '../demos/lib.mjs';

if (!process.env.SKETCHCRAFT_DOC) {
  console.error('Set SKETCHCRAFT_DOC to a scratch model path (and run the bridge with the same); tools/ui-tests/run.mjs does.');
  process.exit(2);
}
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (ok, what, more = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${!ok && more !== '' ? ` (${more})` : ''}`);
  if (!ok) failed++;
};
const photos = fs.mkdtempSync(path.join(os.tmpdir(), 'scan-photos-'));
for (let i = 0; i < 12; i++) fs.writeFileSync(path.join(photos, `IMG_${i}.jpg`), 'x');
const few = fs.mkdtempSync(path.join(os.tmpdir(), 'scan-few-'));
fs.writeFileSync(path.join(few, 'a.jpg'), 'x');

const b = await launch();
const ctx = await b.newContext({ locale: 'en-US', viewport: { width: 1500, height: 950 } });
await ctx.addInitScript(() => localStorage.setItem('sketchcraft.help', 'off'));
const p = await ctx.newPage();
const problems = [];
p.on('pageerror', (e) => problems.push(String(e)));
await p.goto(PAGE);
await p.waitForSelector('.viewport canvas', { state: 'attached' });
await wait(600);
await pageExec(p, { cmd: 'new' });
await pageExec(p, { cmd: 'units', units: 'cm' });
await p.reload();
await p.waitForSelector('.viewport canvas', { state: 'attached' });
await wait(600);
const shot = async (name) => {
  if (!process.env.SHOT_DIR) return;
  fs.mkdirSync(process.env.SHOT_DIR, { recursive: true });
  await p.screenshot({ path: path.join(process.env.SHOT_DIR, `photo-scan-${name}.png`) });
};
const info = () => pageExec(p, { cmd: 'info' });
const panel = p.locator('.scan-panel');
const choose = async (dir) => {
  await panel.getByRole('button', { name: /Choose the folder/ }).click();
  const box = p.getByRole('dialog').getByRole('textbox');
  await box.fill(dir);
  await box.press('Enter');
  await wait(300);
};

await p.getByRole('tab', { name: 'Previz', exact: true }).click();
await wait(400);
await p.getByRole('button', { name: /Photo scan/ }).click();
await panel.waitFor();
await choose(few);
check((await panel.getByRole('button', { name: 'Make the scan' }).count()) === 0, 'one photo is not enough, and it says so', await panel.innerText());
await choose(photos);
check(/12 photos/.test(await panel.innerText()), 'the photos are counted');
await shot('choose');
await panel.getByRole('button', { name: 'Make the scan' }).click();
await wait(1300);
check((await panel.locator('progress').count()) === 1, 'a bar follows the scan');
await shot('working');
const before = await info();
await p.waitForFunction(() => /follow \d+%/.test(document.querySelector('.scan-panel')?.textContent ?? ''), null, { timeout: 60000 });
await wait(900);
let now = await info();
check(now.faces > before.faces + 20, 'the scan comes in as flat faces', JSON.stringify([before.faces, now.faces]));
check(/could not be used: 1/.test(await panel.innerText()), 'photos that were no use are mentioned');

await panel.getByRole('textbox', { name: 'Real size' }).fill('93cm');
await panel.getByRole('textbox', { name: 'Real size' }).press('Enter');
await wait(1500);
const sizes = async () => [...(await panel.innerText()).matchAll(/Now ([\d.]+).* wide, ([\d.]+).* deep, ([\d.]+).* high/g)][0]?.slice(1).map(Number) ?? [];
const s = await sizes();
check(Math.abs(s[0] - 84) < 1.5 && Math.abs(s[1] - 48) < 1.5 && Math.abs(s[2] - 93) < 0.1, 'one size gives the others: 84 x 48 x 93 cm', s.join(' x '));
await shot('placed');

await panel.getByRole('button', { name: 'Turn' }).click();
await wait(1200);
const turned = await sizes();
check(Math.abs(turned[0] - s[1]) < 0.5 && Math.abs(turned[1] - s[0]) < 0.5, 'Turn swaps its width and depth', turned.join(' x '));
for (let i = 0; i < 3; i++) (await panel.getByRole('button', { name: 'Turn' }).click(), await wait(1200));
check((await info()).faces === (await info()).faces && (await sizes()).join() === s.join(), 'four turns and it stands as it did');
const faces = (await info()).faces;

await panel.getByRole('radio', { name: 'Flat faces' }).click();
await wait(1500);
await shot('faces');
now = await info();
check(now.faces === faces, 'each change replaces the last one, it does not add another', JSON.stringify([faces, now.faces]));

// something of the person's own in between is never undone
await pageExec(p, { cmd: 'rect', from: [3, 3, 0], to: [4, 4, 0] });
const mine = (await info()).faces;
await panel.getByRole('button', { name: 'Cancel' }).click();
await wait(600);
check((await info()).faces === mine, 'Cancel leaves what was drawn since alone', JSON.stringify([mine, (await info()).faces]));
await pageExec(p, { cmd: 'undo' });

// from a scan made elsewhere, and cancelled
const model = (await info()).faces;
await p.getByRole('button', { name: /Photo scan/ }).click();
await panel.getByRole('button', { name: /Open a scan/ }).click();
const bad = path.join(few, 'bad.obj');
fs.writeFileSync(bad, 'v 0 0 0\n');
await p.getByRole('dialog').getByRole('textbox').fill(bad);
await p.getByRole('dialog').getByRole('textbox').press('Enter');
await wait(800);
check(/no faces/.test(await panel.getByRole('alert').innerText()), 'a file that is no scan says why');
await panel.getByRole('button', { name: 'Cancel' }).click();
await wait(400);
check((await info()).faces === model, 'and nothing changed');

check(problems.length === 0, 'no errors on the page', problems.join(' | '));
await b.close();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
