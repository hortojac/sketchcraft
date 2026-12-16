// The Time slider (#412): across the bottom of the view in the Animate workspace, the way Maya has it. A ruler of
// frames (a label every 12) with a red mark at each key of what is picked and a playhead to drag; under it the
// range (Start, the playback range as a bar to drag, End), and at the right the playback controls, the frame rate,
// Loop and Auto key. The animation state lives in animstore.ts, the playing in animdriver.tsx; this only draws them.

import { frameTicks } from "./animkey";
export { frameTicks };
import { useMemo, useRef, useState } from "react";
import type { Reply, Scene } from "./engine";
import { useLocale } from "./locale";
import type { Sel } from "./selection";
import { CAMERA, cameraKeyed, keyTimes, neighbourKey, toFrame } from "./anim";
import { animActions, setAnim, useAnim } from "./animstore";
import { playRange } from "./animdriver";

type Run = (cmd: Record<string, unknown>) => Promise<Reply>;

/** the frames the Time slider spans: what was set, else from 0 to at least the playback end, the last key and 96 */
export function viewFrames(scene: Scene, start: number | null, end: number | null): [number, number] {
  const fps = scene.anim?.fps ?? 24;
  const [, re] = playRange(scene.anim, start, end);
  let last = 0;
  for (const tr of Object.values(scene.anim?.tracks ?? {})) for (const t of keyTimes(tr)) last = Math.max(last, t);
  const s = start ?? 0;
  return [s, Math.max(end ?? Math.max(96, Math.ceil(re * fps - 1e-6), Math.ceil(last * fps - 1e-6)), s + 1)];
}


const Icon = ({ d }: { d: string[] }) => (
  <svg viewBox="0 0 14 14" aria-hidden="true">
    {d.map((p) => (
      <path key={p} d={p} />
    ))}
  </svg>
);

export function TimeSlider({ scene, sel, run, onToast }: { scene: Scene; sel: Sel; run: Run; onToast: (t: string, bad?: boolean) => void }) {
  const { t } = useLocale();
  const a = useAnim();
  const anim = scene.anim ?? null;
  const fps = anim?.fps ?? 24;
  const [vs, ve] = viewFrames(scene, a.viewStart, a.viewEnd);
  const span = ve - vs;
  const [rs, re] = playRange(anim, a.viewStart, a.viewEnd);
  const pbs = toFrame(rs, fps);
  const pbe = toFrame(re, fps);
  const frame = toFrame(a.time, fps);
  const lane = useRef<HTMLDivElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const pct = (f: number) => `${Math.min(100, Math.max(0, ((f - vs) / span) * 100))}%`;
  const picks = [...sel.groups, ...sel.instances].map(String);
  const withKeys = picks.filter((id) => anim?.tracks[id]);
  const trackIds = withKeys.length ? withKeys : Object.keys(anim?.tracks ?? {});
  const marks = useMemo(() => {
    const out = new Set<number>();
    for (const id of picks) for (const k of keyTimes(anim?.tracks[id])) out.add(toFrame(k, fps));
    return [...out];
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [anim, picks.join(","), fps]);
  const camMarks = useMemo(() => keyTimes(anim?.tracks[CAMERA]).map((k) => toFrame(k, fps)), [anim, fps]);
  const { step, label } = frameTicks(span);
  const ticks = useMemo(() => {
    const out: number[] = [];
    for (let f = Math.ceil(vs / step) * step; f <= ve; f += step) out.push(f);
    return out;
  }, [vs, ve, step]);

  const at = (clientX: number) => {
    const r = lane.current?.getBoundingClientRect();
    if (!r) return a.time;
    return (vs + Math.min(1, Math.max(0, (clientX - r.left) / Math.max(1, r.width))) * span) / fps;
  };
  const go = (f: number) => animActions.goto(Math.max(0, f) / fps);

  // the playback range as a bar: drag it, or either end (committed when you let go)
  const [drag, setDrag] = useState<{ s: number; e: number } | null>(null);
  const shownS = drag?.s ?? pbs;
  const shownE = drag?.e ?? pbe;
  const setRange = (s: number, e: number) => void run({ cmd: "anim_range", start: Math.max(0, s) / fps, end: Math.max(s + 1, e) / fps });
  const startDrag = (mode: "all" | "s" | "e") => (ev: React.PointerEvent) => {
    ev.preventDefault();
    ev.stopPropagation();
    const el = ev.currentTarget as HTMLElement;
    el.setPointerCapture(ev.pointerId);
    const w = bar.current?.getBoundingClientRect().width ?? 1;
    const x0 = ev.clientX;
    const [s0, e0] = [pbs, pbe];
    let cur = { s: s0, e: e0 };
    const move = (m: PointerEvent) => {
      const d = Math.round(((m.clientX - x0) / w) * span);
      cur = mode === "all" ? { s: Math.max(0, s0 + d), e: Math.max(0, s0 + d) + (e0 - s0) } : mode === "s" ? { s: Math.min(Math.max(0, s0 + d), e0 - 1), e: e0 } : { s: s0, e: Math.max(e0 + d, s0 + 1) };
      setDrag(cur);
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      setDrag(null);
      if (cur.s !== s0 || cur.e !== e0) setRange(cur.s, cur.e);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };

  const num = (label: string, value: number, set: (n: number) => void, testid: string, title?: string) => (
    <input
      key={`${testid}${value}`}
      className="ts-num"
      data-testid={testid}
      aria-label={label}
      title={title ?? label}
      type="number"
      step={1}
      defaultValue={value}
      onKeyDown={(e) => (e.stopPropagation(), e.key === "Enter" && (e.target as HTMLInputElement).blur())}
      onBlur={(e) => e.target.value.trim() !== "" && Number.isFinite(Number(e.target.value)) && Number(e.target.value) !== value && set(Math.round(Number(e.target.value)))}
    />
  );
  const key = (dir: 1 | -1) => {
    const n = neighbourKey(anim, trackIds, a.time, dir);
    if (n != null) animActions.goto(n);
    else onToast(t(dir > 0 ? "anim.noNextKey" : "anim.noPrevKey"));
  };
  const play = (reverse: boolean) => setAnim(a.playing && a.reverse === reverse ? { playing: false } : { playing: true, reverse });

  return (
    <section className="time-slider" data-testid="time-slider" aria-label={t("anim.timeSlider")}>
      <div className="ts-slider">
        <div className="ts-lane" ref={lane} data-testid="ts-lane" title={t("anim.scrub")} onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); animActions.goto(at(e.clientX)); }} onPointerMove={(e) => e.buttons & 1 && animActions.goto(at(e.clientX))}>
          {ticks.map((f) => (
            <i key={f} className={`ts-tick${f % label === 0 ? " maj" : f % 12 === 0 ? " mid" : ""}`} style={{ left: pct(f) }}>
              {f % label === 0 && <b>{f}</b>}
            </i>
          ))}
          {marks.filter((f) => f >= vs && f <= ve).map((f) => (
            <i key={`k${f}`} className="ts-key" data-testid="ts-key" data-frame={f} style={{ left: pct(f) }} />
          ))}
          {camMarks.filter((f) => f >= vs && f <= ve).map((f) => (
            <i key={`c${f}`} className="ts-key cam" data-testid="ts-camkey" data-frame={f} style={{ left: pct(f) }} />
          ))}
          <i className="ts-head" data-testid="ts-playhead" style={{ left: pct(Math.min(Math.max(a.time * fps, vs), ve)) }}>
            <b>{frame}</b>
          </i>
        </div>
        <input
          key={`cf${frame}`}
          className="ts-cur"
          data-testid="ts-frame"
          aria-label={t("anim.currentFrame")}
          type="number"
          defaultValue={frame}
          onKeyDown={(e) => (e.stopPropagation(), e.key === "Enter" && (e.target as HTMLInputElement).blur())}
          onBlur={(e) => e.target.value.trim() !== "" && Number.isFinite(Number(e.target.value)) && go(Math.round(Number(e.target.value)))}
        />
      </div>
      <div className="ts-range">
        <span className="ts-lab">{t("anim.start")}</span>
        {num(t("anim.start"), vs, (n) => setAnim({ viewStart: Math.max(0, Math.min(n, ve - 1)) }), "ts-start", t("anim.sliderStart"))}
        {num(t("anim.playStart"), shownS, (n) => setRange(Math.max(0, n), Math.max(pbe, n + 1)), "ts-pbstart")}
        <div className="ts-bar" ref={bar} data-testid="ts-bar">
          <span className="ts-span" data-testid="ts-span" style={{ left: pct(shownS), right: `calc(100% - ${pct(shownE)})` }} onPointerDown={startDrag("all")} title={t("anim.rangeDrag")}>
            <em className="grip l" onPointerDown={startDrag("s")} />
            <em>{shownS}</em>
            <em>{t("anim.playbackRange")}</em>
            <em>{shownE}</em>
            <em className="grip r" onPointerDown={startDrag("e")} />
          </span>
        </div>
        {num(t("anim.playEnd"), shownE, (n) => setRange(Math.min(pbs, n - 1), Math.max(n, 1)), "ts-pbend")}
        {num(t("anim.end"), ve, (n) => setAnim({ viewEnd: Math.max(n, vs + 1) }), "ts-end", t("anim.sliderEnd"))}
        <span className="ts-lab">{t("anim.end")}</span>
        <div className="ts-pb" role="group" aria-label={t("anim.playback")}>
          <button data-testid="anim-first" title={t("anim.toStart")} aria-label={t("anim.toStart")} onClick={() => animActions.goto(rs)}>
            <Icon d={["M2 2h2v10H2zM12 2v10L5 7z"]} />
          </button>
          <button data-testid="anim-prev-key" title={t("anim.prevKey")} aria-label={t("anim.prevKey")} onClick={() => key(-1)}>
            <Icon d={["M3 2h1.6v10H3zM12 2v10L6 7z"]} />
          </button>
          <button data-testid="anim-play-back" className={a.playing && a.reverse ? "on" : ""} aria-pressed={a.playing && a.reverse} title={t("anim.playBack")} aria-label={t("anim.playBack")} onClick={() => play(true)}>
            <Icon d={["M11 2v10L3 7z"]} />
          </button>
          <button data-testid="anim-play" className={a.playing && !a.reverse ? "on" : ""} aria-pressed={a.playing && !a.reverse} title={a.playing && !a.reverse ? t("timeline.pause") : t("timeline.play")} aria-label={a.playing && !a.reverse ? t("timeline.pause") : t("timeline.play")} onClick={() => play(false)}>
            {a.playing && !a.reverse ? <Icon d={["M3 2h3v10H3zM8 2h3v10H8z"]} /> : <Icon d={["M3 2v10l8-5z"]} />}
          </button>
          <button data-testid="anim-next-key" title={t("anim.nextKey")} aria-label={t("anim.nextKey")} onClick={() => key(1)}>
            <Icon d={["M2 2v10l6-5zM9.4 2H11v10H9.4z"]} />
          </button>
          <button data-testid="anim-last" title={t("anim.toEnd")} aria-label={t("anim.toEnd")} onClick={() => animActions.goto(re)}>
            <Icon d={["M2 2v10l7-5zM10 2h2v10h-2z"]} />
          </button>
          <button data-testid="anim-stop" title={t("anim.stop")} aria-label={t("anim.stop")} onClick={() => animActions.stop()}>
            <Icon d={["M3 3h8v8H3z"]} />
          </button>
        </div>
        <span className="ts-lab">{t("anim.fps")}</span>
        <input
          key={`fps${fps}`}
          className="ts-num"
          data-testid="anim-fps"
          aria-label={t("anim.fps")}
          type="number"
          min={1}
          max={120}
          defaultValue={fps}
          onKeyDown={(e) => (e.stopPropagation(), e.key === "Enter" && (e.target as HTMLInputElement).blur())}
          onBlur={(e) => Number(e.target.value) >= 1 && Number(e.target.value) <= 120 && Number(e.target.value) !== fps && void run({ cmd: "anim_range", fps: Number(e.target.value) })}
        />
        <button type="button" role="switch" aria-checked={a.loop} data-testid="anim-loop" className={`ts-tog${a.loop ? " on" : ""}`} onClick={() => setAnim({ loop: !a.loop })}>
          <i />
          {t("anim.loop")}
        </button>
        <button type="button" role="switch" aria-checked={a.autoKey} data-testid="anim-autokey" className={`ts-tog red${a.autoKey ? " on" : ""}`} title={t("anim.autoKeyTip")} onClick={() => setAnim({ autoKey: !a.autoKey })}>
          <i />
          {t("anim.autoKey")}
        </button>
        <button type="button" className="ts-keycam" data-testid="ts-keycam" title={t("anim.keyCamera.tip")} onClick={() => animActions.keyCamera()}>
          {t("key.camera")}
        </button>
        {cameraKeyed(anim) && (
          <button type="button" role="switch" aria-checked={a.camView} data-testid="anim-camview" className={`ts-tog${a.camView ? " on" : ""}`} title={t("anim.camViewTip")} onClick={() => setAnim({ camView: !a.camView })}>
            <i />
            {t("anim.camView")}
          </button>
        )}
      </div>
    </section>
  );
}
