#!/usr/bin/env node
// The model inside a Layout viewport (#628), in a real browser: double-click a viewport and the mouse orbits, pans and
// zooms the model in it while the frame and the page stay; a view to scale keeps its scale until Zoom is picked; Esc or
// a click outside saves the visit as one undo step; Ctrl+Z inside puts the view back; the Inspector says it is a custom
// view and resets it.
//   SHOT_DIR=/some/folder node tools/ui-tests/viewport-look.mjs
// SKETCHCRAFT_DOC must be set (and the bridge run with the same).
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { launch, PAGE, pageExec } from '../demos/lib.mjs';

if (!process.env.SKETCHCRAFT_DOC) {
  console.error('Set SKETCHCRAFT_DOC to a scratch model path (and run the bridge with the same).');
  process.exit(2);
}
const shots = process.env.SHOT_DIR ?? fs.mkdtempSync(path.join(os.tmpdir(), 'sc-shots-'));
fs.mkdirSync(shots, { recursive: true });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failed++;
};
const until = async (f, ms = 8000) => {
  const t0 = Date.now();
  let v;
  while (Date.now() - t0 < ms) {
    v = await f();
    if (v) return v;
    await wait(100);
  }
  return v;
};

const b = await launch();
const ctx = await b.newContext({ viewport: { width: 1400, height: 900 } });
await ctx.addInitScript(() => {
  try {
    localStorage.setItem('sketchcraft.workspace', 'model');
    localStorage.setItem('sketchcraft.help', 'off');
  } catch {}
});
const p = await ctx.newPage();
const problems = [];
p.on('pageerror', (e) => problems.push(String(e)));
await p.goto(PAGE);
await p.waitForSelector('.viewport canvas');
await wait(400);

// a box with a smaller one on it, so a turned view looks different from every side
await pageExec(p, { cmd: 'new' });
await pageExec(p, { cmd: 'units', units: 'm' });
for (const [from, to, distance] of [
  [[0, 0, 0], [6, 4, 0], 3],
  [[8, 0, 0], [9, 2, 0], 5],
]) {
  const f = (await pageExec(p, { cmd: 'rect', from, to })).face;
  await pageExec(p, { cmd: 'pushpull', face: f, distance });
}
const sheet = (await pageExec(p, { cmd: 'sheet_add', name: 'Views', paper: 'a3' })).sheet;
const add = async (rect_mm, more) => (await pageExec(p, { cmd: 'viewport_add', sheet, rect_mm, ...more })).viewport;
const plan = await add([20, 30, 170, 120], { view: { type: 'plan', cut_z: 1.2, floor_z: 0 }, scale: 100, label: 'Plan' });
const iso = await add([210, 30, 180, 120], { from_view: 'iso', label: '3D' });
await p.reload();
await p.waitForSelector('.viewport canvas');
await wait(800);
await p.getByRole('tab', { name: 'Layout', exact: true }).click();
await p.waitForSelector(`[data-viewport="${plan}"]`);
await wait(800);

const vp = async (id) => (await pageExec(p, { cmd: 'sheets_info' })).sheets[0].items.find((i) => i.id === id);
const box = (id) => p.locator(`[data-viewport="${id}"] .vp-frame`).boundingBox();
const at = async (id, fx = 0.5, fy = 0.5) => {
  const r = await box(id);
  return [r.x + r.width * fx, r.y + r.height * fy];
};
const drag = async (id, dx, dy, o = {}) => {
  const [x, y] = await at(id, o.fx ?? 0.5, o.fy ?? 0.5);
  if (o.shift) await p.keyboard.down('Shift');
  await p.mouse.move(x, y);
  await p.mouse.down({ button: o.button ?? 'left' });
  await p.mouse.move(x + dx, y + dy, { steps: 8 });
  await p.mouse.up({ button: o.button ?? 'left' });
  if (o.shift) await p.keyboard.up('Shift');
  await wait(400);
};
const enter = async (id) => {
  const [x, y] = await at(id);
  await p.mouse.dblclick(x, y);
  await p.waitForSelector('.look-bar');
  await wait(300);
};
const inside = () => p.locator('.look-bar').count();
const tool = () => p.locator('.look-bar button.on').textContent();
/** the pixels of the canvas inside a viewport, as a hash */
const pixels = async (id) => {
  const r = await box(id);
  return p.evaluate(({ r }) => {
    const c = document.querySelector('.paper-canvas');
    const q = c.getBoundingClientRect();
    const k = c.width / q.width;
    const d = c.getContext('2d').getImageData((r.x - q.x + 4) * k, (r.y - q.y + 4) * k, (r.width - 8) * k, (r.height - 8) * k).data;
    let h = 0;
    for (let i = 0; i < d.length; i += 4) h = (h * 31 + d[i] + d[i + 1] * 3 + d[i + 2] * 7) | 0;
    return h;
  }, { r });
};
const json = (v) => JSON.stringify(v);

// ---- a perspective view orbits --------------------------------------------------------------------------------------
const iso0 = await vp(iso);
const edge = () => p.locator('.paper-overlay .paper-edge').boundingBox();
const edge0 = await edge();
await enter(iso);
check((await inside()) === 1 && (await tool()) === 'Orbit', 'double-click goes inside a 3D viewport, ready to orbit');
const before = await pixels(iso);
await drag(iso, 120, 30);
check((await pixels(iso)) !== before, 'a drag turns the model in it');
check(json((await vp(iso)).view) === json(iso0.view), 'nothing is saved while you are inside');
check(json(await edge()) === json(edge0), 'the page stays where it is');
await p.screenshot({ path: path.join(shots, 'viewport-look-orbit.png') });
await drag(iso, 40, 0, { shift: true });
const [cx, cy] = await at(iso, 0.4, 0.5);
await p.mouse.move(cx, cy);
await p.mouse.wheel(0, -120);
await wait(500);
await p.keyboard.press('Escape');
check(await until(async () => (await inside()) === 0), 'Esc comes out');
const iso1 = await until(async () => {
  const v = await vp(iso);
  return v.home && v;
});
check(!!iso1 && json(iso1.view.eye) !== json(iso0.view.eye) && iso1.view.parallel !== true, 'and the turned view is saved, still in perspective');
check(json(iso1.rect_mm) === json(iso0.rect_mm), 'the frame is saved as it was');
const dist = (v) => Math.hypot(...v.eye.map((x, i) => x - v.target[i]));
check(dist(iso1.view) < dist(iso0.view) * 0.95, 'the wheel zoomed it in');

// the Inspector
await p.waitForSelector('.view-moves');
check(await until(async () => (await p.locator('.layout-inspector').textContent()).includes('Custom view')), 'the Inspector calls it a custom view');
const reset = p.locator('.view-moves').getByRole('button', { name: 'Reset to 3D view' });
check(await until(async () => (await reset.count()) === 1), 'with a button to reset it');
await reset.click();
check(await until(async () => json((await vp(iso)).view) === json(iso0.view)), 'which brings the first view back');
check((await reset.count()) === 0 || (await until(async () => (await reset.count()) === 0)), 'and goes away');
// one step each: the reset, then the whole visit
await pageExec(p, { cmd: 'undo' });
check(json((await vp(iso)).view) === json(iso1.view), 'Undo brings the turned view back');
await pageExec(p, { cmd: 'undo' });
check(json(await vp(iso)) === json(iso0), 'and one more Undo takes the whole visit back (orbit, pan and zoom)');
await wait(500);

// ---- a plan pans, to scale ------------------------------------------------------------------------------------------
const plan0 = await vp(plan);
await enter(plan);
check((await tool()) === 'Pan', 'a plan is ready to pan');
await p.mouse.move(...(await at(plan)));
const zoom0 = await p.locator('.paper-zoom').textContent();
const r0 = await box(plan);
const mm = r0.width / 170;
await drag(plan, 60, -30);
check((await p.locator('.look-scale').textContent()) === '1:100', 'its scale shows, and a pan keeps it');
await p.mouse.move(...(await at(plan)));
await p.mouse.wheel(0, -120);
await wait(400);
check((await p.locator('.paper-zoom').textContent()) !== zoom0 && (await p.locator('.look-scale').textContent()) === '1:100', 'the wheel zooms the page, not the scale');
await p.keyboard.press('0');
await wait(400);
await p.screenshot({ path: path.join(shots, 'viewport-look-plan.png') });
// a click on the paper outside
const [ox, oy] = await at(plan, 0.5, 1.4);
await p.mouse.click(ox, oy);
check(await until(async () => (await inside()) === 0), 'a click outside comes out');
const plan1 = await until(async () => {
  const v = await vp(plan);
  return v.home && v;
});
check(plan1?.scale === 100 && plan1.view.type === 'plan', 'the plan is saved as a plan at 1:100');
// 60 px right and 30 up on the paper is that many mm, times 100, in the model
const near = (a, c) => Math.abs(a - c) < 0.06;
check(near(plan0.anchor[0] - plan1.anchor[0], (60 / mm) * 0.1) && near(plan0.anchor[1] - plan1.anchor[1], (30 / mm) * 0.1), 'it moved just as far as the mouse');
check(await until(async () => (await p.locator('.view-moves').getByRole('button', { name: 'Reset to Plan' }).count()) === 1), 'Reset to Plan is offered');

// Zoom changes the scale, Ctrl+Z inside puts it back, and leaving an unmoved view saves nothing
await enter(plan);
await p.keyboard.press('z');
check((await tool()) === 'Zoom', 'Z picks Zoom');
await drag(plan, 0, -40);
const scaled = await p.locator('.look-scale').textContent();
check(scaled !== '1:100', `a drag with it changes the scale (${scaled})`);
await p.keyboard.press('Control+z');
check(await until(async () => (await p.locator('.look-scale').textContent()) === '1:100'), 'Ctrl+Z inside puts the view back');
check((await inside()) === 1, 'and stays inside');
await p.keyboard.press('Escape');
await wait(400);
check(json(await vp(plan)) === json(plan1), 'leaving it unmoved changes nothing');

// ---- the keyboard, and turning a plan into a 3D view ----------------------------------------------------------------
await p.locator('.view-moves').getByRole('button', { name: 'Move view' }).click();
await p.waitForSelector('.look-bar');
await p.keyboard.press('o');
for (let i = 0; i < 6; i++) await p.keyboard.press('ArrowUp');
await p.keyboard.press('ArrowLeft');
await wait(500);
check((await p.locator('.look-scale').textContent()) === '1:100', 'a plan orbited with the arrow keys keeps its scale');
await p.keyboard.press('Enter');
const plan2 = await until(async () => {
  const v = await vp(plan);
  return v.view.type === 'view3d' && v;
});
check(plan2?.view.parallel === true && plan2.scale === 100 && plan2.home.view.type === 'plan', 'it is a parallel 3D view at 1:100 that remembers its plan');
await wait(900);
await p.screenshot({ path: path.join(shots, 'viewport-look-turned-plan.png') });

// picking one of the sheet's tools ends the visit, and saves it
await enter(plan);
await drag(plan, 25, 15, { shift: true });
await p.locator('.paper-tools').getByRole('button', { name: 'Line', exact: true }).click();
check(await until(async () => (await inside()) === 0), 'picking a sheet tool comes out');
check(await until(async () => json((await vp(plan)).anchor) !== json(plan2.anchor)), 'and the pan is saved');
await p.locator('.paper-tools').getByRole('button', { name: 'Select', exact: true }).click();

// going to another workspace while inside saves it too
await enter(iso);
await drag(iso, 50, 0);
await p.getByRole('tab', { name: 'Model', exact: true }).click();
check(await until(async () => !!(await vp(iso)).home), 'leaving Layout while inside saves the view');

check(problems.length === 0, `no errors on the page${problems.length ? `: ${problems.join('; ')}` : ''}`);
await b.close();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
