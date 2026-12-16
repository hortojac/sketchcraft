// A SketchUp Ruby tool (Sketchup::Tool) in use: the app's moves, clicks, keys and typed values go to the script's
// sandbox as they happen, what it records is replayed into the model (one undo step per event), and what it draws,
// its status text and its Measurements value are shown.
//
// UI.inputbox expects its answer on the spot, which a sandbox can't wait for. So when a tool opens a form, the person
// fills it in, the script is started again, and everything that happened so far is played back to it with the answer
// ready; only what the last event did is new.
import type { OpenRuby, RubyEvent, RubyModel, RubyOpts, RubyRun, RubyView } from "./ruby";
import type { PreviewLine } from "./pluginclean";
import type { ToolPoint, ToolSession, ToolView } from "./pluginhost";
import type { Plugin } from "./plugins";

/** Faces kept in all the models a tool has been shown: past this it can't be played back, so it can't open a form. */
const KEEP_FACES = 200_000;
const DOUBLE_MS = 400;

/** The keys a tool hears, as SketchUp names them; the app's own shortcuts keep the rest. */
const KEYS: Record<string, number> = { Shift: 16, Control: 17, Alt: 18, Meta: 91, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Tab: 9, Backspace: 8, Delete: 46 };
const MODIFIERS = new Set(["Shift", "Control", "Alt", "Meta"]);

export interface RubyToolEnv {
  /** the model as a script may read it, now */
  model: () => Promise<RubyModel | undefined>;
  /** replay what a run recorded; false: it failed (and said why) */
  apply: (run: RubyRun) => Promise<boolean>;
  /** a form to fill in; null: cancelled */
  ask: (need: NonNullable<RubyRun["need"]>) => Promise<string[] | null>;
  shown: (what: { preview: PreviewLine[]; hint: string | null; measure: { label: string; value: string } | null }) => void;
  failed: (why: string) => void;
  ended: () => void;
  /** which version of the model this is: it goes up with every change */
  revision: () => number;
  /** start the script again */
  open: (p: Plugin, o: RubyOpts) => Promise<OpenRuby>;
}

/** Carry on with a script whose menu item picked a tool. `opts` are what it was started with; `seeded`, the model's revision when it was read. */
export function rubyTool(plugin: Plugin, started: OpenRuby, opts: RubyOpts, seeded: number, env: RubyToolEnv): ToolSession {
  const { revision, open } = env;
  let ruby = started;
  let model = opts.model;
  let over = false;
  let waiting = 0;
  let pendingMove: (() => void) | null = null;
  let last: RubyView | undefined;
  let lastDown = { at: 0, x: 0, y: 0 };
  // has anything been clicked or typed since the last Esc: the first Esc goes to the tool, the next one leaves it
  let begun = false;
  let chain: Promise<unknown> = Promise.resolve();
  const log: RubyEvent[] = [];
  const answers = [...(opts.answers ?? [])];
  let faces = model?.faces.length ?? 0;

  const show = (r: RubyRun) => env.shown({ preview: r.draw ?? [], hint: r.status ?? null, measure: r.vcb != null && r.vcb !== "" ? { label: r.vcbLabel || "", value: r.vcb } : null });
  const end = () => {
    if (over) return;
    over = true;
    ruby.stop();
    env.ended();
  };

  /** Give the script one event and do what it recorded. */
  async function deliver(ev: RubyEvent) {
    if (over) return;
    const now: RubyEvent[] = [];
    // the model has changed since the script read it (by itself, by Undo, by hand)
    if (revision() !== seeded) {
      const rev = revision();
      const m = await env.model();
      if (m) {
        model = m;
        seeded = rev;
        faces += m.faces.length;
        now.push({ type: "model", model: m });
      }
    }
    now.push(ev);
    const before = log.length;
    log.push(...now);
    let r = await ruby.send({ events: now });
    while (r.need && !over) {
      if (faces > KEEP_FACES) {
        env.failed("it opened a form, which a tool can't do after this much work on a model this big. Start the tool again");
        return end();
      }
      answers.push(await env.ask(r.need));
      if (over) return;
      ruby.stop();
      // the menu item counts as one
      ruby = await open(plugin, { ...opts, answers, events: log, applied: before + 1 });
      r = ruby.first;
    }
    if (over) return;
    if (r.error) {
      env.failed(r.error);
      return end();
    }
    // a move that did nothing but move needn't be played back if another follows
    const prev = log[log.length - 2];
    if (ev.type === "mouse_move" && prev?.type === "mouse_move" && !r.journal.length && now.length === 1) log.splice(log.length - 2, 1);
    if (!(await env.apply(r))) return end();
    if (over) return;
    show(r);
    if (!r.tool) end();
  }

  const queue = (ev: RubyEvent) => {
    waiting++;
    chain = chain
      .then(() => deliver(ev))
      .catch((e) => {
        env.failed(String(e));
        end();
      })
      .then(() => {
        if (--waiting) return;
        const next = pendingMove;
        pendingMove = null;
        next?.();
      });
  };
  const at = (type: string, p: ToolPoint, v?: ToolView): RubyEvent => {
    if (v) last = v;
    const face = p.face == null ? undefined : model?.faces.find((f) => f.id === p.face);
    let group = face?.group ?? null;
    for (let up = group; up != null; up = model?.groups?.find((g) => g.id === up)?.parent ?? null) group = up;
    return { type, x: Math.round(v?.x ?? 0), y: Math.round(v?.y ?? 0), at: p.point, flags: (p.shift ? 4 : 0) | (p.alt ? 32 : 0), pick: [group, face?.id].filter((i): i is number => i != null), view: last };
  };

  show(started.first);
  return {
    move: (p, v) => {
      const go = () => queue(at("mouse_move", p, v));
      // moves that come while the script is busy: only the last one counts
      if (waiting) pendingMove = go;
      else go();
    },
    click: (p, v) => {
      begun = true;
      pendingMove = null;
      const x = v?.x ?? 0;
      const y = v?.y ?? 0;
      const twice = Date.now() - lastDown.at < DOUBLE_MS && Math.hypot(x - lastDown.x, y - lastDown.y) < 5;
      lastDown = { at: twice ? 0 : Date.now(), x, y };
      // the tool hears of the point before the click on it
      queue(at("mouse_move", p, v));
      queue(at(twice ? "double_click" : "lbutton_down", p, v));
    },
    up: (p, v) => {
      pendingMove = null;
      queue(at("lbutton_up", p, v));
    },
    typed: (text) => {
      begun = true;
      queue({ type: "user_text", text, view: last });
    },
    key: (e, down) => {
      if (e.key === "Enter") {
        if (down && !e.repeat) queue({ type: "return", view: last });
        return true;
      }
      if (e.key === "Escape") {
        if (!down) return true;
        if (!begun) return false;
        begun = false;
        queue({ type: "cancel", reason: 0, view: last });
        return true;
      }
      const key = KEYS[e.key];
      if (!key || (!MODIFIERS.has(e.key) && (e.metaKey || e.ctrlKey))) return false;
      // a key held down repeats: once is enough
      if (!e.repeat) queue({ type: down ? "key_down" : "key_up", key, repeat: 1, flags: (e.shiftKey ? 4 : 0) | (e.ctrlKey ? 8 : 0) | (e.altKey ? 32 : 0), view: last });
      return !MODIFIERS.has(e.key);
    },
    stop: () => {
      if (over) return;
      over = true;
      // what it does as it is put away (deactivate) counts too
      void chain.then(async () => {
        const r = await ruby.send({ end: true });
        if (!r.error) await env.apply(r);
        ruby.stop();
        env.ended();
      });
    },
  };
}
