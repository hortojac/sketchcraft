// What runs inside the Ruby sandbox, after Opal, the API and the script's files: `__ruby(message)` loads the script,
// runs a menu item and delivers events, and answers with what it recorded. One text for the worker (ruby.ts) and the
// Node tests (tests/support/ruby.ts).
//
// The first message starts a run: { entries, item (index or label), answers, selection, model, saved, runId, events,
// live, applied }. With `live`, a tool the item picked stays in use, and later messages are { events } or { end: true };
// `applied` says how many of the first message's events (and the item itself) have been replayed into the model already,
// so what they recorded is left out of the answer (see rubytool.ts: how a form opened in the middle of a tool works).
// Opal 1.7.3 counts bytes where it should count letters, so after a letter beyond ASCII (a © or é in a comment is
// enough) it compiles `-(a)` and `+b` to a subtraction with nothing on one side, which stops the script when it runs.
// Its input is plain ASCII, then: each such letter is a word while it compiles, and itself again in the result.
export const plainRuby = (src: string) => src.replace(/[^\x00-\x7f]/g, (c) => `qz${c.charCodeAt(0).toString(16).padStart(4, "0")}zq`);
export const fullRuby = (js: string) => js.replace(/qz([0-9a-f]{4})zq/g, (_, h: string) => String.fromCharCode(parseInt(h, 16)));

// Starts the compiler. Opal gives a Ruby variable whose name JavaScript keeps for itself (`arguments`, `package`) a
// "$" after its name, but in a `for` loop it declares the name as it was: the whole file is then refused as JavaScript.
export const RUBY_COMPILER = `
Opal.require("corelib/string/unpack");
Opal.require("opal/compiler");
(function () {
  const R = Opal.Opal.Rewriters;
  const found = R.ForRewriter.LocalVariableAssigns;
  const find = found.$find;
  Opal.defs(found, "$find", function (node) {
    return find.call(this, node).map((name) => (R.JsReservedWords["$valid_name?"](name) ? name : name + "$"));
  });
})();`;

export const RUBY_DRIVER = `
globalThis.__ruby = (() => {
  const G = globalThis;
  let live = false;
  const fresh = () => { G.__journal = []; G.__out = []; G.__toasts = []; };
  const reply = (extra) => {
    const tool = !!(live && Opal.SC && Opal.SC.$tool && Opal.SC["$tool?"]());
    return Object.assign({ journal: G.__journal, menu: G.__menu, out: G.__out.join(""), toasts: G.__toasts, dialogs: G.__dialogs, status: G.__status, vcb: G.__vcb ?? null, vcbLabel: G.__vcb_label ?? null, draw: G.__draw, tool }, extra);
  };
  const msg = (err) => {
    if (!err) return "it hit an error";
    const m = err.$message ? err.$message() : err.message;
    const cls = err.$class ? err.$class().$name() : "";
    return (cls && cls !== "RuntimeError" ? cls + ": " : "") + String(m || err) + (G.__debug ? " " + err.stack : "");
  };
  const finish = () => {
    Opal.SC.$report();
    Opal.SC.$finish();
    const text = (v) => (v === Opal.nil || v == null ? undefined : String(v));
    return { attrs: text(Opal.SC.$saved_out("attrs")), defaults: text(Opal.SC.$saved_out("defaults")) };
  };
  const run = (d) => {
    if (d.entries) {
      live = !!d.live;
      G.__runId = d.runId;
      fresh();
      G.__menu = [];
      G.__askCount = 0;
      G.__selection = d.selection; G.__model = d.model || null; G.__saved = d.saved || {}; G.__dialogs = []; G.__status = null; G.__draw = [];
      G.__answers = d.answers;
      G.__need = null;
      Opal.require("sketchup_api");
      Opal.require("sketchup_tools");
      Opal.require("sketchup_model");
      for (const name of d.entries) Opal.require(name);
      if (d.item == null) return reply({});
      const items = Opal.UI.$items();
      const it = typeof d.item === "string" ? items.find((x) => x[0] === d.item) : items[d.item];
      if (!it) return reply({ error: "it has no menu item " + d.item + " (has " + items.map((x) => x[0]).join(", ") + ")" });
      if (it[1] === Opal.nil || !it[1]) return reply({ error: "that menu item does nothing" });
      it[1].$call();
      const events = d.events || [];
      const done = d.applied || 0;
      if (done) {
        Opal.SC.$dispatch(events.slice(0, done - 1));
        finish();
        fresh();
      }
      Opal.SC.$dispatch(events.slice(done ? done - 1 : 0));
      if (live) Opal.SC.$draw_now();
      else Opal.SC.$end_tool();
      return reply(finish());
    }
    fresh();
    G.__need = null;
    if (d.end) Opal.SC.$end_tool();
    else Opal.SC.$dispatch(d.events || []);
    return reply(finish());
  };
  return (d) => {
    try {
      return run(d);
    } catch (err) {
      return G.__need ? reply({ need: G.__need, journal: [] }) : reply({ error: msg(err), journal: [] });
    }
  };
})();`;
