// The host side of a plugin run: what a plugin worker starts with, the checks on what it
// sends back, and the one-undo-step batch around its commands. The dialogs and the plugin
// types are in plugins.tsx (which re-exports all of this, so imports keep working).
import { exec, modelRevision, type Reply } from "./engine";
import { pluginSandboxHolds } from "./cspcheck";
import { SANDBOX_PREFACE, startWorker, type SandboxWorker } from "./sandbox";
import { cleanForm, cleanLabel, cleanSelection, displayAllowed, cleanPoint, cleanPreview, cleanResult, type PluginForm, type PreviewLine, type PluginResult } from "./pluginclean";
import { translate } from "./locale";
import type { Plugin } from "./plugins";

/**
 * A first check on what a plugin sends. The real gate is the engine's:
 * commands from plugins run as `execPlugin`, which allows modeling and
 * inspection only (no files, programs, network or plugin management).
 */
export function allowed(cmd: Record<string, unknown>): string | null {
  if (!cmd || typeof cmd !== "object" || Array.isArray(cmd)) return "a command is an object with a cmd";
  if (typeof cmd.cmd !== "string" || !cmd.cmd) return "a command needs a cmd";
  return null;
}

// What runs in the worker before the plugin: the sketchcraft API, and no
// way to reach the network or load more code.
const PRELUDE = `
${SANDBOX_PREFACE}
const __commands = Object.create(null);
const __tools = Object.create(null);
let __tool = null; // the tool in use: { handlers, ctx }
const __waiting = new Map();
let __rid = 0;
const sketchcraft = Object.freeze({
  /** Add a command: fn(ctx) runs when it's picked. */
  command(id, fn) { __commands[String(id)] = fn; },
  /** Add a tool: { start(ctx), move(ctx, at), click(ctx, at), stop(ctx) }, all optional. */
  tool(id, handlers) { __tools[String(id)] = handlers || {}; },
});
self.onmessage = async (e) => {
  const m = e.data || {};
  if (m.type === "reply") {
    const w = __waiting.get(m.rid);
    __waiting.delete(m.rid);
    if (w) w(m.reply);
    return;
  }
  if (m.type === "tool-start" || m.type === "tool-event") return __toolMessage(m);
  if (m.type !== "invoke") return;
  const fn = __commands[m.id];
  if (typeof fn !== "function") return postMessage({ type: "error", error: "this plugin has no command " + JSON.stringify(m.id) });
  const ctx = Object.freeze({
    selection: m.selection,
    units: m.units,
    run: (cmd) => new Promise((res) => { const rid = ++__rid; __waiting.set(rid, res); postMessage({ type: "exec", rid, cmd: JSON.parse(JSON.stringify(cmd)) }); }),
    show: (r) => postMessage({ type: "show", result: JSON.parse(JSON.stringify(r)) }),
    ask: (form) => new Promise((res) => { const rid = ++__rid; __waiting.set(rid, res); postMessage({ type: "ask", rid, form: JSON.parse(JSON.stringify(form)) }); }),
    toast: (t) => postMessage({ type: "toast", text: String(t) }),
    /** Select these things: { faces, edges, groups, instances } (lists of ids). Only what is highlighted changes, never the model or its undo history. */
    select: (s) => postMessage({ type: "select", selection: JSON.parse(JSON.stringify(s || {})) }),
    /** The person picks a file (a form with a file field): { name, bytes } or null. Only the bytes, never a path. */
    pickFile: async (o) => {
      o = o || {};
      const a = await new Promise((res) => { const rid = ++__rid; __waiting.set(rid, res); postMessage({ type: "ask", rid, form: { title: o.title, text: o.text, ok: o.ok, fields: [{ id: "file", label: o.label || "File", type: "file", accept: Array.isArray(o.accept) ? o.accept.map(String) : [], sample: typeof o.sample === "string" ? o.sample : undefined }] } }); });
      return a && a.file ? a.file : null;
    },
    /** Download an https address from a host this plugin lists under "network" in plugin.json (the engine checks):
     * { ok, text } or { ok, bytes } (a Uint8Array), or { ok: false, error }. */
    fetch: (url) => new Promise((res) => { const rid = ++__rid; __waiting.set(rid, res); postMessage({ type: "fetch", rid, url: String(url) }); }),
    /** Say how far a long run has got: a short line and, optionally, a fraction 0–1. */
    progress: (text, fraction) => postMessage({ type: "progress", text: String(text), fraction: typeof fraction === "number" ? fraction : null }),
  });
  try { await fn(ctx); postMessage({ type: "done" }); }
  catch (err) { postMessage({ type: "error", error: String((err && err.message) || err) }); }
};
function __toolCtx(m) {
  return Object.freeze({
    selection: m.selection,
    units: m.units,
    run: (cmd) => new Promise((res) => { const rid = ++__rid; __waiting.set(rid, res); postMessage({ type: "exec", rid, cmd: JSON.parse(JSON.stringify(cmd)) }); }),
    ask: (form) => new Promise((res) => { const rid = ++__rid; __waiting.set(rid, res); postMessage({ type: "ask", rid, form: JSON.parse(JSON.stringify(form)) }); }),
    show: (r) => postMessage({ type: "show", result: JSON.parse(JSON.stringify(r)) }),
    toast: (t) => postMessage({ type: "toast", text: String(t) }),
    /** lines to draw while the tool runs: [[from, to], ...] or { from, to, color } (meters); { color } for all of them */
    preview: (lines, opts) => postMessage({ type: "preview", lines: JSON.parse(JSON.stringify(lines || [])), color: opts && typeof opts.color === "string" ? opts.color : null }),
    /** the hint in the corner while the tool runs */
    hint: (text) => postMessage({ type: "hint", text: String(text) }),
    /** a point the cursor's axis locks and rubber band start from (null: none) */
    anchor: (p) => postMessage({ type: "anchor", point: p ? JSON.parse(JSON.stringify(p)) : null }),
    /** leave the tool */
    finish: () => postMessage({ type: "finish" }),
  });
}
async function __toolMessage(m) {
  try {
    if (m.type === "tool-start") {
      const h = __tools[m.id];
      if (!h) return postMessage({ type: "error", error: "this plugin has no tool " + JSON.stringify(m.id) });
      __tool = { h, ctx: __toolCtx(m) };
      if (h.start) await h.start(__tool.ctx);
    } else if (__tool) {
      const f = __tool.h[m.kind];
      if (f) await f(__tool.ctx, m.at);
    }
    postMessage({ type: "handled", seq: m.seq });
  } catch (err) {
    postMessage({ type: "error", error: String((err && err.message) || err) });
  }
}
`;

const LIMIT_MS = 60_000;
/** The longest a Ruby script's recorded commands may take to replay (a JavaScript run has the same limit). */
export const RUBY_REPLAY_MS = LIMIT_MS;
/** The most times one plugin run may set the selection. */
export const MAX_SELECTS = 200;
/** The most commands one plugin run may send (each is checked, run and counted by the engine). */
export const MAX_COMMANDS = 10_000;
/** The most messages of every kind: each one takes the window a moment, also those it does nothing with. */
export const MAX_MESSAGES = 50_000;

/**
 * Plugin commands run as ONE undo step: the engine's batch opens at the first command
 * and closes when the run (or one tool click) is over, so a single Undo takes back
 * everything the plugin did, however many commands that was.
 */
export function batcher(onEnd?: (r: Reply) => void, revision: () => number = modelRevision) {
  let open = false;
  let id: number | undefined;
  // the engine's own revision when the batch opened (it moves on every change to the model; a plugin can't touch it)
  let openedAt = -1;
  // begin and end are sent in order, each after the last has answered (a plugin that finishes right
  // after an un-awaited command must not get its end ahead of its begin)
  let chain: Promise<unknown> = Promise.resolve();
  const then = (f: () => Promise<unknown>) => (chain = chain.then(f, f));
  return {
    async begin() {
      if (!open) {
        open = true;
        await then(async () => {
          const r = await exec({ cmd: "begin_batch" });
          id = typeof r.batch === "number" ? r.batch : undefined;
          openedAt = revision();
        });
      } else await chain;
    },
    /** True while a batch is open and the engine's revision has moved since it opened (or can't be told: then it counts as changed). */
    changed() {
      const now = revision();
      return open && (openedAt < 0 || now < 0 || now !== openedAt);
    },
    /** Close the batch only if nothing in it has changed the model (an empty step holds nothing to undo). Returns whether it closed. */
    async endIfUnchanged() {
      if (!open || this.changed()) return false;
      await this.end();
      return true;
    },
    async end() {
      if (open) {
        open = false;
        await then(async () => {
          const r = await exec(id === undefined ? { cmd: "end_batch" } : { cmd: "end_batch", id });
          id = undefined;
          onEnd?.(r);
        });
      } else await chain;
    },
  };
}

/**
 * Which `handled` answers a tool's worker may send: one per event the host sent (`sent(seq)` when it posts an event,
 * `accept(seq)` for each `handled` that comes back). An extra, repeated or unknown seq is ignored, so a plugin can't end
 * its undo step more often than the person makes events.
 */
export function eventGate() {
  let inFlight: number | undefined;
  return {
    sent(seq: number) {
      inFlight = seq;
      return seq;
    },
    accept(seq: unknown) {
      if (inFlight === undefined || seq !== inFlight) return false;
      inFlight = undefined;
      return true;
    },
  };
}

/** Counts a run's or a tool's commands and refuses the ones that are malformed or too many. */
function commandGate(noun: "run" | "tool") {
  let sent = 0;
  return {
    /** why this command is refused, or null to let it through (every call counts) */
    check(cmd: Record<string, unknown>): string | null {
      let why = allowed(cmd);
      if (!why && ++sent > MAX_COMMANDS) why = `a plugin ${noun} may send at most ${MAX_COMMANDS} commands`;
      return why;
    },
    get overLimit() {
      return sent > MAX_COMMANDS;
    },
  };
}

/**
 * A plugin may fire many ctx.run / ctx.fetch calls without awaiting them. They are answered one after the other, in the
 * order they came, so the run's one undo step can only be closed once every command it started has finished (and a
 * run that is stopped drops what has not started).
 */
export function jobQueue() {
  let chain: Promise<unknown> = Promise.resolve();
  let stopped = false;
  return {
    push(job: () => Promise<void>) {
      chain = chain.then(() => (stopped ? undefined : job())).catch(() => {});
    },
    /** drop every job that has not started */
    stop() {
      stopped = true;
    },
    /** resolves when everything pushed so far has finished or been dropped */
    idle: () => chain.then(() => {}),
  };
}

/** The most forms (ctx.ask) one run may show, and how many in a row the person may cancel before the plugin is stopped. */
export const MAX_FORMS = 20;
export const MAX_CANCELS = 5;

/** One form at a time, a few in all, and a plugin the person keeps cancelling is stopped. */
export function formGate() {
  let shown = 0;
  let cancelled = 0;
  let open = false;
  return {
    /** null: show it; "busy": one is already open; "many": this run has had its share */
    open(): "busy" | "many" | null {
      if (open) return "busy";
      if (shown >= MAX_FORMS) return "many";
      open = true;
      shown++;
      return null;
    },
    /** the form was answered (null: cancelled); true when the person has now cancelled MAX_CANCELS in a row */
    answered(answers: unknown): boolean {
      open = false;
      cancelled = answers == null ? cancelled + 1 : 0;
      return cancelled >= MAX_CANCELS;
    },
  };
}

/** What the window does for a plugin besides drawing: run its commands, ask its forms, show its results. */
interface PluginEnv {
  run: (cmd: Record<string, unknown>) => Promise<Reply>;
  show: (r: PluginResult, plugin: Plugin) => void;
  toast: (text: string, bad?: boolean, undo?: boolean) => void;
  /** `stop` ends the plugin (the form offers it as a button) */
  ask: (form: PluginForm, plugin: Plugin, stop: () => void) => Promise<Record<string, unknown> | null>;
  /** run a person-only engine command for the plugin (plugin_fetch); defaults to the window's own engine */
  fetch: (cmd: Record<string, unknown>) => Promise<Reply>;
  /** a translator for what the host itself says (English when not given) */
  t?: (id: string) => string;
  /** set the selection (ctx.select): only what is highlighted, nothing in the model */
  select?: (s: { faces: number[]; edges: number[]; groups: number[]; instances: number[] }) => void;
}

const say = (env: { t?: (id: string) => string }, id: string, vars: Record<string, string> = {}) => {
  let text = (env.t ?? ((x: string) => translate("en", x)))(id);
  for (const [k, v] of Object.entries(vars)) text = text.replace(`{${k}}`, () => v);
  return text;
};

/** A plugin run that changed the model says so, with a way back (the engine counted what changed). */
export function announceChange(r: Reply, env: { toast: (text: string, bad?: boolean, undo?: boolean) => void }) {
  const n = typeof r.changed === "number" ? r.changed : 0;
  if (n > 0) env.toast(`changed ${n} thing${n === 1 ? "" : "s"}`, false, true);
}

/** Answer a worker's command: refused with a reason, or queued to run inside the run's one undo step. */
function answerExec(m: { rid: number; cmd: Record<string, unknown> }, worker: Worker, gate: ReturnType<typeof commandGate>, batch: ReturnType<typeof batcher>, env: PluginEnv, queue: ReturnType<typeof jobQueue>) {
  const why = gate.check(m.cmd);
  if (why) return worker.postMessage({ type: "reply", rid: m.rid, reply: { ok: false, error: why } satisfies Reply });
  queue.push(async () => {
    await batch.begin();
    worker.postMessage({ type: "reply", rid: m.rid, reply: await env.run(m.cmd) });
  });
}

/**
 * Answer a worker's form: the time the person spends filling it in doesn't count against the plugin's limit. One form
 * is open at a time, a run gets MAX_FORMS in all, and a person who cancels MAX_CANCELS in a row stops the plugin.
 */
async function answerAsk(m: { rid: number; form: unknown }, worker: Worker, plugin: Plugin, env: PluginEnv, timer: { pause: () => void; resume: () => void }, forms: ReturnType<typeof formGate>, stop: () => void) {
  const why = forms.open();
  if (why === "busy") return worker.postMessage({ type: "reply", rid: m.rid, reply: null });
  if (why === "many") {
    worker.postMessage({ type: "reply", rid: m.rid, reply: null });
    env.toast(say(env, "plugins.tooManyForms", { name: plugin.name }), true);
    return stop();
  }
  timer.pause();
  const answers = await env.ask(cleanForm(m.form), plugin, stop);
  timer.resume();
  const trapped = forms.answered(answers);
  worker.postMessage({ type: "reply", rid: m.rid, reply: answers });
  if (trapped) {
    env.toast(say(env, "plugins.keptAsking", { name: plugin.name }), true);
    stop();
  }
}

/** The most downloads one plugin run may make. */
export const MAX_FETCHES = 500;
/** The most time one run may spend waiting for downloads, all of them together (one download is cut at two minutes by the engine). */
export const FETCH_BUDGET_MS = 180_000;

/**
 * Answer a worker's ctx.fetch: the engine downloads it (`plugin_fetch`, which checks the address against this
 * plugin's own plugin.json and the person's network switch). The time spent downloading doesn't count against the
 * run's 60 seconds, but all the downloads of a run share FETCH_BUDGET_MS, so a server that never answers can't hold the
 * run (and the engine) for long. A reply is text, or bytes when it isn't UTF-8.
 */
export async function answerFetch(m: { rid: number; url: unknown }, worker: Worker, plugin: Plugin, env: PluginEnv, counter: { n: number; ms: number }, timer: { pause: () => void; resume: () => void }, batch: Pick<ReturnType<typeof batcher>, "endIfUnchanged">) {
  let reply: Record<string, unknown>;
  if (typeof m.url !== "string" || !m.url) reply = { ok: false, error: "fetch needs an address" };
  // what the engine would refuse anyway is refused here without touching the run's batch (the engine still checks every download)
  else if (!plugin.network?.length) reply = { ok: false, error: "this plugin doesn't say it downloads anything (no \"network\" in its plugin.json)" };
  else if (plugin.network_on === false) reply = { ok: false, error: "network is turned off for this plugin (File › Plugins)" };
  else if (++counter.n > MAX_FETCHES) reply = { ok: false, error: `a plugin run may download at most ${MAX_FETCHES} times` };
  else if (counter.ms >= FETCH_BUDGET_MS) reply = { ok: false, error: `this run has spent its ${FETCH_BUDGET_MS / 60_000} minutes of download time` };
  else {
    timer.pause();
    const began = Date.now();
    // A download can take a while, and the engine closes a batch that has been open too long on its own. So the run's
    // step is closed here only when nothing in it has changed the model (judged by the engine's own revision, never by
    // anything the plugin says): then the step holds nothing to undo and closing it costs the person nothing. When
    // something changed it stays open through the download, so a plugin can't split its run into many undo steps by
    // alternating commands and downloads; the one split left is the engine's own, once a batch is over its age limit
    // (bounded: one per age limit, not one per download).
    await batch.endIfUnchanged();
    const r = await env.fetch({ cmd: "plugin_fetch", plugin: plugin.id, url: m.url.slice(0, 8192) });
    counter.ms += Date.now() - began;
    timer.resume();
    if (!r.ok) reply = { ok: false, error: String(r.error ?? "couldn't download that") };
    else if (typeof r.text === "string") reply = { ok: true, text: r.text, cached: !!r.cached };
    else if (typeof r.base64 === "string") reply = { ok: true, bytes: Uint8Array.from(atob(r.base64), (c) => c.charCodeAt(0)), cached: !!r.cached };
    else reply = { ok: false, error: "the download came back empty" };
  }
  worker.postMessage({ type: "reply", rid: m.rid, reply });
}

/** The messages that only show something to the person (true when it was one of them). */
function relayDisplay(m: { type: string; result?: unknown; text?: unknown; fraction?: unknown }, plugin: Plugin, env: PluginEnv): boolean {
  if (m.type !== "show" && m.type !== "toast" && m.type !== "progress") return false;
  if (!displayAllowed(plugin.id)) return true;
  if (m.type === "show") env.show(cleanResult(m.result), plugin);
  else if (m.type === "toast") env.toast(cleanLabel(m.text, 300));
  else if (m.type === "progress") {
    const f = typeof m.fraction === "number" && Number.isFinite(m.fraction) ? Math.max(0, Math.min(1, m.fraction)) : null;
    env.toast(`${plugin.name}: ${cleanLabel(m.text, 200)}${f == null ? "" : ` (${Math.round(f * 100)}%)`}`);
  }
  else return false;
  return true;
}

/** A plugin said it hit an error. */
function reportError(m: { error?: unknown }, plugin: Plugin, env: PluginEnv) {
  if (!displayAllowed(plugin.id)) return;
  env.toast(`${plugin.name}: ${cleanLabel(m.error, 300)}`, true);
}

/** A plugin run in progress, as the window shows it. */
export interface RunHandle {
  name: string;
  /** end it now: what it did so far is kept as one undo step */
  stop: () => void;
}

/** The line of the worker's script a plugin's own code starts on (a syntax error is reported by the worker's line). */
const CODE_LINE = PRELUDE.split("\n").length + 2;

/** Run one plugin command. `run` sends engine commands (and refreshes the model). */
export function runPlugin(
  plugin: Plugin,
  commandId: string,
  env: {
    selection: { faces: number[]; edges: number[]; groups: number[]; instances: number[] };
    units: string;
    run: (cmd: Record<string, unknown>) => Promise<Reply>;
    show: (r: PluginResult, plugin: Plugin) => void;
    toast: (text: string, bad?: boolean, undo?: boolean) => void;
    /** show a form; the answers, or null if cancelled. `stop` ends the plugin (the form's "Stop this plugin" button). */
    ask: (form: PluginForm, plugin: Plugin, stop: () => void) => Promise<Record<string, unknown> | null>;
    /** the command finished without an error */
    onDone?: () => void;
    /** the run started (`on`) or ended: the window shows what is running, with a way to stop it */
    running?: (run: RunHandle, on: boolean) => void;
    /** a translator for what the host says itself (English when not given) */
    t?: (id: string) => string;
    /** person-only engine commands made for the plugin (its downloads); the window's engine when not given */
    fetch?: (cmd: Record<string, unknown>) => Promise<Reply>;
    /** the plugin asked for a selection (ctx.select); the window highlights it */
    select?: (s: { faces: number[]; edges: number[]; groups: number[]; instances: number[] }) => void;
    /** the run went wrong (`line` in the plugin's own code, when known): said here instead of in a toast */
    failed?: (text: string, line?: number) => void;
    /** every command has been answered, and the run's undo step is still open: the last chance to add to it */
    settle?: (failed: boolean) => Promise<void>;
  },
): Promise<void> {
  const full: PluginEnv = { ...env, fetch: env.fetch ?? exec };
  let failed = false;
  // why a run ended early, in the plugin's name (or handed to `env.failed` as it is)
  const fail = (text: string, line?: number, joint = " ") => {
    failed = true;
    if (env.failed) env.failed(text, line);
    else env.toast(`${plugin.name}${joint}${text}`, true);
  };
  return pluginSandboxHolds().then((safe) => new Promise<void>((resolve) => {
    if (!safe.ok) {
      if (env.failed) env.failed(`plugins are off: ${safe.why}`);
      else env.toast(`Plugins are off: ${safe.why}.`, true);
      return resolve();
    }
    let sandbox: SandboxWorker;
    try {
      sandbox = startWorker([PRELUDE, "\n;\n", plugin.code]);
    } catch (e) {
      fail(`couldn't start: ${String(e)}`);
      return resolve();
    }
    const { worker } = sandbox;
    const batch = batcher((r) => announceChange(r, env));
    const gate = commandGate("run");
    const fetches = { n: 0, ms: 0 };
    const queue = jobQueue();
    const forms = formGate();
    let selects = 0;
    let messages = 0;
    let timer = 0 as unknown as ReturnType<typeof setTimeout>;
    let closing = false;
    // a minute of running (time spent filling in its forms or waiting for downloads doesn't count: those have their own limits)
    let paused = 0;
    const arm = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        fail("took over a minute, so it was stopped.");
        finish();
      }, LIMIT_MS);
    };
    const clock = {
      pause: () => (paused++, clearTimeout(timer)),
      resume: () => {
        paused = Math.max(0, paused - 1);
        if (!paused && !closing) arm();
      },
    };
    const handle: RunHandle = { name: plugin.name, stop: () => ((failed = true), finish()) };
    // The run ends when its commands have: the batch (one undo step) is closed only after every command the plugin
    // started has been answered. `drain` lets the ones already sent finish (the plugin returned); otherwise they are dropped.
    const finish = (drain = false) => {
      if (!drain) queue.stop();
      if (closing) return;
      closing = true;
      sandbox.stop();
      void queue
        .idle()
        .then(() => env.settle?.(failed))
        .catch(() => {})
        .then(() => batch.end())
        .finally(() => {
          clearTimeout(timer);
          env.running?.(handle, false);
          resolve();
        });
    };
    env.running?.(handle, true);
    arm();
    worker.onerror = (e) => {
      // (said here: not the page's own error as well)
      if (env.failed) e.preventDefault();
      fail(e.message || "it hit an error", e.lineno ? e.lineno - CODE_LINE + 1 : undefined, ": ");
      finish();
    };
    worker.onmessage = async (e) => {
      if (++messages > MAX_MESSAGES) {
        if (closing) return;
        fail(`sent more than ${MAX_MESSAGES} messages, so it was stopped.`);
        return finish();
      }
      const m = e.data ?? {};
      if (closing && m.type !== "exec") return;
      if (m.type === "exec") {
        answerExec(m, worker, gate, batch, full, queue);
        if (gate.overLimit) {
          fail(`sent more than ${MAX_COMMANDS} commands, so it was stopped.`);
          finish();
        }
      } else if (m.type === "select") {
        // at most a few hundred a run, so a plugin can't make the highlight flicker for a minute
        if (++selects <= MAX_SELECTS) env.select?.(cleanSelection(m.selection));
      } else if (m.type === "ask") await answerAsk(m, worker, plugin, full, clock, forms, handle.stop);
      else if (m.type === "fetch") queue.push(() => answerFetch(m, worker, plugin, full, fetches, clock, batch));
      else if (relayDisplay(m, plugin, full)) return;
      else if (m.type === "error") {
        failed = true;
        if (env.failed) env.failed(cleanLabel(m.error, 300));
        else reportError(m, plugin, full);
        finish();
      } else if (m.type === "done") {
        env.onDone?.();
        finish(true);
      }
    };
    worker.postMessage({ type: "invoke", id: commandId, selection: env.selection, units: env.units });
  }));
}

/** Where the cursor is, for a plugin tool: the snapped point and what it's on. */
export interface ToolPoint {
  point: [number, number, number];
  /** what it snapped to: endpoint, midpoint, center, origin, on-edge, face, ground, axis… */
  snap: string;
  /** the face under the cursor (its id), if any */
  face: number | null;
  normal: [number, number, number];
  shift: boolean;
  alt: boolean;
}

/** The camera and where the pointer is in the view, for a SketchUp Ruby tool (metres and pixels). */
export interface ToolView {
  eye: number[];
  target: number[];
  up: number[];
  fov: number;
  /** how many metres tall a parallel view is; null in perspective */
  height: number | null;
  w: number;
  h: number;
  x: number;
  y: number;
}

export interface ToolSession {
  move: (at: ToolPoint, view?: ToolView) => void;
  click: (at: ToolPoint, view?: ToolView) => void;
  stop: () => void;
  /** only a SketchUp Ruby tool: the button let go, a value typed, and a key (true: the tool took it) */
  up?: (at: ToolPoint, view?: ToolView) => void;
  typed?: (text: string) => void;
  key?: (e: KeyboardEvent, down: boolean) => boolean;
}

const EVENT_LIMIT_MS = 10_000;

/** Start a plugin's tool: a worker that stays while the tool is in use and
 * gets every move and click. Moves are dropped while the last one is busy.
 * Checks the window's policy itself (like `runPlugin`, not left to the caller) and answers null, with the
 * reason shown, when the tool can't start. */
export async function startPluginTool(
  plugin: Plugin,
  toolId: string,
  env: {
    selection: { faces: number[]; edges: number[]; groups: number[]; instances: number[] };
    units: string;
    run: (cmd: Record<string, unknown>) => Promise<Reply>;
    show: (r: PluginResult, plugin: Plugin) => void;
    toast: (text: string, bad?: boolean, undo?: boolean) => void;
    ask: (form: PluginForm, plugin: Plugin, stop: () => void) => Promise<Record<string, unknown> | null>;
    t?: (id: string) => string;
    preview: (lines: PreviewLine[]) => void;
    hint: (text: string) => void;
    anchor: (p: [number, number, number] | null) => void;
    /** the tool ended (finished, failed or stopped) */
    ended: () => void;
  },
): Promise<ToolSession | null> {
  const safe = await pluginSandboxHolds();
  if (!safe.ok) {
    env.toast(`Plugins are off: ${safe.why}.`, true);
    return null;
  }
  let sandbox: SandboxWorker;
  try {
    sandbox = startWorker([PRELUDE, "\n;\n", plugin.code]);
  } catch (e) {
    env.toast(`${plugin.name} couldn't start: ${String(e)}`, true);
    return null;
  }
  const { worker } = sandbox;
  // a tool doesn't download (its ctx has no fetch); its env still has the shape the shared helpers take
  const full: PluginEnv = { ...env, fetch: exec };
  let seq = 0;
  let busy = false;
  const handledFor = eventGate();
  let pendingMove: ToolPoint | null = null;
  let messages = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let over = false;
  // one undo step per tool event (a click): the batch opens at its first command and closes when it is handled
  const batch = batcher((r) => announceChange(r, env));
  const gate = commandGate("tool");
  const queue = jobQueue();
  const forms = formGate();
  const end = () => {
    if (over) return;
    over = true;
    queue.stop();
    void queue.idle().then(() => batch.end());
    clearTimeout(timer);
    sandbox.stop();
    env.preview([]);
    env.anchor(null);
    env.ended();
  };
  const arm = () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      env.toast(`${plugin.name} took over 10 seconds on one step, so its tool was stopped.`, true);
      end();
    }, EVENT_LIMIT_MS);
  };
  const send = (m: Record<string, unknown>) => {
    if (over) return;
    busy = true;
    messages = 0;
    arm();
    worker.postMessage({ ...m, seq: handledFor.sent(++seq) });
  };
  worker.onerror = (e) => {
    env.toast(`${plugin.name}: ${e.message || "it hit an error"}`, true);
    end();
  };
  worker.onmessage = async (e) => {
    if (over) return;
    if (++messages > MAX_MESSAGES) {
      env.toast(`${plugin.name} sent more than ${MAX_MESSAGES} messages on one step, so its tool was stopped.`, true);
      return end();
    }
    const m = e.data ?? {};
    if (m.type === "exec") {
      answerExec(m, worker, gate, batch, full, queue);
      // the gate refuses every command past the limit; stop the tool now instead of leaving it to its step timer
      if (gate.overLimit) {
        env.toast(`${plugin.name} sent more than ${MAX_COMMANDS} commands, so its tool was stopped.`, true);
        end();
      }
    } else if (m.type === "ask") await answerAsk(m, worker, plugin, full, { pause: () => clearTimeout(timer), resume: () => (over ? undefined : arm()) }, forms, end);
    else if (relayDisplay(m, plugin, full)) return;
    else if (m.type === "preview") env.preview(cleanPreview(m.lines, m.color));
    else if (m.type === "hint") env.hint(String(m.text).slice(0, 300));
    else if (m.type === "anchor") env.anchor(cleanPoint(m.point));
    else if (m.type === "finish") end();
    else if (m.type === "error") {
      reportError(m, plugin, full);
      end();
    } else if (m.type === "handled") {
      // one `handled` per event the host sent: a plugin can't end its undo step more often than the person makes events
      if (!handledFor.accept(m.seq)) return;
      busy = false;
      clearTimeout(timer);
      // commands the handler started without awaiting finish before its undo step is closed
      await queue.idle();
      await batch.end();
      if (pendingMove) {
        const at = pendingMove;
        pendingMove = null;
        send({ type: "tool-event", kind: "move", at });
      }
    }
  };
  send({ type: "tool-start", id: toolId, selection: env.selection, units: env.units });
  return {
    move: (at) => {
      if (busy) pendingMove = at;
      else send({ type: "tool-event", kind: "move", at });
    },
    click: (at) => {
      // a click always goes through, after whatever's in flight
      pendingMove = null;
      const go = () => (busy ? setTimeout(go, 15) : send({ type: "tool-event", kind: "click", at }));
      go();
    },
    stop: () => {
      if (over) return;
      // let the plugin tidy up, briefly
      worker.postMessage({ type: "tool-event", kind: "stop", at: null, seq: ++seq });
      setTimeout(end, 150);
    },
  };
}
