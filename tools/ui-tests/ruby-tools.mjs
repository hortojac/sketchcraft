#!/usr/bin/env node
// A SketchUp Ruby extension's own tool, used as a person does (#37): picked by name, driven by the mouse, its form
// filled in halfway through a click, Esc, Undo, and what it keeps between runs. Against a scratch model:
//   node tools/ui-tests/run.mjs ruby-tools
import fs from 'node:fs';
import path from 'node:path';
import { launch, PAGE, pageExec, pageScene, ROOT } from '../demos/lib.mjs';

if (!process.env.SKETCHCRAFT_DOC) {
  console.error('Set SKETCHCRAFT_DOC to a scratch model path (and run the bridge with the same); tools/ui-tests/run.mjs does.');
  process.exit(2);
}
let failed = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failed++;
};
const b = await launch();
const problems = [];
const ctx = await b.newContext({ locale: 'en-US', viewport: { width: 1500, height: 950 } });
const p = await ctx.newPage();
p.on('pageerror', (e) => problems.push(String(e)));
const X = (c) => pageExec(p, c);
const shot = (name) => (process.env.SHOT_DIR ? p.screenshot({ path: path.join(process.env.SHOT_DIR, `ruby-tools-${name}.png`) }) : null);
const until = async (f, ms = 15000) => {
  for (let t = 0; t < ms; t += 150) {
    if (await f()) return true;
    await p.waitForTimeout(150);
  }
  return false;
};

await p.goto(PAGE);
await p.waitForSelector('.viewport canvas');
for (const f of ['box_tool', 'bezier_tool', 'edge_tools', 'edge_lib']) {
  const r = await X({ cmd: 'install_plugin', data: fs.readFileSync(path.join(ROOT, `tools/ruby-tests/ext/${f}.rb`)).toString('base64'), name: `${f}.rb`, replace: true });
  check(r.ok, `install ${f}.rb`);
}
await X({ cmd: 'new' });
await p.reload();
await p.waitForSelector('.viewport canvas');
const camera = () =>
  p.evaluate(() => {
    const T = window.__sketchcraftView.current;
    T.controls.target.set(1, 1, 0);
    T.persp.position.set(1, -5, 6);
    T.persp.lookAt(1, 1, 0);
    T.controls.update();
  });
await camera();
const px = (pt) =>
  p.evaluate(([x, y, z]) => {
    const T = window.__sketchcraftView.current;
    const v = T.camera.position.clone().set(x, y, z).project(T.camera);
    const r = document.querySelector('.viewport canvas').getBoundingClientRect();
    return [r.left + ((v.x + 1) / 2) * r.width, r.top + ((1 - v.y) / 2) * r.height];
  }, pt);
const move = async (...pt) => {
  const [x, y] = await px(pt);
  await p.mouse.move(x, y, { steps: 4 });
};
const click = async (...pt) => {
  await move(...pt);
  await p.mouse.down();
  await p.mouse.up();
};
const coach = () => p.evaluate(() => document.querySelector('.coach')?.innerText ?? '');
const hint = (re) => until(async () => re.test(await coach()));
// Shift+S, its name, Enter: how any command is found
const start = async (name) => {
  await p.keyboard.press('Shift+S');
  await p.keyboard.type(name, { delay: 10 });
  // the first time, the script (and SketchCraft's Ruby layer) is being compiled: a good ten seconds
  const there = await until(() => p.evaluate((n) => [...document.querySelectorAll('.palette [role=option], [role=listbox] [role=option]')].some((e) => e.innerText.includes(n)), name), 60000);
  check(there, `${name} is among the commands`);
  await p.keyboard.press('Enter');
};
const boxes = async () => (await X({ cmd: 'info' })).groups.filter((g) => /^Box \d/.test(g.name)).map((g) => g.name);
const drawn = () => p.evaluate(() => window.__sketchcraftView.current.preview.children.length);

await start('Box by two corners');
check(await hint(/Click the first corner/), `the tool is in hand and says what to do: ${(await coach()).replace(/\n/g, ' | ')}`);
await click(0, 0, 0);
await move(2, 1, 0);
check(await hint(/opposite corner/), 'its hint follows what it waits for');
check(await until(async () => (await drawn()) > 0), 'what it draws is in the view');
await move(2.01, 1.01, 0);
const box = () => p.evaluate(() => [...document.querySelectorAll('.measure, .measure input')].map((e) => e.innerText || e.value || e.placeholder).join(' '));
check(await until(async () => /Width[^0-9]*(79|8\d)/.test(await box())), `its width is in the Measurements box (${(await box()).replace(/\n/g, ' ')})`);
await shot('drawing');
await click(2, 1, 0);
const form = p.locator('.modal, [role=dialog]').filter({ hasText: 'Height' });
check(await form.waitFor({ timeout: 10000 }).then(() => true, () => false), 'the form it opens in the middle of the click is shown');
await form.locator('input').first().fill('30');
await shot('form');
await form.locator('button[type=submit], .btn.primary').last().click();
check(await until(async () => (await boxes()).length === 1), `the click built one box (${await boxes()})`);
const part = (await X({ cmd: 'parts' })).parts.find((q) => q.name === 'Box 1');
check(!!part && Math.abs(Math.min(...part.size) - 30 * 0.0254) < 0.01, `30 in high, as typed (${JSON.stringify(part?.size)})`);
await shot('built');

// the tool is still in hand: a second box, with the height it remembers
await click(0, 1.5, 0);
await click(1, 2.2, 0);
await form.waitFor({ timeout: 10000 });
check((await form.locator('input').first().inputValue()) === '30', 'the second time it offers the last height');
await p.keyboard.press('Enter');
check(await until(async () => (await boxes()).length === 2), `a second box, counted from what is kept in the model (${await boxes()})`);
await p.keyboard.press(process.platform === 'darwin' ? 'Meta+z' : 'Control+z');
check(await until(async () => (await boxes()).length === 1), 'Undo takes the second box away in one step');

// Esc: the first one goes to the tool, the next one puts it down
await click(0, 1.5, 0);
check(await hint(/opposite corner/), 'a third box is begun');
await p.keyboard.press('Escape');
check(await hint(/Click the first corner/), 'Esc starts the box over');
await p.keyboard.press('Escape');
check(await until(async () => !/Box by two corners/.test(await coach())), 'Esc again puts the tool down');
check((await drawn()) === 0 || (await boxes()).length === 1, 'and nothing was built');

// a tool that takes typed values and Enter
await X({ cmd: 'new' });
await camera();
await start('Bezier tool');
check(await hint(/Click control points/), 'the second extension’s tool is in hand');
for (const c of [[0, 0, 0], [1, 2, 0], [2, 0, 0]]) await click(...c);
await p.keyboard.type('6');
await p.keyboard.press('Enter');
await p.waitForTimeout(500);
await p.mouse.move(700, 500);
await p.keyboard.press('Enter');
const edges = async () => (await pageScene(p)).edges.length / 6;
check(await until(async () => (await edges()) === 6), `the curve has the 6 pieces typed (${await edges()})`);
await shot('curve');
// picking another tool puts it down
await p.keyboard.press('l');
check(await until(async () => !/Bezier/.test(await coach())), 'picking Line puts it down');
// an extension that edits what is there, with its helpers in another extension
await p.keyboard.press('Escape');
await X({ cmd: 'new' });
await X({ cmd: 'rect', from: [0, 0, 0], to: [2, 2, 0] });
await X({ cmd: 'line', points: [[1, 0, 0], [1, 2, 0]] });
await camera();
await start('Merge flat faces');
check(await until(async () => (await X({ cmd: 'faces' })).faces.length === 1), 'Merge flat faces made the two halves one');
await shot('merged');
await p.keyboard.press('Escape');
await p.keyboard.press(process.platform === 'darwin' ? 'Meta+z' : 'Control+z');
check(await until(async () => (await X({ cmd: 'faces' })).faces.length === 2), 'and Undo splits it again in one step');
check(!problems.length, `no errors on the page ${problems.slice(0, 2)}`);
for (const id of ['box-tool', 'bezier-tool', 'edge-tools', 'edge-lib']) await X({ cmd: 'remove_plugin', id });
await b.close();
console.log(failed ? `\n${failed} failed` : '\nall passed');
process.exit(failed ? 1 : 0);
