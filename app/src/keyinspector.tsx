// The picked key's Value, Tangent, Ease and Frame (#412): under the Channel Box's fields in Animate, and in the Dope Sheet
// and Graph Editor windows. Each change is one engine command (one undo step).

import type { Reply, Scene } from "./engine";
import { useLocale } from "./locale";
import { EASES, INTERPS, keyAt, sameTime, snap, toFrame, type ChannelId, type Ease, type Interp } from "./anim";
import { setAnim, type Picked } from "./animstore";
import { editKey, moveKey } from "./animops";

type Run = (c: Record<string, unknown>) => Promise<Reply>;

/** a channel's name for people: "Rotate X", "Visibility" */
export function chName(c: ChannelId, t: (id: string) => string): string {
  if (c === "vis") return t("cb.visibility");
  if (c === "fov") return t("anim.fov");
  if (c[0] === "e" || c[0] === "t") return `${t(c[0] === "e" ? "anim.eye" : "anim.target")} ${c[1].toUpperCase()}`;
  return `${t(c[0] === "p" ? "cb.translate" : c[0] === "r" ? "cb.rotate" : "cb.scale")} ${c[1].toUpperCase()}`;
}

export function KeyInspector({ scene, run, refresh, picked }: { scene: Scene; run: Run; refresh: () => Promise<void>; picked: Picked }) {
  const { t } = useLocale();
  const fps = scene.anim?.fps ?? 24;
  const ch = picked.ch;
  const key = ch ? keyAt(scene.anim?.tracks[picked.id], ch, picked.t) : undefined;
  if (!ch || !key) return null;
  const id = Number(picked.id);
  const blur = (e: React.KeyboardEvent<HTMLElement>) => (e.stopPropagation(), e.key === "Enter" && (e.target as HTMLElement).blur());
  return (
    <div className="cb-keyinsp" data-testid="anim-key-inspector">
      <div className="cb-sec">{t("cb.keyOf").replace("{ch}", () => chName(ch, t)).replace("{f}", () => String(toFrame(picked.t, fps)))}</div>
      <div className="cb-attr">
        <label>{t("anim.key.value")}</label>
        <input
          key={`v${picked.id}${ch}${picked.t}${key.v}`}
          data-testid="anim-key-value"
          className="cb-in"
          defaultValue={`${+key.v.toFixed(3)}`}
          onKeyDown={blur}
          onBlur={(e) => e.target.value.trim() !== "" && Number.isFinite(Number(e.target.value)) && Number(e.target.value) !== key.v && void editKey(run, id, ch, picked.t, { v: Number(e.target.value) })}
        />
      </div>
      <div className="cb-attr">
        <label>{t("cb.tangent")}</label>
        <select className="cb-in" data-testid="anim-interp" value={key.interp} disabled={ch === "vis"} onChange={(e) => void run({ cmd: "anim_key", ids: [id], time: picked.t, values: { [ch]: key.v }, interp: e.target.value as Interp })}>
          {INTERPS.map((i) => (
            <option key={i} value={i}>{t(`anim.interp.${i}`)}</option>
          ))}
        </select>
      </div>
      <div className="cb-attr">
        <label>{t("anim.key.ease")}</label>
        <select className="cb-in" data-testid="anim-ease" value={key.ease ?? "none"} disabled={ch === "vis"} onChange={(e) => void run({ cmd: "anim_key", ids: [id], time: picked.t, values: { [ch]: key.v }, ease: e.target.value as Ease })}>
          {EASES.map((i) => (
            <option key={i} value={i}>{t(`anim.ease.${i}`)}</option>
          ))}
        </select>
      </div>
      <div className="cb-attr">
        <label>{t("anim.frame")}</label>
        <input
          key={`f${picked.id}${ch}${picked.t}`}
          data-testid="anim-key-frame"
          className="cb-in"
          type="number"
          defaultValue={toFrame(picked.t, fps)}
          onKeyDown={blur}
          onBlur={(e) => {
            const to = snap(Number(e.target.value) / fps, fps);
            if (e.target.value.trim() !== "" && !sameTime(to, picked.t)) void moveKey(scene.anim, id, ch, picked.t, to).then(() => (setAnim({ picked: { ...picked, t: to } }), refresh()));
          }}
        />
      </div>
    </div>
  );
}
