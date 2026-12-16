import { installDownload, exec } from '../lib.mjs';
import { kit } from '../plugindemo.mjs';

/** a slow engine (a debug build): wait for the run's Undo toast */
const BUILT_WAIT = 60000;

export default {
  name: 'flythrough', title: 'Plugins: Flythrough', topic: 'Plugins',
  plugin: 'flythrough', // its picture in the plugin library (capture.mjs --stills)
  about: 'Flythrough: a courtyard with three saved views, and the camera gliding from the gate to the sculpture to the air above, ready for Render video.',
  async setup() { installDownload('flythrough', 'flythrough'); await exec({ cmd: 'new' }); },
  async steps(h) {
    const k = kit(h);
    await h.caption('Flythrough: sample');
    await k.menu(/Flythrough: sample/);
    await h.page.locator('.toast-undo').waitFor({ timeout: BUILT_WAIT });
    await h.page.waitForTimeout(800);
    const through = async (time) => {
      const r = await exec({ cmd: 'anim_show', time });
      await h.page.evaluate(({ eye, target, fov }) => {
        const T = window.__sketchcraftView.current;
        T.controls.target.set(...target);
        T.camera.position.set(...eye);
        T.camera.up.set(0, 0, 1);
        T.camera.fov = fov;
        T.camera.updateProjectionMatrix();
        T.controls.update();
      }, r.camera);
    };
    await h.caption('Three saved views, four seconds apart: the camera glides from one to the next');
    for (let i = 0; i <= 32; i++) {
      await through(i / 4);
      await h.shot(120);
    }
    await h.shot(1600);
    await h.keep();
    await h.caption('Flythrough: through saved views…, or along a path you drew');
    await h.shot(1500);
  },
};
