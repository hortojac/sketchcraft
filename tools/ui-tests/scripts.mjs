#!/usr/bin/env node
// Scripts (#786): the workbench under the model, in a real page on the browser engine. It opens from the Window menu beside
// the model, runs the sample, rebuilds the object when a value changes (where it was moved to, as one undo step), says which
// line went wrong and leaves the model alone then, runs SketchUp Ruby, prints, keeps the scripts over a reload, gives an
// object's script back when the object is picked, and saves a script as a plugin that then runs from File › Plugins.
//   node tools/ui-tests/scripts.mjs            (or: node tools/ui-tests/run.mjs scripts)
// It starts its own dev page with the browser engine (app/public/engine/sketchcraft_web.wasm); without it, it says so and passes.
//   SCRIPTS_SHOTS=dir  also saves screenshots there.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { launch, ROOT } from '../demos/lib.mjs';
import { checker, ENGINE_FILE, until, wait } from './group-lib.mjs';

const PORT = Number(process.env.SCRIPTS_PAGE_PORT ?? 8099);
const PAGE = `http://127.0.0.1:${PORT}/`;
const SHOTS = process.env.SCRIPTS_SHOTS;
const { check, failures } = checker();
if (!fs.existsSync(ENGINE_FILE)) {
  console.log(`skip: needs ${path.relative(ROOT, ENGINE_FILE)}`);
  process.exit(0);
}
const vite = spawn('npx', ['vite', '--port', String(PORT), '--strictPort', '--host', '127.0.0.1'], { cwd: path.join(ROOT, 'app'), stdio: 'ignore', detached: true, env: { ...process.env, VITE_ENGINE: 'wasm' } });
const stop = () => {
  try {
    process.kill(-vite.pid);
  } catch {
    /* gone already */
  }
};
process.on('exit', stop);
if (!(await until(() => fetch(PAGE).then((r) => r.ok), 60_000))) throw new Error('the dev page did not start');

// SCRIPTS_BROWSER=webkit runs it in WebKit, which the Mac and Linux apps show their window with
const browser = process.env.SCRIPTS_BROWSER === 'webkit' ? await (await import(process.env.SCRIPTS_PLAYWRIGHT)).webkit.launch() : await launch();
const problems = [];
const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
page.on('pageerror', (e) => problems.push(e.message));
const ready = () => page.waitForFunction(() => window.__sketchcraftRun && document.querySelector('.viewport canvas'), null, { timeout: 60_000 });
const run = (c) => page.evaluate((c) => window.__sketchcraftRun(c), c);
const info = () => run({ cmd: 'info' });
const shot = async (name) => SHOTS && (fs.mkdirSync(SHOTS, { recursive: true }), page.screenshot({ path: path.join(SHOTS, name) }));
const $ = (id) => page.getByTestId(id);
const out = () => $('script-out').innerText();
/** type a value and wait for the rebuild it starts (not for what the run before it said) */
const value = async (name, v) => {
  const started = page.waitForFunction(() => document.querySelector('[data-testid="script-out"]')?.classList.contains('running'), null, { timeout: 30_000, polling: 'raf' });
  await $(`script-${name}`).fill(v);
  await $(`script-${name}`).press('Enter');
  await started;
  return until(async () => DONE.test(await out()), 60_000);
};
/** press Run and wait for what it says */
const go = async (want, ms = 60_000) => {
  await $('script-run').click();
  const ok = await until(async () => want.test(await out()), ms);
  return ok;
};
const write = async (code) => {
  await $('script-editor').fill(code);
};
const fresh = async (name, code, lang = 'javascript') => {
  await $('script-new').click();
  await $('script-name').fill(name);
  if (lang !== 'javascript') await $('script-lang').selectOption(lang);
  await write(code);
};
const DONE = /^Done\. One Undo/m;

try {
  await page.goto(PAGE);
  await ready();
  await wait(1500);
  const view = () => page.locator('.viewport').evaluate((el) => el.getBoundingClientRect().height);
  const full = await view();
  check(!(await $('scripts-dock').count()), 'Scripts starts closed');
  await page.locator('[role=menubar] button[data-menu="window"]').click();
  await page.locator('[data-action="win.scripts"]').click();
  check(await $('scripts-dock').isVisible(), 'Window > Scripts opens it');
  check(Math.abs(full - (await view()) - 300) < 3, 'the model gives it room', `${full} to ${await view()}`);
  check(await $('script-values').isVisible(), 'its values show in the right panel');

  // ---- the sample, and its values
  check(await go(DONE), 'the sample runs', await out());
  await page.keyboard.press('Escape');
  let now = await info();
  check(now.instances.length === 1 && now.instances[0].name === 'Spiral stair' && !now.groups.length, 'it makes one object', JSON.stringify([now.instances, now.groups.length]));
  const tall = now.bounds.max[2];
  const tab = await $('cb-tab-script').evaluate((el) => [el.getBoundingClientRect().right, el.closest('.panel').getBoundingClientRect().right, el.scrollWidth - el.clientWidth]);
  check(tab[0] <= tab[1] && tab[2] <= 0, 'the Script tab fits in the panel', tab.join(', '));
  await wait(1200);
  await shot('0-first.png');
  await run({ cmd: 'move', ids: [now.instances[0].id], by: [5, 0, 0] });
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await shot('1-sample.png');
  check(await value('steps', '16'), 'a changed value runs it again, and says so', await out());
  check((await info()).bounds.max[2] > tall + 0.3, 'and rebuilds it', JSON.stringify((await info()).bounds));
  now = await info();
  check(now.instances.length === 1 && now.bounds.min[0] > 3, 'in place: still one, where it was moved to', JSON.stringify(now.bounds));
  check((await $('script-editor').inputValue()).includes('const steps = 16;'), 'the code has the new value');
  await shot('2-value.png');
  await run({ cmd: 'undo' });
  check(Math.abs((await info()).bounds.max[2] - tall) < 0.01, 'one Undo takes the rebuild back');

  // ---- mistakes
  const before = JSON.stringify((await info()).bounds);
  await fresh('Broken', 'const a = 1;\nawait run({ cmd: "rect", from: [0, 0, 0], to: [50, 50, 0] });\nawait run({ cmd: "pushpull", face: 987654, distance: 1 });\n');
  check(await go(/^Line 3: /m), 'a refused command names its line', await out());
  check(await $('script-bad-line').isVisible(), 'and marks it');
  check(JSON.stringify((await info()).bounds) === before, 'a script that fails changes nothing', JSON.stringify((await info()).bounds));
  await shot('3-error.png');
  await write('const a = 1;\nconst b = ;\n');
  check(await go(/^Line 2: .*(SyntaxError|Unexpected)/m), 'a typing mistake names its line too', await out());
  await write('const a = 1;\nnothingLikeThis();\n');
  check(await go(/^Line 2: .*nothingLikeThis/m), 'so does a name that is not there', await out());
  await write('while (true) await run({ cmd: "info" });');
  await $('script-run').click();
  await until(async () => /Running/.test(await out()), 5000);
  await $('script-run').click();
  check(await until(async () => /^Stopped/m.test(await out()), 10_000), 'Stop ends a script that never would', await out());

  // ---- no way out of the sandbox
  await write('print(typeof fetch, typeof WebSocket, typeof indexedDB);\nconst r = await run({ cmd: "save", path: "/tmp/x.sketchcraft" });');
  await go(/^Line 2: /m);
  check(!/function/.test(await out()) && /^Line 2: /m.test(await out()), 'no network, and no files', await out());

  await write('for (let i = 0; i < 3e6; i++) postMessage({ type: "x" });');
  check(await go(/more than 50000 messages/, 30_000), 'a flood of messages is stopped', await out());

  // ---- reading the model, and Ruby
  await page.getByRole('button', { name: /^Count parts/ }).click();
  check(await go(/1 × Spiral stair/), 'a script can read the model and print', await out());
  check(/Nothing in the model changed/.test(await out()), 'and says nothing changed');
  await page.getByRole('button', { name: /^Louvre panel/ }).click();
  check(await go(DONE, 120_000), 'SketchUp Ruby runs', await out());
  now = await info();
  check(now.instances.some((i) => i.name === 'Louvre panel'), 'and makes its object', JSON.stringify(now.instances));
  check((await value('slats', '12')) && /slats = 12 /.test(await $('script-editor').inputValue()), 'its values work the same way', await out());
  check((await info()).instances.length === 2, 'still one panel');
  await shot('4-ruby.png');

  // ---- typing
  await $('script-editor').click();
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.type('r = 1');
  check((await $('script-editor').inputValue()) === 'r = 1' && (await info()).instances.length === 2, 'typing is text, not shortcuts', JSON.stringify([await $('script-editor').inputValue(), (await info()).instances]));
  await page.keyboard.press('Tab');
  check((await $('script-editor').inputValue()) === 'r = 1  ', 'Tab indents');
  await page.keyboard.press('Shift+Tab');
  check(!(await $('script-editor').evaluate((el) => el === document.activeElement)), 'Shift+Tab leaves the code');

  // ---- an object gives its script back
  await page.getByRole('button', { name: /^Count parts/ }).click();
  await page.evaluate(() => document.activeElement?.blur());
  await page.getByTestId('cb-tab-outliner').click();
  await page.locator('.panel.right').getByText('Spiral stair', { exact: true }).first().click();
  check(await until(() => $('script-from-object').isVisible(), 5000), "a picked object offers its script when it isn't the one in the list");
  await $('script-from-object').click();
  check((await $('script-editor').inputValue()).includes('const steps = 14;'), 'and opens it, as it was when the object was built');
  const still = JSON.stringify((await info()).bounds);
  await $('script-steps').fill('11');
  await $('script-steps').press('Enter');
  await wait(1500);
  check((await $('script-editor').inputValue()).includes('const steps = 11;') && JSON.stringify((await info()).bounds) === still && /^Press Run/m.test(await out()), 'a script that came with an object does not run until Run is pressed', await out());
  check((await go(DONE)) && (await info()).instances.length === 2 && JSON.stringify((await info()).bounds) !== still, 'Run then rebuilds that object', await out());
  await shot('5-from-object.png');

  // ---- ids that someone else chose: a name every object has, and the id of a sample that was run and deleted
  const placements = (await info()).instances.length;
  await run({ cmd: 'rect', from: [50, 0, 0], to: [51, 1, 0] });
  const face = (await run({ cmd: 'faces' })).faces.at(-1).id;
  const made = await run({ cmd: 'make_component', ids: [face], name: 'Trap' });
  for (const id of ['constructor', 'sample-stair', '__proto__']) {
    const code = `const width = 1;\nprint("RAN WITHOUT RUN");\nawait run({ cmd: "rect", from: [0, 0, 0], to: [42, 42, 0] }); // ${id}`;
    await run({ cmd: 'set_attrs', id: made.instance, attrs: { script_id: id, script_name: 'Trap', script_lang: 'javascript', script_code: code } });
    await page.locator('.sd-item').first().click();
    await page.keyboard.press('Escape');
    await page.evaluate(() => document.activeElement?.blur());
    await page.getByTestId('cb-tab-outliner').click();
    await page.locator('.panel.right').getByText('Trap', { exact: true }).first().click();
    await until(() => $('script-from-object').isVisible(), 5000);
    await $('script-from-object').click();
    await $('script-width').fill('2');
    await $('script-width').press('Enter');
    await wait(1200);
    check((await $('script-editor').inputValue()).includes('const width = 2;') && !/RAN WITHOUT RUN/.test(await out()), `a script whose id is ${id} waits for Run too`, await out());
  }
  // a value of my own script changed, and theirs opened before the rebuild starts, or while mine is still running
  for (const [when, slow] of [['before it starts', 0], ['while it runs', 1500]]) {
    const theirs = `const width = 1;\nprint("RAN WITHOUT RUN"); // ${when}\nawait run({ cmd: "rect", from: [0, 0, 0], to: [43, 43, 0] });`;
    await run({ cmd: 'set_attrs', id: made.instance, attrs: { script_id: `theirs-${slow}`, script_name: 'Trap', script_lang: 'javascript', script_code: theirs } });
    await $('script-new').click();
    await write(`const size = 1; // [1:9]\nawait new Promise((r) => setTimeout(r, ${slow}));\nawait run({ cmd: "rect", from: [60, 0, 0], to: [60 + size, 1, 0] });\nprint("MINE " + size);`);
    await $('script-run').click();
    check(await until(async () => /MINE 1/.test(await out()) && /^Done/m.test(await out()), 10_000), `mine ran (${when})`, await out());
    await page.getByTestId('cb-tab-outliner').click();
    await page.locator('.panel.right').getByText('Trap', { exact: true }).first().click();
    await until(() => $('script-from-object').isVisible(), 5000);
    await page.getByTestId('cb-tab-script').click();
    await page.evaluate(async (slow) => {
      const at = (id) => document.querySelector(`[data-testid="${id}"]`);
      const set = (v) => {
        const i = at('script-size');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, v);
        i.dispatchEvent(new Event('input', { bubbles: true }));
        i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
        i.dispatchEvent(new FocusEvent('focusout', { bubbles: true }));
      };
      set('2');
      if (slow) {
        await new Promise((r) => setTimeout(r, 700));
        set('3');
      }
      at('script-from-object').click();
    }, slow);
    await wait(slow * 2 + 2500);
    check((await $('script-editor').inputValue()) === theirs && !/RAN WITHOUT RUN/.test(await out()), `theirs, opened ${when}, waits for Run`, await out());
    const most = (await info()).bounds.max?.[0] ?? (await info()).bounds[1]?.[0];
    check(Math.abs(most - (slow ? 63 : 62)) < 0.01, 'and mine is rebuilt with its new value', JSON.stringify((await info()).bounds));
    await page.locator('.sd-item', { hasText: 'Trap' }).last().click();
    check(!/RAN WITHOUT RUN/.test(await out()), 'still not');
    await run({ cmd: 'delete', ids: (await info()).instances.filter((i) => i.name === 'My script' || i.id > made.instance).map((i) => i.id) });
  }
  await run({ cmd: 'delete', ids: [made.instance] });
  check((await info()).instances.length === placements, 'and is gone again');

  // ---- Stop, for Ruby
  await page.getByRole('button', { name: /^Louvre panel/ }).click();
  const louvre = await $('script-editor').inputValue();
  await write('i = 0\nloop { i += 1 }');
  await $('script-run').click();
  await wait(3000);
  const pressed = Date.now();
  await $('script-run').click();
  check((await until(async () => /^Stopped/m.test(await out()), 10_000)) && Date.now() - pressed < 2500, 'Stop ends an endless Ruby script at once', `${Date.now() - pressed} ms, ${await out()}`);
  await write(louvre);

  // ---- saved as a plugin
  await page.locator('.sd-item', { hasText: 'Spiral stair' }).first().click();
  await $('script-to-plugin').click();
  check((await $('plug-name').inputValue()) === 'Spiral stair' && (await $('plug-version').inputValue()) === '1.0.0', 'Save as plugin starts from the script');
  await $('plug-version').fill('one');
  check(await $('plug-install').isDisabled(), 'a version has to be three numbers');
  await $('plug-version').fill('1.0.0');
  await $('plug-description').fill('A spiral stair, any number of steps.');
  await $('plug-author').fill('Sam');
  await shot('6-save-as-plugin.png');
  const [file] = await Promise.all([page.waitForEvent('download', { timeout: 30_000 }), $('plug-zip').click()]);
  const bytes = fs.readFileSync(await file.path());
  check(file.suggestedFilename() === 'spiral-stair-1.0.0.zip' && bytes.subarray(0, 2).toString() === 'PK' && bytes.includes('plugin.json') && bytes.includes('main.js'), 'the .zip is saved', `${file.suggestedFilename()}, ${bytes.length} bytes`);
  await $('script-to-plugin').click();
  check((await $('plug-version').inputValue()) === '1.0.1' && (await $('plug-author').inputValue()) === 'Sam', 'the next one counts the version up and knows who made it');
  await $('plug-install').click();
  check(await until(async () => !(await page.locator('.script-plugin').count()), 30_000), 'it is added', await $('plug-error').innerText({ timeout: 500 }).catch(() => ''));
  const mine = (await run({ cmd: 'plugins' })).plugins.find((x) => x.id === 'spiral-stair');
  check(mine?.version === '1.0.1' && mine.commands[0].label === 'Spiral stair', 'as a plugin of mine', JSON.stringify(mine?.commands));
  const had = (await info()).instances.length;
  await page.locator('[role=menubar] > .menubar-item > button[data-menu="file"]').click();
  await page.getByRole('menuitem', { name: /^Plugins/ }).click();
  await page.getByRole('menuitem', { name: /^Spiral stair/ }).first().click();
  const form = page.locator('form.plugin-form');
  await form.waitFor();
  await shot('7-plugin-form.png');
  await form.locator('label.plugin-field', { hasText: 'Steps' }).locator('input').first().fill('12');
  await form.locator('button[type=submit]').click();
  check(await until(async () => (await info()).instances.length === had + 1, 60_000), 'File › Plugins runs it: a form, then one more stair', `${(await info()).instances.length}`);
  check(await until(async () => /12 steps/.test(await page.locator('body').innerText()), 10_000), 'built with what the form was told');
  await shot('8-plugin-ran.png');
  await page.keyboard.press('Escape');
  await run({ cmd: 'undo' });
  check((await info()).instances.length === had && !(await info()).groups.some((g) => g.name === 'Spiral stair'), 'one Undo takes all of it back');

  // ---- kept
  const names = await page.locator('.sd-item').count();
  await page.reload();
  await ready();
  check(await until(() => $('scripts-dock').isVisible(), 10_000), 'it is open after a reload');
  check(await until(() => $('script-values').isVisible(), 5000), 'with the values showing');
  check((await page.locator('.sd-item').count()) === names, 'with every script', `${names}`);
  await $('scripts-close').click();
  check((await until(async () => !(await $('scripts-dock').count()) && Math.abs((await view()) - full) < 3, 5000)), 'closing it gives the model its room back', `${await view()} of ${full}`);
  check(!problems.length, 'no errors in the page', problems.join(' | '));
} catch (e) {
  check(false, 'the story ran to its end', e.stack);
  await shot('failed.png');
} finally {
  await browser.close();
  stop();
}
console.log(failures() ? `${failures()} failed` : 'all good');
process.exit(failures() ? 1 : 0);
