// Scripts (#786): just enough colouring to read code by: comments, text, numbers and the language's own words.
export type Lang = "javascript" | "ruby" | "openscad";
export interface Token {
  text: string;
  kind: "" | "comment" | "string" | "number" | "word";
}

const WORDS: Record<Lang, Set<string>> = {
  javascript: new Set("async await break case catch class const continue default delete do else export extends false finally for function if import in instanceof let new null of return static super switch this throw true try typeof undefined var void while yield".split(" ")),
  ruby: new Set("alias and begin break case class def do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until when while yield".split(" ")),
  openscad: new Set("module function if else for let each true false undef include use echo assert cube sphere cylinder polyhedron square circle polygon text union difference intersection hull minkowski translate rotate scale mirror multmatrix resize color offset linear_extrude rotate_extrude projection render children intersection_for".split(" ")),
};
// (a block comment or a template may run over many lines; one that never ends colours to the end)
const JS = /(\/\/[^\n]*|\/\*[\s\S]*?(?:\*\/|$))|("(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?|`(?:[^`\\]|\\[\s\S])*`?)|(\b\d[\w.]*)|([A-Za-z_$][\w$]*)/g;
const RUBY = /(#[^\n]*)|("(?:[^"\\]|\\[\s\S])*"?|'(?:[^'\\]|\\[\s\S])*'?)|(\b\d[\d_]*(?:\.\d+)?)|([A-Za-z_]\w*[?!]?)/g;
// OpenSCAD: // and /* */ comments, "double-quoted" strings, numbers, and words (special $vars kept whole)
const SCAD = /(\/\/[^\n]*|\/\*[\s\S]*?(?:\*\/|$))|("(?:[^"\\\n]|\\.)*"?)|(\b\d[\w.]*)|(\$?[A-Za-z_]\w*)/g;

/** Past this the code is shown plain: colouring it on every key would be slow. */
export const MAX_COLORED = 60_000;

export function tokens(code: string, lang: Lang): Token[] {
  if (code.length > MAX_COLORED) return [{ text: code, kind: "" }];
  const out: Token[] = [];
  const add = (text: string, kind: Token["kind"]) => {
    const last = out[out.length - 1];
    if (!text) return;
    if (last && last.kind === kind) last.text += text;
    else out.push({ text, kind });
  };
  let at = 0;
  const re = lang === "ruby" ? RUBY : lang === "openscad" ? SCAD : JS;
  for (const m of code.matchAll(re)) {
    add(code.slice(at, m.index), "");
    add(m[0], m[1] ? "comment" : m[2] ? "string" : m[3] ? "number" : WORDS[lang].has(m[4]) ? "word" : "");
    at = m.index + m[0].length;
  }
  add(code.slice(at), "");
  return out;
}
