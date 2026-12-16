// The middle of the Layout workspace: the page you're on, drawn on paper, with the sheet editor's tool bar (#9) and
// its options (grid, snapping, how a dimension measures), or (with no pages yet) what Layout is for and a button to
// start. It covers the 3D view, which stays loaded underneath (camera, selection and all), so switching back is
// instant.

import { useEffect, useState } from "react";
import { PaperView } from "./PaperView";
import { paperItems } from "./items";
import { viewportsOf } from "./pages";
import { GRID_DEFAULT } from "./snap";
import { PAPER_TOOL_INFO, TOOL_GROUPS, type DimChoice, type PaperTool } from "./tools";
import type { LayoutState } from "./uselayout";
import type { EditorOpts } from "./editor";
import { useLocale } from "../locale";

const OPTS_KEY = "sketchcraft.paper.opts";
function loadOpts(): EditorOpts {
  const d: EditorOpts = { grid: GRID_DEFAULT, gridOn: true, snapOn: true, dimChoice: "auto" };
  try {
    const v = JSON.parse(localStorage.getItem(OPTS_KEY) ?? "null");
    if (v && typeof v === "object") return { ...d, ...v, grid: Number(v.grid) > 0 && Number(v.grid) <= 100 ? Number(v.grid) : d.grid };
  } catch {}
  return d;
}

/** The paper's tools, a button each (icon, name, shortcut), in groups. */
function PaperToolbar({ tool, setTool }: { tool: PaperTool; setTool: (t: PaperTool) => void }) {
  const { t: tr } = useLocale();
  return (
    <nav className="paper-tools" role="toolbar" aria-label={tr("paper.stage.sheetTools")} aria-orientation="vertical" onPointerDown={(e) => e.stopPropagation()}>
      {TOOL_GROUPS.map((g, gi) => (
        <div className="paper-tool-group" key={gi}>
          {g.map((t) => {
            const info = PAPER_TOOL_INFO[t];
            return (
              <button
                key={t}
                className={`paper-tool ${tool === t ? "on" : ""}`}
                aria-label={tr(`paper.tool.${t}.name`)}
                aria-pressed={tool === t}
                aria-keyshortcuts={info.key.toUpperCase()}
                title={`${tr(`paper.tool.${t}.name`)} (${info.key.toUpperCase()}): ${tr(`paper.tool.${t}.tip`)}`}
                onClick={() => setTool(t)}
              >
                <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                  <path d={info.icon} />
                </svg>
              </button>
            );
          })}
        </div>
      ))}
    </nav>
  );
}

/** The tool's options: the grid (on, size), snapping, and for dimensions which way they measure. */
function PaperOptions({ tool, opts, setOpts }: { tool: PaperTool; opts: EditorOpts; setOpts: (o: EditorOpts) => void }) {
  const { t } = useLocale();
  const [gridText, setGridText] = useState(String(opts.grid));
  useEffect(() => setGridText(String(opts.grid)), [opts.grid]);
  const modes: [DimChoice, string, string][] = [
    ["auto", t("paper.stage.dim.auto"), t("paper.stage.dim.auto.tip")],
    ["horizontal", t("paper.stage.dim.h"), t("paper.stage.dim.h.tip")],
    ["vertical", t("paper.stage.dim.v"), t("paper.stage.dim.v.tip")],
    ["aligned", t("paper.stage.dim.a"), t("paper.stage.dim.a.tip")],
  ];
  return (
    <div className="paper-opts" role="group" aria-label={t("paper.stage.opts")} onPointerDown={(e) => e.stopPropagation()}>
      <label className="check" title={t("paper.stage.snap.tip")}>
        <input type="checkbox" checked={opts.snapOn} onChange={(e) => setOpts({ ...opts, snapOn: e.target.checked })} />
        <span>{t("paper.stage.snap")}</span>
      </label>
      <label className="check" title={t("paper.stage.grid.tip")}>
        <input type="checkbox" checked={opts.gridOn} onChange={(e) => setOpts({ ...opts, gridOn: e.target.checked })} />
        <span>{t("paper.stage.grid")}</span>
      </label>
      <input
        className="grid-size"
        aria-label={t("paper.stage.gridAria")}
        title={t("paper.stage.gridTip")}
        value={gridText}
        inputMode="decimal"
        onChange={(e) => setGridText(e.target.value)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        }}
        onBlur={() => {
          const v = Number(gridText);
          if (v > 0 && v <= 100) setOpts({ ...opts, grid: v });
          else setGridText(String(opts.grid));
        }}
      />
      <span className="unit">mm</span>
      {tool === "dimension" && (
        <span className="dim-modes" role="radiogroup" aria-label={t("paper.stage.dimAria")}>
          {modes.map(([id, label, tip]) => (
            <button key={id} role="radio" aria-checked={opts.dimChoice === id} className={opts.dimChoice === id ? "on" : ""} title={tip} onClick={() => setOpts({ ...opts, dimChoice: id })}>
              {label}
            </button>
          ))}
        </span>
      )}
    </div>
  );
}

export function LayoutStage({ L }: { L: LayoutState }) {
  const { t } = useLocale();
  const p = L.page;
  const [tool, setTool] = useState<PaperTool>("select");
  const [opts, setOptsRaw] = useState<EditorOpts>(loadOpts);
  const setOpts = (o: EditorOpts) => {
    setOptsRaw(o);
    try {
      localStorage.setItem(OPTS_KEY, JSON.stringify(o));
    } catch {}
  };
  if (!p)
    return (
      <div className="layout-stage">
        {L.ready && (
          <div className="layout-empty" role="region" aria-label={t("paper.stage.noPagesAria")}>
            <svg width="120" height="86" viewBox="0 0 120 86" aria-hidden="true">
              <rect x="4" y="4" width="112" height="78" rx="2" className="sheet" />
              <rect x="14" y="14" width="56" height="46" className="vp" />
              <rect x="76" y="14" width="30" height="22" className="vp" />
              <rect x="76" y="62" width="30" height="12" className="tb" />
            </svg>
            <h2>{t("paper.stage.empty.h")}</h2>
            <p>{t("paper.stage.empty.p")}</p>
            <button className="btn primary" onClick={() => void L.add()}>
              {t("paper.pages.add")}
            </button>
            <p className="hint">{t("paper.stage.empty.hint")}</p>
          </div>
        )}
      </div>
    );
  return (
    <div className="layout-stage">
      <PaperView
        ir={L.ir}
        paper={{ w: p.paper.w_mm, h: p.paper.h_mm }}
        viewports={viewportsOf(p)}
        picked={L.viewport}
        onPick={L.setViewport}
        drawing={L.drawing}
        goInside={L.goInside}
        error={L.irError}
        title={t("paper.stage.pageTitle").replace("{name}", () => String(`${p.number ? `${p.number} ` : ""}${p.name}`))}
        edit={{ page: p, items: paperItems(p), tool, setTool, opts, item: L.item, setItem: L.setItem, run: L.run, scene: L.scene, say: L.say }}
      />
      <PaperToolbar tool={tool} setTool={setTool} />
      <PaperOptions tool={tool} opts={opts} setOpts={setOpts} />
    </div>
  );
}
