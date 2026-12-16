#!/usr/bin/env node
// User story (#42): "Render makes a clean picture quickly." The Render window's Preview, opened from the command search, ends
// without grain; with Remove grain off, the same render shows its raw samples.
//   node tools/ui-tests/run.mjs render-clean
// SHOTS=<dir> also saves the window there.
import { feel } from './feel-lib.mjs';

const { p, X, fresh, story, check, wait, done } = await feel();

/** how much the picture differs from pixel to pixel, on average (0..255): the model is plain, so this is mostly grain */
const grain = () =>
  p.evaluate(async () => {
    const img = document.querySelector('.render-view img');
    await img.decode();
    const c = Object.assign(document.createElement('canvas'), { width: img.naturalWidth, height: img.naturalHeight });
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    const d = g.getImageData(0, 0, c.width, c.height).data;
    let sum = 0, n = 0;
    for (let y = 0; y < c.height; y++) for (let x = 1; x < c.width; x++, n++) sum += Math.abs(d[(y * c.width + x) * 4] - d[(y * c.width + x - 1) * 4]);
    return sum / n;
  });

await story('a Preview render comes out clean', async () => {
  await fresh(async () => {
    await X({ cmd: 'wall', points: [[0, 0, 0], [4, 0, 0], [4, 3, 0], [0, 3, 0]], closed: true, thickness: 0.2, height: 2.4 });
  });
  await p.keyboard.press('Shift+S');
  await p.keyboard.type('Render…');
  await wait(300);
  await p.keyboard.press('Enter');
  const go = p.locator('.render-controls button.btn.small:not(.ghost)').last();
  await go.waitFor({ timeout: 5000 });
  const render = async () => {
    const t = Date.now();
    await go.click();
    await p.waitForFunction(() => /^Sharpening/.test(document.querySelector('.render-progress span')?.textContent ?? ''), null, { timeout: 10_000 });
    await p.waitForFunction(() => /^Done/.test(document.querySelector('.render-progress span')?.textContent ?? ''), null, { timeout: 60_000 });
    return Date.now() - t;
  };
  const took = await render();
  const clean = await grain();
  if (process.env.SHOTS) await p.screenshot({ path: `${process.env.SHOTS}/render-clean.png` });
  console.log(`  (${took} ms)`);
  await p.getByText('More settings').click();
  await p.getByText('Remove grain').click();
  await render();
  const raw = await grain();
  check(clean < raw / 2, `its neighbouring pixels differ by ${clean.toFixed(2)}, the raw samples' by ${raw.toFixed(2)}`);
  await p.getByText('Remove grain').click();
});

await done();
