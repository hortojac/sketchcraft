#!/usr/bin/env node
// See-through materials (#797) in a real page on the browser engine: the slider, glass, what is behind a pane is seen, the
// pane can still be clicked, and only what was picked changes.
//   node tools/ui-tests/see-through.mjs            (or: node tools/ui-tests/run.mjs see-through)
//   CLEAR_SHOTS=dir  also saves screenshots there.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { launch, ROOT } from '../demos/lib.mjs';
import { checker, ENGINE_FILE, until, wait } from './group-lib.mjs';

const PORT = Number(process.env.CLEAR_PAGE_PORT ?? 8098);
const PAGE = `http://127.0.0.1:${PORT}/`;
const SHOTS = process.env.CLEAR_SHOTS;
const { check: ok, failures } = checker();
const check = (what, good, more = '') => ok(good, what, more);
if (!fs.existsSync(ENGINE_FILE)) {
  console.log(`skip: needs ${path.relative(ROOT, ENGINE_FILE)}`);
  process.exit(0);
}
const vite = spawn('npx', ['vite', '--port', String(PORT), '--strictPort', '--host', '127.0.0.1'], { cwd: path.join(ROOT, 'app'), stdio: 'ignore', detached: true, env: { ...process.env, VITE_ENGINE: 'wasm' } });
const stop = () => {
  try {
    process.kill(-vite.pid);
  } catch {
    /* gone already */
  }
};
process.on('exit', stop);
if (!(await until(() => fetch(PAGE).then((r) => r.ok), 60_000))) throw new Error('the dev page did not start');

const browser = await launch();
const problems = [];
const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
page.setDefaultTimeout(15_000);
page.on('pageerror', (e) => problems.push(e.message));
await page.addInitScript(() => localStorage.setItem('sketchcraft.workspaceEdits', JSON.stringify({ model: { showLeft: true } })));
const run = (c) => page.evaluate((c) => window.__sketchcraftRun(c), c);
const good = async (c) => {
  const r = await run(c);
  if (!r.ok) throw new Error(`${JSON.stringify(c)}: ${JSON.stringify(r)}`);
  return r;
};
const shot = async (name) => SHOTS && (fs.mkdirSync(SHOTS, { recursive: true }), page.screenshot({ path: path.join(SHOTS, name) }));
/** an upright slab across the view: `half` wide and high each way, at `y` */
const slab = async (name, half, y, color) => {
  const g = (await good({ cmd: 'begin_group', name })).group;
  const f = (await good({ cmd: 'polygon', points: [[-half, y, -half], [half, y, -half], [half, y, half], [-half, y, half]] })).face;
  await good({ cmd: 'push_pull', face: f, distance: 0.1 });
  await good({ cmd: 'end_group' });
  await good({ cmd: 'paint', ids: [g], color });
  return g;
};
/** the colour in the middle of the view, or `up` pixels above it (and off the blue axis) */
const middle = async (up = 0) => {
  await wait(700);
  const box = await page.locator('.viewport canvas').first().boundingBox();
  const at = { x: Math.round(box.x + box.width / 2) + (up ? 25 : -2), y: Math.round(box.y + box.height / 2) - 2 - up };
  const png = (await page.screenshot({ clip: { ...at, width: 4, height: 4 } })).toString('base64');
  return page.evaluate(async (b) => {
    const img = new Image();
    img.src = `data:image/png;base64,${b}`;
    await img.decode();
    const c = document.createElement('canvas').getContext('2d');
    c.drawImage(img, 0, 0);
    return [...c.getImageData(1, 1, 1, 1).data].slice(0, 3);
  }, png);
};
/** wait for what the view shows to be so: [was it, the last colour seen] */
const seen = async (good, up = 0) => {
  let c = null;
  const was = await until(async () => good((c = await middle(up))), 8000);
  return [!!was, String(c)];
};
/** the red wall behind is in it: more red than the pane has by itself */
const reddish = ([r]) => r > bare + 20;
let bare = 255;
const slide = async (v) => {
  await page.getByTestId('see-through').fill(String(v));
  await page.getByTestId('see-through').press('Shift');
};

try {
  await page.goto(PAGE);
  await page.waitForFunction(() => window.__sketchcraftRun && document.querySelector('.viewport canvas'), null, { timeout: 60_000 });
  await good({ cmd: 'new' });
  // a red wall behind a blue pane, seen from the front
  await slab('Wall', 3, 4, [0.9, 0.1, 0.1]);
  await slab('Pane', 2, 0, [0.2, 0.4, 0.9]);
  await page.keyboard.press('Escape');
  await page.getByText('front', { exact: true }).locator('visible=true').first().click();
  await page.getByText('fit', { exact: true }).locator('visible=true').first().click();
  await wait(1200);
  const solid = await middle();
  bare = solid[0];
  check('a solid pane hides the wall', solid[2] > solid[0] + 40, String(solid));

  const box = await page.locator('.viewport canvas').first().boundingBox();
  const click = () => page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await click();
  await wait(500);
  await page.getByTestId('cb-tab-attributes').click();
  await shot('1-solid.png');
  const selected = () => page.locator('.panel.right').getByText('Pane', { exact: true }).first().isVisible();
  const pct = () => page.getByTestId('see-through').inputValue();
  const away = async () => (await page.mouse.click(box.x + box.width - 40, box.y + box.height - 120), wait(300));
  const pick = async () => {
    await click();
    await wait(500);
    if (!(await page.getByTestId('see-through').isVisible())) await page.locator('.model-paint > summary').click(); // (it folds when nothing is picked)
  };
  await page.locator('.model-paint > summary').click();
  await slide(70);
  await until(async () => (await pct()) === '70', 4000);
  await shot('2-slider.png');
  await away();
  await shot('3-through.png');
  check('the wall shows through the pane', ...(await seen(reddish)));
  await pick();
  check('the pane can still be picked, and says how clear it is', (await selected()) && !!(await until(async () => (await pct()) === '70', 8000)), await pct());
  await page.keyboard.press('ControlOrMeta+z');
  await away();
  check('one Undo takes it back', ...(await seen((c) => !reddish(c))));

  // glass from the finishes is clear with nothing else said, and 0% makes it solid
  await pick();
  await page.getByText('Glass', { exact: true }).locator('visible=true').first().click();
  await wait(800);
  check('Glass starts clear', !!(await until(async () => (await pct()) === '65', 8000)), await pct());
  await away();
  check('and the wall shows through it', ...(await seen(reddish)));
  await shot('4-glass.png');
  await pick();
  await slide(0);
  await away();
  check('0% is solid, for glass too', ...(await seen((c) => !reddish(c))));

  // the app's own window, in a wall, with something red in the room
  await good({ cmd: 'new' });
  const house = (await good({ cmd: 'wall', points: [[-2, 0, 0], [2, 0, 0]] })).group;
  const host = (await good({ cmd: 'faces' })).faces.find((f) => f.group === house && f.normal[1] < -0.9).id;
  await good({ cmd: 'opening', kind: 'window', host, at: [0, 0, 1.4], width: 1.6, height: 1.6, sill: 0.5 });
  await slab('Wall', 3, 4, [0.9, 0.1, 0.1]);
  await page.getByText('front', { exact: true }).locator('visible=true').first().click();
  await page.getByText('fit', { exact: true }).locator('visible=true').first().click();
  await wait(1200);
  await shot('5-window.png');
  check("the room shows through the app's own window", ...(await seen((c) => c[0] > c[2] + 40 && c[1] > 90, 90)));
  await page.getByText('iso', { exact: true }).locator('visible=true').first().click();
  await wait(1200);
  await shot('6-window-iso.png');
} catch (e) {
  check('the story ran to its end', false, e.stack);
  await shot('failed.png');
}
check('no errors in the page', !problems.length, problems.join('\n'));
await browser.close();
stop();
console.log(failures() ? `${failures()} failed` : 'all good');
process.exit(failures() ? 1 : 0);
