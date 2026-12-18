#!/usr/bin/env node
// Checks the community models a pull request adds (.github/workflows/community-model.yml):
//   node check-pr.mjs BASE_COMMIT SKETCHCRAFT_PROGRAM PICTURES_FOLDER      (in the pull request's checkout)
// Everything it reads is from strangers: folder names are checked before they are used, and what is printed for the
// reviewer is JSON, so it can't pass for a workflow command.
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/** A stranger's words, as JSON. GitHub's runner also takes "##[command]" anywhere in a line for a command, so no # is printed, nor anything that
 *  turns the text around or can't be seen. */
export const quoted = (x) => JSON.stringify(x).replace(/[#\u007f-\u009f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`);

const ROOT = 'warehouse/community/';
/** The model folders among changed paths, and what else is wrong with the list. */
export function foldersIn(lines) {
  const folders = new Set();
  const problems = [];
  for (const line of lines) {
    const [kind, ...files] = line.split('\t');
    const file = files.at(-1) ?? '';
    const m = /^warehouse\/community\/([a-z0-9][a-z0-9-]{0,59})\/(model\.sketchcraft|submission\.json)$/.exec(file);
    if (!m) problems.push(`${quoted(file)} isn't part of a submission`);
    else if (kind !== 'A') problems.push(`${quoted(file)} changes a model that is already here`);
    else folders.add(m[1]);
  }
  return { folders: [...folders], problems };
}

if (process.argv[1] && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [base, program, pictures] = process.argv.slice(2);
  const changed = execFileSync('git', ['-c', 'core.quotePath=false', 'diff', '--name-status', '--no-renames', `${base}...HEAD`], { encoding: 'utf8' }).split('\n').filter(Boolean);
  const { folders, problems } = foldersIn(changed);
  if (folders.length > 5) problems.push(`${folders.length} models at once; send at most 5`);
  fs.mkdirSync(pictures, { recursive: true });
  for (const f of folders.slice(0, 5)) {
    const dir = path.join(ROOT, f);
    // a link could point at anything on this machine
    if ([dir, path.join(dir, 'model.sketchcraft'), path.join(dir, 'submission.json')].some((p) => fs.lstatSync(p, { throwIfNoEntry: false })?.isSymbolicLink())) {
      problems.push(`${f}: a file in it is a link`);
      continue;
    }
    const r = spawnSync(program, ['check-model', dir, '--picture', path.join(pictures, `${f}.png`)], { encoding: 'utf8', timeout: 300_000, maxBuffer: 1 << 24 });
    let said;
    try {
      said = JSON.parse(r.stdout);
    } catch {
      problems.push(`${f}: the checker stopped`);
      continue;
    }
    console.log(`${f}: every name in it, to read: ${quoted(said.names)}`);
    problems.push(...said.problems.map((p) => `${f}: ${quoted(p)}`));
  }
  for (const p of problems) console.log(`PROBLEM ${p}`);
  console.log(problems.length ? `${problems.length} problem(s)` : `${folders.length} model(s), nothing wrong found; a person still decides`);
  process.exit(problems.length ? 1 : 0);
}
