// Scripts (#786): the values at the top of a script, shown as fields. Every plain `name = value` line before the first
// line of real code is one. A comment after it says what it may be, the way OpenSCAD's customizer reads it:
//   steps = 14;   // [10:18]        a slider from 10 to 18      width = 950;  // [600:50:1200]   ... in steps of 50
//   wood = "oak"; // [oak, ash]     a choice                    deep = true;                     a check box
// The code is the one place a value lives: a field only rewrites its line. JavaScript, Ruby and OpenSCAD share this.

export type ParamValue = number | string | boolean;
export interface Param {
  name: string;
  /** the name, read as words ("turnPerStep" and "turn_per_step": "Turn per step") */
  label: string;
  value: ParamValue;
  min?: number;
  max?: number;
  step?: number;
  options?: string[];
  /** its line in the code, from 0 */
  line: number;
}

/** A longer line is not a value: the patterns below take the square of a line's length. */
const MAX_LINE = 500;
/** The most fields a script gets. */
export const MAX_PARAMS = 40;
const LITERAL = String.raw`-?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?|true|false|"[^"\\]*"|'[^'\\]*'`;
const LINE = new RegExp(String.raw`^(\s*(?:(?:const|let|var)\s+)?([A-Za-z_]\w*)\s*=\s*)(${LITERAL})(\s*;?\s*)(?:(?:\/\/|#)(.*))?$`, "i");
const NUM = String.raw`\s*(-?\d*\.?\d+)\s*`;
const RANGE = new RegExp(String.raw`^\s*\[${NUM}:${NUM}(?::${NUM})?\]`);
const LIST = /^\s*\[([^\]:]+)\]/;

const words = (name: string): string => {
  const s = name.replace(/_+/g, " ").replace(/([a-z0-9])([A-Z])/g, "$1 $2").trim().toLowerCase();
  return s.charAt(0).toUpperCase() + s.slice(1);
};
const literal = (s: string): ParamValue => (s === "true" ? true : s === "false" ? false : /^["']/.test(s) ? s.slice(1, -1) : Number(s));

export function readParams(code: string): Param[] {
  const out: Param[] = [];
  let inBlock = false;
  for (const [line, raw] of code.split("\n").entries()) {
    const text = raw.replace(/\r$/, "");
    const trimmed = text.trim();
    if (text.length > MAX_LINE && !inBlock && !/^(\/\/|#|\/\*)/.test(trimmed)) break;
    if (inBlock) {
      inBlock = !trimmed.includes("*/");
      continue;
    }
    if (trimmed.startsWith("/*")) {
      inBlock = !trimmed.includes("*/");
      continue;
    }
    if (!trimmed || trimmed.startsWith("//") || trimmed.startsWith("#")) continue;
    const m = LINE.exec(text);
    if (!m || out.length >= MAX_PARAMS) break;
    const value = literal(m[3]);
    const p: Param = { name: m[2], label: words(m[2]) || m[2], value, line };
    const note = m[5] ?? "";
    const range = typeof value === "number" ? RANGE.exec(note) : null;
    if (range) {
      const [a, b, c] = [Number(range[1]), Number(range[2]), range[3] === undefined ? null : Number(range[3])];
      const [min, max, step] = c === null ? [a, b, undefined] : [a, c, b];
      if (max > min) Object.assign(p, { min, max }, step !== undefined && step > 0 ? { step } : {});
    } else {
      const list = typeof value === "string" ? LIST.exec(note) : null;
      if (list) p.options = [...new Set([value as string, ...list[1].split(",").map((s) => s.trim().replace(/^["']|["']$/g, ""))])].filter(Boolean).slice(0, 100);
    }
    // a name given twice: the last one is what the script uses
    const twice = out.findIndex((x) => x.name === p.name);
    if (twice >= 0) out.splice(twice, 1);
    out.push(p);
  }
  return out;
}

/** What the step of a slider is when the script doesn't say: whole numbers for whole limits, else a hundredth of the range. */
export const stepOf = (p: Param): number =>
  p.step ?? ([p.min, p.max, p.value].every((v) => Number.isInteger(v)) ? 1 : Number(((p.max! - p.min!) / 100).toPrecision(1)));

/** The code with one value changed (kept inside its limits); the same code when there is no such value, or it isn't of its kind. */
export function writeParam(code: string, name: string, value: ParamValue): string {
  const p = readParams(code).find((x) => x.name === name);
  if (!p || typeof value !== typeof p.value) return code;
  let v = value;
  if (typeof v === "number") {
    if (!Number.isFinite(v)) return code;
    v = Number(Math.min(p.max ?? Infinity, Math.max(p.min ?? -Infinity, v)).toPrecision(12));
  }
  const lines = code.split("\n");
  const cr = lines[p.line].endsWith("\r") ? "\r" : "";
  const m = LINE.exec(lines[p.line].replace(/\r$/, ""))!;
  const quote = /^["']/.test(m[3]) ? m[3][0] : "";
  if (quote && /["'\\\n\r]/.test(v as string)) return code;
  const head = m[1] + quote + String(v) + quote;
  lines[p.line] = head + lines[p.line].slice(m[1].length + m[3].length).replace(/\r$/, "") + cr;
  return lines.join("\n");
}
