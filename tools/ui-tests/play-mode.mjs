#!/usr/bin/env node
// Play mode (#413), as a person uses it: without the Play mode download there is no Play; install it, place a spawn point
// and a trigger from the plugin's forms, press Play, and walk: eye height, gravity, a step, a jump, a wall that stops you,
// a trigger that shows its message, fly, the model's own animation playing (and what you bump into following it), Esc
// to leave with the view, the camera and the model as they were. And a big model: collision asks only what is near.
//   node tools/ui-tests/run.mjs play-mode
// Pointer lock is not available headless, so it looks by dragging (the controller does the same either way), and every
// wait is for a state, never for a time.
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
const near = (a, b, tol = 0.02) => Math.abs(a - b) <= tol;

const b = await launch();
const ctx = await b.newContext({ locale: 'en-US', viewport: { width: 1500, height: 950 } });
await ctx.addInitScript(() => localStorage.setItem('sketchcraft.help', 'off'));
const p = await ctx.newPage();
const problems = [];
p.on('pageerror', (e) => problems.push(String(e)));
p.on('console', (m) => m.type() === 'error' && console.log('console.error:', m.text().slice(0, 400)));
const X = (c) => pageExec(p, c);
const scene = () => pageScene(p);
const until = async (fn, ms = 15000) => {
  for (let t = 0; t < ms; t += 100) {
    if (await fn()) return true;
    await wait(100);
  }
  return false;
};
const play = (f) => p.evaluate(`(() => { const s = window.__sketchcraftPlay; return s ? (${f})(s) : null; })()`);
const reload = async () => {
  await p.reload();
  await p.waitForSelector('.viewport canvas', { state: 'attached' });
  await p.waitForSelector('[role=menubar]');
  await wait(600);
  await p.locator('.views button', { hasText: 'fit' }).first().click();
  await wait(500);
  await p.keyboard.press('Space'); // Select
};
const openPlugins = async () => {
  await p.locator('[role=menubar] > .menubar-item > button[data-menu="file"]').click();
  await p.getByRole('menuitem', { name: /^Plugins/ }).click();
};
const openPlugin = async (label) => {
  await openPlugins();
  await p.getByRole('menuitem', { name: label }).click();
};
const form = () => p.locator('form.plugin-form');
const field = (name) => form().locator('label.plugin-field').filter({ has: p.locator('span', { hasText: new RegExp(`^${name}$`) }) });
const setText = async (name, v) => field(name).locator('input[type=text]').fill(v);
const submit = () => form().locator('button[type=submit]').click();
const sum = (a) => Array.from(a).reduce((x, y) => x + y, 0);
const box = async (name, [x0, y0, z0], [x1, y1, z1]) => {
  const g = (await X({ cmd: 'begin_group', name })).group;
  const f = (await X({ cmd: 'rect', from: [x0, y0, z0], to: [x1, y1, z0] })).face;
  await X({ cmd: 'pushpull', face: f, distance: z1 - z0 });
  await X({ cmd: 'end_group' });
  return g;
};

await p.goto(PAGE);
await p.waitForSelector('.viewport canvas', { state: 'attached' });
await X({ cmd: 'new' });
// a floor, a step 0.3 m high, a wall 3 m high at x = 8, and a cube that will slide across the way (keys)
const floor = (await X({ cmd: 'begin_group', name: 'Floor' })).group;
await X({ cmd: 'rect', from: [-20, -20, 0], to: [20, 20, 0] });
await X({ cmd: 'end_group' });
await box('Step', [1.5, -3, 0], [2.5, 3, 0.3]);
await box('Wall', [8, -10, 0], [8.3, 10, 3]);
const mover = await box('Mover', [-3, 6, 0], [-2, 7, 1]);
await X({ cmd: 'anim_key', ids: [mover], time: 0, position: [0, 0, 0] });
await X({ cmd: 'anim_key', ids: [mover], time: 2, position: [0, -6, 0] });
await reload();

// 1. without the download there is no Play
await openPlugins();
check((await p.getByRole('menuitem', { name: /^Play$/ }).count()) === 0, 'no Play without the Play mode download');
await p.keyboard.press('Escape');

// 2. with it, File > Plugins has Play and the tool bar has its button
installDownload('play-mode', 'play-mode');
await reload();
await openPlugins();
check((await p.getByRole('menuitem', { name: /^Play$/ }).count()) === 1, 'with the download File > Plugins has Play');
await p.keyboard.press('Escape');
const playButton = p.locator('nav.toolbar button[aria-label*="Play"]');
check((await playButton.count()) === 1, 'and the tool bar has a Play button');

// 3. a spawn point and a trigger, made from the plugin's own forms
await openPlugin(/^Place spawn point…/);
await form().waitFor({ timeout: 15000 });
await setText('Along red', '-5');
await setText('Along green', '0');
await setText('Along blue', '0');
await submit();
await until(async () => (await scene()).groups.some((g) => /^Spawn point/.test(g.name)));
check((await scene()).groups.some((g) => g.name === 'Spawn point 0'), 'Place spawn point makes a group named for the way it faces');
await openPlugin(/^Add trigger…/);
await form().waitFor({ timeout: 15000 });
await setText('Message', 'Mind the wall');
await setText('Width \\(red\\)', '2');
await setText('Depth \\(green\\)', '6');
await setText('Height \\(blue\\)', '2.5');
await setText('Along red', '5');
await setText('Along green', '0');
await setText('Along blue', '0');
await submit();
await until(async () => (await scene()).groups.some((g) => /^Trigger:/.test(g.name)));
check((await scene()).groups.some((g) => g.name === 'Trigger: Mind the wall'), 'Add trigger makes a group named for its message');

// 4. press Play
const before = await scene();
const sumBefore = sum(before.positions);
const groupsBefore = before.groups.map((g) => g.name).join('|');
const rev0 = (await X({ cmd: 'info' })).rev;
const cam0 = await p.evaluate(() => {
  const T = window.__sketchcraftView.current;
  return { pos: T.camera.position.toArray(), target: T.controls.target.toArray(), fov: T.camera.fov, enabled: T.controls.enabled };
});
await openPlugin(/^Play$/);
check(await until(async () => await play((s) => s.active)), 'Play starts');
await p.locator('.play-overlay').waitFor({ timeout: 5000 });
check(await p.locator('.play-hint').isVisible(), 'the view shows how to get around');
let st = await play((s) => ({ x: s.body.x, y: s.body.y, z: s.body.z, eye: s.body.eye, spawned: !!s.markers.spawn }));
check(st.spawned && near(st.x, -5) && near(st.y, 0), 'it starts at the spawn point', JSON.stringify(st));
check(await until(async () => (await play((s) => s.body.grounded)) === true), 'it settles on the floor');
st = await play((s) => ({ ez: s.body.eye[2], camz: window.__sketchcraftView.current.camera.position.z }));
check(near(st.ez, 1.7, 0.03) && near(st.camz, 1.7, 0.03), 'the eye is at eye height', JSON.stringify(st));
check((await p.locator('.toolbar, .tools').first().count()) >= 0 && (await p.locator('.play-overlay .play-dot').count()) === 1, 'there is a dot to aim with');

// 5. the keys are Play's: W walks (and does not pick a tool)
const toolBefore = await p.evaluate(() => window.__sketchcraftLive.current.tool);
// (the step is a metre long: a slow runner polling now and then can miss the walk over it, so the page itself notes the highest the body got)
await p.evaluate(() => {
  window.__maxZ = 0;
  window.__zWatch = setInterval(() => {
    const s = window.__sketchcraftPlay;
    if (s) window.__maxZ = Math.max(window.__maxZ, s.body.z);
  }, 10);
});
await p.keyboard.down('w');
check(await until(async () => (await play((s) => s.body.x)) > -3), 'W walks forward');
check(await until(async () => (await play((s) => s.body.x)) > 3.5), 'it walks on past the step');
const maxZ = await p.evaluate(() => (clearInterval(window.__zWatch), window.__maxZ));
check(maxZ > 0.25 && maxZ < 0.35, 'it climbs the 0.3 m step', String(maxZ));
check((await p.evaluate(() => window.__sketchcraftLive.current.tool)) === toolBefore, 'the keys did not switch tools');

// 6. the trigger shows its message
check(await until(async () => (await play((s) => s.log.length)) > 0), 'walking into the trigger fires it');
check((await play((s) => s.log[0])) === 'Mind the wall', 'with its message');
await p.locator('.play-message').waitFor({ timeout: 3000 });
check((await p.locator('.play-message').innerText()) === 'Mind the wall', 'which shows on the view');

// 7. the wall stops you, and the model is solid for as long as you push
await until(async () => (await play((s) => s.body.x)) > 7);
await wait(1200); // pushing on the wall for a while
st = await play((s) => ({ x: s.body.x, z: s.body.z }));
check(st.x > 7.2 && st.x < 7.7, 'the wall stops you', JSON.stringify(st));
await p.keyboard.up('w');

// 8. jump
await p.keyboard.press('Space');
check(await until(async () => (await play((s) => s.body.z)) > 0.5), 'Space jumps');
check(await until(async () => (await play((s) => s.body.grounded)) === true), 'and you land');
check(near(await play((s) => s.body.z), 0, 0.05), 'on the floor');

// 9. look by dragging, then walk the way you look. Some headless browsers grant pointer lock and some don't: with it,
// every mouse move turns the view, so the yaw is read once the mouse is already down in the middle, and only the
// drag itself is measured (not the move there from wherever the last click left it)
const r = await p.locator('.viewport canvas').first().boundingBox();
await p.mouse.move(r.x + r.width / 2, r.y + r.height / 2);
await p.mouse.down();
await wait(100);
const yaw0 = await play((s) => s.body.yaw);
await p.mouse.move(r.x + r.width / 2 + 200, r.y + r.height / 2, { steps: 8 });
await p.mouse.up();
check(await until(async () => Math.abs((await play((s) => s.body.yaw)) - yaw0) > 0.2), 'the mouse turns the view');

// 10. fly: F, then Space goes up; F again and you come down
await p.keyboard.press('f');
check(await until(async () => (await play((s) => s.body.mode)) === 'fly'), 'F flies');
check((await p.locator('.play-overlay').getAttribute('data-play-mode')) === 'fly', 'and says so');
await p.keyboard.down('Space');
check(await until(async () => (await play((s) => s.body.z)) > 4), 'Space flies up');
await p.keyboard.up('Space');
await p.keyboard.press('f');
check(await until(async () => (await play((s) => s.body.mode)) === 'walk' && (await play((s) => s.body.grounded)) === true), 'F again walks, and you fall back to the floor');

// 11. the model's own animation plays while you walk, as a picture of it, and what you bump into follows it
check(await until(async () => (await scene()).anim_at != null), 'the keyed cube is posed while Play runs');
const builds = await play((s) => s.builds);
check(await until(async () => (await play((s) => s.builds)) > builds + 2), 'and the collision world follows what moves');
const at1 = (await scene()).anim_at;
check(await until(async () => (await scene()).anim_at !== at1), 'the pose keeps changing');
// the cube's triangles in the world Play collides with (it is the only thing between x = -3.5 and -1.5)
const cubeY = () =>
  play((s) => {
    const tris = s.world.tris;
    let lo = Infinity, hi = -Infinity;
    for (let i = 0; i < tris.length; i += 3) if (tris[i] > -3.5 && tris[i] < -1.5 && tris[i + 1] > -1 && tris[i + 1] < 8) (lo = Math.min(lo, tris[i + 1])), (hi = Math.max(hi, tris[i + 1]));
    return { lo, hi };
  });
check(await until(async () => (await cubeY()).lo < 5.5), 'the cube is solid where it is posed, not where it was drawn (y 6 to 7)', JSON.stringify(await cubeY()));
const cy = await cubeY();
check(near(cy.hi - cy.lo, 1, 0.05), 'and it is still a cube', JSON.stringify(cy));

// 12. Esc leaves: the view, the camera and the model are as they were
await p.keyboard.press('Escape');
check(await until(async () => (await play((s) => s.active)) === false), 'Esc leaves Play');
await p.locator('.play-overlay').waitFor({ state: 'detached', timeout: 5000 });
check(await until(async () => (await scene()).anim_at == null), 'the pose is put back');
const cam1 = await p.evaluate(() => {
  const T = window.__sketchcraftView.current;
  return { pos: T.camera.position.toArray(), target: T.controls.target.toArray(), fov: T.camera.fov, enabled: T.controls.enabled };
});
check(cam1.pos.every((v, i) => near(v, cam0.pos[i], 1e-4)) && cam1.target.every((v, i) => near(v, cam0.target[i], 1e-4)) && near(cam1.fov, cam0.fov, 1e-6), 'the camera is where it was', JSON.stringify([cam0, cam1]));
check(cam1.enabled === true, 'and the mouse orbits again');
const after = await scene();
check(near(sum(after.positions), sumBefore, 1e-2) && after.groups.map((g) => g.name).join('|') === groupsBefore, 'the model is as it was');
check((await X({ cmd: 'info' })).rev === rev0, 'and nothing was edited (the model revision has not moved)');
await p.keyboard.press('l');
check(await until(async () => (await p.evaluate(() => window.__sketchcraftLive.current.tool)) === 'line'), 'the keys are the tools again (L is Line)');
await p.keyboard.press('Space');

// 13. (the tool bar's button starts it too) with no spawn point, Play starts at the camera, standing on what is under it
await X({ cmd: 'delete', ids: (await scene()).groups.filter((g) => /^Spawn point/.test(g.name)).map((g) => g.id) });
check(await until(async () => !(await scene()).groups.some((g) => /^Spawn point/.test(g.name))), 'deleting the spawn point group removes it');
await reload(); // the window reads the model again
await playButton.click();
check(await until(async () => await play((s) => s.active)), 'the tool bar button starts Play, with no spawn point');
check((await play((s) => s.markers.spawn)) === null, 'there is none', JSON.stringify(await play((s) => [s.markers.spawn, s.scene.groups.map((g) => g.name)])));
check(await until(async () => (await play((s) => s.body.grounded)) === true), 'and settles on the ground under the camera');
await p.keyboard.press('Escape');
await until(async () => (await play((s) => s.active)) === false);

// 14. a big model stays usable: the world is made once, and a step asks only what is near
const cube = await box('Tile', [30, -20, 0], [30.5, -19.5, 0.5]);
await X({ cmd: 'array', ids: [cube], by: [0.8, 0, 0], count: 400 });
await until(async () => (await scene()).positions.length / 9 > 4500, 30000);
const tris = (await scene()).positions.length / 9;
await openPlugin(/^Play$/);
check(await until(async () => await play((s) => s.active)), `Play starts on a model of ${tris} triangles`);
await p.keyboard.down('w');
await wait(1000);
const big = await play((s) => {
  s.body.step({ fwd: 1, side: 0, up: 0, run: true, jump: false }, 1 / 60, s.world, 0);
  const t0 = performance.now();
  for (let i = 0; i < 200; i++) s.body.step({ fwd: 0, side: 0, up: 0, run: false, jump: false }, 1 / 60, s.world, 0);
  return { ms: (performance.now() - t0) / 200, looked: s.world.looked, count: s.world.count, build: s.buildMs };
});
check(big.count >= tris - 4, 'the collision world holds the whole model', JSON.stringify(big));
check(big.looked < 100, 'a step looks at a few triangles, not the model', JSON.stringify(big));
check(big.ms < 1, 'a step takes well under a millisecond', JSON.stringify(big));
await p.keyboard.up('w');
await p.keyboard.press('Escape');
check(await until(async () => (await play((s) => s.active)) === false), 'and Esc leaves it');

check(problems.length === 0, 'no page errors', problems.join(' | ').slice(0, 300));
await b.close();
console.log(failed ? `\n${failed} FAILED` : '\nall passed');
process.exit(failed ? 1 : 0);
