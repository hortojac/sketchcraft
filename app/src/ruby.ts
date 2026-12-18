// SketchUp Ruby scripts in SketchCraft: compile with Opal (vendored in
// public/ruby), run against the API in ruby/sketchup.rb, and hand back the
// SketchCraft commands they recorded. Both steps run in sandboxed workers (no
// network, no files); the app replays the commands, so they undo as usual.
import SKETCHUP_RB from "./ruby/sketchup.rb?raw";
import SKETCHUP_TOOLS_RB from "./ruby/sketchup_tools.rb?raw";
import SKETCHUP_MODEL_RB from "./ruby/sketchup_model.rb?raw";
import { SANDBOX_PREFACE, startWorker } from "./sandbox";
import { pluginSandboxHolds } from "./cspcheck";
import { withStandIns } from "./rubylibs";
import { RUBY_SHIMS } from "./rubyshims";
import { fullRuby, plainRuby, RUBY_COMPILER, RUBY_DRIVER } from "./rubydriver";
import { cleanPreview, type PreviewLine } from "./pluginclean";
import type { Plugin } from "./plugins";
import { cleanLabel, cleanMenu } from "./pluginclean";

let runtime: Promise<string> | null = null;
let compiler: Promise<string> | null = null;
const text = (url: string) => fetch(url).then((r) => (r.ok ? r.text() : Promise.reject(new Error(`couldn't load ${url}`))));
const opal = () => (runtime ??= text("ruby/opal.js"));
const opalCompiler = () => (compiler ??= text("ruby/opal-compiler.js"));

const STOPPED = "it was stopped";

async function worker(code: string, limitMs: number, msg: unknown, signal?: AbortSignal): Promise<Record<string, unknown>> {
  const safe = await pluginSandboxHolds();
  if (!safe.ok) return { error: `plugins are off: ${safe.why}` };
  if (signal?.aborted) return { error: STOPPED };
  return new Promise((resolve) => {
    const { worker: w, stop } = startWorker([code]);
    const done = (r: Record<string, unknown>) => {
      clearTimeout(timer);
      stop();
      resolve(r);
    };
    const timer = setTimeout(() => done({ error: "it took too long, so it was stopped" }), limitMs);
    signal?.addEventListener("abort", () => done({ error: STOPPED }), { once: true });
    w.onmessage = (e) => done(e.data ?? {});
    w.onerror = (e) => done({ error: e.message || "it hit an error" });
    w.postMessage(msg);
  });
}

/** The longest a script may take to compile: a big library (TT_Lib², 60 files) needs most of a minute on an ordinary computer. */
const COMPILE_MS = 180_000;

/** Ruby files to JavaScript modules (Opal.modules), by name without .rb. */
async function compile(files: Record<string, string>, signal?: AbortSignal): Promise<{ js?: string; error?: string }> {
  const [rt, comp] = await Promise.all([opal(), opalCompiler()]);
  const driver = `
self.onmessage = (e) => {
  const out = [];
  try {
    ${RUBY_COMPILER}
    for (const [name, src] of Object.entries(e.data.files)) {
      try {
        const js = Opal.Opal.Compiler.$new(src, Opal.hash({ file: name, requirable: true })).$compile();
        out.push(js);
      } catch (err) {
        postMessage({ error: name + ".rb: " + String((err && (err.message || err.$message && err.$message())) || err) });
        return;
      }
    }
    postMessage({ js: out.join("\\n;\\n") });
  } catch (err) {
    postMessage({ error: "the Ruby compiler didn't start: " + String((err && err.message) || err) });
  }
};`;
  const plain = Object.fromEntries(Object.entries(files).map(([name, src]) => [name, plainRuby(src)]));
  const r = (await worker(`${SANDBOX_PREFACE}\n${rt}\n;\n${comp}\n;\n${driver}`, COMPILE_MS, { files: plain }, signal)) as { js?: string; error?: string };
  return r.js ? { js: fullRuby(r.js) } : r;
}

// Compiled JavaScript is kept between sessions, so the 2 MB compiler only
// loads the first time a script is seen. The key is a SHA-256 of the Ruby
// source (all its files and the compiler's version), and the entry stores a
// SHA-256 of the JavaScript beside it: an entry that doesn't match its own
// hash (damaged or edited) is thrown away and compiled again, never run.
// Old entries are dropped, so the cache can't grow without end or outlive
// the plugins it was made for.
const OPAL = "opal-1.7.3";
// (".3": what plainRuby and RUBY_COMPILER do)
const CACHE_PREFIX = `sketchcraft.rubyjs.${OPAL}.3.`;
const CACHE_MAX = 40;

async function sha256(s: string): Promise<string> {
  const buf = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(s));
  return Array.from(new Uint8Array(buf), (b) => b.toString(16).padStart(2, "0")).join("");
}

function dropOldCache() {
  try {
    const keys: { k: string; t: number }[] = [];
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (!k?.startsWith("sketchcraft.rubyjs.")) continue;
      // other Opal versions' entries are never used again
      if (!k.startsWith(CACHE_PREFIX)) {
        keys.push({ k, t: 0 });
        continue;
      }
      let t = 0;
      try {
        t = JSON.parse(localStorage.getItem(k) ?? "{}").t ?? 0;
      } catch {
        /* unreadable: oldest */
      }
      keys.push({ k, t });
    }
    keys.sort((a, b) => a.t - b.t);
    for (const { k } of keys.slice(0, Math.max(0, keys.length - CACHE_MAX))) localStorage.removeItem(k);
  } catch {
    /* no storage */
  }
}

async function cachedCompile(files: Record<string, string>, signal?: AbortSignal): Promise<{ js?: string; error?: string }> {
  let key = "";
  try {
    key = CACHE_PREFIX + (await sha256(JSON.stringify(files)));
    const raw = localStorage.getItem(key);
    if (raw) {
      const hit = JSON.parse(raw) as { js?: string; h?: string };
      if (typeof hit.js === "string" && typeof hit.h === "string" && (await sha256(hit.js)) === hit.h) return { js: hit.js };
      localStorage.removeItem(key); // doesn't match its own hash: not trusted
    }
  } catch {
    /* no storage or no crypto: compile every time */
  }
  const r = await compile(files, signal);
  if (r.js && key) {
    try {
      localStorage.setItem(key, JSON.stringify({ js: r.js, h: await sha256(r.js), t: Date.now() }));
      dropOldCache();
    } catch {
      /* full: fine, it compiles again next time */
    }
  }
  return r;
}

const compiled = new Map<string, Promise<{ js?: string; error?: string }>>();
let apiJs: Promise<{ js?: string; error?: string }> | null = null;

/** The plugin's files compiled, once per version of them (keyed by a hash of every file). */
async function compiledPlugin(p: Plugin, signal?: AbortSignal): Promise<{ js?: string; error?: string }> {
  const files = withStandIns(p.files ?? {});
  let key = p.id;
  try {
    key += ":" + (await sha256(JSON.stringify(files)));
  } catch {
    key += ":" + JSON.stringify(files); // no crypto: the whole text is the key
  }
  if (!compiled.has(key)) {
    const named = Object.fromEntries(Object.entries(files).map(([k, v]) => [k.replace(/\.rb$/i, ""), v]));
    const work = cachedCompile(named, signal);
    compiled.set(key, work);
    // stopped halfway: the next run compiles it again
    signal?.addEventListener("abort", () => void work.then((r) => r.error && compiled.delete(key)), { once: true });
  }
  return compiled.get(key)!;
}

export interface RubyDialog {
  id: number;
  title: string;
  html: string;
  file?: string | null;
  url?: string | null;
  scripts: string[];
  visible: boolean;
}

/** The model as the script may read it, in meters: the `faces` command with `outlines` and `edges`, and from `info` the groups, materials and tags. */
export interface RubyModel {
  faces: { id: number; normal: number[]; outer: number[][]; inner?: number[][][]; corners?: number[][]; group?: number | null; material?: string | null; hidden?: boolean }[];
  edges?: { id: number; a: number; b: number; from: number[]; to: number[]; group?: number | null; soft?: boolean; hidden?: boolean }[];
  groups?: { id: number; name: string; kind?: string; parent?: number | null; tag?: string; hidden?: boolean; locked?: boolean }[];
  materials?: string[];
  tags?: { name: string; visible: boolean }[];
}

/** What the person (or a test) did while a Ruby tool was active: mouse and key events, in order. `at` is the world point under the cursor, meters. */
export interface RubyEvent {
  type: string;
  x?: number;
  y?: number;
  flags?: number;
  at?: number[];
  key?: number;
  repeat?: number;
  text?: string;
  reason?: number;
  ids?: number[];
  id?: number;
  name?: string;
  params?: string;
  /** what is under the cursor, outermost first: the group (if any), then the face */
  pick?: number[];
  /** the camera and the size of the view when it happened */
  view?: RubyView;
  /** for type "model": the model read again, after a change */
  model?: RubyModel;
}

/** The camera (metres) and the view's size in pixels; `height` is how many metres tall a parallel view is. */
export interface RubyView {
  eye: number[];
  target: number[];
  up: number[];
  fov: number;
  height: number | null;
  w: number;
  h: number;
}

/** What a plugin keeps between runs, as JSON text: attributes on the model, and write_default's values. */
export interface RubySaved {
  attrs?: string;
  defaults?: string;
}

export interface RubyRun {
  /** SketchCraft commands to replay, in order */
  journal: Record<string, unknown>[];
  /** the menu items it added (its commands) */
  menu: string[];
  /** what it printed */
  out: string;
  /** messages it showed (UI.messagebox) */
  toasts: string[];
  /** dialogs it opened (UI::HtmlDialog): what it set, to show or test */
  dialogs: RubyDialog[];
  /** its status bar text (Sketchup.status_text=) */
  status?: string | null;
  /** a form it needs filled in (UI.inputbox) before it can finish */
  need?: { prompts: string[]; defaults: string[]; lists: string[]; title: string };
  error?: string;
  /** a tool of its own is in use (only for a live run) */
  tool?: boolean;
  /** what the tool draws, and what it shows in the Measurements box */
  draw?: PreviewLine[];
  vcb?: string | null;
  vcbLabel?: string | null;
  /** what it changed of what it keeps between runs */
  attrs?: string;
  defaults?: string;
}

export interface RubyOpts {
  /** other installed extensions it loads files from (`librariesFor`) */
  libs?: Plugin[];
  item?: number;
  /** null: that form was cancelled */
  answers?: (string[] | null)[];
  selection?: { id: number; name: string; kind: string }[];
  model?: RubyModel;
  events?: RubyEvent[];
  saved?: RubySaved;
  /** names for what the script makes start with this (a tool that is started again must use the same names) */
  runId?: string;
  /** how many of `events`, counting the menu item as the first, are in the model already */
  applied?: number;
}

/** A script in its sandbox, after its first answer. */
export interface OpenRuby {
  first: RubyRun;
  send: (msg: { events: RubyEvent[] } | { end: true }) => Promise<RubyRun>;
  stop: () => void;
}

/**
 * Load a Ruby plugin and (if `item` is given) run that menu item, against
 * `answers` for its input boxes so far. Nothing touches the model: the result
 * says what to do.
 */
export async function runRuby(p: Plugin, opts: RubyOpts, signal?: AbortSignal): Promise<RubyRun> {
  const run = openRuby(p, opts, false, signal).then((o) => (o.stop(), o.first));
  if (!signal) return run;
  // (what it waits for can be shared with other scripts, like the Ruby layer itself: that goes on, this doesn't)
  return Promise.race([run, new Promise<RubyRun>((r) => signal.addEventListener("abort", () => r({ ...NOTHING, error: STOPPED }), { once: true }))]);
}

const NOTHING: RubyRun = { journal: [], menu: [], out: "", toasts: [], dialogs: [] };

/** The longest one event may take in a tool. */
const EVENT_MS = 10_000;

/** As `runRuby`, but with `live` the sandbox stays, with the tool the menu item picked still in use, for events sent as they happen. */
export async function openRuby(p: Plugin, opts: RubyOpts, live = true, signal?: AbortSignal): Promise<OpenRuby> {
  const empty = NOTHING;
  const failed = (error: string): OpenRuby => ({ first: { ...empty, error }, send: () => Promise.resolve({ ...empty, error }), stop: () => {} });
  apiJs ??= cachedCompile({ sketchup_api: SKETCHUP_RB, sketchup_tools: SKETCHUP_TOOLS_RB, sketchup_model: SKETCHUP_MODEL_RB });
  const [rt, api, mine, safe, ...libs] = await Promise.all([opal(), apiJs, compiledPlugin(p, signal), pluginSandboxHolds(), ...(opts.libs ?? []).map((l) => compiledPlugin(l))]);
  if (api.error) return failed(`SketchCraft's Ruby layer: ${api.error}`);
  const bad = [mine, ...libs].find((x) => x.error);
  if (bad) return failed(bad.error!);
  if (!safe.ok) return failed(`plugins are off: ${safe.why}`);
  if (signal?.aborted) return failed(STOPPED);
  const entries = (p.entry ?? []).map((e) => e.replace(/\.rb$/i, ""));
  // Kernel#require finds the plugin's own files by name; a few SketchUp library names are already loaded
  const { worker: w, stop } = startWorker([`${SANDBOX_PREFACE}\n${rt}\n;\n${api.js}\n;\n${libs.map((l) => l.js).join("\n;\n")}\n;\n${mine.js}\n;\n${RUBY_SHIMS}\n;\n${RUBY_DRIVER}\nself.onmessage = (e) => postMessage(globalThis.__ruby(e.data));`]);
  signal?.addEventListener("abort", stop, { once: true });
  // one message, one answer, in turn
  const ask = (msg: unknown, limitMs: number) =>
    new Promise<RubyRun>((resolve) => {
      const done = (r: Record<string, unknown>) => {
        clearTimeout(timer);
        resolve(cleanRun(r));
      };
      const timer = setTimeout(() => {
        stop();
        done({ error: "it took too long, so it was stopped" });
      }, limitMs);
      w.onmessage = (e) => done(e.data ?? {});
      w.onerror = (e) => done({ error: e.message || "it hit an error" });
      w.postMessage(msg);
    });
  const first = await ask(
    {
      runId: opts.runId ?? Date.now().toString(36),
      entries,
      live,
      item: opts.item ?? null,
      answers: opts.answers ?? [],
      selection: opts.selection ?? [],
      model: opts.model ?? null,
      events: opts.events ?? [],
      applied: opts.applied ?? 0,
      saved: opts.saved ?? {},
    },
    // loading it (no menu item chosen) gets a short leash: it runs on every launch
    opts.item == null ? 10_000 : 30_000,
  );
  return { first, send: (msg) => ask(msg, EVENT_MS), stop };
}

/** A sandbox's answer, with everything that may be shown cleaned. */
function cleanRun(r: Record<string, unknown>): RubyRun {
  const label = (v: unknown, n: number) => (v == null ? null : cleanLabel(v, n));
  return {
    journal: (r.journal as RubyRun["journal"]) ?? [],
    menu: cleanMenu(r.menu).items,
    out: String(r.out ?? ""),
    toasts: Array.isArray(r.toasts) ? (r.toasts as unknown[]).slice(0, 50).map((t) => cleanLabel(t, 300)).filter(Boolean) : [],
    dialogs: Array.isArray(r.dialogs) ? (r.dialogs as RubyDialog[]).slice(0, 50).map((d) => ({ ...d, title: cleanLabel(d?.title, 80) })) : [],
    status: label(r.status, 300),
    need: r.need as RubyRun["need"],
    error: r.error as string | undefined,
    tool: r.tool === true,
    draw: cleanPreview(r.draw),
    vcb: label(r.vcb, 60),
    vcbLabel: label(r.vcbLabel, 60),
    attrs: typeof r.attrs === "string" ? r.attrs : undefined,
    defaults: typeof r.defaults === "string" ? r.defaults : undefined,
  };
}

/** Most faces a script may read from the model (a bigger model is cut off, and the script is told). */
export const MAX_READ_FACES = 20_000;

/** Most edges: a box has twelve for its six faces. */
const MAX_READ_EDGES = 3 * MAX_READ_FACES;

/** Turn the engine's `faces` (with outlines and edges) and `info` replies into the model a script reads. */
export function modelForRuby(faces: unknown, info: unknown): RubyModel | undefined {
  const { faces: fl, edges } = (faces ?? {}) as { faces?: RubyModel["faces"]; edges?: RubyModel["edges"] };
  if (!Array.isArray(fl) || fl.length > MAX_READ_FACES || (edges?.length ?? 0) > MAX_READ_EDGES) return undefined;
  const i = (info ?? {}) as { groups?: RubyModel["groups"]; materials?: string[]; tags?: Record<string, boolean> };
  return {
    faces: fl.filter((f) => Array.isArray(f.outer) && f.outer.length >= 3),
    edges,
    groups: (i.groups ?? []).map((g) => ({ ...g, name: String(g.name ?? ""), kind: "group" })),
    materials: i.materials ?? [],
    tags: Object.entries(i.tags ?? {}).map(([name, visible]) => ({ name, visible })),
  };
}
