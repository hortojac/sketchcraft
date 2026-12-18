// What the app has been doing, for the debugger (↑↑↓↓←→←→BA) and its bug report. Recorded from the start, so that what
// went wrong before the debugger was opened is there. In memory only: nothing is saved or sent.
//
// It can't grow: each list has a most entries and a most characters, and the oldest go first. Problems have a list of
// their own, so a drag's hundreds of commands can't push out the error. A command is kept as its name, id and size, never
// what it carried. File paths are taken out before anything is kept.

export type Severity = "info" | "warning" | "error";
export type Subsystem = "engine" | "plugin" | "script" | "app" | "window";

export interface DebugEvent {
  /** when, and for one that repeats when it last was (ms since 1970) */
  at: number;
  last: number;
  count: number;
  severity: Severity;
  subsystem: Subsystem;
  text: string;
  /** the engine command it is about */
  command?: number;
  /** how long that took */
  ms?: number;
  /** the longest list the command carried (its points, its ids) */
  items?: number;
  /** a problem: the commands just before it */
  before?: string[];
}

const MAX_TEXT = 600;

/** A list that forgets its oldest entries. */
export class Ring {
  list: DebugEvent[] = [];
  private chars = 0;
  dropped = 0;
  constructor(
    private most: number,
    private mostChars: number,
  ) {}
  private size = (e: DebugEvent) => 80 + e.text.length + (e.before?.reduce((n, b) => n + b.length, 0) ?? 0);
  push(e: DebugEvent) {
    this.list.push(e);
    this.chars += this.size(e);
    let n = 0;
    while (n < this.list.length - 1 && (this.list.length - n > this.most || this.chars > this.mostChars)) this.chars -= this.size(this.list[n++]);
    if (n) this.list.splice(0, n);
    this.dropped += n;
  }
  clear() {
    this.list = [];
    this.chars = 0;
    this.dropped = 0;
  }
}

// what the app opens and writes: a name ending in one of these is the name of someone's file
const FILES = "sketchcraft|rendercraft|skp|skb|layout|dxf|dwg|obj|mtl|glb|gltf|stl|3mf|3ds|3dm|dae|ifc|fbx|ply|las|laz|e57|xyz|pts|step|stp|iges|igs|usdz|osm|csv|svg|pdf|docx|xlsx|zip|png|jpe?g|webp|gif|bmp|tiff?|heic|hdr|exr|mp4|mov|webm";
const CODE = "tsx?|m?js|jsx|rb|rs|wasm|html";
const ENDS = new RegExp(String.raw`^(?:[^\n]*\.(?:${FILES})(?![A-Za-z0-9])|[^\n"'()]*?\.(?:${CODE})(?![A-Za-z0-9]))`, "i");
const PATH = /(?:[a-z][a-z0-9+.-]*:\/\/[^\s/]*)?\/(?:@fs\/)?(?:Users|home)\/|(^|[^A-Za-z0-9])(?:file:\/\/|(?:[a-z][a-z0-9+.-]*:\/\/[^\s/]*)?\/(?:@fs\/)?(?:Volumes|private|tmp|var|mnt|media|storage|data|sdcard|root|opt|run|srv)\/|~[\w.-]*[\\/]|\\\\|[A-Za-z]:[\\/](?!\/))/i;
const NAMED = new RegExp(String.raw`(^|[:"“‘\n] ?)((?:can't open|couldn't open|opened|imported|saved|exported|opening|importing|reading|open|read)\s+)?([^\n:"“”‹›]*[^\s:"“”‹›.][^\n:"“”‹›]*\.(${FILES}))(?![A-Za-z0-9])`, "gi");
const ending = (path: string) => /\.[A-Za-z0-9]{1,14}$/.exec(path.trim())?.[0] ?? "";

/** Text without file names and paths (a home folder names its owner, a file its client), email addresses or keys, and not
 *  too long. Where a path ends can't be told (names have spaces, commas and brackets in them), so it is taken to the last
 *  ending we know on its line, or to the end of the line. */
export function clean(raw: string): string {
  // (cut first: the patterns below never see megabytes)
  let s = String(raw).slice(0, MAX_TEXT * 3);
  // in quotes: to the closing quote, whatever is in it
  s = s.replace(/(["“‘`'])((?:file:\/\/|~[\\/]|\/|\\\\|[A-Za-z]:[\\/])[^"'`”’\n]*)(["”’`'])(?![A-Za-z0-9])/g, (_, a: string, p: string, b: string) => `${a}‹file${ending(p)}›${b}`);
  s = s
    .split("\n")
    .map((line) => {
      let done = "";
      for (let rest = line; ; ) {
        const at = PATH.exec(rest);
        if (!at) return done + rest;
        // (older WebKit has no look-behind: the character before the path is matched, and stays)
        const from = at.index + (at[1]?.length ?? 0);
        const path = ENDS.exec(rest.slice(from))?.[0] ?? rest.slice(from);
        done += `${rest.slice(0, from)}‹file${ending(path)}›`;
        rest = rest.slice(from + path.length);
      }
    })
    .join("\n");
  s = s.replace(NAMED, (_, before: string, did: string | undefined, _name: string, kind: string) => `${before}${did ?? ""}‹file.${kind}›`);
  s = s.replace(/[^\s@"'<>()]+@[^\s@"'<>()]+\.[A-Za-z]{2,}/g, "‹email›");
  s = s.replace(/\b(?:gh[a-z]_|github_pat_)[A-Za-z0-9_]{10,}/g, "‹key›");
  // other secrets a third party might echo into a message we capture: bearer tokens, JWTs, and key/token/password
  // values in a query string (the app stores none of these itself, but an error from a service can)
  s = s.replace(/\beyJ[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,}/g, "‹jwt›");
  s = s.replace(/\b(?:bearer|token)\s+[A-Za-z0-9._~+/-]{8,}=*/gi, (m) => `${m.slice(0, m.indexOf(" ") + 1)}‹key›`);
  s = s.replace(/([?&](?:[\w-]*(?:api[_-]?key|apikey|access[_-]?token|token|secret|password|pwd|sig|signature)))=[^&\s"'<>]+/gi, "$1=‹key›");
  return s.length > MAX_TEXT ? `${s.slice(0, MAX_TEXT)}…` : s;
}

const now = () => Date.now();
export const problems = new Ring(300, 200_000);
export const commands = new Ring(1000, 200_000);
/** commands the engine has not answered yet */
export const waiting = new Map<number, { at: number; name: string }>();
const MAX_WAITING = 200;
let nextId = 1;
let version = 0;
const watchers = new Set<() => void>();
export const debugVersion = () => version;
export function subscribeDebug(f: () => void) {
  watchers.add(f);
  return () => void watchers.delete(f);
}
let telling: ReturnType<typeof setTimeout> | null = null;
/** Tell the window, a few times a second at most, and never at once: a problem noted while the app is drawing would make it draw again. */
const changed = () => {
  if (!watchers.size || telling !== null) return;
  telling = setTimeout(() => {
    telling = null;
    version++;
    watchers.forEach((f) => f());
  }, 100);
};

export const commandLine = (e: DebugEvent) => `#${e.command} ${e.text}${e.items ? ` [${e.items}]` : ""} ${Math.round(e.ms ?? 0)} ms${e.severity === "error" ? " failed" : ""}`;

/** Note something that went wrong. The same thing again (an error in every frame) adds to the one before it. */
export function problem(severity: "warning" | "error", subsystem: Subsystem, raw: string, command?: { id: number; ms: number }) {
  const text = clean(raw);
  if (!text.trim()) return;
  const at = now();
  const same = problems.list.slice(-20).find((e) => (e.subsystem === subsystem ? e.text === text : subsystem === "app" && at - e.last < 2000 && e.text.endsWith(text)));
  if (same) {
    // (the toast that shows an engine error is the same problem, not a second one)
    if (same.subsystem === subsystem) same.count++;
    same.last = at;
    if (command) (same.command = command.id), (same.ms = command.ms);
  } else problems.push({ at, last: at, count: 1, severity, subsystem, text, command: command?.id, ms: command?.ms, before: commands.list.slice(-7).filter((c) => c.command !== command?.id).slice(-6).map(commandLine) });
  changed();
}

/** The longest list in a command: how big it is, without going through it. */
function itemsIn(cmd: Record<string, unknown>): number | undefined {
  let n = 0;
  for (const v of Object.values(cmd)) if (Array.isArray(v) && v.length > n) n = v.length;
  return n || undefined;
}

/** Follow an engine command to its answer. Never changes what the caller gets. */
export function followCommand<T extends { ok: boolean; error?: string }>(cmd: Record<string, unknown>, answer: Promise<T>, plugin?: string): Promise<T> {
  const id = nextId++;
  const name = clean(String(cmd.cmd ?? "?")).slice(0, 60);
  const from: Subsystem = plugin === undefined ? "engine" : "plugin";
  const text = plugin ? `${name} (${clean(plugin).slice(0, 60)})` : name;
  const at = now();
  const t0 = performance.now();
  if (waiting.size < MAX_WAITING) waiting.set(id, { at, name: text });
  const done = (error: string | null) => {
    const ms = performance.now() - t0;
    waiting.delete(id);
    commands.push({ at, last: at, count: 1, severity: error === null ? "info" : "error", subsystem: from, text, command: id, ms, items: itemsIn(cmd) });
    if (error !== null) problem("error", from, `${text}: ${error}`, { id, ms });
    else changed();
  };
  answer.then(
    (r) => done(r?.ok === false ? r.error || "no reason given" : null),
    (e) => done(String((e as Error)?.message ?? e)),
  );
  return answer;
}

export function clearDebug() {
  problems.clear();
  commands.clear();
  changed();
}

const told = (a: unknown): string => {
  if (a instanceof Error) return a.stack?.includes(a.message) ? a.stack.split("\n").slice(0, 6).join("\n") : `${a.name}: ${a.message}\n${(a.stack ?? "").split("\n").slice(0, 5).join("\n")}`;
  if (typeof a === "string") return a;
  // (an object's contents can be the model: only what it is)
  return a !== null && typeof a === "object" ? `[${a.constructor?.name ?? "object"}]` : String(a);
};

let started = false;
/** Start noting the window's own errors and warnings. Once, before the app draws. */
export function startDebugLog(w: Window & typeof globalThis = window) {
  if (started) return;
  started = true;
  w.addEventListener("error", (e) => problem("error", "window", e.error ? told(e.error) : e.message || "a file of the app did not load"), true);
  w.addEventListener("unhandledrejection", (e) => problem("error", "window", told(e.reason)));
  for (const [level, severity] of [["error", "error"], ["warn", "warning"]] as const) {
    const real = w.console[level].bind(w.console);
    w.console[level] = (...args: unknown[]) => {
      real(...args);
      try {
        problem(severity, "window", args.slice(0, 6).map(told).join(" "));
      } catch {
        /* the log must never break what it watches */
      }
    };
  }
}
