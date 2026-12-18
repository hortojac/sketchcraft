#!/usr/bin/env node
// Share a model (#298) in a real page on the browser engine: what is shown before sending is the real packed model, nothing
// can be sent before the person agreed, and signing in, sending, and each way it can go wrong. GitHub and the desktop side
// are a stand-in here (core/tests/community_send.rs tests the real sending).
//   node tools/ui-tests/share-model.mjs            (or: node tools/ui-tests/run.mjs share-model)
//   SHARE_SHOTS=dir  also saves screenshots there.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { launch, ROOT } from '../demos/lib.mjs';
import { checker, ENGINE_FILE, until, wait } from './group-lib.mjs';

const PORT = Number(process.env.SHARE_PAGE_PORT ?? 8099);
const PAGE = `http://127.0.0.1:${PORT}/`;
const SHOTS = process.env.SHARE_SHOTS;
const { check: ok, failures } = checker();
const check = (what, good, more = '') => ok(good, what, more);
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

const browser = await launch();
const problems = [];
const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 }, permissions: ['clipboard-read', 'clipboard-write'] })).newPage();
page.setDefaultTimeout(15_000);
page.on('pageerror', (e) => problems.push(e.message));
const run = (c) => page.evaluate((c) => window.__sketchcraftRun(c), c);
const shot = async (name) => SHOTS && (fs.mkdirSync(SHOTS, { recursive: true }), page.screenshot({ path: path.join(SHOTS, name) }));
const $ = (id) => page.getByTestId(id);
const gh = (change) => page.evaluate((c) => Object.assign(window.__gh, c), change);
const asked = (cmd) => page.evaluate((c) => window.__gh.asked.filter((a) => a.cmd === c), cmd);
const openIt = async () => {
  await page.getByText('File', { exact: true }).first().click();
  await page.getByText('Share a model…', { exact: true }).click();
  await $('share-title').waitFor();
};

try {
  await page.addInitScript(() => {
    const gh = (window.__gh = { asked: [], login: null, typed: false, refuse: null });
    window.__sketchcraftShare = async (cmd, args) => {
      gh.asked.push({ cmd, args });
      if (cmd === 'community_status') return { ready: true, login: gh.login };
      if (cmd === 'community_signin') return { code: 'WDJB-MJHT', every: 0.2, lasts: 900 };
      if (cmd === 'community_signin_check') return gh.typed ? { login: (gh.login = 'pat-b') } : { slower: 0 };
      if (cmd === 'community_signout') gh.login = null;
      if (cmd === 'community_submit') {
        await new Promise((r) => setTimeout(r, 300));
        if (gh.refuse) throw gh.refuse;
      }
      return true;
    };
  });
  await page.goto(PAGE);
  await page.waitForFunction(() => window.__sketchcraftRun && document.querySelector('.viewport canvas'), null, { timeout: 60_000 });
  await wait(1500);
  await run({ cmd: 'begin_group', name: 'Bench' });
  await run({ cmd: 'rect', from: [4, 4, 0.4], to: [6, 4.5, 0.4] });
  await run({ cmd: 'end_group' });
  await run({ cmd: 'begin_group', name: 'Pot' });
  await run({ cmd: 'rect', from: [0, 0, 0], to: [1, 1, 0] });
  await run({ cmd: 'end_group' });
  await page.keyboard.press('Escape');

  await openIt();
  await $('share-picture').waitFor();
  check('the picture is the packed model, drawn', (await $('share-picture').getAttribute('src')).startsWith('data:image/png;base64,'));
  check('its size and faces are told', /2 faces/.test(await $('share-numbers').innerText()), await $('share-numbers').innerText());
  check('the agreement is there word for word', /public domain \(CC0 1\.0\)/.test(await page.locator('.share-agree').innerText()));
  check('nothing can be done yet', await $('share-go').isDisabled());
  await $('share-title').fill('Garden bench');
  await $('share-by').fill('Pat B');
  check('not even with a title and a name: it has to be agreed to', await $('share-go').isDisabled());
  await $('share-agree').check();
  await shot('1-form.png');

  // sign in, change of mind, sign in
  await $('share-go').click();
  await until(async () => (await $('share-code').innerText()) === 'WDJB-MJHT');
  await shot('2-code.png');
  await $('share-back').click();
  check('Back keeps what was typed', (await $('share-title').inputValue()) === 'Garden bench');
  await gh({ typed: true });
  await wait(600);
  check('a sign-in that was called off stays off', (await $('share-login').count()) === 0);
  await gh({ typed: false });
  await $('share-go').click();
  await $('share-github').click();
  check('the code is copied', (await page.evaluate(() => navigator.clipboard.readText())) === 'WDJB-MJHT');
  check("GitHub's page is opened by the desktop side, by name", (await asked('community_open'))[0]?.args.sent === false);
  await gh({ typed: true });
  await $('share-login').waitFor();
  check('it says who is signed in', /pat-b/.test(await $('share-login').innerText()));
  check('nothing was sent by signing in', (await asked('community_submit')).length === 0);

  // the ways it can go wrong
  await gh({ refuse: 'sending the model didn\u2019t work: nope [500]' });
  await $('share-go').click();
  await $('share-error').waitFor();
  check('why it failed is shown, and the form is still filled in', /nope/.test(await $('share-error').innerText()) && (await $('share-title').inputValue()) === 'Garden bench');
  await gh({ refuse: 'changed' });
  await $('share-go').click();
  await until(async () => /changed/.test(await $('share-error').innerText()));
  check('a model that changed has to be agreed to again', !(await $('share-agree').isChecked()));
  await $('share-picture').waitFor();
  await $('share-agree').check();
  await gh({ refuse: 'signed-out' });
  await $('share-go').click();
  await until(async () => (await $('share-login').count()) === 0 && (await $('share-go').count()) === 1);
  check('signed out by GitHub: it asks to sign in again', /Sign in/.test(await $('share-go').innerText()));

  // and right
  await gh({ refuse: null });
  await $('share-go').click();
  await $('share-login').waitFor();
  await $('share-go').click();
  await $('share-sent').waitFor();
  await shot('3-sent.png');
  const sent = (await asked('community_submit')).at(-1).args;
  const now = await run({ cmd: 'community_preview' });
  check('what was agreed to is what is sent', sent.title === 'Garden bench' && sent.by === 'Pat B' && sent.seen === now.sha256 && sent.consent === now.consent && sent.ids.length === 0, JSON.stringify(sent));
  await $('share-see').click();
  check('the pull request is opened by the desktop side', (await asked('community_open')).at(-1).args.sent === true);
  await page.keyboard.press('Escape');

  // a selection: only that, unless the whole model is asked for
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press(process.platform === 'darwin' ? 'Meta+a' : 'Control+a');
  await wait(400);
  await openIt();
  check('with something selected, that is what is shared', await $('share-picked').isChecked());
  await $('share-title').fill('Two things');
  await $('share-agree').check();
  await $('share-go').click();
  await $('share-sent').waitFor();
  check('only the selected groups go', (await asked('community_submit')).at(-1).args.ids.length === 2);
  check('no errors in the page', problems.length === 0, problems.join('; '));
} catch (e) {
  await shot('failed.png');
  check('the story ran to its end', false, e.message);
} finally {
  await browser.close();
  stop();
}
console.log(failures() ? `${failures()} failed` : 'all good');
process.exit(failures() ? 1 : 0);
