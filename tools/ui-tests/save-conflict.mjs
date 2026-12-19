#!/usr/bin/env node
// User story: "I opened a model, another program (a script) rewrote the file on disk, and my next Ctrl+S put my older
// model back over it without a word." File › Save now asks before it saves over a file that changed on disk, and Cancel
// leaves the other program's version as it is.
//   node tools/ui-tests/run.mjs save-conflict
// It needs the bridge engine: File › Open and the file on disk are real paths.
import fs from 'node:fs';
import path from 'node:path';
import { IN_PAGE_ENGINE } from '../demos/lib.mjs';
import { feel } from './feel-lib.mjs';

if (IN_PAGE_ENGINE) {
  console.log('skipped: the browser engine has no files on disk to change behind its back');
  process.exit(0);
}
const { p, X, until, key, fresh, story, check, wait, done } = await feel();
const dir = path.dirname(process.env.SKETCHCRAFT_DOC);
const file = path.join(dir, 'Office.sketchcraft');
const other = path.join(dir, 'Other.sketchcraft');
const shots = process.env.SHOT_DIR;
const shot = async (name) => shots && (fs.mkdirSync(shots, { recursive: true }), await p.screenshot({ path: path.join(shots, `${name}.png`) }));
const dialog = (text) => p.locator('.sheet, [role="dialog"], [role="alertdialog"]').filter({ hasText: text });
/** Wait for something observable (a question on screen, a file on disk) instead of a fixed time; false when it never came. */
const soon = async (cond, ms = 5000) => {
  for (let t = 0; t < ms; t += 100) {
    if (await cond()) return true;
    await wait(100);
  }
  return !!(await cond());
};
const read = () => (fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : null);
/** The model open in the window, as a save writes it. */
const openModel = async () => (await X({ cmd: 'model_text' })).data;

await story('File › Open a model, then another program saves a different model in its place', async () => {
  await fresh(async () => {
    // what the other program will save: another model (three rectangles, one of them moved)
    await X({ cmd: 'rect', from: [0, 0, 0], to: [1, 1, 0] });
    await X({ cmd: 'rect', from: [2, 0, 0], to: [3, 2, 0] });
    await X({ cmd: 'rect', from: [4, 0, 0], to: [5, 1, 0] });
    await X({ cmd: 'save', path: other });
    await X({ cmd: 'new' });
    await X({ cmd: 'rect', from: [0, 0, 0], to: [1, 1, 0] });
    await X({ cmd: 'rect', from: [2, 0, 0], to: [3, 1, 0] });
    await X({ cmd: 'save', path: file });
    await X({ cmd: 'new' });
  });
  // in a browser File › Open uploads the file (no path): a recent file opens by its path, as the desktop app does
  await p.evaluate((f) => localStorage.setItem('sketchcraft.recent', JSON.stringify([{ path: f, at: Date.now() }])), file);
  await p.locator('[role=menubar] > .menubar-item > button[data-menu="help"]').click();
  await p.locator('[data-action="help.welcome"]').click();
  await p.locator(`.welcome-recent button[title="${file}"]`).click();
  const s = await until((s) => s.faces.length === 2);
  check(s.faces.length === 2, 'File › Open brought the model in');
  // the title shows the opened file's name a tick after the model loads, so wait for it rather than reading once
  const named = await p.getByText('Office', { exact: true }).first().waitFor({ state: 'visible', timeout: 4000 }).then(() => true).catch(() => false);
  check(named, 'and the window names the file it opened');
  await X({ cmd: 'rect', from: [5, 0, 0], to: [6, 1, 0] });
  check((await until((s) => s.faces.length === 3)).faces.length === 3, 'the person draws a third rectangle');
  // the other program: its own model, written in the file's place
  fs.copyFileSync(other, file);
  check(read() === fs.readFileSync(other, 'utf8') && read() !== (await openModel()), 'the file on disk is now a different model');
});

const theirs = read();

await story('Ctrl+S asks first, and Cancel leaves their version alone', async () => {
  await key('Control+s');
  const asked = await soon(async () => (await dialog(/changed on disk/).count()) > 0);
  await shot('save-conflict-asks');
  check(asked, 'Save asks: the file changed on disk');
  check(read() === theirs, "the other program's version is still on disk, byte for byte");
  if (asked) {
    await key('Escape');
    check(await soon(async () => (await dialog(/changed on disk/).count()) === 0), 'Cancel closes the question');
    check(read() === theirs, 'Cancel saved nothing');
  }
});

await story('Save over it, on purpose, writes the open model', async () => {
  await key('Control+s');
  const b = p.getByRole('button', { name: 'Save over it' });
  check(await soon(async () => (await b.count()) > 0), 'the question offers Save over it');
  if (await b.count()) {
    // reached with the keyboard: Tab to it and Enter takes that button, not the first one (Save As…)
    await b.first().focus();
    await key('Enter');
    const model = await openModel();
    check(await soon(async () => read() === model), 'the file now holds the model open in the window, because the person chose it');
    await shot('save-conflict-saved-over');
    await X({ cmd: 'rect', from: [8, 0, 0], to: [9, 1, 0] });
    await until((s) => s.faces.length === 4);
    const next = await openModel();
    await key('Control+s');
    check(await soon(async () => read() === next), 'the next Save writes without asking (its own save is not a change)');
    check((await dialog(/changed on disk/).count()) === 0, 'and no question was shown');
  }
});

await story('The file is moved away: Save asks before making it again', async () => {
  fs.renameSync(file, path.join(dir, 'Moved.sketchcraft'));
  await X({ cmd: 'rect', from: [11, 0, 0], to: [12, 1, 0] });
  await until((s) => s.faces.length === 5);
  await key('Control+s');
  const asked = await soon(async () => (await dialog(/no longer there/).count()) > 0);
  check(asked, 'Save asks: the file is no longer there');
  check(read() === null, 'nothing was made before the person answered');
  const b = p.getByRole('button', { name: 'Save it there' });
  const offered = asked && (await b.count()) > 0;
  check(offered, 'the question offers Save it there');
  if (offered) {
    // reached with the keyboard: Tab to it and Enter takes that button, not the first one (Save As…)
    await b.first().focus();
    await key('Enter');
    const model = await openModel();
    check(await soon(async () => read() === model), 'Save it there makes the file again with the open model');
  }
});

await done();
