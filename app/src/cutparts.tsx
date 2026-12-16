// Cut plan › Parts list: the parts that are cut the same way on one line, with their banding, grain and whether they are cut
// at all. Every change is one `cut_part` command (one undo step), and the engine answers with the new plan.
import { useState } from "react";
import { bandOf, lengthWords, linesByStock, sizeWords, toggleEdge, weightWords, type CutPlanReply, type Edges, type Line } from "./cutplan";
import { useLocale } from "./locale";

type Mark = (ids: number[], patch: Record<string, unknown>) => Promise<void>;

/** The part seen from above, its length left to right: a click on a side bands it, or takes the banding off. */
function EdgePicker({ line, onToggle }: { line: Line; onToggle: (k: number) => void }) {
  const { t } = useLocale();
  return (
    <span className="cut-edges" role="group" aria-label={t("cut.banding")}>
      {(["top", "bottom", "left", "right"] as const).map((side, k) => {
        const on = line.edges[k];
        const what = `${t(k < 2 ? "cut.longEdge" : "cut.shortEdge")} ${(k % 2) + 1}`;
        return <button key={side} type="button" className={`cut-edge ${side}${on ? " on" : ""}`} aria-pressed={!!on} aria-label={`${line.name} ${what}`} title={on ? `${what}: ${on}` : what} onClick={() => onToggle(k)} />;
      })}
    </span>
  );
}

export function PartsList({ plan, units, mark }: { plan: CutPlanReply; units: "mm" | "in"; mark: Mark }) {
  const { t } = useLocale();
  const names = Object.keys(plan.stock.bands ?? {});
  const [typed, setTyped] = useState("");
  const [picked, setPicked] = useState("");
  const [busy, setBusy] = useState(false);
  const band = bandOf(typed, picked, names, t("cut.bandName"));
  const send = async (ids: number[], patch: Record<string, unknown>) => {
    if (busy) return;
    setBusy(true);
    try {
      await mark(ids, patch);
      // a new banding, once used, is in the list like any other
      if (patch.edges && typed.trim()) (setPicked(band), setTyped(""));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="cut-parts">
      <div className="cut-band-pick">
        <label className="field">
          <span>{t("cut.bandToUse")}</span>
          <select value={typed ? "" : band} disabled={!names.length} aria-label={t("cut.bandToUse")} onChange={(e) => (setPicked(e.target.value), setTyped(""))}>
            {(typed || !names.length) && <option value="">{typed || t("cut.bandName")}</option>}
            {names.map((n) => <option key={n}>{n}</option>)}
          </select>
        </label>
        <label className="field">
          <span>{t("cut.bandNew")}</span>
          <input value={typed} maxLength={100} placeholder={t("cut.bandHint")} aria-label={t("cut.bandNew")} onChange={(e) => setTyped(e.target.value)} />
        </label>
        <p className="muted">{t("cut.partsNote")}</p>
      </div>
      {linesByStock(plan.lines).map((g) => (
        <table key={g.key} className="cut-lines" data-stock={g.key}>
          <caption>
            <b>{[g.material || t("cut.noMaterial"), g.stock].join(" · ")}</b> {t(`cut.kind.${g.kind}`)} · {g.qty} ×{g.weight ? ` · ${weightWords(g.weight, units)}` : ""}
          </caption>
          <thead>
            <tr>
              {["cut.qty", "cut.part", "cut.size", "cut.cutTo", "cut.banding", "cut.lies", "cut.include"].map((k) => <th key={k}>{t(k)}</th>)}
            </tr>
          </thead>
          <tbody>
            {g.lines.map((l) => (
              <tr key={l.numbers[0]} data-line={l.name} className={l.skip ? "skipped" : undefined}>
                <td>{l.qty}</td>
                <td title={l.numbers.map((n) => `#${n}`).join(" ")}>{l.name}</td>
                <td>{sizeWords(l.size, units)}</td>
                <td>{l.cut.some((v, k) => Math.abs(v - l.size[k]) > 1e-5) ? l.cut.slice(0, l.kind === "solid" ? 3 : 2).map((v) => lengthWords(v, units)).join(" × ") : "–"}</td>
                <td><EdgePicker line={l} onToggle={(k) => void send(l.ids, { edges: toggleEdge(l.edges as Edges, k, band) })} /></td>
                <td>
                  {l.kind === "sheet" ? (
                    <select value={l.turn ?? "material"} aria-label={`${l.name} ${t("cut.lies")}`} onChange={(e) => void send(l.ids, { turn: e.target.value })}>
                      {["material", "along", "across", "any"].map((v) => <option key={v} value={v}>{t(`cut.turn.${v}`)}</option>)}
                    </select>
                  ) : "–"}
                </td>
                <td><input type="checkbox" checked={!l.skip} aria-label={`${l.name} ${t("cut.include")}`} onChange={(e) => void send(l.ids, { skip: !e.target.checked })} /></td>
              </tr>
            ))}
          </tbody>
        </table>
      ))}
    </div>
  );
}
