#!/usr/bin/env node
// User story: "I downloaded a PBR set (colour, roughness, normal) and an HDRI from a free library. Can I put them on a wall
// and light it with the sky picture, and see that in the window and in the render?" (#44) The Materials panel takes the
// roughness, metalness and normal pictures of a picture material (and its roughness and metalness numbers), the Render
// window's More settings take an HDRI (a Radiance .hdr) with a rotation and a strength, and Live render shows it.
// The CC0 pictures are the ones the engine's own tests use (core/tests/fixtures/pbr).
//   node tools/ui-tests/run.mjs pbr-hdri
//   SKETCHCRAFT_ENGINE=wasm SKETCHCRAFT_DEV_PORT=8091 SKETCHCRAFT_DOC=/tmp/x.sketchcraft SHOT_DIR=/tmp/shots node tools/ui-tests/pbr-hdri.mjs
import fs from 'node:fs';
import path from 'node:path';
import { ROOT } from '../demos/lib.mjs';
import { feel } from './feel-lib.mjs';

const FIXTURES = path.join(ROOT, 'core/tests/fixtures/pbr');
const dataUrl = (file, mime) => `data:${mime};base64,${fs.readFileSync(path.join(FIXTURES, file)).toString('base64')}`;
const { p, X, scene, until, camera, fresh, story, check, wait, done } = await feel();
const shot = (name) => (process.env.SHOT_DIR ? p.screenshot({ path: path.join(process.env.SHOT_DIR, `pbr-hdri-${name}.png`) }).catch(() => {}) : null);

const workspace = async (name) => {
  const tab = p.locator('.ws-switch button', { hasText: name });
  if (await tab.count()) await tab.first().click();
  else await p.locator('select.su-ws').selectOption({ label: name });
  await wait(400);
};
/** Press `button`, which opens a file picker, and give it `file`. */
const chooseFile = async (button, file) => {
  const [chooser] = await Promise.all([p.waitForEvent('filechooser'), button.click()]);
  await chooser.setFiles(path.join(FIXTURES, file));
};

await story('a brick slab with its colour picture, and the Materials panel shows no PBR set until it is chosen', async () => {
  await fresh(async () => {
    await X({ cmd: 'begin_group', name: 'Slab', as: 'slab' });
    const r = await X({ cmd: 'rect', from: [-1, -1, 0], to: [1, 1, 0], as: 'top' });
    await X({ cmd: 'pushpull', face: r.face, distance: 0.5, toward: [0, 0, 1] });
    await X({ cmd: 'end_group' });
    await X({ cmd: 'texture', name: 'Bricks', data: dataUrl('bricks_color.jpg', 'image/jpeg'), width: 0.5, height: 0.5 });
    await X({ cmd: 'paint', ids: ['@slab'], material: 'Bricks' });
  });
  await workspace('Design');
  await camera([3.2, -3.2, 1.9], [0, 0, 0.3]);
  await wait(600);
  check((await p.locator('[data-testid="pbr-set"]').count()) === 0, 'no PBR set controls before a picture material is picked');
  await shot('1-before');
  await p.locator('.panel.right .swatches .swatch.texture').first().click();
  await wait(400);
  check((await p.locator('[data-testid="pbr-set"]').count()) === 1, 'picking the picture material shows its PBR set');
});

await story('the roughness, metalness and normal pictures are chosen from files', async () => {
  for (const [kind, file] of [['roughness', 'bricks_roughness.jpg'], ['normal', 'bricks_normal.jpg']]) {
    await chooseFile(p.locator(`[data-testid="pbr-map-${kind}"] button`, { hasText: 'Choose' }), file);
    const s = await until((s) => !!s.materials.find((m) => m.name === 'Bricks')?.maps?.[kind], 6000);
    check(!!s.materials.find((m) => m.name === 'Bricks')?.maps?.[kind], `the ${kind} map is on the material`);
  }
  await wait(400);
  check((await p.locator('[data-testid="pbr-map-roughness"] .swatch').count()) === 1, 'its preview shows beside the name');
  check((await p.locator('[data-testid="pbr-map-roughness"] button', { hasText: 'Remove' }).count()) === 1, 'with Remove');
  const strength = p.locator('.pbr-set label.field', { hasText: 'Normal strength' }).locator('input');
  check((await strength.count()) === 1, 'a Normal strength slider appears with the normal map');
  await strength.fill('2');
  const s = await until((s) => s.materials.find((m) => m.name === 'Bricks')?.maps?.normalStrength === 2, 4000);
  check(s.materials.find((m) => m.name === 'Bricks')?.maps?.normalStrength === 2, 'the slider sets the strength in the model');
  const rough = p.locator('.pbr-set label.field', { hasText: 'Roughness' }).locator('input');
  await rough.fill('0.3');
  const t = await until((s) => Math.abs((s.materials.find((m) => m.name === 'Bricks')?.roughness ?? 0) - 0.3) < 1e-3, 4000);
  check(Math.abs((t.materials.find((m) => m.name === 'Bricks')?.roughness ?? 0) - 0.3) < 1e-3, 'the Roughness slider sets the number');
  await shot('2-materials-panel');
  // Remove takes a picture off again
  await p.locator('[data-testid="pbr-map-normal"] button', { hasText: 'Remove' }).click();
  const u = await until((s) => !s.materials.find((m) => m.name === 'Bricks')?.maps?.normal, 4000);
  check(!u.materials.find((m) => m.name === 'Bricks')?.maps?.normal, 'Remove takes the normal map off');
  await chooseFile(p.locator('[data-testid="pbr-map-normal"] button', { hasText: 'Choose' }), 'bricks_normal.jpg');
  await until((s) => !!s.materials.find((m) => m.name === 'Bricks')?.maps?.normal, 6000);
});

await story('the Render window takes an HDRI with a rotation and a strength', async () => {
  await workspace('Previz');
  await p.locator('.previz-render button', { hasText: 'Render…' }).first().click();
  await p.locator('.render-dlg').first().waitFor({ timeout: 5000 });
  await p.locator('.render-dlg button', { hasText: 'More settings' }).click();
  await wait(300);
  check((await p.locator('[data-testid="render-hdri"] .render-hdri-file', { hasText: 'None: the plain sky' }).count()) === 1, 'More settings says there is no HDRI yet');
  await shot('3-render-before');
  await chooseFile(p.locator('[data-testid="render-hdri-choose"]'), 'sky_256.hdr');
  const s = await until((s) => !!s.hdri, 8000);
  check(!!s.hdri && s.hdri.strength === 1 && s.hdri.rotation === 0, `the HDRI is in the model (${JSON.stringify(s.hdri)})`);
  const rot = p.locator('[data-testid="render-hdri"] label.field', { hasText: 'Rotation' }).locator('input');
  const str = p.locator('[data-testid="render-hdri"] label.field', { hasText: 'Strength' }).locator('input');
  // the panel shows them once it has drawn the HDRI the model now has
  await Promise.all([rot.first().waitFor({ timeout: 5000 }), str.first().waitFor({ timeout: 5000 })]).catch(() => {});
  check((await rot.count()) === 1 && (await str.count()) === 1, 'Rotation and Strength appear');
  await rot.fill('200');
  await str.fill('1.5');
  const t = await until((s) => s.hdri?.rotation === 200 && s.hdri?.strength === 1.5, 4000);
  check(t.hdri?.rotation === 200 && t.hdri?.strength === 1.5, 'they set the model\'s HDRI');
  await shot('4-render-after');
  // a picture the engine refuses is reported, and the HDRI stays
  const [chooser] = await Promise.all([p.waitForEvent('filechooser'), p.locator('[data-testid="render-hdri-choose"]').click()]);
  await chooser.setFiles(path.join(FIXTURES, 'bricks_color.jpg'));
  await wait(600);
  const u = await scene();
  check(!!u.hdri, 'a file that is not an HDRI leaves the one set');
  await p.keyboard.press('Escape');
  await wait(300);
});

await story('Live render shows the HDRI behind and on the model', async () => {
  await camera([3.2, -3.2, 0.9], [0, 0, 0.9]);
  await p.locator('.views button', { hasText: /^Live$/ }).first().click();
  await wait(4000);
  await shot('5-live-hdri');
  const lit = await p.evaluate(() => {
    const w = window.__sketchcraftView.current.world;
    return { env: !!w.environment, bg: !!w.background };
  });
  check(lit.env && lit.bg, `the view is lit by the picture and shows it behind (${JSON.stringify(lit)})`);
  // taken off as a person does, so the window hears of it
  await p.locator('.previz-render button', { hasText: 'Render…' }).first().click();
  await p.locator('.render-dlg button', { hasText: 'More settings' }).click();
  await p.locator('[data-testid="render-hdri-remove"]').click();
  const off = await p.waitForFunction(() => !window.__sketchcraftView.current.world.background, null, { timeout: 20000 }).then(() => true, () => false);
  check(off, 'taking the HDRI off puts the plain sky back');
  await shot('6-live-plain');
});

await done();
