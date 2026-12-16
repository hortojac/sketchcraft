#!/usr/bin/env node
// The "Editing group · Done" button is whole, uncovered and works in every layout, also in languages with longer words and
// at narrow widths. In the top bar it ended up under the workspace tabs in Spanish on a laptop's screen.
// In a real browser against the dev page and bridge (docs/dev/building.md), on a scratch model:
//   SHOT_DIR=/some/folder node tools/ui-tests/run.mjs editing-button
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { launch, PAGE, pageExec } from '../demos/lib.mjs';

if (!process.env.SKETCHCRAFT_DOC) {
  console.error('Set SKETCHCRAFT_DOC to a scratch model path (and run the bridge with the same).');
  process.exit(2);
}
const shots = process.env.SHOT_DIR ?? fs.mkdtempSync(path.join(os.tmpdir(), 'sc-shots-'));
fs.mkdirSync(shots, { recursive: true });
let failed = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failed++;
};
// what may lie beside it, never over or under it
const OTHERS = ['.coach', '.tool-settings', '.views', '.toolbar', '.axis-gizmo', '.measure', '.su-end', '.su-doctabs', '.ws-strip', '.ws-switch'];

const b = await launch();
const problems = [];
for (const layout of ['classic', 'floating', 'side', 'web', 'desktop']) {
  for (const [width, height, langs] of [[1280, 720, ['en', 'es', 'de']], [1920, 1080, ['es']]]) {
    for (const lang of langs) {
      const tag = `${layout} ${width}px ${lang}`;
      const ctx = await b.newContext({ locale: 'en-US', viewport: { width, height } });
      await ctx.addInitScript(([l, g]) => {
        localStorage.setItem('sketchcraft.layout', l);
        localStorage.setItem('sketchcraft.language', g);
      }, [layout, lang]);
      const p = await ctx.newPage();
      p.on('pageerror', (e) => problems.push(String(e)));
      await p.goto(PAGE);
      await p.waitForSelector('.viewport canvas');
      await pageExec(p, { cmd: 'new' });
      const { group } = await pageExec(p, { cmd: 'begin_group', name: 'Wall' });
      await pageExec(p, { cmd: 'rect', from: [0, 0, 0], to: [4, 3, 0] });
      await pageExec(p, { cmd: 'end_group' });
      await pageExec(p, { cmd: 'edit', id: group });
      await p.reload();
      const pill = p.locator('.editing-pill');
      await pill.waitFor({ timeout: 10000 });
      // with a drawing tool in hand there is a hint card as well
      for (const key of ['r', ' ']) {
        await p.keyboard.press(key);
        await p.waitForTimeout(400);
        const r = await p.evaluate((others) => {
          const e = document.querySelector('.editing-pill');
          const a = e.getBoundingClientRect();
          const at = (x, y) => document.elementFromPoint(a.x + x, a.y + y);
          const spots = [[6, 6], [a.width - 6, 6], [6, a.height - 6], [a.width - 6, a.height - 6], [a.width / 2, a.height / 2]];
          return {
            text: e.textContent,
            whole: e.scrollWidth <= e.clientWidth + 1 && a.height < 40,
            covered: spots.map(([x, y]) => at(x, y)).filter((x) => x !== e).map((x) => x?.className ?? 'nothing'),
            over: others.filter((s) => [...document.querySelectorAll(s)].some((o) => {
              const c = o.getBoundingClientRect();
              return c.width > 0 && a.x < c.right && c.x < a.right && a.y < c.bottom && c.y < a.bottom;
            })),
          };
        }, OTHERS);
        check(r.whole && !r.covered.length && !r.over.length, `${tag}, ${key === 'r' ? 'drawing' : 'selecting'}: "${r.text}" is whole and clear ${JSON.stringify([r.whole, r.covered, r.over])}`);
        if (width === 1280 && lang === 'es') await p.screenshot({ path: path.join(shots, `editing-${layout}-${key === 'r' ? 'drawing' : 'selecting'}.png`) });
      }
      const bar = await p.evaluate(() => {
        const last = [...document.querySelectorAll('.topbar .menubar-item > button')].pop()?.getBoundingClientRect();
        const tabs = document.querySelector('.ws-switch');
        return last && tabs ? { menus: Math.round(last.right), tabs: Math.round(tabs.getBoundingClientRect().left), shown: getComputedStyle(tabs).visibility === 'visible' } : null;
      });
      if (bar) check(!bar.shown || bar.menus <= bar.tabs, `${tag}: the last menu isn't under the workspace tabs ${JSON.stringify(bar)}`);
      // at 1280 px whether they fit depends on the system's font (Linux's is wider); at 1920 px they always do
      if (bar && (width === 1920 || lang === 'en')) check(bar.shown || (width === 1280 && bar.menus > bar.tabs), `${tag}: and the tabs are there when they fit`);
      await pill.click();
      await pill.waitFor({ state: 'detached', timeout: 5000 }).then(() => check(true, `${tag}: a click on it closes the group`), () => check(false, `${tag}: a click on it closes the group`));
      await ctx.close();
    }
  }
}
check(problems.length === 0, `no page errors ${problems.join(' | ').slice(0, 200)}`);
await b.close();
console.log(failed ? `\n${failed} check(s) failed` : '\nall checks passed');
process.exit(failed ? 1 : 0);
