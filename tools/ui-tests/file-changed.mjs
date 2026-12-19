#!/usr/bin/env node
// Another program saves a new model over the open file. Only Reload replaces what's on screen.
//   node tools/ui-tests/run.mjs file-changed
import fs from 'node:fs';
import path from 'node:path';
import { IN_PAGE_ENGINE } from '../demos/lib.mjs';
import { feel } from './feel-lib.mjs';

if (IN_PAGE_ENGINE) {
  console.log('skipped: the browser engine has no files on disk');
  process.exit(0);
}
const { p, X, fresh, iso, story, check, done } = await feel();
const dir = path.dirname(process.env.SKETCHCRAFT_DOC);
const file = path.join(dir, 'Studio.sketchcraft');
const other = path.join(dir, 'Second.sketchcraft');
const third = path.join(dir, 'Third.sketchcraft');
const shots = process.env.SHOT_DIR;
const shot = async (name) => shots && (fs.mkdirSync(shots, { recursive: true }), await p.screenshot({ path: path.join(shots, `${name}.png`) }));
const bar = p.getByRole('status').filter({ hasText: 'Studio.sketchcraft changed on disk' });
const dialog = p.locator('.sheet.ask');
const button = (where, name) => where.getByRole('button', { name, exact: true });
const focus = () => p.evaluate(() => window.dispatchEvent(new Event('focus')));
const faces = (n) => p.waitForFunction((n) => window.__sketchcraftLive.current.scene?.faces.length === n, n, { timeout: 5000 });
const model = async () => (await X({ cmd: 'model_text' })).data;

await story('Focus shows the change. Keep mine still leaves Ctrl+S protected', async () => {
  await fresh(async () => {
    for (const [i, name] of [file, other, third].entries()) {
      await X({ cmd: 'rect', from: [2 * i, 0, 0], to: [2 * i + 1, 1, 0] });
      await X({ cmd: 'save', path: name });
    }
    await X({ cmd: 'new' });
  });
  await p.evaluate((f) => localStorage.setItem('sketchcraft.recent', JSON.stringify([{ path: f, at: Date.now() }])), file);
  await p.locator('[role=menubar] > .menubar-item > button[data-menu="help"]').click();
  await p.locator('[data-action="help.welcome"]').click();
  await p.locator(`.welcome-recent button[title="${file}"]`).click();
  await faces(1);
  await p.getByText('Studio', { exact: true }).first().waitFor();
  fs.copyFileSync(other, file);
  await focus();
  await bar.waitFor({ timeout: 5000 });
  await shot('file-changed');
  await button(bar, 'Keep mine').click();
  await bar.waitFor({ state: 'hidden' });
  await p.keyboard.press('Control+s');
  await button(dialog, 'Save over it').waitFor({ timeout: 5000 });
  await button(dialog, 'Cancel').click();
  check(fs.readFileSync(file).equals(fs.readFileSync(other)), 'Cancel leaves their file alone');
});

await story('A third version shows again. Reload waits for confirmation', async () => {
  const mine = await model();
  fs.copyFileSync(third, file);
  await focus();
  await bar.waitFor({ timeout: 5000 });
  await button(bar, 'Reload').click();
  await dialog.getByText(/unsaved changes.*undo history/i).waitFor();
  await shot('file-changed-confirm');
  await button(dialog, 'Cancel').click();
  check((await model()) === mine && await bar.isVisible(), 'Cancel keeps the model and the notice');
  await iso([2, 0, 0]);
  const eye = () => p.evaluate(() => window.__sketchcraftView.current.camera.position.toArray());
  const before = await eye();
  await button(bar, 'Reload').click();
  await button(dialog, 'Reload').click();
  await faces(3);
  await bar.waitFor({ state: 'hidden' });
  check((await model()) === fs.readFileSync(third, 'utf8'), 'the window holds the model from disk');
  check((await eye()).every((v, i) => Math.abs(v - before[i]) < 0.001), 'Reload keeps the camera');
  await shot('file-changed-reloaded');
});

await story('The timer notices another change without a focus event', async () => {
  fs.copyFileSync(other, file);
  await bar.waitFor({ timeout: 12000 });
  await shot('file-changed-timer');
  await p.keyboard.press('Control+s');
  await button(dialog, 'Save over it').click();
  await bar.waitFor({ state: 'hidden', timeout: 3000 });
  check(fs.readFileSync(file, 'utf8') === await model(), 'Save over it clears the notice right away');
});

await story('A failed Reload keeps the model and the recent file', async () => {
  const mine = await model();
  fs.writeFileSync(file, '{');
  await focus();
  await button(bar, 'Reload').click({ timeout: 5000 });
  await button(dialog, 'Reload').click();
  await p.locator('.toast.bad').filter({ hasText: 'Studio.sketchcraft' }).waitFor({ timeout: 5000 });
  check((await model()) === mine, 'a partial file did not replace the open model');
  check(await p.evaluate((f) => JSON.parse(localStorage.getItem('sketchcraft.recent')).some((r) => r.path === f), file), 'the file is still in Recents');
});

await done();
