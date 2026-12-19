// Scripts (#786): a script saved as a plugin. Its values become the form the plugin asks with, and the code is copied as it
// is, so main.js stays something to read and edit. The engine checks and zips the files (pack_plugin); installing goes the
// way every plugin does. Pure, so it can be tested on its own.
import { readParams, stepOf, type Param } from "./params";
import type { Script } from "./run";

/** What plugin.json says besides the code. */
export interface About {
  name: string;
  description: string;
  author: string;
  version: string;
}

export const VERSION = /^\d{1,4}\.\d{1,4}\.\d{1,4}$/;
/** The version after this one: 1.0.9 → 1.0.10. */
export const nextVersion = (v: string): string => (VERSION.test(v) ? v.replace(/\d+$/, (n) => String(Math.min(9999, Number(n) + 1))) : "1.0.0");

const js = (v: unknown) => JSON.stringify(v);
/** Text as Ruby source: single quotes, where only \ and ' mean anything (double ones would run #{…}). */
const rb = (s: string) => `'${s.replace(/[\r\n]+/g, " ").replace(/[\\']/g, "\\$&")}'`;

/** The code with each value's literal replaced by where the form's answer is; nothing else moves. */
function withAnswers(code: string, params: Param[], answer: (p: Param, i: number) => string): string {
  const lines = code.split("\n");
  for (const [i, p] of params.entries()) lines[p.line] = lines[p.line].replace(/^([^=]*=\s*)("[^"]*"|'[^']*'|[^\s;/#]+)/, (_, head: string) => head + answer(p, i));
  return lines.join("\n");
}

const field = (p: Param) => ({
  id: p.name,
  label: p.label,
  type: typeof p.value === "boolean" ? "check" : typeof p.value === "number" ? "number" : p.options ? "choice" : "text",
  value: p.value,
  ...(p.options ? { options: p.options } : {}),
  ...(p.min !== undefined ? { min: p.min, max: p.max } : {}),
});

function javascript(s: Script, name: string): string {
  const params = readParams(s.code);
  const ask = params.length
    ? `  const __values = await ask({
    title: ${js(name)},
    fields: [
${params.map((p) => `      ${js(field(p))},`).join("\n")}
    ],
  });
  if (!__values) return; // cancelled
`
    : "";
  const script = `    await (async () => {
${withAnswers(s.code, params, (p) => `__values.${p.name}`)}
    })();
`;
  // one object: what the script makes goes into a group that becomes a component; a script that fails leaves nothing
  const build = s.object
    ? `  const __group = (await run({ cmd: "begin_group", name: ${js(name)} })).group;
  const __close = async () => {
    for (let i = 0; i < 50; i++) {
      const open = (await run({ cmd: "info" })).active_group;
      if (open === __group || open == null) break;
      await run({ cmd: "end_group" });
    }
    const made = await run({ cmd: "entities" });
    await run({ cmd: "end_group" });
    return ["faces", "edges", "groups", "instances"].some((k) => (made[k] || []).length > 0);
  };
  try {
${script}    if (await __close()) await run({ cmd: "make_component", ids: [__group], name: ${js(name)} });
    else await run({ cmd: "delete", ids: [__group] });
  } catch (e) {
    await __close();
    await run({ cmd: "delete", ids: [__group] });
    throw e;
  } finally {`
    : `  try {
${script}  } finally {`;
  return `// ${name.replace(/[\r\n\u2028\u2029]+/g, " ")}: made from a script in SketchCraft (Window › Scripts).
sketchcraft.command("run", async (ctx) => {
  const { selection, units, ask, toast, select, progress, pickFile } = ctx;
  const __printed = [];
  const print = (...a) => { if (__printed.length < 1000) __printed.push(a.map((x) => (typeof x === "string" ? x : JSON.stringify(x))).join(" ")); };
  // a refused command stops the script
  const run = async (cmd) => {
    const r = await ctx.run(cmd);
    if (!r || !r.ok) throw new Error(String((r && r.error) || "that did not work"));
    return r;
  };
${ask}${build}
    if (__printed.length) ctx.show({ text: __printed.join("\\n") });
  }
});
`;
}

function openscad(s: Script, name: string): string {
  const params = readParams(s.code);
  const ask = params.length
    ? `  const __values = await ask({
    title: ${js(name)},
    fields: [
${params.map((p) => `      ${js(field(p))},`).join("\n")}
    ],
  });
  if (!__values) return; // cancelled
`
    : "";
  // the OpenSCAD source is handed over as it is; the form's answers go as parameter overrides, not pasted into the code
  const call = `    await run({ cmd: "scad", source: ${js(s.code)}, overrides: ${params.length ? "__values" : "{}"} });
`;
  const build = s.object
    ? `  const __group = (await run({ cmd: "begin_group", name: ${js(name)} })).group;
  try {
${call}  } catch (e) {
    await run({ cmd: "delete", ids: [__group] });
    throw e;
  }
  for (let i = 0; i < 50; i++) {
    const open = (await run({ cmd: "info" })).active_group;
    if (open === __group || open == null) break;
    await run({ cmd: "end_group" });
  }
  const made = await run({ cmd: "entities" });
  await run({ cmd: "end_group" });
  if (["faces", "edges", "groups", "instances"].some((k) => (made[k] || []).length > 0)) await run({ cmd: "make_component", ids: [__group], name: ${js(name)} });
  else await run({ cmd: "delete", ids: [__group] });
`
    : call;
  return `// ${name.replace(/[\r\n\u2028\u2029]+/g, " ")}: made from an OpenSCAD script in SketchCraft (Window › Scripts).
sketchcraft.command("run", async (ctx) => {
  const { ask } = ctx;
  const run = async (cmd) => {
    const r = await ctx.run(cmd);
    if (!r || !r.ok) throw new Error(String((r && r.error) || "that did not work"));
    return r;
  };
${ask}${build}});
`;
}

function ruby(s: Script, name: string): string {
  const params = readParams(s.code);
  // a whole number is asked for as one, unless the value moves in smaller steps
  const start = (p: Param) => {
    if (typeof p.value === "boolean") return rb(p.value ? "Yes" : "No");
    if (typeof p.value === "string") return rb(p.value);
    const whole = Number.isInteger(p.value) && (p.min === undefined || Number.isInteger(stepOf(p)));
    return whole ? String(p.value) : Number.isInteger(p.value) ? `${p.value}.0` : String(p.value);
  };
  const list = (p: Param) => rb(typeof p.value === "boolean" ? "Yes|No" : (p.options ?? []).map((o) => o.replace(/\|/g, "/")).join("|"));
  const answer = (p: Param, i: number) => `__values[${i}]${typeof p.value === "boolean" ? ' == "Yes"' : p.min !== undefined ? `.clamp(${p.min}, ${p.max})` : ""}`;
  const ask = params.length
    ? `  __values = UI.inputbox([${params.map((p) => rb(p.label)).join(", ")}], [${params.map(start).join(", ")}], [${params.map(list).join(", ")}], ${rb(name)})
  next unless __values # cancelled
`
    : "";
  return `# ${name.replace(/[\r\n]+/g, " ")}: made from a script in SketchCraft (Window › Scripts).
UI.menu("Plugins").add_item(${rb(name)}) {
${ask}${withAnswers(s.code, params, answer)}
}
`;
}

/** The plugin's files, by name. `app` is this SketchCraft's version: the oldest one the plugin is known to work with. */
export function pluginFiles(s: Script, about: About, app: string): Record<string, string> {
  const isRuby = s.lang === "ruby";
  const isScad = s.lang === "openscad";
  const name = about.name.trim();
  const manifest = {
    name,
    version: about.version,
    ...(about.author.trim() ? { author: about.author.trim() } : {}),
    ...(about.description.trim() ? { description: about.description.trim() } : {}),
    ...(/^\d+\.\d+\.\d+$/.test(app) ? { requires: app } : {}),
    ...(isRuby ? { ruby: true, entry: ["script.rb"], commands: [] } : { commands: [{ id: "run", label: name }] }),
  };
  const main = isScad ? openscad(s, name) : javascript(s, name);
  return { "plugin.json": `${JSON.stringify(manifest, null, 2)}\n`, ...(isRuby ? { "script.rb": ruby(s, name) } : { "main.js": main }) };
}
