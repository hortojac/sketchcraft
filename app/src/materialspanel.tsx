// The Materials panel: finishes, pictures and the model's materials.
import { cleanLabel } from "./pluginclean";
import { confirm } from "./ask";
import { type MaterialInfo, type Scene } from "./engine";
import { descendants } from "./grouptree";
import { Icons } from "./icons";
import { type Sel } from "./selection";
import { BuiltinMaterials } from "./builtinmaterials";
import { prepareImage } from "./textures";
import { useEffect, useRef, useState } from "react";
import type { Cam } from "./Viewport";
import { LengthInput, type Run } from "./panelkit";
import { useLocale } from "./locale";

/** Image materials: add one from a photo, paint with it, size it, project it. */
/** How a surface reflects: SketchUp-style presets over physically based values. */
const FINISHES: { label: string; roughness?: number; metalness?: number; glass?: boolean; emission?: number }[] = [
  { label: "Matte", roughness: 0.9, metalness: 0 },
  { label: "Satin", roughness: 0.5, metalness: 0 },
  { label: "Gloss", roughness: 0.12, metalness: 0 },
  { label: "Metal", roughness: 0.25, metalness: 1 },
  { label: "Brushed metal", roughness: 0.55, metalness: 1 },
  { label: "Glass", roughness: 0.02, glass: true },
  { label: "Glow", roughness: 0.9, emission: 3 },
];

/** A picture's size in the model, as people read it. */
function pictureSize(data: string): string {
  const mb = (data.length * 0.75) / (1 << 20);
  return mb >= 1 ? `${mb.toFixed(1)} MB` : `${Math.max(1, Math.round((data.length * 0.75) / 1024))} KB`;
}

/** The three pictures of a PBR set a material can wear, with the key `material` takes each by. */
const PBR_MAPS = [
  { key: "roughness", cmd: "roughness_map", label: "materials.mapRoughness" },
  { key: "metalness", cmd: "metalness_map", label: "materials.mapMetalness" },
  { key: "normal", cmd: "normal_map", label: "materials.mapNormal" },
] as const;
/** The most the normal map's bumps are scaled by (core's `MAX_NORMAL_STRENGTH`). */
const NORMAL_STRENGTH_MAX = 4;

/** Roughness and metalness numbers, and the pictures of a free PBR set (roughness, metalness, normal) laid on a picture material. */
function PbrSet({ material, run, onToast }: { material: MaterialInfo; run: Run; onToast: (t: string, bad?: boolean) => void }) {
  const { t } = useLocale();
  const pick = useRef<HTMLInputElement>(null);
  const [asking, setAsking] = useState<(typeof PBR_MAPS)[number] | null>(null);
  const maps = material.maps;
  // a roughness or metalness picture multiplies the number: with none set, the picture alone decides (1)
  const number = (key: "roughness" | "metalness", dflt: number) => material[key] ?? (maps?.[key] ? 1 : dflt);
  const set = async (file: File) => {
    const which = asking;
    if (!which) return;
    try {
      const img = await prepareImage(file);
      const r = await run({ cmd: "material", name: material.name, [which.cmd]: img.data });
      if (r.ok) onToast(t("materials.mapSet").replace("{what}", () => t(which.label)).replace("{name}", () => material.name));
    } catch (e) {
      onToast(String(e), true);
    }
  };
  return (
    <div className="pbr-set" data-testid="pbr-set">
      <div className="section-title" title={t("materials.pbr.tip")}>
        {t("materials.pbr")}
      </div>
      {(["roughness", "metalness"] as const).map((key) => (
        <label key={key} className="field">
          <span>{t(`materials.${key}`).replace("{v}", () => number(key, key === "roughness" ? 0.6 : 0).toFixed(2))}</span>
          <input type="range" min={0} max={1} step={0.05} value={number(key, key === "roughness" ? 0.6 : 0)} onChange={(e) => run({ cmd: "material", name: material.name, [key]: Number(e.target.value) })} />
        </label>
      ))}
      {PBR_MAPS.map((m) => (
        <div key={m.key} className="row gap pbr-map" data-testid={`pbr-map-${m.key}`}>
          <span className="pbr-map-name">{t(m.label)}</span>
          {maps?.[m.key] && <span className="swatch texture small" style={{ backgroundImage: `url(${maps[m.key]})` }} />}
          <button
            className="btn small ghost"
            onClick={() => {
              setAsking(m);
              pick.current?.click();
            }}
          >
            {t("materials.mapChoose")}
          </button>
          {maps?.[m.key] && (
            <button className="btn small ghost" onClick={() => run({ cmd: "material", name: material.name, [m.cmd]: "" })}>
              {t("materials.mapRemove")}
            </button>
          )}
        </div>
      ))}
      {maps?.normal && (
        <label className="field">
          <span>{t("materials.normalStrength").replace("{v}", () => maps.normalStrength.toFixed(1))}</span>
          <input type="range" min={0} max={NORMAL_STRENGTH_MAX} step={0.1} value={maps.normalStrength} onChange={(e) => run({ cmd: "material", name: material.name, normal_strength: Number(e.target.value) })} />
        </label>
      )}
      <input
        ref={pick}
        type="file"
        accept="image/*"
        hidden
        onChange={(e) => {
          const f = e.target.files?.[0];
          e.target.value = "";
          if (f) void set(f);
        }}
      />
    </div>
  );
}

/** Make what is picked see-through (glass in a window, a wall to look past): its own material at that opacity, so nothing
 *  else painted with the same one changes. One undo step when the slider is let go. */
function SeeThrough({ scene, sel, run }: { scene: Scene; sel: Sel; run: Run }) {
  const { t } = useLocale();
  const ids = [...sel.faces, ...sel.groups];
  const inside = new Set(descendants(scene.groups, sel.groups));
  const first = scene.faces.find((f) => sel.faces.includes(f.id) || (f.group != null && inside.has(f.group)));
  const now = Math.round((1 - (scene.materials.find((m) => m.name === first?.material)?.solidity ?? 1)) * 100);
  const [drag, setDrag] = useState<number | null>(null);
  const sent = useRef(false);
  useEffect(() => (setDrag(null), void (sent.current = false)), [scene, ids.join()]); // eslint-disable-line react-hooks/exhaustive-deps
  const value = drag ?? now;
  const set = () => {
    if (drag === null || drag === now || !ids.length || sent.current) return;
    sent.current = true; // (letting go and then clicking away ask twice: one change, one Undo)
    void run({ cmd: "finish", ids, opacity: 1 - drag / 100 }).then((r) => r.ok || (setDrag(null), (sent.current = false)));
  };
  return (
    <label className="field" title={ids.length ? t("materials.clearTip") : t("materials.selectFirst")}>
      <span>{t("materials.seeThrough").replace("{pct}", () => String(value))}</span>
      <input type="range" min={0} max={95} step={5} value={value} disabled={!ids.length} data-testid="see-through" onChange={(e) => (setDrag(Number(e.target.value)), (sent.current = false))} onPointerUp={set} onKeyUp={set} onBlur={set} />
    </label>
  );
}

export function Textures({
  scene,
  paintMaterial,
  choose,
  run,
  camera,
  sel,
  onToast,
}: {
  scene: Scene;
  paintMaterial: string | null;
  choose: (name: string | null) => void;
  run: Run;
  camera: () => Cam;
  sel: Sel;
  onToast: (t: string, bad?: boolean) => void;
}) {
  const { t } = useLocale();
  const input = useRef<HTMLInputElement>(null);
  const [bq, setBq] = useState("");
  const textures = scene.materials.filter((m) => m.texture);
  const active = textures.find((m) => m.name === paintMaterial);
  const add = async (file: File) => {
    try {
      const img = await prepareImage(file);
      let name = file.name.replace(/\.[^.]+$/, "") || "Image";
      while (scene.materials.some((m) => m.name === name)) name += " 2";
      const width = 1;
      const r = await run({ cmd: "texture", name, data: img.data, width, height: width * img.aspect, color: img.color });
      if (r.ok) {
        choose(name);
        onToast(t("materials.added").replace("{name}", () => String(name)));
      }
    } catch (e) {
      onToast(String(e), true);
    }
  };
  const replacer = useRef<HTMLInputElement>(null);
  // a new picture for a material that exists: every face that uses it shows the new one
  const replace = async (file: File) => {
    if (!active) return;
    try {
      const img = await prepareImage(file);
      const r = await run({ cmd: "texture", name: active.name, data: img.data, color: img.color, width: active.texture!.width, height: active.texture!.width * img.aspect });
      if (r.ok) onToast(t("materials.replaced").replace("{name}", () => String(active.name)).replace("{file}", () => String(file.name)));
    } catch (e) {
      onToast(String(e), true);
    }
  };
  // take a material (and its picture) out of the model; its faces go to another material or back to the plain look
  const remove = async (replaceWith?: string) => {
    if (!active) return;
    const uses = scene.faces.filter((f) => f.material === active.name).length;
    const where = replaceWith ? t("materials.willUse").replace("{name}", () => String(replaceWith.replace(/^[a-z]+:/, ""))) : t("materials.plainLook");
    if (!(await confirm(t("materials.deleteQ").replace("{name}", () => String(active.name)), t(uses === 1 ? "materials.deleteBodyOne" : "materials.deleteBodyMany").replace("{n}", () => String(String(uses))).replace("{where}", () => String(where)).replace("{size}", () => String(pictureSize(active.texture!.data))), t("menu.delete")))) return;
    const r = await run(replaceWith ? { cmd: "delete_material", name: active.name, replace_with: replaceWith } : { cmd: "delete_material", name: active.name });
    if (r.ok) {
      choose(null);
      onToast(t("materials.deleted").replace("{name}", () => String(active.name)));
    }
  };
  const purgeUnused = async () => {
    const r = await run({ cmd: "purge_materials" });
    if (r.ok) onToast(Number(r.removed) ? `${t(r.removed === 1 ? "materials.purgedOne" : "materials.purgedMany").replace("{n}", () => String(String(r.removed)))}${Number(r.freed_mb) ? ` (${t("materials.freedMb").replace("{mb}", () => String(String(r.freed_mb)))})` : ""}${t("materials.undoBack")}` : t("materials.allInUse"));
  };
  const project = async () => {
    if (!active) return;
    const c = camera();
    const dir = [c.target[0] - c.eye[0], c.target[1] - c.eye[1], c.target[2] - c.eye[2]];
    await run({ cmd: "texture", name: active.name, project: dir, origin: c.target });
    onToast(t("materials.projected"));
  };
  const ids = [...sel.faces, ...sel.groups];
  return (
    <div className="section">
      <div className="section-title">{t("materials.finish")}</div>
      <div className="finishes" title={ids.length ? t("materials.finishTip") : t("materials.selectFirst")}>
        {FINISHES.map((f) => (
          <button key={f.label} className="btn small ghost" disabled={!ids.length} onClick={() => run({ cmd: "finish", ids, ...f }).then((r) => r.ok && onToast(t("materials.finishToast").replace("{finish}", () => String(t(`materials.finish.${f.label.toLowerCase().replace(/ /g, "")}`)))))}>
            {t(`materials.finish.${f.label.toLowerCase().replace(/ /g, "")}`)}
          </button>
        ))}
      </div>
      <SeeThrough scene={scene} sel={sel} run={run} />
      <div className="section-title">{t("materials.textures")}</div>
      <div className="swatches">
        {textures.map((m) => (
          <button
            key={m.name}
            className={`swatch texture ${paintMaterial === m.name ? "on" : ""}`}
            style={{ backgroundImage: `url(${m.texture!.data})` }}
            title={`${m.name} (${pictureSize(m.texture!.data)})`}
            onClick={() => {
              choose(m.name);
              if (ids.length) run({ cmd: "paint", ids, material: m.name });
            }}
          />
        ))}
        <button className="swatch add" title={t("materials.addImage")} onClick={() => input.current?.click()}>
          <Icons.plus />
        </button>
        <input ref={input} type="file" accept="image/*" hidden onChange={(e) => e.target.files?.[0] && add(e.target.files[0])} />
      </div>
      <div className="section-title" title={t("builtin.tip")}>
        {t("builtin.title")}
      </div>
      <input className="lib-search" placeholder={t("builtin.search")} value={bq} onChange={(e) => setBq(e.target.value)} data-testid="builtin-search" />
      <BuiltinMaterials
        scene={scene}
        run={run}
        q={bq}
        chosen={paintMaterial}
        onToast={onToast}
        choose={(n) => {
          choose(n);
          if (ids.length) void run({ cmd: "paint", ids, material: n });
        }}
      />
      {textures.length > 0 && (
        <p className="muted small">
          {t(textures.length === 1 ? "materials.picturesOne" : "materials.picturesMany").replace("{n}", () => String(String(textures.length))).replace("{size}", () => String(pictureSize(textures.map((m) => m.texture!.data).join(""))))}{" "}
          {[...textures].sort((a, b) => b.texture!.data.length - a.texture!.data.length).slice(0, 3).map((m) => `${cleanLabel(m.name, 40)} ${pictureSize(m.texture!.data)}`).join(", ")}
          {textures.length > 3 ? "…" : ""}
        </p>
      )}
      <div className="row gap">
        <button className="btn small ghost" title={t("materials.purgeTip")} onClick={purgeUnused}>
          {t("materials.purge")}
        </button>
      </div>
      {active?.texture && (
        <div className="build-options">
          <p>
            <b>{active.name}</b>{t("materials.paintApplies")} {active.texture.project ? t("materials.isProjected") : t("materials.isLaid")}
          </p>
          <LengthInput
            label={t("materials.tileWidth")}
            value={active.texture.width}
            units={scene.units || "m"}
            onChange={(w) => run({ cmd: "texture", name: active.name, width: w })}
          />
          <label className="field" title={t("materials.seeThroughTip")}>
            <span>{t("materials.seeThrough").replace("{pct}", () => String(String(Math.round((1 - (active.opacity ?? 1)) * 100))))}</span>
            <input type="range" min={0} max={0.9} step={0.05} value={1 - (active.opacity ?? 1)} onChange={(e) => run({ cmd: "opacity", material: active.name, value: 1 - Number(e.target.value) })} />
          </label>
          <PbrSet material={active} run={run} onToast={onToast} />
          <div className="row gap">
            <button className="btn small" onClick={project}>
              {t("materials.projectView")}
            </button>
            {active.texture.project && (
              <button className="btn small ghost" onClick={() => run({ cmd: "texture", name: active.name, project: null })}>
                {t("materials.layOnFaces")}
              </button>
            )}
          </div>
          <div className="row gap">
            <button className="btn small ghost" title={t("materials.replaceTip")} onClick={() => replacer.current?.click()}>
              {t("materials.replacePicture")}
            </button>
            <button className="btn small ghost" title={t("materials.deleteTip")} onClick={() => remove()}>
              {t("menu.delete")}
            </button>
            <input ref={replacer} type="file" accept="image/*" hidden onChange={(e) => e.target.files?.[0] && replace(e.target.files[0])} />
          </div>
          {scene.materials.some((m) => m.name !== active.name) && (
            <label className="field" title={t("materials.deleteUseTip")}>
              <span>{t("materials.deleteUse")}</span>
              <select value="" onChange={(e) => e.target.value && remove(e.target.value)}>
                <option value="">{t("materials.choose")}</option>
                {scene.materials.filter((m) => m.name !== active.name).map((m) => (
                  <option key={m.name} value={m.name}>
                    {m.name.replace(/^[a-z]+:/, "")}
                  </option>
                ))}
              </select>
            </label>
          )}
        </div>
      )}
    </div>
  );
}
