// Tool sets and side panels you can pull out, dock and lock (#627). Each has a grip: drag it to float the thing or dock
// it at an edge of the model (the edges light up), or click it for the same as a menu. A docked set gets a strip of its
// own beside the model, never over it. Kept per layout and workspace; Window › Reset arrangement puts it all back.
// A desktop pointer only: phones and tablets keep their layout. The sums are in arrange.ts.

import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type CSSProperties, type ReactNode } from "react";
import { ContextMenu, type MenuItem } from "./contextmenu";
import { useLocale } from "./locale";
import { ToolButtons } from "./toolbar";
import { cleanStore, columns, docked, EDGES, MAIN, moved, NOWHERE, reachable, sideways, slot, target, type Arrangement, type Edge, type PanelId, type Place, type Rect, type ToolSet, type Unit } from "./arrange";

const KEY = "sketchcraft.arrange";
/** a fine pointer, and a window with room for it */
const DESKTOP = "(pointer: fine) and (min-width: 800px)";

const media = () => (typeof matchMedia === "function" ? matchMedia(DESKTOP) : null);
export const useDesktop = () =>
  useSyncExternalStore(
    (f) => {
      const m = media();
      m?.addEventListener("change", f);
      return () => m?.removeEventListener("change", f);
    },
    () => !!media()?.matches,
  );

export interface Arranger {
  a: Arrangement;
  locked: boolean;
  put: (u: Unit, to: Place | null) => void;
  lock: (on: boolean) => void;
  /** this layout and workspace back to how it comes */
  reset: () => void;
}

/** The arrangement of one layout and workspace (`on` false: never moved, and not movable). */
export function useArrangement(key: string, on: boolean): Arranger {
  const [store, setStore] = useState(() => {
    try {
      return cleanStore(JSON.parse(localStorage.getItem(KEY) ?? "null"));
    } catch {
      return cleanStore(null);
    }
  });
  const save = (f: (s: typeof store) => typeof store) =>
    setStore((s) => {
      const n = f(s);
      try {
        localStorage.setItem(KEY, JSON.stringify(n));
      } catch {
        /* private window: for this session */
      }
      return n;
    });
  return {
    a: (on && store.at[key]) || NOWHERE,
    locked: store.locked,
    put: (u, to) => save((s) => ({ ...s, at: { ...s.at, [key]: moved(s.at[key] ?? NOWHERE, u, to) } })),
    lock: (locked) => save((s) => ({ ...s, locked })),
    reset: () => save((s) => ({ ...s, at: Object.fromEntries(Object.entries(s.at).filter(([k]) => k !== key)) })),
  };
}

// ---- dragging: one thing at a time, shown by ArrangeLayer -------------------------------------------------------------

type Drag = { unit: Unit; label: string; x: number; y: number; w: number; h: number; dx: number; dy: number; to: "home" | Edge | "float"; tools?: string[] };
type MenuAt = { unit: Unit; x: number; y: number; moved: boolean };
let state: { drag: Drag | null; menu: MenuAt | null } = { drag: null, menu: null };
const subs = new Set<() => void>();
const set = (p: Partial<typeof state>) => {
  state = { ...state, ...p };
  subs.forEach((f) => f());
};
const useDrag = () =>
  useSyncExternalStore(
    (f) => (subs.add(f), () => void subs.delete(f)),
    () => state,
  );

const rectOf = (q: string): Rect | null => {
  const r = document.querySelector(q)?.getBoundingClientRect();
  return r && r.width > 0 ? r : null;
};
/** the model, with the docks round it */
const area = (): Rect => {
  const rs = [...document.querySelectorAll(".app > .stage, .app > .tool-dock")].map((e) => e.getBoundingClientRect()).filter((r) => r.width > 0 && r.height > 0);
  return { left: Math.min(...rs.map((r) => r.left)), top: Math.min(...rs.map((r) => r.top)), right: Math.max(...rs.map((r) => r.right)), bottom: Math.max(...rs.map((r) => r.bottom)) };
};
const edgesFor = (u: Unit): Edge[] => (u.kind === "panel" ? ["left", "right"] : EDGES);

/**
 * The handle of a tool set or a panel: drag it, or click it (or press Enter on it) for a menu. `of` finds the thing it
 * moves, from the handle; `docks` false: it can only float (the Web layout has no edges to dock at).
 */
export function Grip({ unit, label, arr, of, className = "", tools, isMoved = false, docks = true }: { unit: Unit; label: string; arr: Arranger; of: string; className?: string; tools?: string[]; isMoved?: boolean; docks?: boolean }) {
  const { t } = useLocale();
  // a drag ends with a click on the handle: that one isn't for the menu
  const dragged = useRef(false);
  if (arr.locked) return null;
  const down = (e: React.PointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    const el = e.currentTarget;
    const box = el.closest(of)?.getBoundingClientRect();
    if (!box) return;
    dragged.current = false;
    el.setPointerCapture(e.pointerId);
    const [x0, y0] = [e.clientX, e.clientY];
    // a panel is carried by its top, however tall it is; a long bar near where it was taken hold of
    const size = unit.kind === "panel" ? { w: Math.min(box.width, 320), h: Math.min(box.height, 520) } : { w: box.width, h: box.height };
    const [dx, dy] = [Math.min(x0 - box.left, size.w), Math.min(y0 - box.top, size.h)];
    const move = (m: PointerEvent) => {
      if (!state.drag && Math.hypot(m.clientX - x0, m.clientY - y0) < 5) return;
      dragged.current = true;
      const home = unit.kind === "set" && unit.id !== MAIN ? rectOf(".stage > .toolbar") : null;
      const to = target(m.clientX, m.clientY, area(), docks ? edgesFor(unit) : [], home);
      set({ menu: null, drag: { unit, label, tools, x: m.clientX, y: m.clientY, ...size, dx, dy, to } });
    };
    const end = (drop: boolean) => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", cancel);
      window.removeEventListener("keydown", key, true);
      const d = state.drag;
      set({ drag: null });
      if (!d || !drop) return;
      if (d.to === "home") return arr.put(unit, null);
      if (d.to === "float") {
        // floating, a wide bar becomes a palette: keep it under the pointer
        const wide = unit.kind === "set" ? { dx: Math.min(d.dx, 40), dy: Math.min(d.dy, 12) } : d;
        return arr.put(unit, { at: "float", ...reachable(d.x - wide.dx, d.y - wide.dy, window.innerWidth, window.innerHeight), ...(unit.kind === "panel" ? { w: d.w, h: d.h } : {}) });
      }
      const there = [...document.querySelectorAll<HTMLElement>(`.tool-dock[data-edge="${d.to}"] > .tool-set`)].filter((s) => s.dataset.set !== unit.id).map((s) => s.getBoundingClientRect());
      arr.put(unit, { at: d.to, n: slot(d.x, d.y, d.to, there.map((r) => ({ x: r.left + r.width / 2, y: r.top + r.height / 2 }))) });
    };
    const up = () => end(true);
    const cancel = () => end(false);
    const key = (k: KeyboardEvent) => {
      if (k.key !== "Escape") return;
      k.preventDefault();
      k.stopImmediatePropagation();
      end(false);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", cancel);
    window.addEventListener("keydown", key, true);
  };
  const open = (x: number, y: number) => set({ menu: { unit, x, y, moved: isMoved } });
  const name = t("arrange.grip").replace("{name}", () => label);
  return (
    <button
      type="button"
      className={`arr-grip ${className}`}
      data-grip={unit.kind === "set" ? unit.id : `panel-${unit.id}`}
      aria-label={name}
      aria-haspopup="menu"
      title={name}
      onPointerDown={down}
      onClick={(e) => {
        e.stopPropagation();
        if (dragged.current) return void (dragged.current = false);
        const r = e.currentTarget.getBoundingClientRect();
        open(r.left, r.bottom + 4);
      }}
      onContextMenu={(e) => (e.preventDefault(), e.stopPropagation(), open(e.clientX, e.clientY))}
    />
  );
}

/** What a tool set is called: its first tool, or the bar, or the plugins. */
export const useSetName = () => {
  const { t } = useLocale();
  return (id: string) => (id === MAIN ? t("arrange.bar") : id === "plugins" ? t("arrange.plugins") : t("arrange.set").replace("{tool}", () => t(`tool.${id}`).split(/[:(]/)[0].trim()));
};

export interface SetLook {
  tool: string;
  choose: (id: string) => void;
  iconStyle: "default" | "workshop";
  /** the paint colour, beside the Paint tool */
  chip: ReactNode;
}

function SetBody({ s, look, cols }: { s: ToolSet & { groups?: string[][] }; look: SetLook; cols: number }) {
  return <ToolButtons groups={s.groups ?? [s.tools]} tool={look.tool} choose={look.choose} iconStyle={look.iconStyle} cols={cols} chip={look.chip} />;
}

const BUTTON = 35;

/** The strips beside the model that hold docked tool sets (none is drawn where nothing is docked). */
export function ToolDocks({ sets, arr, look }: { sets: (ToolSet & { groups?: string[][] })[]; arr: Arranger; look: SetLook }) {
  return (
    <>
      {EDGES.map((edge) => {
        const here = docked(sets, edge);
        return here.length > 0 && <Dock key={edge} edge={edge} sets={here} arr={arr} look={look} />;
      })}
    </>
  );
}

function Dock({ edge, sets, arr, look }: { edge: Edge; sets: (ToolSet & { groups?: string[][] })[]; arr: Arranger; look: SetLook }) {
  const name = useSetName();
  const { t } = useLocale();
  const box = useRef<HTMLDivElement>(null);
  const [tall, setTall] = useState(Infinity);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || sideways(edge)) return;
    const measure = () => setTall(el.clientHeight);
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    measure();
    return () => ro.disconnect();
  }, [edge]);
  const cols = sideways(edge) ? 0 : columns(sets.flatMap((s) => s.groups ?? [s.tools]), tall - 20 * sets.length, BUTTON, 14);
  return (
    <div className="tool-dock" data-edge={edge} ref={box} role="group" aria-label={t(`arrange.${edge}`)}>
      {sets.map((s) => (
        <div key={s.id} className="tool-set" data-set={s.id}>
          <Grip unit={{ kind: "set", id: s.id }} label={name(s.id)} arr={arr} of=".tool-set" className="bar" tools={s.tools} isMoved />
          <SetBody s={s} look={look} cols={cols} />
        </div>
      ))}
    </div>
  );
}

/** Tool sets floating over everything, each in a small palette of its own. */
export function FloatingSets({ sets, arr, look, docks = true }: { sets: (ToolSet & { groups?: string[][] })[]; arr: Arranger; look: SetLook; docks?: boolean }) {
  const name = useSetName();
  return (
    <>
      {sets.map((s) => {
        if (s.place.at !== "float") return null;
        const at = reachable(s.place.x, s.place.y, window.innerWidth, window.innerHeight);
        const n = (s.groups ?? [s.tools]).flat().length;
        return (
          <div key={s.id} className="tool-set float" data-set={s.id} role="group" aria-label={name(s.id)} style={{ left: at.x, top: at.y }}>
            <Grip unit={{ kind: "set", id: s.id }} label={name(s.id)} arr={arr} of=".tool-set" className="bar" tools={s.tools} isMoved docks={docks} />
            <SetBody s={s} look={look} cols={s.id === MAIN ? 3 : n > 4 ? Math.ceil(n / 2) > 6 ? 4 : Math.ceil(n / 2) : n} />
          </div>
        );
      })}
    </>
  );
}

/** A side panel's handle: along its top edge, seen when the pointer is on the panel; a title bar while it floats. */
export function PanelHandle({ id, home, label, arr }: { id: PanelId; home: Edge; label: string; arr: Arranger }) {
  const { t } = useLocale();
  const place = arr.a.panels[id];
  const unit: Unit = { kind: "panel", id, home };
  if (place?.at !== "float")
    return (
      <div className="panel-grip">
        <Grip unit={unit} label={label} arr={arr} of=".panel" isMoved={!!place} />
      </div>
    );
  const size = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const el = e.currentTarget;
    const r = el.closest(".panel")!.getBoundingClientRect();
    el.setPointerCapture(e.pointerId);
    const [x0, y0] = [e.clientX, e.clientY];
    const move = (m: PointerEvent) => arr.put(unit, { ...place, w: Math.round(Math.max(200, Math.min(r.width + m.clientX - x0, window.innerWidth * 0.6))), h: Math.round(Math.max(160, Math.min(r.height + m.clientY - y0, window.innerHeight - 20))) });
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };
  return (
    <>
      <div className="panel-bar">
        <Grip unit={unit} label={label} arr={arr} of=".panel" className="bar" isMoved />
        <b>{label}</b>
        <button type="button" className="panel-dock-btn" aria-label={t("arrange.back")} title={t("arrange.back")} onClick={() => arr.put(unit, null)}>
          ×
        </button>
      </div>
      <div className="panel-size" aria-hidden="true" onPointerDown={size} />
    </>
  );
}

/** A floating panel's place, as its style (undefined while it is docked). */
export function panelStyle(a: Arrangement, id: PanelId): CSSProperties | undefined {
  const p = a.panels[id];
  if (p?.at !== "float") return undefined;
  const at = reachable(p.x, p.y, window.innerWidth, window.innerHeight);
  return { left: at.x, top: at.y, width: p.w ?? 280, height: Math.min(p.h ?? 480, window.innerHeight - 20) };
}

/** What shows while something is dragged (its outline, and the edges it can go to), and the handles' menu. */
export function ArrangeLayer({ arr, look, docks }: { arr: Arranger; look: SetLook; docks: boolean }) {
  const { t } = useLocale();
  const { drag, menu } = useDrag();
  useEffect(() => () => set({ drag: null, menu: null }), []);
  if (menu) {
    const { unit } = menu;
    const now = unit.kind === "set" ? arr.a.sets[unit.id] : (arr.a.panels[unit.id] ?? null);
    const item = (id: string, run: () => void, on?: boolean, off = false): MenuItem => ({ label: id, labelId: id, run, checked: on, disabled: off });
    const items: MenuItem[] = [
      item("arrange.float", () => {
        const r = document.querySelector(unit.kind === "panel" ? `.panel.${unit.id}` : `[data-grip="${CSS.escape(unit.id)}"]`)?.getBoundingClientRect();
        const s = area();
        // clear of a tool bar that runs down the side
        const bar = rectOf(".stage > .toolbar");
        const from = bar && bar.bottom - bar.top > bar.right - bar.left ? bar.right + 16 : s.left + 24;
        const [x, y] = unit.kind === "panel" ? [unit.home === "left" ? s.left + 24 : s.right - 320, s.top + 60] : [Math.min(Math.max(r?.left ?? 0, from), s.right - 260), Math.min(Math.max((r?.top ?? 0) - 90, s.top + 100), s.bottom - 160)];
        arr.put(unit, { at: "float", ...reachable(x, y, window.innerWidth, window.innerHeight), ...(unit.kind === "panel" ? { w: 290, h: Math.min(520, window.innerHeight - 160) } : {}) });
      }, now?.at === "float"),
      ...(docks ? edgesFor(unit).map((e) => item(`arrange.${e}`, () => arr.put(unit, { at: e, n: 99 }), now?.at === e || (unit.kind === "panel" && !now && unit.home === e))) : []),
      item("arrange.back", () => arr.put(unit, null), undefined, !menu.moved),
      item("arrange.lock", () => arr.lock(true)),
      item("arrange.reset", arr.reset),
    ];
    return <div className="arr-menu"><ContextMenu x={menu.x} y={menu.y} items={items} close={() => set({ menu: null })} /></div>;
  }
  if (!drag) return null;
  const s = area();
  const D = 46;
  const zone = (e: Edge): CSSProperties =>
    e === "left" ? { left: s.left, top: s.top, width: D, height: s.bottom - s.top } : e === "right" ? { left: s.right - D, top: s.top, width: D, height: s.bottom - s.top } : e === "top" ? { left: s.left, top: s.top, width: s.right - s.left, height: D } : { left: s.left, top: s.bottom - D, width: s.right - s.left, height: D };
  const home = drag.to === "home" ? rectOf(".stage > .toolbar") : null;
  return (
    <div className="arr-drag" aria-hidden="true">
      {docks && edgesFor(drag.unit).map((e) => <i key={e} className={`arr-zone${drag.to === e ? " on" : ""}`} data-edge={e} style={zone(e)} />)}
      {home && <i className="arr-zone on" data-edge="home" style={{ left: home.left - 3, top: home.top - 3, width: home.right - home.left + 6, height: home.bottom - home.top + 6 }} />}
      <div className={`arr-ghost ${drag.unit.kind}`} style={drag.tools && drag.unit.id !== MAIN ? { left: drag.x - 14, top: drag.y - 10 } : { left: drag.x - Math.min(drag.dx, 60), top: drag.y - Math.min(drag.dy, 14), width: Math.min(drag.w, 280), height: drag.unit.kind === "panel" ? Math.min(drag.h, 260) : undefined }}>
        {drag.tools && drag.unit.id !== MAIN ? <ToolButtons groups={[drag.tools]} tool="" choose={() => {}} iconStyle={look.iconStyle} cols={Math.min(6, drag.tools.length)} /> : <b>{drag.label}</b>}
      </div>
      <span className="arr-say" style={{ left: drag.x + 18, top: drag.y + 22 }}>{t(drag.to === "home" ? "arrange.back" : `arrange.${drag.to}`)}</span>
    </div>
  );
}
