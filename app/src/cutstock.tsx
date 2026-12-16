// Cut plan › Stock & prices: the saw, the usual sheet and boards, each material (how it is cut, the sizes it is sold in, what
// is left over from other jobs, prices, allowances) and the edge bandings. cutplan.ts turns the form into one `cut_stock`.
import type { StockForm } from "./cutplan";
import { useLocale } from "./locale";

type MaterialForm = StockForm["materials"][string];

export function StockEditor({ form, setForm, units, error, onApply }: { form: StockForm; setForm: (f: StockForm) => void; units: "mm" | "in"; error: string | null; onApply: () => void }) {
  const { t } = useLocale();
  const set = (k: "kerf" | "trim" | "sheet" | "boardLengths" | "currency", v: string) => setForm({ ...form, [k]: v });
  const imperial = units === "in";
  const general: [Parameters<typeof set>[0], string, string][] = [
    ["kerf", "cut.kerf", units], ["trim", "cut.trim", units], ["sheet", "cut.sheetSize", units], ["boardLengths", "cut.boardLengths", units], ["currency", "cut.currency", ""],
  ];
  return (
    <div className="cut-stock">
      <div className="cut-fields">
        {general.map(([k, label, unit]) => (
          <label className="field" key={k}>
            <span>{t(label)}{unit && ` (${unit})`}</span>
            <input value={form[k]} maxLength={k === "currency" ? 8 : undefined} onChange={(e) => set(k, e.target.value)} aria-label={t(label)} />
          </label>
        ))}
      </div>
      {Object.entries(form.materials).map(([name, m]) => {
        const edit = (patch: Partial<MaterialForm>) => setForm({ ...form, materials: { ...form.materials, [name]: { ...m, ...patch } } });
        const shown = name || t("cut.noMaterial");
        const field = (k: Exclude<keyof MaterialForm, "grain" | "kind">, label: string, unit = "", hint = "", wide = false) => (
          <label className={`field${wide ? " wide" : ""}`} key={k}>
            <span>{t(label)}{unit && ` (${unit})`}</span>
            <input value={m[k]} placeholder={hint} onChange={(e) => edit({ [k]: e.target.value })} aria-label={`${shown} ${t(label)}`} />
          </label>
        );
        const [sheet, board, solid] = [m.kind === "auto" || m.kind === "sheet", m.kind === "auto" || m.kind === "board", m.kind === "solid"];
        return (
          <fieldset key={name} data-material={name}>
            <legend>{shown}</legend>
            <div className="cut-fields">
              <label className="field">
                <span>{t("cut.kind")}</span>
                <select value={m.kind} aria-label={`${shown} ${t("cut.kind")}`} onChange={(e) => edit({ kind: e.target.value as MaterialForm["kind"] })}>
                  {["auto", "sheet", "board", "solid"].map((k) => <option key={k} value={k}>{t(`cut.kind.${k}`)}</option>)}
                </select>
              </label>
              {sheet && field("sheetPrice", "cut.pricePerSheet")}
              {board && field("boardPrice", "cut.pricePerBoard")}
              {(board || solid) && field("boardFootPrice", "cut.pricePerBf")}
              {solid && field("waste", "cut.wastePct", "%")}
              {field("density", "cut.density", imperial ? "lb/ft³" : "kg/m³")}
              {sheet && (
                <label className="cut-check">
                  <input type="checkbox" checked={m.grain} onChange={(e) => edit({ grain: e.target.checked })} aria-label={`${shown} ${t("cut.grain")}`} />
                  <span>{t("cut.grain")}</span>
                </label>
              )}
            </div>
            <div className="cut-fields">
              {field("over", "cut.over", units, imperial ? "1/2, 1/4" : "10, 5")}
              {sheet && field("sizes", "cut.sizes", units, imperial ? "120 × 60 × 0.75 = 92; 60 × 60" : "3050 × 1525 × 18 = 92; 1525 × 1525", true)}
              {!solid && field("leftovers", "cut.leftovers", units, imperial ? "30 × 20 × 0.75 × 2" : "800 × 500 × 18 × 2", true)}
            </div>
          </fieldset>
        );
      })}
      <fieldset className="cut-bands">
        <legend>{t("cut.banding")}</legend>
        {form.bands.map((b, i) => {
          const edit = (patch: Partial<typeof b>) => setForm({ ...form, bands: form.bands.map((x, j) => (j === i ? { ...x, ...patch } : x)) });
          return (
            <div className="cut-fields" key={b.name} data-band={b.name}>
              <b>{b.name}</b>
              <label className="field"><span>{t("cut.thickness")} ({units})</span><input value={b.thickness} onChange={(e) => edit({ thickness: e.target.value })} aria-label={`${b.name} ${t("cut.thickness")}`} /></label>
              <label className="field"><span>{t(imperial ? "cut.pricePerFt" : "cut.pricePerM")}</span><input value={b.price} onChange={(e) => edit({ price: e.target.value })} aria-label={`${b.name} ${t("cut.cost")}`} /></label>
              <label className="cut-check"><input type="checkbox" checked={b.reduce} onChange={(e) => edit({ reduce: e.target.checked })} aria-label={`${b.name} ${t("cut.reduce")}`} /><span>{t("cut.reduce")}</span></label>
              <button type="button" className="btn small ghost" aria-label={`${t("cut.remove")} ${b.name}`} onClick={() => setForm({ ...form, bands: form.bands.filter((_, j) => j !== i), gone: [...form.gone, b.name] })}>{t("cut.remove")}</button>
            </div>
          );
        })}
        {!form.bands.length && <p className="muted">{t("cut.bandsNone")}</p>}
      </fieldset>
      <p className="muted">{t("cut.stockNote")} {t("cut.stockNote2")}</p>
      {error && <p role="alert" className="cut-bad">{error}</p>}
      <button className="btn small primary" onClick={onApply}>{t("cut.apply")}</button>
    </div>
  );
}
