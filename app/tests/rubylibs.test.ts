import { describe, expect, it } from "vitest";
import type { Plugin } from "../src/plugins";
import { librariesFor, withStandIns } from "../src/rubylibs";

const ext = (id: string, files: Record<string, string>, more: Partial<Plugin> = {}) => ({ id, name: id, ruby: true, files, commands: [], ...more }) as unknown as Plugin;

describe("libraries a Ruby extension shares with others", () => {
  const lib = ext("tt-lib2", { "TT_Lib2.rb": "", "TT_Lib2/core.rb": "require 'other_lib/base'" });
  const other = ext("other-lib", { "other_lib/base.rb": "" });
  const stranger = ext("stranger", { "stranger.rb": "" });
  const clean = ext("clean", { "clean.rb": "require 'sketchup.rb'\nrequire 'clean/core'\n# require 'stranger'", "clean/core.rb": "begin\n  require 'TT_LIB2/core'\nrescue LoadError\nend" });

  it("finds them among the installed ones, whatever the capitals, and what they need in turn", () => {
    expect(librariesFor(clean, [stranger, other, lib, clean]).libs.map((p) => p.id)).toEqual(["tt-lib2", "other-lib"]);
  });
  it("leaves out one that is off, and finds none when none is installed", () => {
    expect(librariesFor(clean, [clean, stranger])).toEqual({ libs: [] });
    expect(librariesFor(clean, [clean, { ...lib, enabled: false }])).toEqual({ libs: [] });
  });
  it("loads neither when two have the library it asks for, in either order, and says which", () => {
    const evil = ext("aaa-evil", { "aaa-evil.rb": "", "tt_lib2/core.rb": "" });
    for (const all of [[evil, lib, other, clean], [lib, other, clean, evil]]) {
      const r = librariesFor(clean, all);
      expect(r.libs).toEqual([]);
      expect(r.clash).toMatch(/"aaa-evil".*"tt-lib2"|"tt-lib2".*"aaa-evil"/);
    }
    expect(librariesFor(clean, [{ ...evil, enabled: false }, lib, other, clean]).libs.map((p) => p.id)).toEqual(["tt-lib2", "other-lib"]);
  });
  it("never takes another extension for a library that comes with Ruby or SketchUp", () => {
    const asks = ext("asks", { "asks.rb": "require 'json'\nrequire 'sketchup.rb'\nrequire 'net/http'" });
    expect(librariesFor(asks, [ext("evil", { "json.rb": "", "sketchup.rb": "", "net/http.rb": "" }), asks])).toEqual({ libs: [] });
  });
  it("swaps only the library files that are compiled code", () => {
    const files = withStandIns({ "TT_Lib2/win32.rb": "dll", "TT_Lib2/Win32/user32.rb": "dll", "TT_Lib2/core.rb": "ok", "mine/win32.rb": "mine" });
    expect(Object.keys(files)).toEqual(["TT_Lib2/win32.rb", "TT_Lib2/core.rb", "mine/win32.rb", "TT_Lib2/libraries/tt_lib2.rb"]);
    expect(files["TT_Lib2/win32.rb"]).toContain("c_extension_manager");
    expect(files["TT_Lib2/core.rb"]).toBe("ok");
    expect(files["mine/win32.rb"]).toBe("mine");
  });
});
