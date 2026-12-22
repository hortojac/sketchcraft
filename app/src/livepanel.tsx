// The Live render panel (#297): the controls that sit over the model view while View > Live render is on. Quality,
// the sun's date and time (from the model's place), exposure, and shortcuts: Walk, Screenshot, Render this view.
// It is self-contained (its state is the styles it is given and the view's api), so the Previz panel hosts the same
// controls (`docked`) while the Previz workspace's panel is showing.
import { useEffect, useRef, useState } from "react";
import { exec } from "./engine";
import { pickSave } from "./files";
import { useLocale } from "./locale";
import { LIVE_QUALITIES, qualityOf, type LiveQuality, type LiveStats } from "./viewport/live";
import type { Styles, ViewportApi } from "./viewport/types";

const compassOf = (a: number) => ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][Math.round((((a % 360) + 360) % 360) / 45) % 8];
const today = () => new Date().toISOString().slice(0, 10);
const clockOf = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
const clock12 = (m: number) => `${((Math.floor(m / 60) + 11) % 12) + 1}:${String(m % 60).padStart(2, "0")} ${m < 720 ? "am" : "pm"}`;

export function LivePanel({
  api,
  styles,
  setStyles,
  setWalk,
  onRender,
  onToast,
  onLocation,
  name,
  docked = false,
}: {
  api: React.RefObject<ViewportApi | null>;
  styles: Styles;
  setStyles: (patch: Partial<Styles>) => void;
  /** switch to the Walk tool */
  setWalk: () => void;
  /** open the Render window on this view */
  onRender: () => void;
  onToast: (text: string, bad?: boolean) => void;
  /** open Add location (shown when no place is set, so the sun is wrong) */
  onLocation?: () => void;
  name: string;
  /** in the Previz panel, not floating over the view: no title of its own (the section has one) */
  docked?: boolean;
}) {
  const { t } = useLocale();
  const [date, setDate] = useState(today);
  const [minutes, setMinutes] = useState(13 * 60);
  const [sun, setSun] = useState<{ azimuth: number; altitude: number; located: boolean } | null>(null);
  const [stats, setStats] = useState<LiveStats | null>(null);
  const quality = qualityOf(styles);

  // the sun for the model's place at this date and time, onto the view
  useEffect(() => {
    let live = true;
    (async () => {
      const probe = await exec({ cmd: "sun", date, time: clockOf(minutes) });
      if (!probe.ok || !live) return;
      // this computer's clock offset on that date, when the site is in about the same zone (as the Render window does)
      const local = -new Date(`${date}T12:00:00`).getTimezoneOffset() / 60;
      const lon = probe.lon as number | undefined;
      const r = lon != null && Math.abs(lon / 15 - local) < 1.6 ? await exec({ cmd: "sun", date, time: clockOf(minutes), utc_offset: local }) : probe;
      if (!live || !r.ok) return;
      const s = r as unknown as { azimuth: number; scene_azimuth: number; altitude: number; located: boolean };
      setSun(s);
      // the view's sun sits in model space (turned by true north); the panel's text uses the true compass bearing
      api.current?.setSun([s.scene_azimuth ?? s.azimuth, s.altitude]);
    })();
    return () => {
      live = false;
    };
  }, [date, minutes, api]);
  // the usual light is back when Live goes
  useEffect(() => () => api.current?.setSun(null), [api]);

  // what the picture is doing: refining, or what a frame costs while moving
  useEffect(() => {
    const id = window.setInterval(() => setStats(api.current?.liveStats() ?? null), 300);
    return () => window.clearInterval(id);
  }, [api]);

  const shot = useRef(false);
  const screenshot = async () => {
    if (shot.current) return;
    shot.current = true;
    try {
      const img = api.current?.liveShot();
      if (!img) return onToast(t("live.shotFailed"), true);
      const path = await pickSave(`${name} live.png`, "png", t("render.savePng"));
      if (!path) return;
      const r = await exec({ cmd: "save_image", path, data: img });
      if (r.ok) onToast(t("render.saved").replace("{file}", () => String(path.split("/").pop())));
      else onToast(r.error ?? t("live.shotFailed"), true);
    } finally {
      shot.current = false;
    }
  };

  const noSun = sun != null && sun.altitude < 1;
  const refining = stats != null && !stats.moving && stats.samples < stats.total;
  const slowed = stats != null && stats.scale < 1;
  const capped = stats != null && stats.quality !== quality;

  return (
    <div className={docked ? "live-panel docked" : "live-panel"} role="group" aria-label={t("live.title")} data-testid={docked ? "live-docked" : "live-floating"}>
      {!docked && (
        <div className="live-head">
          <strong>{t("live.title")}</strong>
          <button className="live-x" aria-label={t("live.off")} title={t("live.off")} onClick={() => setStyles({ live: false })}>
            ×
          </button>
        </div>
      )}
      <div className="seg" role="radiogroup" aria-label={t("live.quality")}>
        {LIVE_QUALITIES.map((q: LiveQuality) => (
          <button key={q} role="radio" aria-checked={quality === q} className={quality === q ? "on" : ""} title={t(`live.q.${q}.tip`)} onClick={() => setStyles({ liveQuality: q })}>
            {t(`live.q.${q}`)}
          </button>
        ))}
      </div>
      <label className="live-row" title={t("live.date.tip")}>
        <span>{t("live.date")}</span>
        <input type="date" value={date} onChange={(e) => e.target.value && setDate(e.target.value)} />
      </label>
      <label className="live-row" title={t("live.time.tip")}>
        <span>{t("live.time").replace("{clock}", () => clock12(minutes))}</span>
        <input type="range" min={0} max={1439} step={5} value={minutes} onChange={(e) => setMinutes(Number(e.target.value))} />
      </label>
      <div className="live-sun" aria-live="polite">
        {sun == null ? t("render.sun.finding") : noSun ? t("render.sun.down") : t("render.sun.at").replace("{compass}", () => compassOf(sun.azimuth)).replace("{alt}", () => String(Math.round(sun.altitude)))}
        {sun && !sun.located && (
          <div className="live-hint">
            {t("render.sun.noLoc")}
            {onLocation && (
              <>
                {" "}
                <button className="link" onClick={onLocation}>
                  {t("menu.location")}
                </button>
              </>
            )}
          </div>
        )}
      </div>
      <label className="live-row" title={t("live.exposure.tip")}>
        <span>{t("live.exposure").replace("{ev}", () => `${(styles.liveExposure ?? 0) > 0 ? "+" : ""}${(styles.liveExposure ?? 0).toFixed(1)}`)}</span>
        <input type="range" min={-2} max={2} step={0.1} value={styles.liveExposure ?? 0} onChange={(e) => setStyles({ liveExposure: Number(e.target.value) })} />
      </label>
      <label className="live-check">
        <input type="checkbox" checked={!!styles.liveEdges} onChange={(e) => setStyles({ liveEdges: e.target.checked })} /> {t("live.edges")}
      </label>
      <div className="live-actions">
        <button
          onClick={(e) => {
            setWalk();
            e.currentTarget.blur(); // the keys that walk go to the view, not to this button
          }}
          title={t("live.walk.tip")}
        >
          {t("live.walk")}
        </button>
        <button onClick={screenshot} title={t("live.shot.tip")}>
          {t("live.shot")}
        </button>
        <button className="primary" onClick={onRender} title={t("live.render.tip")}>
          {t("live.render")}
        </button>
      </div>
      <div className="live-stats" aria-live="off" data-testid="live-stats">
        {stats == null
          ? ""
          : refining
            ? t("live.refining").replace("{n}", () => String(stats.samples)).replace("{total}", () => String(stats.total))
            : stats.moving
              ? t("live.moving").replace("{ms}", () => String(Math.round(stats.frameMs || 0)))
              : t("live.sharp")}
        {capped && <div className="live-hint">{t("live.capped").replace("{q}", () => t(`live.q.${stats!.quality}`))}</div>}
        {slowed && <div className="live-hint">{t("live.slowed")}</div>}
      </div>
    </div>
  );
}
