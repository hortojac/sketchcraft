#!/usr/bin/env node
// Mesh selection (#312): Option/Alt+click on an edge adds its edge loop, Option/Alt+Shift+click its ring, and
// Edit › Grow / Shrink selection (Mod+= / Mod+-) take a step of neighbours. In a real browser against the dev page and
// bridge, on a scratch model: SKETCHCRAFT_DOC must be set (run it through tools/ui-tests/run.mjs).
import { launch, PAGE, pageExec, pageScene } from '../demos/lib.mjs';

if (!process.env.SKETCHCRAFT_DOC) {
  console.error('Set SKETCHCRAFT_DOC to a scratch model path (and run the bridge with the same).');
  process.exit(2);
}
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failed++;
};

const b = await launch();
const problems = [];
const ctx = await b.newContext({ locale: 'en-US', viewport: { width: 1280, height: 800 } });
const p = await ctx.newPage();
p.on('pageerror', (e) => problems.push(String(e)));
await p.goto(PAGE);
await p.waitForSelector('.viewport canvas');
await wait(600);
const X = (c) => pageExec(p, c);
const until = async (fn, ms = 6000) => {
  for (let t = 0; t < ms; t += 150) {
    if (await fn()) return true;
    await wait(150);
  }
  return false;
};
/** the app's selection, as the viewport has it (dev builds) */
const sel = () => p.evaluate(() => window.__sketchcraftLive.current.sel);
const screen = (pt) =>
  p.evaluate(([x, y, z]) => {
    const T = window.__sketchcraftView.current;
    const v = T.camera.position.clone().set(x, y, z).project(T.camera);
    const r = T.renderer.domElement.getBoundingClientRect();
    return [r.left + (v.x * 0.5 + 0.5) * r.width, r.top + (-v.y * 0.5 + 0.5) * r.height];
  }, pt);
/** where the camera is */
const eye = () => p.evaluate(() => window.__sketchcraftView.current.camera.position.toArray());
const reload = async (faces) => {
  await p.reload();
  await p.waitForSelector('.viewport canvas');
  await p.locator('.views button', { hasText: 'fit' }).first().click();
  await until(async () => (await pageScene(p)).faces.length === faces);
  await wait(300);
  // fit again now the model is in (the first fit can come before it)
  await p.locator('.views button', { hasText: 'fit' }).first().click();
  await wait(400);
  await p.keyboard.press('Space'); // Select
};
const mid = (e) => [(e.a[0] + e.b[0]) / 2, (e.a[1] + e.b[1]) / 2, (e.a[2] + e.b[2]) / 2];
const dist = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
const altClick = async (pt, shift = false) => {
  const [x, y] = await screen(pt);
  await p.keyboard.down('Alt');
  if (shift) await p.keyboard.down('Shift');
  await p.mouse.click(x, y);
  if (shift) await p.keyboard.up('Shift');
  await p.keyboard.up('Alt');
};

// ---- a pushed 16-sided cylinder: Alt+click a rim edge selects all 16 rim edges ---------------------------------
await X({ cmd: 'new' });
const c = await X({ cmd: 'circle', center: [0, 0, 0], radius: 1, segments: 16 });
await X({ cmd: 'pushpull', face: c.face, distance: 2, toward: [0, 0, 1] });
await reload(18);
{
  const s = await pageScene(p);
  const at = await eye();
  // the top rim edge nearest the camera
  const rim = s.edgeList.filter((e) => e.a[2] > 1.99 && e.b[2] > 1.99).sort((x, y) => dist(mid(x), at) - dist(mid(y), at))[0];
  await altClick(mid(rim));
  const ok = await until(async () => (await sel()).edges.length === 16);
  check(ok, `Option/Alt+click on a rim edge selects its loop: all 16 rim edges (${(await sel()).edges.length})`);
  const ids = new Set((await sel()).edges);
  check(s.edgeList.filter((e) => ids.has(e.id)).every((e) => e.a[2] > 1.99 && e.b[2] > 1.99), 'and only rim edges, all at the top');

}

// ---- a 7 x 7 grid: Grow twice from the middle face gives a 5 x 5 patch, Shrink goes back ------------------------
await X({ cmd: 'new' });
for (let i = 0; i < 7; i++) for (let j = 0; j < 7; j++) await X({ cmd: 'rect', from: [i, j, 0], to: [i + 1, j + 1, 0] });
await reload(49);
{
  const [x, y] = await screen([3.5, 3.5, 0]);
  await p.mouse.click(x, y);
  check(await until(async () => (await sel()).faces.length === 1), 'a click selects the middle face');
  await p.keyboard.press('ControlOrMeta+=');
  check(await until(async () => (await sel()).faces.length === 9), `Mod+= grows it to 3 x 3 (${(await sel()).faces.length})`);
  await p.keyboard.press('ControlOrMeta+=');
  check(await until(async () => (await sel()).faces.length === 25), `and again to 5 x 5 (${(await sel()).faces.length})`);
  await p.keyboard.press('ControlOrMeta+-');
  check(await until(async () => (await sel()).faces.length === 9), `Mod+- shrinks it back to 3 x 3 (${(await sel()).faces.length})`);
  // the Edit menu has both
  await p.getByRole('menubar').getByRole('menuitem', { name: 'Edit', exact: true }).click();
  check((await p.locator('[data-action="edit.growsel"]').isEnabled()) && (await p.locator('[data-action="edit.shrinksel"]').isEnabled()), 'Edit has Grow selection and Shrink selection');
  await p.locator('[data-action="edit.growsel"]').click();
  check(await until(async () => (await sel()).faces.length === 25), 'Edit › Grow selection grows it');
  // Option/Alt+Shift+click on an edge adds its ring: across the strip of squares, 8 edges from y = 0 to 7
  await p.keyboard.press('Escape');
  await until(async () => (await sel()).faces.length === 0);
  await altClick([2.5, 3, 0], true);
  check(await until(async () => (await sel()).edges.length === 8), `Option/Alt+Shift+click on an edge selects its ring (${(await sel()).edges.length} of 8)`);
}

// ---- Insert Loop (#313): Tools › Insert Loop, click a cylinder's side; type 3 and click a box's upright edge ---------
const pickTool = async (id = 'insertloop') => {
  await p.getByRole('menubar').getByRole('menuitem', { name: 'Tools', exact: true }).click();
  await p.locator(`[data-action="tool:${id}"]`).click();
};
await X({ cmd: 'new' });
const c2 = await X({ cmd: 'circle', center: [0, 0, 0], radius: 1, segments: 16 });
await X({ cmd: 'pushpull', face: c2.face, distance: 2, toward: [0, 0, 1] });
await reload(18);
{
  await pickTool();
  const s = await pageScene(p);
  const at = await eye();
  const side = s.edgeList.filter((e) => Math.abs(e.a[2] - e.b[2]) > 1.9).sort((x, y) => dist(mid(x), at) - dist(mid(y), at))[0];
  const [x, y] = await screen(mid(side));
  await p.mouse.move(x - 2, y);
  await p.mouse.move(x, y);
  // the preview: the strip's cut lines are drawn before the click
  check(await until(() => p.evaluate(() => window.__sketchcraft.current.loopRing?.ring.length === 16)), 'hovering a side edge previews the loop round all 16 sides');
  await p.mouse.click(x, y);
  check(await until(async () => (await pageScene(p)).faces.length === 34), `a click cuts it: 32 sides and 2 caps (${(await pageScene(p)).faces.length})`);
  await p.keyboard.press('ControlOrMeta+z');
  check(await until(async () => (await pageScene(p)).faces.length === 18), 'one Undo takes the loop back');
}
await X({ cmd: 'new' });
const r2 = await X({ cmd: 'rect', from: [0, 0, 0], to: [2, 2, 0] });
await X({ cmd: 'pushpull', face: r2.face, distance: 2, toward: [0, 0, 1] });
await reload(6);
{
  await pickTool();
  await p.keyboard.type('3');
  await p.keyboard.press('Enter');
  const s = await pageScene(p);
  const at = await eye();
  const upright = s.edgeList.filter((e) => Math.abs(e.a[2] - e.b[2]) > 1.9).sort((x, y) => dist(mid(x), at) - dist(mid(y), at))[0];
  const [x, y] = await screen(mid(upright));
  await p.mouse.move(x, y);
  await p.mouse.click(x, y);
  check(await until(async () => (await pageScene(p)).faces.length === 18), `typing 3 then clicking an upright edge cuts 3 loops round the box: 16 sides + 2 (${(await pageScene(p)).faces.length})`);
}

// ---- Inset (#314): Tools › Inset, click the top of a 2 m box, type 0.2: a 1.6 m square inside a border of 4 ----------
await X({ cmd: 'new' });
const r3 = await X({ cmd: 'rect', from: [0, 0, 0], to: [2, 2, 0] });
await X({ cmd: 'pushpull', face: r3.face, distance: 2, toward: [0, 0, 1] });
await reload(6);
{
  await pickTool('inset');
  const [x, y] = await screen([1, 1, 2]);
  await p.mouse.move(x, y);
  await p.mouse.click(x, y);
  await p.mouse.move(x + 8, y + 4);
  await p.keyboard.type('0.2');
  await p.keyboard.press('Enter');
  check(await until(async () => (await pageScene(p)).faces.length === 10), `typing 0.2 insets the top: 6 + 4 border faces (${(await pageScene(p)).faces.length})`);
  const top = (await pageScene(p)).faces.filter((f) => f.outer.every((q) => q[2] > 1.999));
  const xs = top.flatMap((f) => f.outer.map((q) => q[0]));
  check(top.some((f) => Math.abs(Math.min(...f.outer.map((q) => q[0])) - 0.2) < 1e-6 && Math.abs(Math.max(...f.outer.map((q) => q[0])) - 1.8) < 1e-6), `and the inner top runs from 0.2 to 1.8 (${xs.join(',')})`);
}

// ---- Push/Pull several faces (#315): pick 3 of 4 top strips, P, click one, type 0.5: one block ----------------------
await X({ cmd: 'new' });
const r4 = await X({ cmd: 'rect', from: [0, 0, 0], to: [2, 2, 0] });
await X({ cmd: 'pushpull', face: r4.face, distance: 2, toward: [0, 0, 1] });
{
  const s0 = await pageScene(p);
  const topEdge = s0.edgeList.find((e) => e.a[2] > 1.99 && e.b[2] > 1.99 && Math.abs(e.a[1]) < 1e-9 && Math.abs(e.b[1]) < 1e-9);
  await X({ cmd: 'insert_loop', edge: topEdge.id, count: 3 });
}
await reload(18);
{
  // strips across x: 0-0.5, 0.5-1, 1-1.5, 1.5-2; pick the first three
  for (const [i, x0] of [0.25, 0.75, 1.25].entries()) {
    const [x, y] = await screen([x0, 1, 2]);
    if (i) await p.keyboard.down('Shift');
    await p.mouse.click(x, y);
    if (i) await p.keyboard.up('Shift');
  }
  check(await until(async () => (await sel()).faces.length === 3), `three top strips picked (${(await sel()).faces.length})`);
  await p.keyboard.press('p');
  const [x, y] = await screen([0.75, 1, 2]);
  await p.mouse.click(x, y);
  await p.mouse.move(x, y - 30);
  await p.keyboard.type('0.5');
  await p.keyboard.press('Enter');
  check(await until(async () => (await pageScene(p)).faces.length === 26), `Push/Pull on one of them lifts all three as one block: 8 walls (${(await pageScene(p)).faces.length} faces)`);
  const raised = (await pageScene(p)).faces.filter((f) => f.outer.every((q) => Math.abs(q[2] - 2.5) < 1e-6));
  check(raised.length === 3, `the three strips are at 2.5 m (${raised.length})`);
}

// ---- Tools › Mesh (#316): click a rectangle's diagonal, Dissolve edges: one face ----------------------------------
await X({ cmd: 'new' });
await X({ cmd: 'rect', from: [0, 0, 0], to: [4, 2, 0] });
await X({ cmd: 'line', points: [[0, 0, 0], [4, 2, 0]] });
await reload(2);
{
  const [x, y] = await screen([2, 1, 0]);
  await p.mouse.click(x, y);
  check(await until(async () => (await sel()).edges.length === 1), `a click picks the diagonal (${JSON.stringify(await sel())})`);
  await p.getByRole('menubar').getByRole('menuitem', { name: 'Tools', exact: true }).click();
  await p.getByRole('menuitem', { name: 'Mesh', exact: true }).click();
  await p.locator('[data-action="mesh.dissolve"]').click();
  check(await until(async () => (await pageScene(p)).faces.length === 1), `Tools › Mesh › Dissolve edges joins the two halves (${(await pageScene(p)).faces.length} faces)`);
}

// ---- Knife (#317): Tools › Knife, click two opposite corners of a box's top, Backspace / re-click, Enter ------------
await X({ cmd: 'new' });
const r5 = await X({ cmd: 'rect', from: [0, 0, 0], to: [2, 2, 0] });
await X({ cmd: 'pushpull', face: r5.face, distance: 2, toward: [0, 0, 1] });
await reload(6);
{
  await pickTool('knife');
  const click = async (pt) => {
    const [x, y] = await screen(pt);
    await p.mouse.move(x, y);
    await p.mouse.click(x, y);
    await wait(150);
  };
  await click([0, 0, 2]);
  await click([1, 1, 2]); // a stray point, taken back
  await p.keyboard.press('Backspace');
  check(await p.evaluate(() => window.__sketchcraft.current.op?.pts?.length === 1), 'Backspace takes the last knife point back');
  await click([2, 2, 2]);
  await p.keyboard.press('Enter');
  check(await until(async () => (await pageScene(p)).faces.length === 7), `Enter cuts the top corner to corner: 7 faces (${(await pageScene(p)).faces.length})`);
}

// ---- Follow Me (Sweep) (#319): a 3D polyline, a circle elsewhere, J, click the circle, click the line: a pipe --------
await X({ cmd: 'new' });
await X({ cmd: 'line', points: [[0, 0, 0], [4, 0, 0], [4, 3, 0], [4, 3, 2]] });
await X({ cmd: 'circle', center: [-3, -3, 0], radius: 0.3, segments: 12 });
// Zoom Extents frames faces only: a small face past the line's far end keeps the line in view
await X({ cmd: 'rect', from: [6, 5, 0], to: [6.3, 5.3, 0] });
await reload(2);
{
  await p.keyboard.press('Shift+S');
  await p.locator('.palette input').fill('sweep');
  check(/Follow Me/.test(await p.locator('.palette li').first().innerText().catch(() => '')), 'searching "sweep" finds Follow Me');
  await p.keyboard.press('Escape');
  await p.keyboard.press('j');
  const [cx, cy] = await screen([-3, -3, 0]);
  await p.mouse.move(cx, cy);
  await p.mouse.click(cx, cy);
  await wait(600); // a second click this soon would be a double-click
  const [lx, ly] = await screen([4, 3, 1]);
  await p.mouse.move(lx, ly);
  await p.mouse.click(lx, ly);
  check(await until(async () => (await pageScene(p)).faces.length >= 3 * 12 + 3), `click the circle, then the line: a pipe along all three pieces (${(await pageScene(p)).faces.length} faces)`);
}

// ---- Render with Blender (#318): File › Render…, Render with Blender; a real render where Blender is installed --------
{
  const info = await X({ cmd: 'blender_info' });
  await p.getByRole('menubar').getByRole('menuitem', { name: 'File', exact: true }).click();
  await p.locator('[data-action="file.render"]').click();
  const btn = p.getByRole('button', { name: 'Render with Blender' });
  check(await btn.isVisible().catch(() => false), 'the Render window has Render with Blender');
  if (info.found) {
    await btn.click();
    const shown = await until(async () => ((await p.locator('.render-view img').getAttribute('src').catch(() => '')) ?? '').startsWith('data:image/png'), 180000);
    check(shown, `Blender (${info.version}) renders the view and the picture shows`);
  } else if (!info.path) {
    // SketchCraft renders by itself: no Blender is a quiet note, and a problem only once it is asked for
    const problem = p.locator('.render-blender-error');
    check(await until(async () => p.getByText('Blender is optional').isVisible()), 'without Blender, the window says it is optional');
    check((await problem.count()) === 0, 'and shows no error');
    check(await p.getByRole('button', { name: 'Locate Blender…' }).isVisible(), 'Locate Blender… is there');
    await btn.click();
    check(await until(async () => problem.isVisible()), 'asking for Blender says why it can\'t be used');
  }
  await p.keyboard.press('Escape');
}

check(problems.length === 0, `no page errors ${problems.join(' | ')}`);
await b.close();
console.log(failed ? `${failed} checks failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
