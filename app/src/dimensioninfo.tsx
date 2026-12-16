// Entity Info for a picked model dimension (#445): how far it sits from the measured points, how its extension lines
// run, and the plane it lies in. Each change is one command, so one Undo step.
import { type Scene } from "./engine";
import { usePickedDimensions } from "./dimsel";
import { formatLength, parseLength } from "./units";
import { type Run } from "./panelkit";
import { useLocale } from "./locale";

type Dim = Extract<Scene["annotations"][number], { kind: "dimension" }>;

/** The extension-line lengths used when a dimension has none of its own (the viewport's drawing defaults). */
export const defaultGap = (offset: number) => Math.min(0.1, offset * 0.2);
export const DEFAULT_OVER = 0.12;

/** Which choice in the plane list a stored plane normal is: an axis, none, or some face's own plane. */
export function planeChoice(n: [number, number, number] | undefined | null): "auto" | "x" | "y" | "z" | "face" {
  if (!n) return "auto";
  const hit = (i: number) => Math.abs(Math.abs(n[i]) - 1) < 1e-6 && n.every((v, j) => j === i || Math.abs(v) < 1e-6);
  return hit(0) ? "x" : hit(1) ? "y" : hit(2) ? "z" : "face";
}

export function DimensionInfo({ scene, run }: { scene: Scene; run: Run }) {
  const { t } = useLocale();
  const ids = usePickedDimensions();
  const id = ids.length === 1 ? ids[0] : null; // the fields edit one dimension; a rubber-band may pick several to delete
  const dim = id == null ? undefined : (scene.annotations.find((a) => a.kind === "dimension" && a.id === id) as Dim | undefined);
  if (!dim) return null;
  const units = scene.units || "m";
  const off = Math.hypot(...dim.offset);
  const length = Math.hypot(dim.b[0] - dim.a[0], dim.b[1] - dim.a[1], dim.b[2] - dim.a[2]);
  const gap = dim.gap ?? defaultGap(off);
  const over = dim.over ?? DEFAULT_OVER;
  const choice = planeChoice(dim.plane);
  const length_ = (key: string, label: string, value: number, field: "offset" | "gap" | "over", min: number) => (
    <label className="field" key={key}>
      <span>{label}</span>
      <input
        key={`${key}-${value}`}
        className="dim-field"
        data-field={field}
        defaultValue={formatLength(value, units)}
        inputMode="decimal"
        onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
        onBlur={(e) => {
          const v = parseLength(e.target.value, units);
          if (Number.isFinite(v) && v >= min && Math.abs(v - value) > 1e-9) run({ cmd: "dimension_edit", id: dim.id, [field]: v });
          else e.target.value = formatLength(value, units);
        }}
      />
    </label>
  );
  return (
    <div className="section dimension-info">
      <div className="section-title">{t("entity.dim.title")}</div>
      <div className="kv">
        <span>{t("entity.length")}</span>
        <b>{formatLength(length, units)}</b>
      </div>
      {length_("offset", t("entity.dim.offset"), off, "offset", -1e6)}
      {length_("gap", t("entity.dim.gap"), gap, "gap", 0)}
      {length_("over", t("entity.dim.over"), over, "over", 0)}
      <label className="field">
        <span>{t("entity.dim.plane")}</span>
        <select
          className="dim-plane"
          value={choice}
          onChange={(e) => {
            const v = e.target.value;
            if (v !== "face" && v !== choice) run({ cmd: "dimension_edit", id: dim.id, plane: v });
          }}
        >
          <option value="auto">{t("entity.dim.planeAuto")}</option>
          <option value="x">{t("entity.dim.planeX")}</option>
          <option value="y">{t("entity.dim.planeY")}</option>
          <option value="z">{t("entity.dim.planeZ")}</option>
          {choice === "face" && <option value="face">{t("entity.dim.planeFace")}</option>}
        </select>
      </label>
      {(dim.gap != null || dim.over != null) && (
        <button className="btn small" onClick={() => run({ cmd: "dimension_edit", id: dim.id, reset_ext: true })}>
          {t("entity.dim.resetExt")}
        </button>
      )}
    </div>
  );
}
