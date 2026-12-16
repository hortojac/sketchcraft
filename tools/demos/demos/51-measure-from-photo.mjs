import { exec } from '../lib.mjs';
import { CHEST, chestPhoto, chestPixel } from '../setups.mjs';

let photo = '';
export default {
  name: 'measure-from-photo',
  title: 'Measure furniture from a photo',
  topic: 'Photos',
  about: 'One photo and one size you know: line it up, type that size, and read the others off the picture.',
  workspace: 'previz',
  async setup() {
    photo = await chestPhoto();
    await exec({ cmd: 'units', units: 'in' });
  },
  async steps(h) {
    const { page } = h;
    await h.caption('A photo of a chest of drawers. You know one thing: it is 36 inches wide');
    await h.click(page.getByRole('tab', { name: 'Views' }));
    await page.locator('.photo-actions input[type=file]').setInputFiles(photo);
    await page.waitForSelector('.matchphoto image');
    await page.waitForTimeout(400);
    await h.shot(1400);
    const svg = page.locator('.matchphoto svg');
    const im = await svg.locator('> image').first().boundingBox();
    const drag = async (handle, q, show) => {
      const b = await handle.boundingBox(), [x, y] = chestPixel(q);
      const to = [im.x + (x / CHEST.width) * im.width, im.y + (y / CHEST.height) * im.height];
      await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
      await page.mouse.down();
      await page.mouse.move(to[0] - 6, to[1] - 4);
      await page.mouse.move(...to);
      if (show) await h.shot(show);
      await page.mouse.up();
    };
    const line = async (at, i, from, to, show) => {
      await drag(at.nth(i * 2), from, show);
      await drag(at.nth(i * 2 + 1), to, show);
      await h.shot(350);
    };
    const ends = (color) => svg.locator(`circle[r="7"][stroke="${color}"]`);
    const { w, d, h: tall } = CHEST;
    await h.caption('Red along the front, the bottom edge and the top. The magnifier helps you hit the corner');
    await line(ends('#e5484d'), 0, [0, 0, 0], [-w, 0, 0], 700);
    await line(ends('#e5484d'), 1, [0, 0, tall], [-w, 0, tall]);
    await h.caption('Green along the side');
    await line(ends('#30a46c'), 0, [0, 0, 0], [0, d, 0]);
    await line(ends('#30a46c'), 1, [0, 0, tall], [0, d, tall]);
    await h.caption('Blue on two upright edges makes the sizes more exact');
    await h.click(page.getByRole('button', { name: /Add blue lines/ }));
    await line(ends('#3e63dd'), 0, [0, 0, 0], [0, 0, tall]);
    await line(ends('#3e63dd'), 1, [-w, 0, 0], [-w, 0, tall]);
    await drag(svg.locator('circle[fill="#f5d90a"]'), [0, 0, 0]);
    await h.caption('The purple line is the size you know: type 36 inches');
    await line(svg.locator('[data-size="known"] circle'), 0, [0, 0, tall], [-w, 0, tall]);
    await page.getByRole('textbox', { name: 'Known size' }).fill('36in');
    await h.shot(1200);
    await h.caption('Now measure anything: how tall, how deep, one drawer');
    const add = page.getByRole('button', { name: /Measure another size/ });
    for (const [i, from, to, face] of [[0, [0, 0, 0], [0, 0, tall]], [1, [0, 0, 15], [0, d, 15], 'side'], [2, [-2, 0, 2], [-2, 0, 10]]]) {
      await h.click(add, { after: 200 });
      if (face) await page.getByRole('combobox', { name: `Face: ${'ABC'[i]}` }).selectOption(face);
      await line(svg.locator(`[data-size="${i}"] circle`), 0, from, to);
      await h.shot(900);
    }
    await h.caption('Done: the sizes are dimensions, and you can model right over the photo');
    await h.click(page.locator('.mp-panel').getByRole('button', { name: 'Done' }), { after: 900 });
    await h.shot(2200);
  },
};
