import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { exec } from '../lib.mjs';

// What is scanned: run the bridge with SKETCHCRAFT_PHOTOSCAN set to tools/photoscan/pretend.mjs (a plain gray chest of drawers),
// or to a script that copies a scan made before: a real one takes minutes.
let photos = '';
export default {
  name: 'photo-scan',
  title: 'Photo scan',
  topic: 'Photos',
  about: 'Photos taken all round a piece of furniture become a model with flat faces, at its real size. It all happens on your computer.',
  workspace: 'previz',
  async setup() {
    photos = process.env.DEMO_PHOTOS ?? '';
    if (!photos) {
      photos = fs.mkdtempSync(path.join(os.tmpdir(), 'demo-photos-'));
      for (let i = 0; i < 72; i++) fs.writeFileSync(path.join(photos, `IMG_${i}.jpg`), 'x');
    }
    await exec({ cmd: 'new' });
    await exec({ cmd: 'units', units: 'cm' });
  },
  async steps(h) {
    const { page } = h;
    await h.caption('Walk round a thing and photograph it from every side');
    await h.click(page.getByRole('tab', { name: 'Views' }));
    await h.click(page.getByRole('button', { name: /Photo scan/ }));
    const panel = page.locator('.scan-panel');
    await panel.getByRole('button', { name: /Choose the folder/ }).click();
    const box = page.getByRole('dialog').getByRole('textbox');
    await box.fill(photos);
    await box.press('Enter');
    await panel.getByRole('button', { name: 'Make the scan' }).waitFor();
    await h.shot(1400);
    await h.caption('The scan is made on your own computer. A real one takes a few minutes');
    await h.click(panel.getByRole('button', { name: 'Make the scan' }), { after: 700 });
    for (let i = 0; i < 3; i++) (await page.waitForTimeout(600), await h.shot(500));
    await page.waitForFunction(() => /follow/.test(document.querySelector('.scan-panel')?.textContent ?? ''), null, { timeout: 60000 });
    await page.waitForTimeout(1500);
    await h.shot(1400);
    await h.caption('Type one size you measured, and the rest follows');
    await panel.getByRole('textbox', { name: 'Real size' }).fill('93cm');
    await panel.getByRole('textbox', { name: 'Real size' }).press('Enter');
    await page.waitForTimeout(1800);
    await h.shot(1600);
    await h.caption('The scan to trace over, or flat faces to push, pull and measure');
    await h.click(panel.getByRole('radio', { name: 'Points' }), { after: 1800 });
    await h.shot(1500);
    await h.click(panel.getByRole('radio', { name: 'Flat faces' }), { after: 1800 });
    await h.shot(1500);
    await h.click(panel.getByRole('button', { name: 'Done' }), { after: 600 });
    await h.shot(1800);
  },
};
