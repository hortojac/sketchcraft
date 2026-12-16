#!/usr/bin/env node
// Does a plugin's main.js load, and does it add the commands its plugin.json names (#594)? The app runs a plugin in a
// sandboxed worker with only `sketchcraft` to call; here main.js gets the same two calls and nothing else to start with.
// Nothing it adds is run. It is a stranger's code, and node:vm keeps mistakes in, not attacks: so it runs in a Node of its own
// with no files, programs or environment (--permission), for a few seconds at most, on a runner with nothing to steal.
//   loadProblems(mainJsText, commands) → ["…"]
import { spawnSync } from 'node:child_process';

// `setup` runs inside the context before main.js, so every object main.js can reach was made there: a function of this
// side would lead back to this side's Function, and with it to process and the network, which --permission leaves open
// in Node 22. What it needs later it keeps, so main.js can't change it. All of it is strict: a stack trace then gives
// nobody the functions on the stack.
const RUNNER = `'use strict';
const vm = require('node:vm');
const { main, random } = JSON.parse(require('node:fs').readFileSync(0, 'utf8'));
const box = vm.createContext(Object.create(null), { codeGeneration: { strings: false, wasm: false } });
const read = vm.runInContext("(" + function setup() {
  'use strict';
  const { stringify } = JSON, { freeze, defineProperty } = Object;
  const names = { command: [], tool: [] }, count = { command: 0, tool: 0 };
  // an own property, whatever main.js does to Array.prototype
  const add = (kind, id) => { if (count[kind] < 2000) defineProperty(names[kind], count[kind]++, { value: ('' + id).slice(0, 200), enumerable: true }); };
  globalThis.self = globalThis;
  globalThis.console = { log() {}, warn() {}, error() {}, info() {} };
  globalThis.sketchcraft = freeze({ command(id) { add('command', id); }, tool(id) { add('tool', id); } });
  return () => stringify([names.command, names.tool]);
} + ")()", box);
let error = null;
try { vm.runInContext(main, box, { filename: 'main.js', timeout: 3000 }); } catch (e) { try { error = String(e && e.message || e).slice(0, 300); } catch { error = 'it threw something'; } }
let names = '[[],[]]';
try { names = String(read()); } catch { error ??= 'it broke what it was loaded with'; }
process.stdout.write('\\n' + random + JSON.stringify({ names, error }), () => process.exit(0));
`;

export function loadProblems(main, commands) {
  // marks the runner's own answer: main.js can't know it, so it can't print one
  const random = `<<${Math.random().toString(36).slice(2)}${Math.random().toString(36).slice(2)}>>`;
  const r = spawnSync(process.execPath, ['--permission', '--max-old-space-size=256', '--no-warnings', '-e', RUNNER], { input: JSON.stringify({ main, random }), encoding: 'utf8', timeout: 10_000, env: {}, maxBuffer: 1 << 20 });
  const at = (r.stdout ?? '').lastIndexOf(random);
  if (at < 0) return [`main.js didn't load: ${r.error?.code === 'ETIMEDOUT' ? 'it took over 10 seconds' : 'it stopped the program that loads it'}`];
  let got;
  let names;
  try {
    got = JSON.parse(r.stdout.slice(at + random.length));
    names = JSON.parse(got.names);
  } catch {
    return ["main.js didn't load: it broke what it was loaded with"];
  }
  if (got.error) return [`main.js didn't load: ${got.error}`];
  const [added, tools] = [0, 1].map((i) => (Array.isArray(names?.[i]) ? names[i] : []));
  return commands.filter((c) => !(c.tool ? tools : added).includes(c.id)).map((c) => `plugin.json names the ${c.tool ? 'tool' : 'command'} "${c.id}" but main.js doesn't add it (sketchcraft.${c.tool ? 'tool' : 'command'}("${c.id}", …))`);
}
