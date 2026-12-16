#!/usr/bin/env node
// Tool sets and panels you can pull out, dock and lock (#627), as a person does it: drag a set off the tool bar by its
// handle and it floats (its tools still work), drag it to an edge and it docks in a strip beside the model, never over it;
// Esc while dragging leaves it; drop it on the bar and it is back. The same from the handle's menu. The whole bar goes by
// its first handle. The side panels float, change sides and come back. Lock takes the handles away; the arrangement is kept per
// layout and workspace and after a reload; Window › Reset arrangement puts it back. A touch screen has none of it.
//   node tools/ui-tests/run.mjs dockable
import fs from 'node:fs';
import path from 'node:path';
import { launch, PAGE, pageExec } from '../demos/lib.mjs';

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
const problems = [];
const open = async (opts = {}, layout = 'floating') => {
  const ctx = await b.newContext({ locale: 'en-US', viewport: { width: 1500, height: 950 }, ...opts });
  await ctx.addInitScript((l) => {
    localStorage.setItem('sketchcraft.help', 'off');
    if (!localStorage.getItem('sketchcraft.layout')) localStorage.setItem('sketchcraft.layout', l);
  }, layout);
  const p = await ctx.newPage();
  p.on('pageerror', (e) => problems.push(String(e)));
  await p.goto(PAGE);
  await p.waitForSelector('.viewport canvas', { state: 'attached' });
  await p.waitForSelector('[role=menubar]');
  await wait(700);
  return p;
};
const shot = async (p, name) => {
  if (!process.env.SHOT_DIR) return;
  fs.mkdirSync(process.env.SHOT_DIR, { recursive: true });
  await p.screenshot({ path: path.join(process.env.SHOT_DIR, `dockable-${name}.png`) });
};
const box = (p, q) => p.locator(q).first().boundingBox();
const grip = (p, id) => p.locator(`[data-grip="${id}"]`).first();
/** drag a handle to a point, stopping on the way for `mid` */
const drag = async (p, id, [x, y], mid) => {
  const g = await grip(p, id).boundingBox();
  const from = [g.x + g.width / 2, g.y + g.height / 2];
  await p.mouse.move(...from);
  await p.mouse.down();
  for (let i = 1; i <= 8; i++) await p.mouse.move(from[0] + ((x - from[0]) * i) / 8, from[1] + ((y - from[1]) * i) / 8);
  if (mid) await mid();
  await p.mouse.up();
  await wait(250);
};
const apart = (a, c) => a.x + a.width <= c.x + 1 || c.x + c.width <= a.x + 1 || a.y + a.height <= c.y + 1 || c.y + c.height <= a.y + 1;
const menu = async (p, name) => {
  await p.locator('[role=menubar] > .menubar-item > button[data-menu="window"]').click();
  await p.getByRole('menuitem', { name }).or(p.getByRole('menuitemcheckbox', { name })).click();
  await wait(250);
};
const pick = async (p, id, name) => {
  await p.mouse.move(700, 400);
  await grip(p, id).focus();
  await p.keyboard.press('Enter');
  await p.locator('.arr-menu').getByRole('button', { name }).or(p.locator('.arr-menu').getByRole('menuitemcheckbox', { name })).click();
  await wait(250);
};

const p = await open();
await pageExec(p, { cmd: 'new' });
await p.reload();
await p.waitForSelector('.toolbar');
await wait(700);
const bar0 = await box(p, '.toolbar');
// a bar with no room for every tool folds the last ones into "+6 more"; room that comes free is theirs first
const folded = async () => Number((await p.locator('.toolbar').first().textContent()).match(/\+(\d+)/)?.[1] ?? 0);
const folded0 = await folded();
const stage0 = await box(p, '.stage');
check((await p.locator('.app.arranged').count()) === 0 && (await p.locator('.tool-dock, .tool-set').count()) === 0, 'untouched, the layout is as it always was');

// 1. a set comes off the bar and floats
let zones = 0;
await drag(p, 'move', [520, 300], async () => {
  zones = await p.locator('.arr-zone').count();
  await shot(p, 'dragging');
});
check(zones === 4, 'while dragging, the four edges light up', String(zones));
check((await p.locator('.tool-set.float[data-set="move"] .tool').count()) === 3, 'the Move set floats with its three tools');
check((await p.locator('.toolbar .tool[aria-label^="Move"]').count()) === 0, 'and is off the bar');
{
  const [w, n] = [(await box(p, '.toolbar')).width, await folded()];
  check(w < bar0.width || n < folded0, 'which is shorter for it, or shows tools that had no room', `${bar0.width} to ${w}, ${folded0} to ${n} folded`);
}
await p.locator('.tool-set.float .tool').nth(1).click();
check((await p.locator('.tool-set.float .tool').nth(1).getAttribute('class')).includes('on'), 'its tools work: Rotate is picked');

// 2. to an edge: a strip beside the model, not over it
await drag(p, 'move', [stage0.x + 14, 420], async () => check((await p.locator('.arr-zone.on').getAttribute('data-edge')) === 'left', 'near the left edge, the left edge is the one that lights'));
let [d, s] = [await box(p, '.tool-dock[data-edge="left"]'), await box(p, '.stage')];
check(!!d && apart(d, s), 'docked at the left, it has a strip of its own beside the model', JSON.stringify([d, s]));
check(s.width < stage0.width && s.x > stage0.x, 'and the model is narrower by it');
await drag(p, 'line', [stage0.x + 14, 880]);
check(JSON.stringify(await p.locator('.tool-dock[data-edge="left"] .tool-set').evaluateAll((e) => e.map((x) => x.dataset.set))) === '["move","line"]', 'a second set docks under the first');
const tools = await p.locator('.tool-dock[data-edge="left"] .tool').evaluateAll((e) => e.map((x) => x.getBoundingClientRect().bottom));
check(Math.max(...tools) < 950, 'and every button fits the window', String(Math.max(...tools)));
await shot(p, 'left');
await pick(p, 'tape', 'Dock at the top');
await pick(p, 'push', 'Dock at the bottom');
await pick(p, 'orbit', 'Dock at the right');
s = await box(p, '.stage');
const docks = await Promise.all(['left', 'right', 'top', 'bottom'].map((e) => box(p, `.tool-dock[data-edge="${e}"]`)));
check(docks.every(Boolean) && docks.every((r) => apart(r, s)) && docks.every((r, i) => docks.every((q, j) => i === j || apart(r, q))), 'all four edges at once, from the menu, none over another or the model', JSON.stringify(docks));
await shot(p, 'all-edges');

// 3. Esc, and back to the bar
await drag(p, 'push', [700, 400], async () => void (await p.keyboard.press('Escape')));
check((await p.locator('.tool-dock[data-edge="bottom"] [data-set="push"]').count()) === 1, 'Esc while dragging leaves it where it was');
const tb = await box(p, '.toolbar');
await drag(p, 'push', [tb.x + tb.width / 2, tb.y + tb.height / 2]);
check((await p.locator('.toolbar .tool[aria-label^="Push"]').count()) === 1 && (await p.locator('.tool-dock[data-edge="bottom"]').count()) === 0, 'dropped on the bar it is back on it, and the empty strip is gone');

// 4. kept after a reload, and only in this workspace
await p.reload();
await p.waitForSelector('.toolbar');
await wait(700);
check((await p.locator('.tool-dock').count()) === 3, 'the arrangement is there after a reload');
await p.getByRole('tab', { name: 'Arch', exact: true }).click();
await wait(400);
check((await p.locator('.tool-dock').count()) === 0, 'Arch has its own');
await p.getByRole('tab', { name: 'Model', exact: true }).click();
await wait(400);
check((await p.locator('.tool-dock').count()) === 3, 'and Model still has this one');

// 5. locked: no handles
await menu(p, 'Lock tools and panels');
check((await p.locator('[data-grip]').count()) === 0, 'locked, there is nothing to take hold of');
check((await p.locator('.tool-dock .tool').count()) > 5, 'and the docked tools are still there');
await menu(p, 'Lock tools and panels');
check((await p.locator('[data-grip]').count()) > 5, 'unlocked, the handles are back');
await menu(p, 'Reset arrangement');
check((await p.locator('.tool-dock, .tool-set').count()) === 0, 'Reset arrangement puts it all back');
const bar1 = await box(p, '.toolbar');
check(Math.abs(bar1.width - bar0.width) < 1 && Math.abs(bar1.x - bar0.x) < 1, 'exactly as it was');

// 6. the whole bar by its first handle
const st = await box(p, '.stage');
await drag(p, 'main', [st.x + st.width - 12, 400]);
check((await p.locator('.toolbar').count()) === 0 && (await p.locator('.tool-dock[data-edge="right"] .tool').count()) > 20, 'the whole bar docks at the right');
check((await p.locator('.tool-dock .chip').count()) === 1, 'with the paint colour beside Paint');
const low = await p.locator('.tool-dock .tool').evaluateAll((e) => Math.max(...e.map((x) => x.getBoundingClientRect().bottom)));
check(low < 950, 'in as many columns as it needs to fit', String(low));
await shot(p, 'bar-right');
await drag(p, 'main', [600, 300]);
check((await p.locator('.tool-set.float[data-set="main"]').count()) === 1, 'and floats as a palette');
await shot(p, 'bar-float');
await pick(p, 'main', 'Back to its usual place');
check((await p.locator('.toolbar').count()) === 1, 'and goes back from the menu');

// 7. the side panels
const pr = await box(p, '.panel.right');
await p.mouse.move(pr.x + pr.width / 2, pr.y + 200);
await drag(p, 'panel-right', [600, 260]);
let f = await box(p, '.panel.right');
s = await box(p, '.stage');
check((await p.locator('.panel.right.floating .panel-bar').count()) === 1 && f.x < 700, 'the right panel floats, with a title bar');
check(s.width > st.width + 200, 'and the model has its room', `${s.width} ${st.width}`);
await shot(p, 'panel-float');
await drag(p, 'panel-right', [s.x + 8, 300]);
f = await box(p, '.panel.right');
s = await box(p, '.stage');
check(f.x < 5 && apart(f, s) && s.x >= f.width - 1, 'dropped at the left edge it docks there', JSON.stringify([f, s]));
const split = await p.locator('.panel-splitter[data-side="right"]').boundingBox();
check(Math.abs(split.x + 3 - (f.x + f.width)) < 2, 'and its splitter is on the side next to the model');
await shot(p, 'panel-left');
await menu(p, 'Reset arrangement');
check(Math.abs((await box(p, '.panel.right')).x - pr.x) < 1, 'Reset puts the panel back');
await p.context().close();

// 8. the other layouts: the whole thing holds together in each
for (const layout of ['classic', 'side', 'desktop', 'web']) {
  const q = await open({}, layout);
  const head = (await box(q, 'header')).height;
  await pick(q, 'line', layout === 'web' ? 'Float' : 'Dock at the left');
  if (layout === 'web') {
    check((await q.locator('.tool-set.float[data-set="line"] .tool').count()) > 5, `${layout}: a set floats`);
    check(apart(await box(q, '.tool-set.float'), await box(q, '.toolbar')), `${layout}: clear of the tool bar`);
    await grip(q, 'line').focus();
    await q.keyboard.press('Enter');
    check((await q.locator('.arr-menu').getByText('Dock at the left').count()) === 0, `${layout}: and isn't offered an edge to dock at`);
    await q.keyboard.press('Escape');
  } else {
    await pick(q, 'push', 'Dock at the top');
    const [st2, l, t2] = [await box(q, '.stage'), await box(q, '.tool-dock[data-edge="left"]'), await box(q, '.tool-dock[data-edge="top"]')];
    const panel = await box(q, layout === 'side' ? '.panel.left' : '.panel.right');
    check(st2.width > 500 && st2.height > 500 && apart(l, st2) && apart(t2, st2) && apart(panel, st2) && apart(panel, l) && Math.abs((await box(q, 'header')).height - head) < 1, `${layout}: docks at the left and the top, beside the model and the panel`, JSON.stringify([head, (await box(q, 'header')).height, st2, l, t2, panel]));
  }
  await shot(q, `layout-${layout}`);
  await q.context().close();
}

// 9. a touch screen keeps its layout
const t = await open({ hasTouch: true, isMobile: true, viewport: { width: 1100, height: 800 } });
check((await t.locator('[data-grip]').count()) === 0, 'a touch screen has no handles');
await t.context().close();

check(problems.length === 0, 'no errors on the page', problems.join(' | '));
await b.close();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
