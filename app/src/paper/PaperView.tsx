// The paper: a saved sheet drawn from the engine's display list on a Canvas2D, with pan and zoom, and an SVG overlay
// on top for what you can pick (the viewports, their frame and handles). The sheet is drawn into tiles cached per zoom
// step, so panning only copies pictures and zooming redraws only every √2; a changed display list starts over.
//
// Mouse: click a viewport to pick it (the inspector shows it), click the paper to pick the page; drag to pan (or
// middle-drag, or hold Space); scroll to zoom at the cursor (pinch on a trackpad; two-finger scroll pans).
// Double-click a viewport (or Enter) to go inside it: the mouse then moves the model in it (look.tsx, #628).
// Keys, with the paper focused: + and - zoom, 0 fits the page, arrows pan.

import { useEffect, useLayoutEffect, useRef, useState, type MutableRefObject } from "react";
import { drawItems, drawPage, IrCache, PAPER_FONT, type Ir } from "./draw";
import { scaleText, viewName, type ViewportItem } from "./pages";
import { fit, hitRect, panBy, tilesFor, toPaper, toScreen, zoomAt, zoomPercent, zoomStepUp, type PaperCam } from "./view";
import { LookBar, useLook } from "./look";
import { firstTool, isPerspective, ORBIT_PER_PX, type LookTool } from "./lookmoves";
import { buttonAction, loadPrefs, wheelGesture } from "../viewport/mouseprefs";
import { newWheelMemory, wheelKind } from "../viewport/wheel";
import { focusNext, useEditor, type EditorProps } from "./editor";
import { useLocale } from "../locale";

const TILE = 512;
/** the sheet tools' bar down the left: a fitted page starts clear of it */
const TOOLS_W = 56;
const fitBeside = (w: number, h: number, bw: number, bh: number) => {
  const c = fit(w, h, Math.max(1, bw - TOOLS_W), bh);
  return { ...c, ox: c.ox + TOOLS_W };
};
/** how far under its frame a viewport's caption and scale bar reach (mm) */
const CAPTION_MM = 10;
const MAX_TILES = 40;
/** most tiles drawn in one frame (the rest come on the next frames, so the view never stalls) */
const TILES_PER_FRAME = 6;

interface Props {
  ir: Ir | null;
  /** the sheet's paper, for the frame before its drawing arrives */
  paper: { w: number; h: number };
  viewports: ViewportItem[];
  picked: number | null;
  onPick: (viewport: number | null) => void;
  drawing: boolean;
  error: string;
  goInside: MutableRefObject<((viewport: number) => void) | null>;
  /** names the sheet for screen readers */
  title: string;
  /** the sheet editor (#9): the page, its items, the tool and what it sends */
  edit: Omit<EditorProps, "cam" | "size" | "viewports" | "picked" | "onPick">;
}

export function PaperView({ ir, paper, viewports, picked, onPick, drawing, error, goInside, title, edit }: Props) {
  const { t: tr } = useLocale();
  const host = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [cam, setCam] = useState<PaperCam | null>(null);
  const [hover, setHover] = useState<number | null>(null);
  const [panning, setPanning] = useState(false);
  const [space, setSpace] = useState(false);
  const camRef = useRef(cam);
  camRef.current = cam;
  const tiles = useRef(new Map<string, HTMLCanvasElement>());
  const cache = useRef(new IrCache());
  const frame = useRef(0);
  const [fontTick, setFontTick] = useState(0);

  // the box's size
  useLayoutEffect(() => {
    const el = host.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    setSize({ w: el.clientWidth, h: el.clientHeight });
    return () => ro.disconnect();
  }, []);

  // the paper's own font, then draw the text again
  useEffect(() => {
    let live = true;
    document.fonts?.load(`400 12px ${PAPER_FONT}`).then(() => document.fonts.load(`600 12px ${PAPER_FONT}`)).then(() => {
      if (!live) return;
      tiles.current.clear();
      setFontTick((t) => t + 1);
    }, () => {});
    return () => {
      live = false;
    };
  }, []);

  // a new page size or a new box: fit the page
  const pw = paper.w;
  const ph = paper.h;
  useEffect(() => {
    if (size.w > 0 && size.h > 0) setCam(fitBeside(pw, ph, size.w, size.h));
    // only when the page's size or the box changes (not on every redraw)
  }, [pw, ph, size.w > 0 && size.h > 0]); // eslint-disable-line react-hooks/exhaustive-deps

  // a new drawing: the cached tiles are stale
  useEffect(() => {
    tiles.current.clear();
    cache.current = new IrCache();
  }, [ir]);

  const look = useLook({ page: edit.page.id, viewports, run: edit.run, scene: edit.scene, ir });
  const { inside, picture, enter, leave } = look;
  const insideId = inside?.id ?? null;
  useEffect(() => {
    goInside.current = (id) => {
      const v = viewports.find((x) => x.id === id);
      if (!v) return;
      enter(v);
      host.current?.focus({ preventScroll: true });
    };
    return () => {
      goInside.current = null;
    };
  }, [goInside, viewports, enter]);

  // a sheet tool picked while inside: out again, and on with the tool
  useEffect(() => {
    if (edit.tool !== "select") leave();
  }, [edit.tool, leave]);

  // draw: the desk, the page's shadow, then the tiles of the page at this zoom step
  useEffect(() => {
    const cv = canvas.current;
    if (!cv || !cam || !size.w) return;
    const dpr = window.devicePixelRatio || 1;
    const draw = () => {
      frame.current = 0;
      const W = Math.round(size.w * dpr);
      const H = Math.round(size.h * dpr);
      if (cv.width !== W || cv.height !== H) {
        cv.width = W;
        cv.height = H;
      }
      const g = cv.getContext("2d");
      if (!g) return;
      g.setTransform(1, 0, 0, 1, 0, 0);
      g.clearRect(0, 0, W, H);
      g.setTransform(dpr, 0, 0, dpr, 0, 0);
      const [x0, y0] = toScreen(cam, [0, 0]);
      const pwPx = pw * cam.k;
      const phPx = ph * cam.k;
      g.save();
      g.shadowColor = "rgba(0,0,0,0.28)";
      g.shadowBlur = 14;
      g.shadowOffsetY = 3;
      g.fillStyle = ir?.bg ?? "#ffffff";
      g.fillRect(x0, y0, pwPx, phPx);
      g.restore();
      if (!ir) return;
      const kt = zoomStepUp(cam.k) * dpr;
      const need = tilesFor(cam, kt, size.w, size.h, ir.w, ir.h, TILE);
      let made = 0;
      let missing = false;
      cache.current.onImage = () => {
        tiles.current.clear();
        if (!frame.current) frame.current = requestAnimationFrame(draw);
      };
      for (const [tx, ty] of need) {
        const key = `${kt}:${tx}:${ty}`;
        let t = tiles.current.get(key);
        if (!t) {
          if (made >= TILES_PER_FRAME) {
            missing = true;
            continue;
          }
          t = document.createElement("canvas");
          t.width = TILE;
          t.height = TILE;
          const tg = t.getContext("2d");
          if (!tg) continue;
          tg.setTransform(kt, 0, 0, kt, -tx * TILE, -ty * TILE);
          drawPage(tg, ir, cache.current, kt);
          tiles.current.set(key, t);
          made++;
          // least recently made goes first
          while (tiles.current.size > MAX_TILES) tiles.current.delete(tiles.current.keys().next().value!);
        } else {
          // recently used: to the back of the queue
          tiles.current.delete(key);
          tiles.current.set(key, t);
        }
        // each tile's edges on whole device pixels, shared with its neighbours: no seams between tiles
        const [ax, ay] = toScreen(cam, [(tx * TILE) / kt, (ty * TILE) / kt]);
        const [bx, by] = toScreen(cam, [((tx + 1) * TILE) / kt, ((ty + 1) * TILE) / kt]);
        const snap = (v: number) => Math.round(v * dpr) / dpr;
        g.drawImage(t, snap(ax), snap(ay), snap(bx) - snap(ax), snap(by) - snap(ay));
      }
      // inside a viewport: the rest of the page fades back, and its drawing as it stands goes over the saved one
      const paperColor = ir.bg ?? "#ffffff";
      if (insideId != null) {
        g.save();
        g.globalAlpha = 0.6;
        g.fillStyle = paperColor;
        g.fillRect(x0, y0, pwPx, phPx);
        g.restore();
      }
      if (picture) {
        const [rx, ry, rw, rh] = picture.rect;
        g.save();
        g.translate(x0, y0);
        g.scale(cam.k, cam.k);
        g.fillStyle = paperColor;
        g.fillRect(rx, ry, rw, rh + CAPTION_MM);
        drawItems(g, picture.ir.items, picture.cache, cam.k);
        g.restore();
      }
      if (missing) frame.current = requestAnimationFrame(draw);
    };
    if (frame.current) cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(draw);
    return () => {
      if (frame.current) cancelAnimationFrame(frame.current);
      frame.current = 0;
    };
  }, [cam, ir, size, pw, ph, fontTick, picture, insideId]);

  // ---- pan and zoom -------------------------------------------------------------------------------------------------
  const drag = useRef<{ x: number; y: number; moved: boolean; button: number } | null>(null);
  const local = (e: { clientX: number; clientY: number }): [number, number] => {
    const r = host.current!.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  const rects = viewports.map((v) => v.rect_mm);
  const vpAt = (s: [number, number]) => {
    if (!cam) return null;
    const i = hitRect(rects, toPaper(cam, s));
    return i < 0 ? null : viewports[i].id;
  };
  const E = useEditor({ ...edit, cam, size, viewports, picked, onPick });
  const zoomBy = (f: number, at?: [number, number]) => setCam((c) => (c ? zoomAt(c, at ?? [size.w / 2, size.h / 2], f) : c));
  const fitPage = () => size.w && setCam(fitBeside(pw, ph, size.w, size.h));

  // ---- inside a viewport --------------------------------------------------------------------------------------------
  const lookDrag = useRef<{ x: number; y: number; tool: LookTool; at: [number, number] } | null>(null);
  const wheelMem = useRef(newWheelMemory());
  const overInside = (s: [number, number]) => !!cam && !!inside && hitRect([inside.rect_mm], toPaper(cam, s)) === 0;
  const prefs = () => loadPrefs((k) => localStorage.getItem(k));
  /** a drag of dx, dy screen pixels with `tool` */
  const lookBy = (tool: LookTool, dx: number, dy: number, at: [number, number]) => {
    if (!cam) return;
    if (tool === "orbit") look.move({ orbit: [-dx * ORBIT_PER_PX, dy * ORBIT_PER_PX] });
    else if (tool === "pan") look.move({ pan_mm: [dx / cam.k, dy / cam.k] });
    else look.move({ zoom: Math.exp(-dy * 0.01), at_mm: toPaper(cam, at) });
  };
  /** true when the press was for the model inside the viewport (or ended the visit) */
  const lookDown = (e: React.PointerEvent): boolean => {
    if (!inside || space) return false;
    const at = local(e);
    if (!overInside(at)) {
      if (e.button !== 0) return false;
      look.leave();
      return true;
    }
    const action = e.button === 0 ? (e.shiftKey ? "pan" : look.tool) : buttonAction(prefs(), e.button === 1 ? 1 : 2, e.shiftKey);
    if (action !== "none") lookDrag.current = { x: e.clientX, y: e.clientY, tool: action, at };
    return true;
  };
  /** true when the wheel moved the model; the page's own zoom and pan take the rest */
  const lookWheel = (e: WheelEvent, at: [number, number]): boolean => {
    if (!cam || !overInside(at)) return false;
    const p = prefs();
    const g = wheelGesture(e, wheelKind(e, p.device, performance.now(), wheelMem.current), p);
    if (!g) return true;
    if (g.type === "zoom") {
      // a view to scale keeps its scale unless you picked Zoom: the wheel zooms the page, as it does outside
      if (!isPerspective(look.look?.view) && look.tool !== "zoom") return false;
      look.move({ zoom: Math.exp(-g.amount), at_mm: toPaper(cam, at) });
    } else if (g.type === "orbit" && (look.tool === "orbit" || firstTool(look.look?.view) === "orbit")) lookBy("orbit", g.dx, g.dy, at);
    else look.move({ pan_mm: [-g.dx / cam.k, -g.dy / cam.k] });
    return true;
  };
  const lookKey = (e: React.KeyboardEvent): boolean => {
    if (!inside || !cam) return false;
    const k = e.key;
    if ((e.metaKey || e.ctrlKey) && k.toLowerCase() === "z" && !e.shiftKey && look.moved) {
      look.revert();
      return true;
    }
    if (e.metaKey || e.ctrlKey || e.altKey || k === " " || k === "0" || k === "Tab") return false;
    // (a button of the bar takes its own Enter)
    if (k === "Enter" && (e.target as Element).closest?.("button")) return false;
    const pick = ({ o: "orbit", h: "pan", z: "zoom" } as Record<string, LookTool>)[k.toLowerCase()];
    const dir = ({ ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] } as Record<string, [number, number]>)[k];
    if (k === "Escape" || k === "Enter") look.leave();
    else if (pick) look.setTool(pick);
    else if (k === "+" || k === "=") look.move({ zoom: 1.1 });
    else if (k === "-" || k === "_") look.move({ zoom: 1 / 1.1 });
    else if (dir && look.tool === "orbit" && !e.shiftKey) look.move({ orbit: [-dir[0] * 5, dir[1] * 5] });
    else if (dir) look.move({ pan_mm: [dir[0] * 2, dir[1] * 2] });
    // the sheet's tools wait until you are out
    return true;
  };

  useEffect(() => {
    const el = host.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const at = local(e);
      if (lookWheel(e, at)) return;
      // a pinch (ctrl) or a mouse wheel's notch zooms; a trackpad's two-finger scroll pans
      const notch = e.deltaMode !== 0 || (e.deltaX === 0 && Math.abs(e.deltaY) >= 50 && Number.isInteger(e.deltaY));
      if (e.ctrlKey || notch) setCam((c) => (c ? zoomAt(c, at, Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.0015))) : c));
      else setCam((c) => (c ? panBy(c, -e.deltaX, -e.deltaY) : c));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  });

  const selectTool = edit.tool === "select";
  const cursor = insideId != null && !space && !panning ? (look.tool === "zoom" ? "ns-resize" : "move") : panning ? "grabbing" : space ? "grab" : E.cursor ?? (hover != null ? "pointer" : "grab");
  const lookHint = () => {
    const what = tr(`paper.look.${look.tool}.hint`);
    const end = isPerspective(look.look?.view) ? tr("paper.look.hintPersp") : look.tool === "zoom" ? "" : tr("paper.look.hintScale").replace("{scale}", () => scaleText(look.look?.scale ?? 1));
    return [what, end, tr("paper.look.hintOut")].filter(Boolean).join(" · ");
  };
  const hint = space ? tr("paper.view.pan") : insideId != null ? lookHint() : !selectTool || E.busy ? E.hint : hover != null ? tr("paper.view.hoverVp") : E.hoverItem != null ? tr("paper.view.hoverItem") : tr("paper.view.hoverPaper");

  return (
    <div
      ref={host}
      className="paper-view"
      tabIndex={0}
      role="application"
      aria-roledescription={tr("paper.view.role")}
      aria-label={tr("paper.view.aria").replace("{title}", () => String(title))}
      style={{ cursor }}
      onPointerDown={(e) => {
        host.current?.focus({ preventScroll: true });
        (e.target as Element).setPointerCapture?.(e.pointerId);
        if (lookDown(e)) {
          e.preventDefault();
          return;
        }
        // the editor's tools first (a left press, not panning with Space)
        if (!space && E.down(e, local(e))) {
          // the paper keeps the keys (Enter, Escape, arrows), not the frame or item that was clicked
          e.preventDefault();
          return;
        }
        drag.current = { ...{ x: e.clientX, y: e.clientY }, moved: false, button: e.button };
        if (e.button === 1 || space) setPanning(true);
      }}
      onDoubleClick={(e) => {
        if (insideId != null || E.dbl(e, local(e)) || !selectTool) return;
        const v = viewports.find((x) => x.id === vpAt(local(e)));
        if (v) {
          onPick(v.id);
          look.enter(v);
        }
      }}
      onContextMenu={(e) => insideId != null && e.preventDefault()}
      onPointerMove={(e) => {
        const ld = lookDrag.current;
        if (ld) {
          lookBy(ld.tool, e.clientX - ld.x, e.clientY - ld.y, ld.at);
          ld.x = e.clientX;
          ld.y = e.clientY;
          return;
        }
        if (insideId != null && !drag.current) return;
        const d = drag.current;
        if (!d && !space && E.move(e, local(e))) {
          setHover(selectTool ? vpAt(local(e)) : null);
          return;
        }
        if (d) {
          const dx = e.clientX - d.x;
          const dy = e.clientY - d.y;
          if (!d.moved && Math.hypot(dx, dy) > 3) {
            d.moved = true;
            setPanning(true);
          }
          if (d.moved) {
            setCam((c) => (c ? panBy(c, dx, dy) : c));
            d.x = e.clientX;
            d.y = e.clientY;
          }
          return;
        }
        setHover(vpAt(local(e)));
      }}
      onPointerCancel={() => {
        lookDrag.current = null;
      }}
      onPointerUp={(e) => {
        if (lookDrag.current) {
          lookDrag.current = null;
          return;
        }
        if (insideId != null && !drag.current) return;
        if (!drag.current && E.up(e, local(e))) return;
        const d = drag.current;
        drag.current = null;
        setPanning(false);
        if (d && !d.moved && d.button === 0 && !space) onPick(vpAt(local(e)));
      }}
      onPointerLeave={() => setHover(null)}
      onKeyDown={(e) => {
        const step = 60;
        const k = e.key;
        let used = true;
        if (lookKey(e)) {
          e.preventDefault();
          e.stopPropagation();
          return;
        }
        if (k !== " " && insideId == null && E.key(e)) {
          e.preventDefault();
          e.stopPropagation();
          return;
        }
        if (k === "+" || k === "=") zoomBy(1.25);
        else if (k === "-" || k === "_") zoomBy(0.8);
        else if (k === "0") fitPage();
        else if (k === "ArrowLeft") setCam((c) => (c ? panBy(c, step, 0) : c));
        else if (k === "ArrowRight") setCam((c) => (c ? panBy(c, -step, 0) : c));
        else if (k === "ArrowUp") setCam((c) => (c ? panBy(c, 0, step) : c));
        else if (k === "ArrowDown") setCam((c) => (c ? panBy(c, 0, -step) : c));
        else if (k === "Enter" && picked != null && selectTool && insideId == null) goInside.current?.(picked);
        else if (k === " ") setSpace(true);
        else if (k === "Escape" && picked != null) onPick(null);
        else used = false;
        if (used) {
          e.preventDefault();
          e.stopPropagation();
        }
      }}
      onKeyUp={(e) => e.key === " " && setSpace(false)}
      onBlur={() => setSpace(false)}
    >
      <canvas ref={canvas} className="paper-canvas" aria-hidden="true" />
      {cam && (
        <svg className={`paper-overlay tool-${edit.tool}`} width={size.w} height={size.h} aria-label={tr("paper.view.overlayAria")}>
          {/* the page's edge */}
          <rect className="paper-edge" x={cam.ox} y={cam.oy} width={pw * cam.k} height={ph * cam.k} />
          {viewports.map((v) => {
            const [x, y] = toScreen(cam, [v.rect_mm[0], v.rect_mm[1]]);
            const w = v.rect_mm[2] * cam.k;
            const h = v.rect_mm[3] * cam.k;
            const on = v.id === picked;
            const name = `${v.label || viewName(v, tr)}, ${scaleText(v.scale)}${(v.opacity ?? 1) < 1 ? tr("paper.view.opacityNote").replace("{pct}", () => String(String(Math.round((v.opacity ?? 1) * 100)))) : ""}`;
            return (
              <g key={v.id} className={`vp ${on ? "on" : ""} ${hover === v.id ? "hover" : ""} ${insideId === v.id ? "inside" : ""}`} data-viewport={v.id}>
                <rect
                  className="vp-frame"
                  x={x}
                  y={y}
                  width={w}
                  height={h}
                  role="button"
                  tabIndex={0}
                  data-focus=""
                  aria-pressed={on}
                  aria-label={`${tr("paper.view.vpAria").replace("{name}", () => String(name))}${on ? tr("paper.view.vpOn") : ""}`}
                  onFocus={() => setHover(v.id)}
                  onBlur={() => setHover(null)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      e.stopPropagation();
                      if (on && e.key === "Enter" && selectTool) goInside.current?.(v.id);
                      else onPick(on ? null : v.id);
                    } else if (!on && e.key.startsWith("Arrow")) {
                      e.preventDefault();
                      e.stopPropagation();
                      focusNext(e.currentTarget, e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : -1);
                    }
                  }}
                >
                  <title>{tr("paper.view.vpTip").replace("{name}", () => String(name))}</title>
                </rect>
                {on &&
                  !selectTool &&
                  [
                    [x, y],
                    [x + w / 2, y],
                    [x + w, y],
                    [x + w, y + h / 2],
                    [x + w, y + h],
                    [x + w / 2, y + h],
                    [x, y + h],
                    [x, y + h / 2],
                  ].map(([hx, hy], i) => <rect key={i} className="vp-handle" x={hx - 4} y={hy - 4} width={8} height={8} aria-hidden="true" />)}
                {on && insideId !== v.id && (
                  <text className="vp-tag" x={x + 6} y={Math.max(14, y - 6)} aria-hidden="true">
                    {name}
                  </text>
                )}
              </g>
            );
          })}
          {insideId == null && E.overlay}
        </svg>
      )}
      {insideId == null && E.html}
      {cam && inside && <LookBar L={look} at={toScreen(cam, [inside.rect_mm[0], inside.rect_mm[1]])} />}
      <div className="paper-bar" role="toolbar" aria-label={tr("paper.view.barAria")} onPointerDown={(e) => e.stopPropagation()}>
        <button title={tr("paper.view.zoomOut.tip")} aria-label={tr("paper.view.zoomOut")} onClick={() => zoomBy(0.8)}>
          −
        </button>
        <span className="paper-zoom" aria-live="polite" title={tr("paper.view.zoomPct.tip")}>
          {cam ? `${zoomPercent(cam.k)}%` : ""}
        </span>
        <button title={tr("paper.view.zoomIn.tip")} aria-label={tr("paper.view.zoomIn")} onClick={() => zoomBy(1.25)}>
          +
        </button>
        <button title={tr("paper.view.fit.tip")} onClick={fitPage}>
          {tr("paper.view.fit")}
        </button>
        <span className="paper-hint" role="status" aria-live="polite">
          {hint}
        </span>
      </div>
      {(drawing || error || look.error || ir?.truncated) && (
        <div className={`paper-status ${error || look.error ? "bad" : ""}`} role="status">
          {error || look.error ? error || look.error : drawing && !ir ? tr("paper.view.drawing") : drawing ? tr("paper.view.updating") : tr("paper.view.truncated")}
        </div>
      )}
    </div>
  );
}
