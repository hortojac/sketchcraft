// The Views panel: section planes and saved scenes (cameras with their style).
import { useRef, useState } from "react";
import { ask } from "./ask";
import { blenderHere as filesHere, type Scene } from "./engine";
import { Icons } from "./icons";
import type { Cam } from "./Viewport";
import { type Run } from "./panelkit";
import { useLocale } from "./locale";

/** Section planes: click one to cut with it (again to stop), double-click to rename. */
function SectionList({ scene, run }: { scene: Scene; run: Run }) {
  const { t } = useLocale();
  const list = scene.sections ?? [];
  if (!list.length) return null;
  const rename = async (id: number, name: string) => {
    const n = await ask(t("views.renameSection"), name);
    if (n?.trim()) await run({ cmd: "section_edit", id, name: n.trim() });
  };
  return (
    <>
      <div className="section-title sub" style={{ marginTop: 12 }}>
        {t("views.sections")}
      </div>
      <ul className="layers views-list">
        {list.map((p) => {
          const on = (scene.activeSections ?? (scene.activeSection != null ? [scene.activeSection] : [])).includes(p.id);
          return (
            <li key={p.id} className={on ? "on" : ""} onClick={(e) => (e.shiftKey || e.ctrlKey || e.metaKey ? run({ cmd: "section_edit", id: p.id, active: !on }) : run(on ? { cmd: "section_off" } : { cmd: "section_edit", id: p.id, active: true, exclusive: true }))} onDoubleClick={() => rename(p.id, p.name)} title={on ? t("views.cuttingTip") : t("views.cutTip")}>
              <Icons.section />
              <span className="name">{p.name}</span>
              {on && <span className="muted small">{t("views.cutting")}</span>}
              <button
                className="eye"
                title={t("views.deleteSection")}
                onClick={(e) => {
                  e.stopPropagation();
                  run({ cmd: "section_edit", id: p.id, delete: true });
                }}
              >
                <Icons.trash />
              </button>
            </li>
          );
        })}
      </ul>
    </>
  );
}

export function Views({ scene, run, camera, goTo, onMatchPhoto, onPhotoModel, onPhotoScan, onRefImage, selected = [] }: { scene: Scene; run: Run; camera: () => Cam; goTo: (c: Cam & { photo?: string }) => void; onMatchPhoto: (f: File) => void; onPhotoModel: () => void; onPhotoScan: () => void; onRefImage: () => void; selected?: number[] }) {
  const { t } = useLocale();
  const [name, setName] = useState("");
  const photoInput = useRef<HTMLInputElement>(null);
  /** `only`: a scene that shows just the selection, and hides what is drawn later (#229) */
  const save = async (only?: number[]) => {
    const n = name.trim() || t("views.viewDefault").replace("{n}", () => String(String(scene.views.length + 1)));
    await run({ cmd: "save_view", name: n, ...camera(), ...(only ? { only } : {}) });
    setName("");
  };
  return (
    <>
      <div className="row">
        <input className="num wide-input" placeholder={t("views.namePlaceholder")} value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && save()} />
        <button className="btn small" onClick={() => save()}>
          <Icons.plus /> {t("menu.save")}
        </button>
      </div>
      <button
        className="btn small ghost only-save"
        disabled={!selected.length}
        onClick={() => save(selected)}
        title={selected.length ? t("views.saveOnlyTipOn") : t("views.saveOnlyTipOff")}
      >
        {t("views.saveOnly")}{selected.length ? ` (${selected.length})` : ""}
      </button>
      <div className="photo-actions" role="group" aria-label={t("views.fromPhotos")}>
        <span className="section-label">{t("views.fromPhotos")}</span>
        <button onClick={() => photoInput.current?.click()}>
          <b>{t("views.matchPhoto")}</b>
          <span>{t("views.matchPhotoHint")}</span>
        </button>
        <input ref={photoInput} type="file" accept="image/*" hidden onChange={(e) => e.target.files?.[0] && (onMatchPhoto(e.target.files[0]), (e.target.value = ""))} />
        <button onClick={onPhotoModel}>
          <b>{t("views.photoModel")}</b>
          <span>{scene.views.filter((v) => v.photo).length >= 2 ? t("views.photoModelReady") : t("views.photoModelNeeds")}</span>
        </button>
        {filesHere && (
          <button onClick={onPhotoScan}>
            <b>{t("views.photoScan")}</b>
            <span>{t("views.photoScanHint")}</span>
          </button>
        )}
        <button onClick={onRefImage}>
          <b>{t("views.refImage")}</b>
          <span>{t("views.refImageHint")}</span>
        </button>
      </div>
      <ul className="layers views-list">
        {scene.views.map((v) => (
          <li key={v.name} onClick={() => goTo(v)}>
            {v.photo ? <img className="view-thumb" src={v.photo} alt="" /> : <Icons.camera />}
            <span className="name">{v.name}</span>
            {v.only && (
              <span className="muted small" title={t("views.onlyTip")}>
                {t("views.onlyN").replace("{n}", () => String(String(v.only!.length)))}
              </span>
            )}
            <button
              className="eye"
              title={t("views.deleteView")}
              onClick={(e) => {
                e.stopPropagation();
                run({ cmd: "delete_view", name: v.name });
              }}
            >
              <Icons.trash />
            </button>
          </li>
        ))}
        {!scene.views.length && <li className="empty">{t("views.empty")}</li>}
      </ul>
      <SectionList scene={scene} run={run} />
    </>
  );
}
