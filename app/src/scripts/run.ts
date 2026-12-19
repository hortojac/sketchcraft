// Scripts (#786): how a script runs. It becomes a plugin of one command (so the same sandbox, limits and engine policy hold:
// no files, no network, one undo step), and "Build as one object" keeps what it makes in one component. Running it again
// swaps that component's contents, so the object stays where it was moved or turned to and its copies follow along.
import type { Reply, Scene } from "../engine";
import type { Plugin } from "../plugins";
import type { Lang } from "./highlight";

export interface Script {
  id: string;
  name: string;
  lang: Lang;
  code: string;
  /** keep what it builds in one object that running again replaces */
  object: boolean;
  /** the id it had in the object it was opened from */
  from?: string;
  /** what it was last saved as a plugin with */
  plugin?: { description: string; author: string; version: string };
}

/** What a script's object carries, on each placement: which script made it, the script itself, and where its own zero was
 *  in the model the script drew in (a component's corner becomes its zero). */
export const ATTR = { id: "script_id", name: "script_name", lang: "script_lang", code: "script_code", at: "script_at" } as const;
/** The longest script an object carries along (the scene repeats it for every placement). */
export const MAX_KEPT_CODE = 20_000;
/** The name the engine and the undo list know a script by. */
export const RUNNER_ID = "script";

type Run = (cmd: Record<string, unknown>) => Promise<Reply>;
type Placed = Scene["instances"][number];

/**
 * The wrapper round a JavaScript script: what plugins call `ctx` is simply there (`run`, `selection`, `units`, `ask`…),
 * `print` collects lines for the output, and `run` throws when the engine refuses a command, so a script stops at its
 * first mistake. An error says its line as "@12@what went wrong" (`readError` takes it apart). The script starts on the
 * wrapper's second line; the worker's own line numbers tell how far down that is.
 */
const HEAD = [
  'sketchcraft.command("run", async (__ctx) => {',
  "const { selection, units, ask, toast, select, progress, pickFile } = __ctx;",
  "const __out = [];",
  "const print = (...a) => { if (__out.length < 1000) __out.push(a.map((x) => (typeof x === 'string' ? x : JSON.stringify(x))).join(' ')); };",
  "const __lines = (e) => Array.from(String((e && e.stack) || '').matchAll(/:(\\d+):\\d+\\)?\\s*$/gm), (m) => +m[1]);",
  "const __top = __lines(new Error())[0] || 0;",
  "const __at = (e) => { const n = __lines(e).find((l) => l > __top); return n ? n - __top : 0; };",
  "const run = async (cmd) => { const here = __at(new Error()); const r = await __ctx.run(cmd); if (!r || !r.ok) { const e = new Error(String((r && r.error) || 'that did not work')); e.__line = here; throw e; } return r; };",
  "try { await (async () => {",
].join(" ");
const TAIL = "\n})(); } catch (e) { const n = (e && e.__line) || __at(e); throw new Error((n ? '@' + n + '@' : '') + String((e && e.message) || e)); } finally { if (__out.length) __ctx.show({ text: __out.join('\\n') }); } });";

export function asPlugin(s: Script): Plugin {
  const base = { id: RUNNER_ID, name: s.name, builtin: false, commands: [{ id: "run", label: s.name }] };
  if (s.lang === "ruby") return { ...base, code: "", ruby: true, files: { "script.rb": `UI.menu("Plugins").add_item("Run") { ${s.code}\n}` }, entry: ["script.rb"] };
  // OpenSCAD runs in the engine: a tiny command wrapper hands the source to the `scad` command, which builds the solid.
  // Its error carries the OpenSCAD line as "@line@what went wrong" (readError understands it), so a mistake underlines
  // the right line.
  if (s.lang === "openscad")
    return {
      ...base,
      code: [
        'sketchcraft.command("run", async (__ctx) => {',
        `  const r = await __ctx.run({ cmd: "scad", source: ${JSON.stringify(s.code)} });`,
        '  if (!r || !r.ok) throw new Error(String((r && r.error) || "that did not work"));',
        '  if (r.echo && Array.isArray(r.echo) && r.echo.length) __ctx.show({ text: r.echo.join("\\n") });',
        "});",
      ].join("\n"),
    };
  return { ...base, code: `${HEAD}\n${s.code}${TAIL}` };
}

/** An error as the sandbox sent it: the script's line (from 1) when it is known and real, and the words. */
export function readError(text: string, workerLine: number | undefined, code: string): { text: string; line?: number } {
  const m = /^@(\d+)@([\s\S]*)$/.exec(text);
  // (a syntax error comes from the browser, with the worker's line: the wrapper is the first one)
  const line = m ? Number(m[1]) : workerLine === undefined ? undefined : workerLine - 1;
  const words = (m ? m[2] : text).replace(/^Uncaught\s+/, "").trim();
  const count = code.split("\n").length;
  return { text: words, line: line === undefined || line < 1 ? undefined : Math.min(line, count) };
}

/** The placement a run replaces: the picked one, else one of the component the script last built or opened, else any it made. */
export function objectOf(script: Script, instances: Placed[], picked: number[], component: number | undefined): Placed | undefined {
  const mine = instances.filter((i) => i.attrs?.[ATTR.id] && (i.component === component || i.attrs[ATTR.id] === script.id || i.attrs[ATTR.id] === script.from));
  return mine.find((i) => picked.includes(i.id)) ?? mine.find((i) => i.component === component) ?? mine[0];
}

/** The script an object carries, if it is whole (a file from someone else may hold anything). */
export function carried(i: Placed | undefined): Script | null {
  const a = i?.attrs;
  if (!a?.[ATTR.id] || typeof a[ATTR.code] !== "string" || a[ATTR.code].length > MAX_KEPT_CODE) return null;
  const lang = a[ATTR.lang];
  if (lang !== "javascript" && lang !== "ruby" && lang !== "openscad") return null;
  return { id: a[ATTR.id].slice(0, 60), name: (a[ATTR.name] ?? "").slice(0, 80), lang, code: a[ATTR.code], object: true };
}

/** A script that failed changes nothing: its undo step, if it left one, is taken back. So is a rebuild that made nothing (the engine counts the visit). */
export const takesBack = (r: { failed: boolean; empty: boolean; rebuilt: boolean; changed: number }): boolean => r.changed > 0 && (r.failed || (r.empty && r.rebuilt));

/** Where the object's own zero was when it was made (a file from someone else may say anything: then nowhere else). */
const zeroOf = (old: Placed): number[] => {
  const at = (old.attrs?.[ATTR.at] ?? "").split(",").map(Number);
  return at.length === 3 && at.every((n) => Number.isFinite(n) && Math.abs(n) < 1e5) ? at : [0, 0, 0];
};

const ids = (r: Reply): number[] => (["faces", "edges", "groups", "instances"] as const).flatMap((k) => (Array.isArray(r[k]) ? (r[k] as { id: number }[]).map((x) => x.id) : []));

/**
 * What goes round a script that builds one object. `before` opens a group for it (inside the old object, when there is
 * one); `settle` closes it and makes it the object. The old contents go only once the new ones are there: a script that
 * fails or makes nothing leaves the object as it was.
 */
export function objectBuild(script: Script, old: Placed | undefined, instances: Placed[], run: Run) {
  let group: number | undefined;
  let before: number[] = [];
  let inside = false;
  const out: { component?: number; empty: boolean } = { component: old?.component, empty: false };
  const attrs = { [ATTR.id]: script.id, [ATTR.name]: script.name, [ATTR.lang]: script.lang, [ATTR.code]: script.code.length <= MAX_KEPT_CODE ? script.code : "" };
  return {
    out,
    async before() {
      if (old) {
        inside = (await run({ cmd: "edit", id: old.id })).ok === true;
        if (inside) before = ids(await run({ cmd: "entities" }));
        else out.component = undefined;
      }
      const r = await run({ cmd: "begin_group", name: script.name });
      if (r.ok) group = r.group as number;
    },
    async settle(failed: boolean) {
      if (group === undefined) return;
      // a script may leave groups of its own open: back out to ours
      for (let i = 0; i < 50; i++) {
        const at = (await run({ cmd: "info" })).active_group;
        if (at === group || at == null) break;
        await run({ cmd: "end_group" });
      }
      out.empty = !failed && ids(await run({ cmd: "entities" })).length === 0;
      await run({ cmd: "end_group" });
      if (failed || out.empty) {
        await run({ cmd: "delete", ids: [group] });
        if (inside) await run({ cmd: "close" });
        return;
      }
      if (inside) {
        if (before.length) await run({ cmd: "delete", ids: before });
        // the script drew where it always draws, in the model's coordinates: these are the object's own
        const at = zeroOf(old!);
        if (at.some((n) => n !== 0)) await run({ cmd: "move", ids: [group], by: at.map((n) => -n) });
        await run({ cmd: "ungroup", id: group });
        await run({ cmd: "close" });
        for (const i of instances) if (i.component === old!.component) await run({ cmd: "set_attrs", id: i.id, attrs: { ...attrs, [ATTR.at]: at.join() } });
        return;
      }
      const made = await run({ cmd: "make_component", ids: [group], name: script.name });
      if (!made.ok) return;
      out.component = made.component as number;
      const at = Array.isArray(made.origin) ? made.origin.join() : "0,0,0";
      await run({ cmd: "set_attrs", id: made.instance, attrs: { ...attrs, [ATTR.at]: at } });
    },
  };
}
