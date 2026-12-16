#!/usr/bin/env node
// User story (#732): "Guide lines snap loosely, and I can only delete all of them at once."
// Two crossing guides: a rectangle's corners lock onto the crossings from a few pixels away (exact coordinates), and a
// single guide goes with Select + Delete or the Eraser while the others stay; Clear guides still clears them all.
//   node tools/ui-tests/run.mjs guide-snap-delete
//   (or on the browser engine: SKETCHCRAFT_ENGINE=wasm SKETCHCRAFT_DOC=/tmp/x SKETCHCRAFT_DEV_PORT=8091 node tools/ui-tests/guide-snap-delete.mjs)
// SHOTS=<dir> also saves screenshots there.
import { feel } from './feel-lib.mjs';

const { p, X, scene, until, near, px, click, key, fresh, story, check, wait, done } = await feel();
const SHOTS = process.env.SHOTS;
const shot = async (name) => SHOTS && (await wait(400), p.screenshot({ path: `${SHOTS}/${name}.png`, clip: { x: 300, y: 150, width: 800, height: 650 } }));

// guides at x = 3 and x = 7 (along y), y = 4 and y = 8 (along x): four crossings
const GUIDES = [
  { point: [3, 0, 0], direction: [0, 1, 0] },
  { point: [7, 0, 0], direction: [0, 1, 0] },
  { point: [0, 4, 0], direction: [1, 0, 0] },
  { point: [0, 8, 0], direction: [1, 0, 0] },
];
const lay = async () => {
  for (const g of GUIDES) await X({ cmd: 'guide', ...g });
  await wait(300);
};
const guideIds = async () => (await scene()).guides.map((g) => g.id);
/** the mouse a few pixels off a world point */
const near_px = async (pt, dx, dy) => {
  const [x, y] = await px(pt);
  await p.mouse.move(x + dx, y + dy, { steps: 4 });
  await wait(120);
};
const hint = () => p.locator('.snap .snap-label').allTextContents().then((t) => t.join('|'));

await story('Rectangle corners lock onto guide crossings', async () => {
  await fresh(lay);
  await key('r');
  await near_px([3, 4, 0], 6, -5);
  check((await hint()) === 'Intersection', `near a crossing the tip says Intersection (${await hint()})`);
  await shot('1-first-corner-intersection');
  await p.mouse.down();
  await p.mouse.up();
  await wait(200);
  await near_px([7, 8, 0], -7, 6);
  check((await hint()) === 'Intersection', `the far crossing too (${await hint()})`);
  await shot('2-second-corner-intersection');
  await p.mouse.down();
  await p.mouse.up();
  const s = await until((s) => s.faces.length === 1);
  const pts = s.faces[0]?.outer ?? [];
  const want = [[3, 4], [7, 4], [7, 8], [3, 8]];
  check(want.every(([x, y]) => pts.some((v) => near(v[0], x, 1e-6) && near(v[1], y, 1e-6) && near(v[2], 0, 1e-6))), `the rectangle's corners are exactly the crossings (${JSON.stringify(pts)})`);
  await key('Escape');
});

await story('Along a guide the cursor rides the line', async () => {
  await fresh(lay);
  await key('l');
  await near_px([3, 6, 0], 5, 0);
  check((await hint()) === 'On Guide', `between crossings it is On Guide (${await hint()})`);
  await key('Escape');
});

await story('Select + Delete removes one guide', async () => {
  await fresh(lay);
  const before = await guideIds();
  await key(' ');
  await near_px([3, 6, 0], 0, 0);
  await shot('3-guide-hovered-select');
  await click([3, 6, 0]);
  await shot('4-guide-picked');
  await key('Delete');
  const left = (await until((s) => s.guides.length === 3)).guides.map((g) => g.id);
  check(left.length === 3 && !left.includes(before[0]) && before.slice(1).every((id) => left.includes(id)), `only the clicked guide is gone (${before} -> ${left})`);
  await shot('5-after-delete');
  await key('Control+z');
  const back = await until((s) => s.guides.length === 4);
  check(back.guides.length === 4, 'undo brings it back');
});

await story('The Eraser removes one guide', async () => {
  await fresh(lay);
  const before = await guideIds();
  await key('e');
  await near_px([5, 4, 0], 0, 0);
  await shot('6-guide-hovered-eraser');
  await click([5, 4, 0]);
  const left = (await until((s) => s.guides.length === 3)).guides.map((g) => g.id);
  check(left.length === 3 && !left.includes(before[2]) && before.filter((_, i) => i !== 2).every((id) => left.includes(id)), `only the erased guide is gone (${before} -> ${left})`);
  await shot('7-after-erase');
});

await story('Clear guides still clears them all', async () => {
  await fresh(lay);
  await X({ cmd: 'clear_guides' });
  check((await until((s) => s.guides.length === 0)).guides.length === 0, 'every guide is gone');
});

await done();
