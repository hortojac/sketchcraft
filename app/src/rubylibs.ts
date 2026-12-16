// What a SketchUp Ruby extension needs besides its own files: the libraries it shares with other extensions (TT_Lib² is
// an extension of its own that CleanUp³ and others load from), found among the installed plugins, and our stand-ins for
// the few library files that only load compiled Windows or Mac code, which the sandbox can't run.
import type { Plugin } from "./plugins";
import TT_LIB2 from "./ruby/standin_tt_lib2.rb?raw";
import TT_INPUTBOX from "./ruby/standin_tt_inputbox.rb?raw";

type Files = Record<string, string>;

// by path in lower case: the file to use instead, from what it was
const STAND_INS: [RegExp, (was: string) => string][] = [
  [/^tt_lib2\/c_extension_manager\.rb$/, () => TT_LIB2],
  [/^tt_lib2\/win32(_shim)?\.rb$/, () => "require 'TT_Lib2/c_extension_manager.rb'\n"],
  [/^tt_lib2\/inputbox\.rb$/, (was) => `${was}\n${TT_INPUTBOX}`],
];

/** An extension's files as they are run here: with the stand-ins for what is compiled code. */
export function withStandIns(files: Files): Files {
  const swapped = Object.fromEntries(
    Object.entries(files)
      .filter(([name]) => !/^tt_lib2\/win32\//i.test(name))
      .map(([name, src]) => [name, STAND_INS.find(([re]) => re.test(name.toLowerCase()))?.[1](src) ?? src]),
  );
  // and a compiled file it loads by name, which has no Ruby to swap
  const core = Object.keys(files).find((name) => name.toLowerCase() === "tt_lib2/core.rb");
  if (core) swapped[core.replace(/core\.rb$/i, "libraries/tt_lib2.rb")] = "\n";
  return swapped;
}

const top = (name: string) => name.toLowerCase().replace(/^(\.\/|\/)+/, "").replace(/\.rbe?$/, "").split("/")[0];

/** The first parts of the names `files` requires ("tt_lib2" for `require 'TT_Lib2/core'`). */
function required(files: Files): Set<string> {
  const out = new Set<string>();
  for (const src of Object.values(files)) for (const m of src.matchAll(/^[^#\n]*?\b(?:require|load|Sketchup\.require)[ (]*["']([^"'#\n]+)["']/gm)) out.add(top(m[1]));
  return out;
}

// what comes with Ruby or SketchUp: another extension never stands in for one of these
const STANDARD = new Set(
  "sketchup extensions langhandler abbrev base64 benchmark bigdecimal cgi csv date delegate digest english erb etc fiddle fileutils find forwardable io json logger matrix monitor net observer open-uri open3 openssl optparse ostruct pathname pp prettyprint prime psych rbconfig resolv rexml rubygems securerandom set shellwords singleton socket stringio strscan tempfile thread time timeout tmpdir tsort uri weakref win32 win32api win32ole yaml zlib".split(" "),
);

/** The other installed extensions whose files `p` requires, and those they require in turn. Only ones that are on.
 *  A library runs with what `p` may see, so it has to be clear which one is meant: when two extensions have a folder of the
 *  name `p` asks for, `clash` says so and neither may be used. (In SketchUp they would be one folder, and one would overwrite the other.) */
export function librariesFor(p: Plugin, all: Plugin[]): { libs: Plugin[]; clash?: string } {
  const found: Plugin[] = [];
  let clash: string | undefined;
  const ruby = all.filter((x) => x.ruby && x.enabled !== false && x.id !== p.id);
  const look = (x: Plugin) => {
    const own = new Set(Object.keys(x.files ?? {}).map(top));
    for (const name of required(x.files ?? {})) {
      if (own.has(name) || STANDARD.has(name)) continue;
      const [lib, other] = ruby.filter((y) => y !== x && Object.keys(y.files ?? {}).some((f) => top(f) === name));
      if (other) clash ??= `"${lib.name}" and "${other.name}" both have a library called "${name}", so it isn't clear which one to load. Turn one of them off.`;
      if (!lib || other || found.includes(lib)) continue;
      found.push(lib);
      look(lib);
    }
  };
  look(p);
  return clash ? { libs: [], clash } : { libs: found };
}
