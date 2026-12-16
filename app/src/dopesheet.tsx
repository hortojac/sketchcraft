// The Dope Sheet and the Graph Editor (#412): two floating windows (Window menu), each its own, resizable. They
// were one panel under the Previz timeline; now the timeline is only for video clips and these open from anywhere.
//
// The engine holds the keys (core/src/anim.rs) and works out every pose and curve. Scrubbing and playing only ask it to
// *show* the model posed at a time (`anim_show`, animdriver.tsx): nothing is edited, nothing goes on the undo list. These
// windows share the playhead and the picked key with the Time slider and the Channel Box (animstore.ts).

import { pickSave } from "./files";
import { useEffect, useMemo, useRef, useState } from "react";
import type { Reply, Scene } from "./engine";
import { useLocale } from "./locale";
import type { Sel } from "./selection";
import { ALL_CHANNELS, CAMERA, keyAt, keyTimes, sameTime, snap, toFrame, type ChannelId } from "./anim";
import { animActions, setAnim, useAnim, type Picked } from "./animstore";
import { moveKey, relocateKey, setKeys } from "./animops";
import { FloatingWindow } from "./floatwin";
import { KeyInspector, chName } from "./keyinspector";
import { viewFrames, frameTicks } from "./timeslider";

type Run = (cmd: Record<string, unknown>) => Promise<Reply>;
type Common = { scene: Scene; run: Run; refresh: () => Promise<void>; sel: Sel; onToast: (t: string, bad?: boolean) => void };

/** the names of the groups and components, and the camera */
const useNames = (scene: Scene, camera: string) =>
  useMemo(() => {
    const m = new Map<string, string>([[String(CAMERA), camera]]);
    for (const g of scene.groups) m.set(String(g.id), g.name);
    for (const i of scene.instances) m.set(String(i.id), i.name);
    return m;
  }, [scene.groups, scene.instances, camera]);

// ===================================================================================================================
// Dope Sheet
// ===================================================================================================================

export function DopeSheetWindow({ scene, run, refresh, sel, onToast, onClose }: Common & { onClose: () => void }) {
  const { t } = useLocale();
  const a = useAnim();
  const anim = scene.anim ?? null;
  const fps = anim?.fps ?? 24;
  const [vs, ve] = viewFrames(scene, a.viewStart, a.viewEnd);
  const span = ve - vs;
  const names = useNames(scene, t("anim.camera"));
  const ids = Object.keys(anim?.tracks ?? {});
  const picks = [...sel.groups, ...sel.instances];
  const [open, setOpen] = useState<Record<string, boolean>>({});
  const [busy, setBusy] = useState(false);
  const lane = useRef<HTMLDivElement>(null);
  const picked = a.picked;
  const pct = (f: number) => `${Math.min(100, Math.max(0, ((f - vs) / span) * 100))}%`;
  const { label } = frameTicks(span);
  const ticks: number[] = [];
  for (let f = Math.ceil(vs / label) * label; f <= ve; f += label) ticks.push(f);
  const scrub = (e: React.PointerEvent) => {
    const r = lane.current?.getBoundingClientRect();
    if (r) animActions.goto((vs + Math.min(1, Math.max(0, (e.clientX - r.left) / Math.max(1, r.width))) * span) / fps);
  };
  const channelName = (c: ChannelId) => chName(c, t);

  const exportAnim = async () => {
    const path = await pickSave(`${t("anim.file")}.mp4`, "mp4", t("anim.export.mp4"), [{ ext: "gif", label: "GIF" }]);
    if (!path) return;
    setBusy(true);
    try {
      const r = await run({ cmd: "anim_export", path });
      if (r.ok) onToast(t("anim.exported").replace("{n}", () => String(r.frames)).replace("{file}", () => String(path.split("/").pop() ?? path)));
    } finally {
      setBusy(false);
    }
  };
  const setKey = async () => {
    if (!picks.length) return onToast(t("anim.pick"), true);
    const at = snap(a.time, fps);
    const r = await setKeys(run, picks, at, fps);
    if (r.ok) onToast(t("anim.keyed").replace("{n}", () => String(picks.length)).replace("{f}", () => String(toFrame(at, fps))));
  };

  const dragFrom = useRef<{ x: number; p: Picked } | null>(null);
  const keyDot = (id: string, ch: ChannelId | null, kt: number, stepped = false) => {
    const p: Picked = { id, ch, t: kt };
    const on = picked?.id === id && picked.ch === ch && sameTime(picked.t, kt);
    return (
      <button
        key={`${ch ?? "all"}${kt}`}
        className={`ds-key ${on ? "on" : ""} ${stepped ? "stepped" : ""}`}
        data-testid="ds-key"
        data-id={id}
        data-ch={ch ?? ""}
        data-t={kt}
        style={{ left: pct(kt * fps) }}
        aria-label={`${ch ?? ""} ${toFrame(kt, fps)}`}
        onPointerDown={(e) => {
          e.stopPropagation();
          e.currentTarget.setPointerCapture(e.pointerId);
          dragFrom.current = { x: e.clientX, p };
          setAnim({ picked: p });
          animActions.goto(kt);
        }}
        onPointerUp={(e) => {
          const d = dragFrom.current;
          dragFrom.current = null;
          const w = lane.current?.getBoundingClientRect().width ?? 0;
          if (!d || !w) return;
          const to = snap(Math.max(0, kt + ((e.clientX - d.x) / w) * (span / fps)), fps);
          if (Math.abs(e.clientX - d.x) > 3 && !sameTime(to, kt)) void moveKey(anim, Number(id), ch, kt, to).then(() => (setAnim({ picked: { ...p, t: to } }), refresh()));
        }}
      />
    );
  };

  return (
    <FloatingWindow id="dopesheet" testid="dopesheet-window" title={t("win.dopesheet")} onClose={onClose} initial={{ x: 120, y: 140, w: 760, h: 380 }}>
      <div className="dopesheet" data-testid="anim-sheet" role="group" aria-label={t("anim.aria")}>
        <div className="ds-head">
          <button data-testid="anim-setkey" className="on" onClick={() => void setKey()} title={t("anim.setKey.tip")}>
            {t("anim.setKey")} (S)
          </button>
          <button data-testid="anim-keycam" onClick={() => animActions.keyCamera()} title={t("anim.keyCamera.tip")}>
            {t("key.camera")}
          </button>
          <span className="tl-time" data-testid="anim-time">
            {t("anim.frame")} {toFrame(a.time, fps)}
          </span>
          <span style={{ flex: 1 }} />
          <button data-testid="anim-export" disabled={busy || ids.length === 0} onClick={() => void exportAnim()} title={t("anim.export.tip")}>
            {busy ? t("anim.exporting") : t("anim.export")}
          </button>
        </div>
        <div className="ds-body">
          <div className="ds-labels">
            <div className="ds-corner" />
            {ids.map((id) => (
              <div key={id}>
                <button className={`ds-name ${picks.includes(Number(id)) ? "sel" : ""}`} data-testid={`anim-row-${id}`} onClick={() => setOpen((o) => ({ ...o, [id]: !o[id] }))} aria-expanded={!!open[id]} title={t("anim.expand")}>
                  {open[id] ? "▾" : "▸"} {names.get(id) ?? t("anim.gone")}
                </button>
                {open[id] && ALL_CHANNELS.filter((c) => anim?.tracks[id]?.channels[c]?.length).map((c) => (
                  <div key={c} className="ds-chan">{channelName(c)}</div>
                ))}
              </div>
            ))}
          </div>
          <div className="ds-lane" ref={lane}>
            <div className="ds-ruler" data-testid="anim-ruler" title={t("anim.scrub")} onPointerDown={(e) => (e.currentTarget.setPointerCapture(e.pointerId), scrub(e))} onPointerMove={(e) => e.buttons & 1 && scrub(e)}>
              {ticks.map((f) => (
                <span key={f} style={{ left: pct(f) }}>{f}</span>
              ))}
            </div>
            {ids.length === 0 && <div className="ds-empty muted small">{t("anim.empty")}</div>}
            {ids.map((id) => {
              const track = anim!.tracks[id];
              return (
                <div key={id}>
                  <div className="ds-row" onPointerDown={(e) => e.target === e.currentTarget && (e.currentTarget.setPointerCapture(e.pointerId), scrub(e))}>
                    {keyTimes(track).map((kt) => keyDot(id, null, kt))}
                  </div>
                  {open[id] && ALL_CHANNELS.filter((c) => track.channels[c]?.length).map((c) => (
                    <div key={c} className="ds-row chan">
                      {track.channels[c]!.map((k) => keyDot(id, c, k.t, k.interp === "stepped"))}
                    </div>
                  ))}
                </div>
              );
            })}
            <div className="ds-head-line" data-testid="anim-playhead" style={{ left: pct(a.time * fps) }} />
          </div>
        </div>
        {picked?.ch && keyAt(anim?.tracks[picked.id], picked.ch, picked.t) && <KeyInspector scene={scene} run={run} refresh={refresh} picked={picked} />}
        {scene.anim_at != null && (
          <div className="ds-note muted small" data-testid="anim-shown">
            {t("anim.shown").replace("{t}", () => scene.anim_at!.toFixed(2))}
          </div>
        )}
      </div>
    </FloatingWindow>
  );
}

// ===================================================================================================================
// Graph Editor
// ===================================================================================================================

const COLORS: Record<string, string> = { x: "#e5484d", y: "#2f9e5b", z: "#2f6fe4" };
const colorOf = (c: ChannelId) => (c === "vis" ? "#7a7f8c" : COLORS[c[1]] ?? "#9a5bd6");

/** a nice step for an axis that spans `range` with about `n` lines */
function niceStep(range: number, n: number): number {
  const raw = range / n;
  const p = Math.pow(10, Math.floor(Math.log10(raw || 1)));
  const f = raw / p;
  return (f < 1.5 ? 1 : f < 3.5 ? 2 : f < 7.5 ? 5 : 10) * p;
}

export function GraphEditorWindow({ scene, run, refresh, sel, onClose }: Common & { onClose: () => void }) {
  const { t } = useLocale();
  const a = useAnim();
  const anim = scene.anim ?? null;
  const fps = anim?.fps ?? 24;
  const names = useNames(scene, t("anim.camera"));
  const ids = Object.keys(anim?.tracks ?? {});
  const pickIds = [...sel.groups, ...sel.instances];
  const id = (a.picked && anim?.tracks[a.picked.id] ? a.picked.id : undefined) ?? ids.find((i) => pickIds.includes(Number(i))) ?? ids[0];
  const have = id ? ALL_CHANNELS.filter((c) => anim?.tracks[id]?.channels[c]?.length) : [];
  const [hidden, setHidden] = useState<Record<string, boolean>>({});
  const shown = have.filter((c) => !hidden[`${id}${c}`]);
  const [vs, ve] = viewFrames(scene, a.viewStart, a.viewEnd);
  const [curves, setCurves] = useState<Record<string, number[]>>({});
  const sig = JSON.stringify([id, shown, anim?.tracks[id ?? ""], vs, ve]);
  useEffect(() => {
    let live = true;
    if (!id || !shown.length) return setCurves({});
    void run({ cmd: "anim_curve", id: Number(id), channels: shown, from: vs / fps, to: ve / fps, samples: 240 }).then((r) => live && r.ok && setCurves(r.curves as Record<string, number[]>));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sig]);

  // the drawing is in pixels: measure it
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 600, h: 260 });
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => setSize({ w: Math.max(120, el.clientWidth), h: Math.max(80, el.clientHeight) });
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    measure();
    return () => ro.disconnect();
  }, []);
  const L = 44;
  const B = 18;
  const W = size.w - L - 8;
  const H = size.h - B - 8;
  const keysOf = (c: ChannelId) => (id ? anim?.tracks[id]?.channels[c] ?? [] : []);
  const vals = shown.flatMap((c) => [...(curves[c] ?? []), ...keysOf(c).map((k) => k.v)]);
  let lo = Math.min(...vals, 0);
  let hi = Math.max(...vals, 0.0001);
  if (!Number.isFinite(lo) || hi - lo < 1e-6) [lo, hi] = [lo - 0.5, lo + 0.5];
  const pad = (hi - lo) * 0.1;
  lo -= pad;
  hi += pad;
  const X = (f: number) => L + ((f - vs) / (ve - vs)) * W;
  const Y = (v: number) => 4 + H - ((v - lo) / (hi - lo)) * H;
  const fromX = (px: number) => vs + ((px - L) / W) * (ve - vs);
  const fromY = (py: number) => lo + ((4 + H - py) / H) * (hi - lo);

  // a key being dragged: where it is now (the model follows when you let go)
  const [drag, setDrag] = useState<{ ch: ChannelId; t0: number; f: number; v: number } | null>(null);
  const svg = useRef<SVGSVGElement>(null);
  const local = (e: { clientX: number; clientY: number }) => {
    const r = svg.current!.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top] as const;
  };
  const startDrag = (c: ChannelId, k: { t: number; v: number }) => (e: React.PointerEvent<SVGElement>) => {
    e.stopPropagation();
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    setAnim({ picked: { id: id!, ch: c, t: k.t } });
    animActions.goto(k.t);
    let cur = { ch: c, t0: k.t, f: toFrame(k.t, fps), v: k.v };
    let moved = false;
    const move = (m: Event) => {
      const [px, py] = local(m as PointerEvent);
      moved = true;
      cur = { ch: c, t0: k.t, f: Math.max(0, Math.round(fromX(px))), v: c === "vis" ? (fromY(py) >= 0.5 ? 1 : 0) : fromY(py) };
      setDrag(cur);
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      setDrag(null);
      if (!moved) return;
      const to = cur.f / fps;
      void relocateKey(anim, Number(id), c, k.t, to, Math.round(cur.v * 1e4) / 1e4).then(() => (setAnim({ picked: { id: id!, ch: c, t: to } }), refresh()));
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };

  const yStep = niceStep(hi - lo, 5);
  const yLines: number[] = [];
  for (let v = Math.ceil(lo / yStep) * yStep; v <= hi; v += yStep) yLines.push(Math.round(v / yStep) * yStep);
  const { label } = frameTicks(ve - vs);
  const xLines: number[] = [];
  for (let f = Math.ceil(vs / label) * label; f <= ve; f += label) xLines.push(f);
  const picked = a.picked;

  return (
    <FloatingWindow id="grapheditor" testid="graph-window" title={t("win.graph")} onClose={onClose} initial={{ x: 160, y: 120, w: 820, h: 500 }}>
      <div className="graph-editor" data-testid="anim-graph">
        <div className="ge-list" data-testid="ge-list">
          {ids.length === 0 && <p className="muted small">{t("anim.empty")}</p>}
          {ids.map((i) => (
            <div key={i}>
              <button className={`ge-obj ${i === id ? "on" : ""}`} data-testid={`ge-obj-${i}`} onClick={() => setAnim({ picked: { id: i, ch: null, t: a.time } })}>
                {names.get(i) ?? t("anim.gone")}
              </button>
              {i === id &&
                have.map((c) => (
                  <label key={c} className="ge-chan" data-testid={`anim-graph-ch-${c}`}>
                    <input type="checkbox" checked={!hidden[`${id}${c}`]} onChange={() => setHidden((h) => ({ ...h, [`${id}${c}`]: !h[`${id}${c}`] }))} />
                    <i style={{ background: colorOf(c) }} />
                    {chName(c, t)}
                  </label>
                ))}
            </div>
          ))}
        </div>
        <div className="ge-main">
          <div className="ge-plot" ref={box}>
            <svg
              ref={svg}
              width={size.w}
              height={size.h}
              data-testid="ge-svg"
              onPointerDown={(e) => {
                animActions.goto(Math.max(0, fromX(local(e)[0])) / fps);
                e.currentTarget.setPointerCapture(e.pointerId);
              }}
              onPointerMove={(e) => {
                if (e.buttons & 1 && !drag) animActions.goto(Math.max(0, fromX(local(e)[0])) / fps);
              }}
            >
              {yLines.map((v) => (
                <g key={`y${v}`}>
                  <line x1={L} x2={L + W} y1={Y(v)} y2={Y(v)} className={Math.abs(v) < 1e-9 ? "zero" : "grid"} />
                  <text x={L - 4} y={Y(v) + 3} textAnchor="end">{+v.toFixed(3)}</text>
                </g>
              ))}
              {xLines.map((f) => (
                <g key={`x${f}`}>
                  <line x1={X(f)} x2={X(f)} y1={4} y2={4 + H} className="grid" />
                  <text x={X(f)} y={size.h - 4} textAnchor="middle">{f}</text>
                </g>
              ))}
              {shown.map((c) => {
                const cv = curves[c] ?? [];
                const d = cv.map((v, i) => `${i ? "L" : "M"}${X(vs + (i / Math.max(1, cv.length - 1)) * (ve - vs)).toFixed(1)},${Y(v).toFixed(1)}`).join("");
                return d ? <path key={c} d={d} data-testid="anim-graph-curve" stroke={colorOf(c)} /> : null;
              })}
              <line x1={X(a.time * fps)} x2={X(a.time * fps)} y1={4} y2={4 + H} className="head" />
              {shown.flatMap((c) =>
                keysOf(c).map((k) => {
                  const d = drag && drag.ch === c && sameTime(drag.t0, k.t) ? drag : null;
                  const on = picked && picked.id === id && picked.ch === c && sameTime(picked.t, k.t);
                  return <circle key={`${c}${k.t}`} data-testid="anim-graph-key" data-ch={c} data-t={k.t} className={on ? "on" : ""} cx={d ? X(d.f) : X(k.t * fps)} cy={d ? Y(d.v) : Y(k.v)} r={6} stroke={colorOf(c)} onPointerDown={startDrag(c, k)} />;
                }),
              )}
            </svg>
          </div>
          {picked?.ch && picked.id === id && keyAt(anim?.tracks[picked.id], picked.ch, picked.t) ? <KeyInspector scene={scene} run={run} refresh={refresh} picked={picked} /> : <p className="muted small ge-hint">{t("graph.hint")}</p>}
        </div>
      </div>
    </FloatingWindow>
  );
}
