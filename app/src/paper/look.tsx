// Inside a viewport (#628): double-click one and the mouse orbits, pans and zooms the model in it, not the page. The
// engine does the moving and draws every preview (`viewport_look` with `preview`), with the code that draws the PDF,
// so what you see is what prints. Leaving saves the whole visit as one undo step.

import { useCallback, useEffect, useRef, useState } from "react";
import { exec, type Reply, type Scene } from "../engine";
import { useLocale } from "../locale";
import { IrCache, type Ir } from "./draw";
import { firstTool, isPerspective, joinMoves, type Look, type LookTool, type Move } from "./lookmoves";
import { scaleText, type ViewportItem } from "./pages";

/** How fine a perspective picture is while it moves, and once it rests (pixels per paper mm; 6 is as printed). */
const MOVING_PX = 2;
const RESTING_PX = 6;

export interface LookState {
  /** the viewport you are inside */
  inside: ViewportItem | null;
  look: Look | null;
  tool: LookTool;
  setTool: (t: LookTool) => void;
  /** its drawing as it stands (and the pictures in it, loaded), over the saved one */
  picture: { ir: Ir; cache: IrCache; rect: ViewportItem["rect_mm"] } | null;
  moved: boolean;
  error: string;
  enter: (v: ViewportItem) => void;
  move: (m: Move) => void;
  /** back to how it was on the way in */
  revert: () => void;
  /** out again; a moved view is saved */
  leave: () => void;
}

interface Visit {
  id: number;
  queue: Move[];
  look: Look | null;
  moved: boolean;
  busy: boolean;
  /** counts reverts: an answer to a question asked before one is dropped */
  turn: number;
  /** counts questions: a drawing of the view at rest is dropped when a movement was asked for since */
  asked: number;
  leaving: boolean;
}

export function useLook({ page, viewports, run, scene, ir }: { page: number; viewports: ViewportItem[]; run: (cmd: Record<string, unknown>) => Promise<Reply>; scene: Scene | null; ir: Ir | null }): LookState {
  const [id, setId] = useState<number | null>(null);
  const [look, setLook] = useState<Look | null>(null);
  const [tool, setTool] = useState<LookTool>("orbit");
  const [picture, setPicture] = useState<LookState["picture"]>(null);
  const [moved, setMoved] = useState(false);
  const [error, setError] = useState("");
  const visit = useRef<Visit | null>(null);
  const rest = useRef(0);
  const runRef = useRef(run);
  runRef.current = run;
  const vpsRef = useRef(viewports);
  vpsRef.current = viewports;

  /** ask for the drawing after `m` (or as it is), and show it once its pictures are ready */
  const ask = useCallback(async (v: Visit, m: Move, px: number) => {
    const turn = v.turn;
    const n = ++v.asked;
    const moves = Object.keys(m).length > 0;
    const r = await exec({ cmd: "viewport_look", id: v.id, ...(v.look ? { from: v.look } : {}), ...m, preview: true, px_per_mm: px });
    if (v.turn !== turn || (!moves && v.asked !== n)) return;
    if (r.ok && moves) {
      v.look = r.look as Look;
      v.moved = true;
    }
    if (visit.current !== v) return;
    if (!r.ok) {
      setError(String(r.error ?? ""));
      return;
    }
    setError("");
    setMoved(v.moved);
    if (!v.leaving) setLook(r.look as Look);
    const cache = new IrCache();
    const drawn = r as unknown as Ir;
    await cache.load(drawn.items);
    const vp = vpsRef.current.find((x) => x.id === v.id);
    if (vp && visit.current === v && v.turn === turn && (moves || v.asked === n)) setPicture({ ir: drawn, cache, rect: vp.rect_mm });
  }, []);

  const save = useCallback((v: Visit) => {
    if (!v.moved || !v.look) return;
    void runRef.current({ cmd: "viewport_look", id: v.id, from: v.look }).then((r) => {
      if (!r.ok && visit.current === v) setPicture(null);
    });
  }, []);

  /** send what is waiting, one question at a time; what arrives meanwhile is joined */
  const pump = useCallback(
    async (v: Visit) => {
      if (v.busy) return;
      v.busy = true;
      window.clearTimeout(rest.current);
      while (v.queue.length) {
        const m = v.queue.shift()!;
        await ask(v, m, MOVING_PX);
      }
      v.busy = false;
      if (v.leaving) save(v);
      else if (visit.current === v && isPerspective(v.look?.view)) rest.current = window.setTimeout(() => visit.current === v && !v.busy && void ask(v, {}, RESTING_PX), 180);
    },
    [ask, save],
  );

  const leave = useCallback(() => {
    const v = visit.current;
    if (!v) return;
    window.clearTimeout(rest.current);
    setId(null);
    setLook(null);
    setError("");
    setMoved(false);
    v.leaving = true;
    // (what is still waiting is worked out first, then saved)
    if (!v.busy) save(v);
    if (!v.moved && !v.queue.length && !v.busy) setPicture(null);
  }, [save]);

  const enter = useCallback(
    (vp: ViewportItem) => {
      leave();
      const v: Visit = { id: vp.id, queue: [], look: null, moved: false, busy: false, turn: 0, asked: 0, leaving: false };
      visit.current = v;
      setId(vp.id);
      setLook({ view: vp.view ?? {}, anchor: [0, 0, 0], scale: vp.scale });
      setTool(firstTool(vp.view));
      setPicture(null);
      void ask(v, {}, RESTING_PX);
    },
    [ask, leave],
  );

  const move = useCallback(
    (m: Move) => {
      const v = visit.current;
      if (!v || v.leaving) return;
      const last = v.queue[v.queue.length - 1];
      const one = last && joinMoves(last, m);
      if (one) v.queue[v.queue.length - 1] = one;
      else v.queue.push(m);
      void pump(v);
    },
    [pump],
  );

  const revert = useCallback(() => {
    const v = visit.current;
    if (!v || v.leaving) return;
    v.turn++;
    v.queue = [];
    v.look = null;
    v.moved = false;
    setMoved(false);
    void ask(v, {}, RESTING_PX);
  }, [ask]);

  // the saved drawing of the page has caught up with what was left here: stop covering it
  useEffect(() => {
    if (visit.current?.leaving) setPicture(null);
  }, [ir]);

  // the model changed while you are in here (an agent, a friend, undo): the same look at the new model
  useEffect(() => {
    const v = visit.current;
    if (v && !v.leaving && !v.busy) void ask(v, {}, RESTING_PX);
  }, [scene, ask]);

  const inside = id == null ? null : (viewports.find((v) => v.id === id) ?? null);
  // it was deleted: nothing to save
  useEffect(() => {
    if (id != null && !inside) {
      visit.current = null;
      setId(null);
      setPicture(null);
    }
  }, [id, inside]);

  // another page, or another workspace: the visit ends as if you had clicked outside
  useEffect(
    () => () => {
      leave();
      setPicture(null);
    },
    [page, leave],
  );

  return { inside, look, tool, setTool, picture, moved, error, enter, move, revert, leave };
}

/** The little bar on the viewport you are inside: what a drag does, the scale, and the way out. */
export function LookBar({ L, at }: { L: LookState; at: [number, number] }) {
  const { t: tr } = useLocale();
  const v = L.inside;
  if (!v || !L.look) return null;
  const tools: [LookTool, string][] = [
    ["orbit", "O"],
    ["pan", "H"],
    ["zoom", "Z"],
  ];
  return (
    <div className="look-bar" role="toolbar" aria-label={tr("paper.look.aria")} style={{ left: at[0], top: at[1] }} onPointerDown={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}>
      {tools.map(([t, key]) => (
        <button key={t} className={L.tool === t ? "on" : ""} aria-pressed={L.tool === t} aria-keyshortcuts={key} title={`${tr(`paper.look.${t}.tip`)} (${key})`} onClick={() => L.setTool(t)}>
          {tr(`paper.look.${t}`)}
        </button>
      ))}
      <span className="look-scale" aria-live="polite">
        {isPerspective(L.look.view) ? tr("paper.look.perspective") : scaleText(L.look.scale)}
      </span>
      <button className="done" title={tr("paper.look.done.tip")} onClick={L.leave}>
        {tr("paper.insp.done")}
      </button>
    </div>
  );
}
