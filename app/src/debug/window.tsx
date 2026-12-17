// God mode: the debugger behind ↑↑↓↓←→←→BA. Shows what log.ts has noted, how the window and the engine are doing, and
// copies a bug report.
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import type { Scene } from "../engine";
import { FloatingWindow } from "../floatwin";
import { useLocale } from "../locale";
import { clearDebug, commandLine, commands, debugVersion, problems, subscribeDebug, waiting, type DebugEvent } from "./log";
import { clock, report } from "./report";

/** Frames a second the window manages, measured while this is open. */
function useFps() {
  const [fps, setFps] = useState(0);
  useEffect(() => {
    let frames = 0, from = performance.now(), id = 0;
    const tick = (t: number) => {
      frames++;
      if (t - from >= 1000) {
        setFps(Math.round((frames * 1000) / (t - from)));
        frames = 0;
        from = t;
      }
      id = requestAnimationFrame(tick);
    };
    id = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(id);
  }, []);
  return fps;
}

let graphicsName = "";
function graphics(): string {
  if (graphicsName) return graphicsName;
  try {
    const gl = document.createElement("canvas").getContext("webgl2");
    const ext = gl?.getExtension("WEBGL_debug_renderer_info");
    graphicsName = String((ext && gl?.getParameter(ext.UNMASKED_RENDERER_WEBGL)) || gl?.getParameter(gl.RENDERER) || "unknown").slice(0, 120);
    gl?.getExtension("WEBGL_lose_context")?.loseContext();
  } catch {
    graphicsName = "unknown";
  }
  return graphicsName;
}
const memory = () => {
  const m = (performance as unknown as { memory?: { usedJSHeapSize: number } }).memory;
  return m ? `${Math.round(m.usedJSHeapSize / 1e6)} MB` : null;
};

export function DebugWindow({ scene, onClose, onReport }: { scene: Scene | null; onClose: () => void; onReport: () => void }) {
  const { t, language } = useLocale();
  useSyncExternalStore(subscribeDebug, debugVersion);
  const fps = useFps();
  const [tab, setTab] = useState<"problems" | "commands">("problems");
  const [copied, setCopied] = useState<"yes" | "no" | null>(null);
  const text = useRef<HTMLTextAreaElement>(null);
  const counts = scene ? { faces: scene.faces.length, edges: scene.edgeList.length, groups: scene.groups.length + scene.instances.length, triangles: scene.triFace.length } : null;
  const made = () =>
    report({
      version: __APP_VERSION__,
      platform: navigator.userAgent,
      language,
      window: `${window.innerWidth} x ${window.innerHeight} at ${window.devicePixelRatio}x, ${fps} fps${memory() ? `, ${memory()}` : ""}`,
      graphics: graphics(),
      model: counts ? `${counts.faces} faces, ${counts.edges} edges, ${counts.groups} groups and components, ${counts.triangles} triangles` : "none",
    });
  const copy = async () => {
    const r = made();
    try {
      await navigator.clipboard.writeText(r);
      setCopied("yes");
    } catch {
      // no clipboard here: the text itself, selected, to copy by hand
      setCopied("no");
      requestAnimationFrame(() => {
        if (text.current) (text.current.value = r), text.current.select();
      });
    }
  };
  const last = commands.list[commands.list.length - 1];
  const list = (tab === "problems" ? problems : commands).list.slice(-200).reverse();
  return (
    <FloatingWindow id="debug" testid="debug" title={t("god.title")} onClose={onClose} initial={{ x: 120, y: 120, w: 620, h: 420 }}>
      <div className="dbg-stats" data-testid="debug-stats">
        <span>{fps} fps</span>
        {memory() && <span>{memory()}</span>}
        {counts && <span>{t("god.model").replace("{faces}", () => counts.faces.toLocaleString(language)).replace("{edges}", () => counts.edges.toLocaleString(language))}</span>}
        {last && <span>{commandLine(last)}</span>}
        {waiting.size > 0 && <span className="dbg-wait">{t("god.waiting").replace("{n}", () => String(waiting.size))}</span>}
      </div>
      <div className="dbg-bar">
        <div className="dbg-tabs" role="tablist">
          {(["problems", "commands"] as const).map((k) => (
            <button key={k} role="tab" aria-selected={tab === k} className={tab === k ? "on" : ""} onClick={() => setTab(k)} data-testid={`debug-${k}`}>
              {t(`god.${k}`)} {(k === "problems" ? problems : commands).list.length}
            </button>
          ))}
        </div>
        <button className="btn small" onClick={clearDebug} data-testid="debug-clear">
          {t("god.clear")}
        </button>
        <button className="btn small primary" onClick={() => void copy()} data-testid="debug-copy">
          {t(copied === "yes" ? "group.copied" : "god.copy")}
        </button>
        <button className="btn small" onClick={onReport}>
          {t("menu.bug")}
        </button>
      </div>
      {copied === "no" && <textarea ref={text} className="dbg-text" readOnly aria-label={t("god.copy")} />}
      <div className="dbg-list" role="log" data-testid="debug-list">
        {list.length ? list.map((e) => <Line key={`${e.at}-${e.command ?? ""}-${e.text}`} e={e} problem={tab === "problems"} />) : <p className="muted">{t(tab === "problems" ? "god.none" : "god.noCommands")}</p>}
      </div>
      <p className="muted small">{t("god.private")}</p>
    </FloatingWindow>
  );
}

function Line({ e, problem }: { e: DebugEvent; problem: boolean }) {
  if (!problem)
    return (
      <div className={`dbg-line ${e.severity}`}>
        <time>{clock(e.at)}</time> {commandLine(e)}
      </div>
    );
  return (
    <details className={`dbg-line ${e.severity}`}>
      <summary>
        <time>{clock(e.last)}</time> <b>{e.severity}</b> {e.subsystem} {e.count > 1 && <span className="dbg-count">×{e.count}</span>} {e.text.split("\n")[0]}
      </summary>
      <pre>{[e.text, ...(e.before?.length ? ["", ...e.before] : [])].join("\n")}</pre>
    </details>
  );
}
