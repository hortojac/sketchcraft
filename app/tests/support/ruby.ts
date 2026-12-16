// Runs the SketchUp Ruby layer in Node (Opal in a vm), the way ruby.ts runs it in a worker, so the API can be
// tested without a browser: compile sketchup.rb + sketchup_tools.rb + the script's files, run a menu item, feed
// events to its tool, and read back the journal.
import fs from "node:fs";
import path from "node:path";
import vm, { type Context } from "node:vm";
import { withStandIns } from "../../src/rubylibs";
import { RUBY_SHIMS } from "../../src/rubyshims";
import { fullRuby, plainRuby, RUBY_COMPILER, RUBY_DRIVER } from "../../src/rubydriver";

const root = path.resolve(__dirname, "../..");
const read = (p: string) => fs.readFileSync(path.join(root, p), "utf8");

let compilerCtx: Context | null = null;
function compiler(): Context {
  if (compilerCtx) return compilerCtx;
  const ctx = vm.createContext({ console });
  vm.runInContext(read("public/ruby/opal.js"), ctx);
  vm.runInContext(read("public/ruby/opal-compiler.js"), ctx);
  vm.runInContext(RUBY_COMPILER, ctx);
  compilerCtx = ctx;
  return ctx;
}

const compiled = new Map<string, string>();
export function compile(name: string, src: string): string {
  const key = name + "\0" + src;
  const hit = compiled.get(key);
  if (hit) return hit;
  const ctx = compiler();
  ctx.__src = plainRuby(src);
  ctx.__name = name;
  const js = fullRuby(vm.runInContext(`Opal.Opal.Compiler.$new(__src, Opal.hash({ file: __name, requirable: true })).$compile()`, ctx) as string);
  compiled.set(key, js);
  return js;
}

export interface Ran {
  journal: Record<string, unknown>[];
  menu: string[];
  out: string;
  toasts: string[];
  dialogs: { id: number; title: string; html: string; scripts: string[]; visible: boolean; file?: string | null }[];
  status: string | null;
  error?: string;
  need?: unknown;
  tool?: boolean;
  draw?: { from: number[]; to: number[]; color?: string }[];
  vcb?: string | null;
  attrs?: string;
  defaults?: string;
}

export interface RunOpts {
  /** the menu item to run (its label); without one the extension is only loaded */
  item?: string;
  events?: object[];
  model?: unknown;
  selection?: unknown[];
  answers?: (string[] | null)[];
  saved?: { attrs?: string; defaults?: string };
  runId?: string;
  applied?: number;
  /** the extension's files, by name (with or without .rb) */
  files: Record<string, string>;
  /** which of them are required at load, in order (default: all) */
  entry?: string[];
}

export function runRuby(o: RunOpts): Ran {
  return openRuby(o, false).first;
}

/** The sandbox kept open, as ruby.ts's openRuby: send it events one message at a time. */
export function openRuby(o: RunOpts, live = true): { first: Ran; send: (msg: unknown) => Ran } {
  const ctx = vm.createContext({ console });
  vm.runInContext(read("public/ruby/opal.js"), ctx);
  const mods = [
    compile("sketchup_api", read("src/ruby/sketchup.rb")),
    compile("sketchup_tools", read("src/ruby/sketchup_tools.rb")),
    compile("sketchup_model", read("src/ruby/sketchup_model.rb")),
    ...Object.entries(withStandIns(o.files)).map(([n, s]) => compile(n.replace(/\.rb$/i, ""), s)),
  ];
  // strict, as in the app's sandbox
  for (const js of mods) vm.runInContext(`"use strict";\n${js}`, ctx);
  vm.runInContext(RUBY_SHIMS, ctx);
  vm.runInContext(RUBY_DRIVER, ctx);
  vm.runInContext(`globalThis.__debug = ${!!process.env.RUBY_DEBUG}`, ctx);
  // values go in and out as text: those made inside the vm have its own prototypes
  const send = (msg: unknown): Ran => {
    ctx.__in = JSON.stringify(msg);
    return JSON.parse(vm.runInContext("JSON.stringify(globalThis.__ruby(JSON.parse(__in)))", ctx) as string) as Ran;
  };
  const entries = (o.entry ?? Object.keys(o.files)).map((e) => e.replace(/\.rb$/i, ""));
  const first = send({ runId: o.runId ?? "t", entries, live, item: o.item ?? null, answers: o.answers ?? [], selection: o.selection ?? [], model: o.model ?? null, events: o.events ?? [], applied: o.applied ?? 0, saved: o.saved ?? {} });
  return { first, send };
}
