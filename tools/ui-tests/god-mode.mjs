#!/usr/bin/env node
// The master debugger (the one behind ↑↑↓↓←→←→BA) in a real page on the browser engine: what went wrong before it was opened is
// there, the code's B and A pick no tool, the same error many times is one line, and the copied report has no file paths.
//   node tools/ui-tests/god-mode.mjs            (or: node tools/ui-tests/run.mjs god-mode)
// It starts its own dev page with the browser engine (app/public/engine/sketchcraft_web.wasm); without it, it says so and passes.
//   DEBUG_SHOTS=dir  also saves screenshots there.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { launch, ROOT } from '../demos/lib.mjs';
import { checker, ENGINE_FILE, until, wait } from './group-lib.mjs';

const PORT = Number(process.env.DEBUG_PAGE_PORT ?? 8097);
const PAGE = `http://127.0.0.1:${PORT}/`;
const SHOTS = process.env.DEBUG_SHOTS;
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

// DEBUG_BROWSER=webkit runs it in WebKit, which the Mac and Linux apps show their window with
const browser = process.env.DEBUG_BROWSER === 'webkit' ? await (await import(process.env.DEBUG_PLAYWRIGHT)).webkit.launch() : await launch();
const problems = [];
const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 }, permissions: ['clipboard-read', 'clipboard-write'] })).newPage();
page.setDefaultTimeout(15_000);
page.on('pageerror', (e) => problems.push(e.message));
const ready = () => page.waitForFunction(() => window.__sketchcraftRun && document.querySelector('.viewport canvas'), null, { timeout: 60_000 });
const run = (c) => page.evaluate((c) => window.__sketchcraftRun(c), c);
const shot = async (name) => SHOTS && (fs.mkdirSync(SHOTS, { recursive: true }), page.screenshot({ path: path.join(SHOTS, name) }));
const $ = (id) => page.getByTestId(id);
const CODE = ['ArrowUp', 'ArrowUp', 'ArrowDown', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'ArrowLeft', 'ArrowRight', 'b', 'a'];
const type = async (keys) => {
  for (const k of keys) await page.keyboard.press(k);
};
const tool = () => page.evaluate(() => window.__sketchcraftLive.current.tool);
const list = () => $('debug-list').innerText();

try {
  await page.goto(PAGE);
  await ready();
  await wait(1500);
  await run({ cmd: 'rect', from: [0, 0, 0], to: [4, 3, 0] });
  await run({ cmd: 'pushpull', face: 9999, distance: 1 });
  await page.evaluate(() => {
    for (let i = 0; i < 200; i++) console.error('could not draw /Users/pat/My House/plan.skp: gone');
    setTimeout(() => {
      throw new Error('a deliberate one');
    });
  });
  await wait(200);
  problems.length = 0; // (the deliberate one)
  check(!(await $('debug').count()), 'nothing shows before the code');
  await type(CODE);
  check(await until(() => $('debug').isVisible(), 5000), 'the code opens it');
  check((await tool()) === 'select', 'and its B and A pick no tool', await tool());
  const seen = await list();
  check(/pushpull/.test(seen) && /9999/.test(seen), 'a command that failed before it was opened is there', seen);
  check(/×200/.test(seen) && seen.split('could not draw').length === 2, 'the same error 200 times is one line', seen);
  check(/a deliberate one/.test(seen), 'so is an error nothing caught');
  check(!/pat|My House/.test(seen) && /‹file\.skp›/.test(seen), 'with no file path', seen);
  check(/\d+ fps/.test(await $('debug-stats').innerText()), 'it shows the frame rate', await $('debug-stats').innerText());
  await page.locator('.dbg-line summary').last().click();
  await wait(1200);
  await shot('problems.png');
  await $('debug-commands').click();
  check(/rect/.test(await list()), 'the commands are listed', await list());
  await run({ cmd: 'line', points: [[0, 5, 0], [1, 5, 0], [2, 6, 0]] });
  check(await until(async () => /line \[3\] \d+ ms/.test(await list()), 3000), 'and new ones come in, with their time', await list());
  await shot('commands.png');
  await $('debug-copy').click();
  await wait(300);
  const report = await page.evaluate(() => navigator.clipboard.readText());
  check(/^\*\*SketchCraft \d/.test(report) && /ERROR engine #\d+/.test(report) && /before it: .*#\d+ rect/.test(report), 'the copied report has the version, the problem and what ran before it', report.slice(0, 900));
  check(!/pat|My House/.test(report), 'and no file path either');
  if (SHOTS) fs.writeFileSync(path.join(SHOTS, 'report.md'), report);
  await $('debug-problems').click();
  await $('debug-clear').click();
  check(await until(async () => /Nothing has gone wrong/.test(await list()), 3000), 'Clear empties it', await list());
  await page.mouse.click(400, 600);
  await type(CODE);
  check(await until(async () => !(await $('debug').count()), 3000), 'the code again puts it away');
  await page.keyboard.press('b');
  check((await until(async () => (await tool()) === 'paint', 3000)), 'and B alone is the Paint Bucket as ever', await tool());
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
