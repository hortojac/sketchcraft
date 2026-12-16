#!/usr/bin/env node
// Camera keys (#615), as a person uses them: in Animate, go to a frame, set the view, press Key Camera, and again further
// on; Play and scrubbing look through the camera (until Through camera is turned off), the Dope Sheet and Graph Editor have
// a Camera row whose keys can be edited, Render video offers to follow it, and the model itself never changes. Then the
// Flythrough plugin: three saved views picked in its form become a camera that moves between them.
//   node tools/ui-tests/run.mjs camera-keys
import fs from 'node:fs';
import path from 'node:path';
import { installDownload, launch, PAGE, pageExec, pageScene } from '../demos/lib.mjs';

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
const b = await launch();
const ctx = await b.newContext({ locale: 'en-US', viewport: { width: 1500, height: 950 } });
await ctx.addInitScript(() => localStorage.setItem('sketchcraft.help', 'off'));
const p = await ctx.newPage();
const problems = [];
p.on('pageerror', (e) => problems.push(String(e)));
const X = (c) => pageExec(p, c);
const until = async (fn, ms = 10000) => {
  for (let t = 0; t < ms; t += 100) {
    if (await fn()) return true;
    await wait(100);
  }
  return false;
};
const shot = async (name) => {
  if (!process.env.SHOT_DIR) return;
  fs.mkdirSync(process.env.SHOT_DIR, { recursive: true });
  await p.screenshot({ path: path.join(process.env.SHOT_DIR, `${name}.png`) });
};
const menu = async (which, name) => {
  await p.locator(`[role=menubar] > .menubar-item > button[data-menu="${which}"]`).click();
  await p.getByRole('menuitem', { name }).click();
};
/** the view: where it stands and what it looks at */
const look = (eye, target) =>
  p.evaluate(([e, t]) => {
    const T = window.__sketchcraftView.current;
    T.controls.target.set(...t);
    T.camera.position.set(...e);
    T.controls.update();
  }, [eye, target]);
const eyeNow = () => p.evaluate(() => window.__sketchcraftView.current.camera.position.toArray());
const near = (a, c, by = 0.02) => a.every((v, i) => Math.abs(v - c[i]) < by);
const goTo = async (f) => {
  await p.getByTestId('ts-frame').fill(String(f));
  await p.getByTestId('ts-frame').press('Enter');
  await until(async () => (await p.getByTestId('ts-playhead').textContent()) === String(f), 4000);
  await wait(400); // the view follows the camera there, then it is yours to move
};
const camera = async () => (await pageScene(p)).anim?.tracks['0']?.channels ?? {};
const reload = async () => {
  await p.reload();
  await p.waitForSelector('.viewport canvas', { state: 'attached' });
  await p.waitForSelector('[role=menubar]');
  await wait(600);
};

await p.goto(PAGE);
await p.waitForSelector('.viewport canvas', { state: 'attached' });
await X({ cmd: 'new' });
await X({ cmd: 'begin_group', name: 'Block' });
const f = (await X({ cmd: 'rect', from: [0, 0, 0], to: [2, 2, 0] })).face;
await X({ cmd: 'pushpull', face: f, distance: 2 });
await X({ cmd: 'end_group' });
installDownload('animation', 'animation-timeline');
installDownload('flythrough', 'flythrough');
await reload();
await p.getByRole('tab', { name: 'Animate', exact: true }).click();
await p.getByTestId('time-slider').waitFor({ timeout: 8000 });
const still = JSON.stringify((await pageScene(p)).positions);

// 1. nothing is picked: the camera is keyed all the same
const [A, B] = [[1, -9, 3], [10, 1, 5]];
check((await p.getByTestId('anim-camview').count()) === 0, 'no Through camera switch until the camera has keys');
await look(A, [1, 1, 1]);
await p.getByTestId('ts-keycam').click();
check(await until(async () => (await camera()).ex?.length === 1), 'Key Camera keys the view at frame 0, with nothing picked');
await goTo(48);
await look(B, [1, 1, 1]);
await menu('key', 'Key Camera');
check(await until(async () => (await camera()).ex?.length === 2), 'and again at frame 48, from the Key menu');
const keys = await camera();
check(near([keys.ex[0].v, keys.ey[0].v, keys.ez[0].v], A) && near([keys.ex[1].v, keys.ey[1].v, keys.ez[1].v], B), 'each key is where the view was', JSON.stringify([keys.ex, keys.ey, keys.ez]));
check(await until(async () => (await p.getByTestId('ts-camkey').count()) === 2), 'two purple marks on the Time slider');

// 2. scrubbing and playing look through it
await goTo(0);
check(await until(async () => near(await eyeNow(), A)), 'at frame 0 the view is at the first key');
await goTo(24);
check(await until(async () => { const e = await eyeNow(); return e[0] > 2 && e[0] < 9 && e[2] > 3.2 && e[2] < 4.8; }), 'at frame 24 it is on the way', String(await eyeNow()));
await goTo(0);
await p.getByTestId('anim-play').click();
const seen = [];
for (let i = 0; i < 8; i++) (seen.push((await eyeNow())[0].toFixed(2)), await wait(120));
await p.getByTestId('anim-play').click();
check(new Set(seen).size >= 4, 'Play moves the view', seen.join(' '));
check(JSON.stringify((await pageScene(p)).positions) === still, 'the model itself has not moved');
await p.getByTestId('anim-camview').click();
await goTo(48);
await look([5, 5, 9], [1, 1, 1]);
await goTo(0);
await wait(400);
check(near(await eyeNow(), [5, 5, 9]), 'with Through camera off the view stays where it is put', String(await eyeNow()));
await p.getByTestId('anim-camview').click();

// 3. the Dope Sheet and the Graph Editor have it as a row, and its keys are edited like any other
await menu('window', /Dope Sheet/);
await p.getByTestId('anim-row-0').waitFor();
check((await p.getByTestId('anim-row-0').textContent()).includes('Camera'), 'the Dope Sheet has a Camera row');
await p.getByTestId('anim-row-0').click();
check((await p.locator('[data-testid=ds-key][data-id="0"][data-ch="fov"]').count()) === 2, 'it opens to eye, target and field of view');
await p.locator('[data-testid=ds-key][data-id="0"][data-ch="fov"]').nth(1).click();
await p.getByTestId('dopesheet-window').getByTestId('anim-key-value').fill('70');
await p.getByTestId('dopesheet-window').getByTestId('anim-key-value').press('Enter');
check(await until(async () => (await camera()).fov?.[1].v === 70), 'typing a value changes the field of view at that key', JSON.stringify((await camera()).fov));
await shot('camera-keys-dopesheet');
await p.keyboard.press('Control+z');
check(await until(async () => (await camera()).fov?.[1].v !== 70), 'and Undo takes it back');
await p.getByTestId('dopesheet-window').getByRole('button', { name: /close/i }).first().click();
await menu('window', /Graph Editor/);
await p.getByTestId('anim-graph-ch-ex').waitFor();
check(await until(async () => (await p.getByTestId('anim-graph-curve').count()) === 7), 'the Graph Editor draws its seven curves', String(await p.getByTestId('anim-graph-curve').count()));
await shot('camera-keys-graph');
await p.getByTestId('graph-window').getByRole('button', { name: /close/i }).first().click();

// 4. Render video follows it, or stays
await menu('file', /^Render…/);
await p.getByTestId('render-mode').getByRole('radio').nth(1).click();
check(await p.getByTestId('render-follow').isChecked(), 'Render video moves with the camera keys unless told not to');
await shot('camera-keys-render');
await p.keyboard.press('Escape');

// 5. the plugin: three saved views become a flight
for (const [name, eye] of [['Gate', [1, -12, 2]], ['Corner', [9, -6, 4]], ['Roof', [1, 8, 12]]]) await X({ cmd: 'save_view', name, eye, target: [1, 1, 1], fov: 45, camera_only: true });
await wait(400);
await p.getByRole('menuitem', { name: 'File', exact: true }).click();
await p.getByRole('menuitem', { name: /^Plugins/ }).click();
await p.getByRole('menuitem', { name: /Flythrough: through saved views/ }).click();
const form = p.locator('.plugin-form');
await form.waitFor();
await shot('camera-keys-form');
check((await form.locator('select').first().inputValue()) !== '', 'the form starts with the views in their order');
await form.getByRole('button', { name: 'Fly', exact: true }).click();
check(await until(async () => (await camera()).ex?.length === 3), 'Flythrough keys the camera at the three views');
const k = (await camera()).ex ?? [];
check(JSON.stringify(k.map((x) => [x.t, x.v])) === JSON.stringify([[0, 1], [4, 9], [8, 1]]), 'four seconds apart, in order', JSON.stringify(k));
await goTo(96);
check(await until(async () => near(await eyeNow(), [9, -6, 4])), 'and the time slider shows the second view at frame 96', String(await eyeNow()));
await shot('camera-keys-flight');

check(problems.length === 0, 'no errors on the page', problems.join(' | '));
await b.close();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
