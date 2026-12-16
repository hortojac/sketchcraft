// Photo scan (#591): photos taken all the way round a thing become a model to edit, on this computer alone. A panel beside
// the model, not over it: a scan takes minutes and the person can go on modeling; and once it is in, its size, which way up it
// stands and what is kept of it are changed while it is looked at. The engine does the work (photo_scan, import_scan).

import { useEffect, useRef, useState } from "react";
import { exec, modelRevision, type Reply } from "./engine";
import { pickFolder, pickScan } from "./files";
import { useLocale } from "./locale";
import { formatLength, parseLength } from "./units";

type Run = (cmd: Record<string, unknown>) => Promise<Reply>;

/** Which way of the scan is up, in the order Tip over goes through them (scans come with y up, mostly). */
const UPS = ["y", "z", "-y", "-z", "x", "-x"] as const;
const ALONG = { z: "height", x: "width", y: "depth" } as const;
type Along = keyof typeof ALONG;
type Keep = "both" | "faces" | "points";
const STEPS = { simple: 0.04, normal: 0.02, fine: 0.01 } as const;
type Steps = keyof typeof STEPS;
/** Fewer photos than this make no scan; fewer than `GOOD` a poor one. */
const FEWEST = 10;
const GOOD = 40;
/** The flat faces follow less of the scan than this: it is not a thing with flat sides. */
const POOR = 0.7;

interface Placing {
  /** the scan's file; none: the one the photos just made */
  path?: string;
  up: number;
  turn: number;
  along: Along;
  size: string;
  keep: Keep;
  steps: Steps;
}
interface Placed {
  size: [number, number, number];
  covers?: number;
  /** the model as bringing it in left it: only then is it taken back by an undo */
  rev: number;
}

const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

export function PhotoScan({ units, run, onPlaced, onClose }: { units: string; run: Run; onPlaced: () => void; onClose: () => void }) {
  const { t } = useLocale();
  const fill = (key: string, v: Record<string, string | number>) => Object.entries(v).reduce((s, [k, x]) => s.replace(`{${k}}`, () => String(x)), t(key));
  const [can, setCan] = useState<{ can: boolean; missing?: string } | null>(null);
  const [folder, setFolder] = useState<{ path: string; photos: number } | null>(null);
  const [detail, setDetail] = useState<"preview" | "reduced" | "medium">("reduced");
  const [work, setWork] = useState<{ progress: number; seconds: number; photos: number; still: number } | null>(null);
  const [wrong, setWrong] = useState("");
  const [skipped, setSkipped] = useState(0);
  const [placing, setPlacing] = useState<Placing | null>(null);
  const [placed, setPlaced] = useState<Placed | null>(null);
  const [busy, setBusy] = useState(false);
  const last = useRef<Placed | null>(null);

  useEffect(() => {
    void exec({ cmd: "photo_scan_info" }).then((r) => setCan({ can: !!r.can, missing: r.missing as string | undefined }));
  }, []);

  // follow the scan
  const working = !!work;
  useEffect(() => {
    if (!working) return;
    let on = true;
    const look = async () => {
      const s = await exec({ cmd: "photo_scan_status" });
      if (!on) return;
      if (s.running) {
        const seconds = Number(s.seconds) || 0;
        const progress = Number(s.progress) || 0;
        setWork((w) => w && { progress, seconds, photos: Number(s.photos) || 0, still: progress > w.progress ? seconds : w.still });
        timer = setTimeout(look, 700);
        return;
      }
      setWork(null);
      setSkipped(Number(s.skipped) || 0);
      if (s.scan) void place({ up: 0, turn: 0, along: "z", size: "", keep: "both", steps: "normal" });
      else setWrong(String(s.error ?? ""));
    };
    let timer = setTimeout(look, 300);
    return () => {
      on = false;
      clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [working]);

  /** Take back what bringing the scan in did, if that is still the last thing that happened to the model: never something
   *  done since, here or by another program (so the engine is asked how the model stands now). */
  const takeBack = async () => {
    const was = last.current;
    last.current = null;
    if (!was) return;
    await exec({ cmd: "photo_scan_status" });
    if (was.rev === modelRevision()) await run({ cmd: "undo" });
  };

  /** Bring the scan in this way, in place of the way it was in before. */
  const place = async (p: Placing) => {
    setPlacing(p);
    const length = p.size.trim() ? parseLength(p.size, units) : null;
    if (p.size.trim() && !(length && length > 0)) return;
    setBusy(true);
    setWrong("");
    await takeBack();
    const r = await run({
      cmd: "import_scan",
      ...(p.path ? { path: p.path } : {}),
      up: UPS[p.up],
      turn: p.turn,
      ...(length ? { size: { along: p.along, length } } : {}),
      clean: p.keep !== "points",
      points: p.keep !== "faces",
      detail: STEPS[p.steps],
      name: t("scan.name"),
    });
    setBusy(false);
    if (!r.ok) {
      setPlaced(null);
      setWrong(r.error ?? "");
      return;
    }
    last.current = { size: r.size as [number, number, number], covers: r.covers as number | undefined, rev: modelRevision() };
    setPlaced(last.current);
    onPlaced();
  };

  const chooseFolder = async () => {
    const path = await pickFolder(t("scan.folder"));
    if (!path) return;
    const r = await exec({ cmd: "photo_scan_info", folder: path });
    setWrong(r.ok ? "" : (r.error ?? ""));
    setFolder(r.ok ? { path, photos: Number(r.photos) || 0 } : null);
  };
  const chooseScan = async () => {
    const path = await pickScan(t("scan.file"));
    if (path) void place({ path, up: 0, turn: 0, along: "z", size: "", keep: "both", steps: "normal" });
  };
  const start = async () => {
    if (!folder) return;
    setWrong("");
    const r = await exec({ cmd: "photo_scan", folder: folder.path, detail });
    if (r.ok) setWork({ progress: 0, seconds: 0, photos: folder.photos, still: 0 });
    else setWrong(r.error ?? "");
  };
  const cancel = async () => {
    if (work) await exec({ cmd: "photo_scan_stop" });
    await takeBack();
    onClose();
  };

  const change = (d: Partial<Placing>) => placing && void place({ ...placing, ...d });
  const badSize = !!placing?.size.trim() && !((parseLength(placing.size, units) ?? 0) > 0);
  const len = (m: number) => formatLength(m, units);
  const choice = <K extends string>(label: string, all: readonly K[], now: K, pick: (k: K) => void, key: string) => (
    <div className="seg" role="radiogroup" aria-label={label}>
      {all.map((k) => (
        <button key={k} type="button" role="radio" aria-checked={now === k} className={now === k ? "on" : ""} disabled={busy} onClick={() => pick(k)}>
          {t(`${key}.${k}`)}
        </button>
      ))}
    </div>
  );

  return (
    <section className="scan-panel" aria-label={t("scan.title")}>
      <h3>{t("scan.title")}</h3>

      {!work && !placing && (
        <>
          {can?.can && (
            <>
              <p>{t("scan.intro")}</p>
              <p>{t("scan.tips")}</p>
              <button className="btn" onClick={() => void chooseFolder()}>
                {t("scan.folder")}
              </button>
              {folder && (
                <p className={folder.photos < FEWEST ? "scan-wrong" : "scan-count"} role="status">
                  {fill(folder.photos < FEWEST ? "scan.tooFew" : folder.photos < GOOD ? "scan.few" : "scan.count", { n: folder.photos })}
                </p>
              )}
              {folder && folder.photos >= FEWEST && (
                <>
                  <span className="section-label">{t("scan.detail")}</span>
                  {choice(t("scan.detail"), ["preview", "reduced", "medium"] as const, detail, setDetail, "scan.detail")}
                  <button className="btn primary scan-go" onClick={() => void start()}>
                    {t("scan.start")}
                  </button>
                </>
              )}
              <p className="scan-note">{t("scan.local")}</p>
            </>
          )}
          {can && !can.can && <p>{t(can.missing === "system" ? "scan.noMac" : "scan.oldMac")}</p>}
          <span className="section-label">{t("scan.orFile")}</span>
          <button className="btn" onClick={() => void chooseScan()}>
            {t("scan.file")}
          </button>
        </>
      )}

      {work && (
        <div role="status">
          <progress value={work.progress} max={1} aria-label={t("scan.title")} />
          <p className="scan-count">{fill("scan.working", { n: work.photos, p: Math.round(work.progress * 100), t: clock(work.seconds) })}</p>
          <p>{t(work.seconds - work.still > 20 ? "scan.first" : "scan.goOn")}</p>
        </div>
      )}

      {placing && (
        <>
          <p>{t("scan.realSize")}</p>
          <div className="scan-row">
            <select aria-label={t("scan.along")} value={placing.along} disabled={busy} onChange={(e) => setPlacing({ ...placing, along: e.target.value as Along, size: "" })}>
              {(Object.keys(ALONG) as Along[]).map((k) => (
                <option key={k} value={k}>
                  {t(`scan.${ALONG[k]}`)}
                </option>
              ))}
            </select>
            <input
              type="text"
              aria-label={t("scan.size")}
              aria-invalid={badSize}
              placeholder={placed ? len(placed.size["xyz".indexOf(placing.along)]) : ""}
              value={placing.size}
              onChange={(e) => setPlacing({ ...placing, size: e.target.value })}
              onKeyDown={(e) => e.key === "Enter" && change({})}
              onBlur={() => placing.size.trim() && !badSize && placed && Math.abs((parseLength(placing.size, units) ?? 0) - placed.size["xyz".indexOf(placing.along)]) > 1e-6 && change({})}
            />
          </div>
          {placed && <p className="scan-count">{fill("scan.now", { w: len(placed.size[0]), d: len(placed.size[1]), h: len(placed.size[2]) })}</p>}
          <div className="scan-row">
            <button className="btn" disabled={busy} title={t("scan.tipTip")} onClick={() => change({ up: (placing.up + 1) % UPS.length })}>
              {t("scan.tip")}
            </button>
            <button className="btn" disabled={busy} title={t("scan.turnTip")} onClick={() => change({ turn: (placing.turn + 1) % 4 })}>
              {t("scan.turn")}
            </button>
          </div>
          <span className="section-label">{t("scan.keep")}</span>
          {choice(t("scan.keep"), ["both", "faces", "points"] as const, placing.keep, (keep) => change({ keep }), "scan.keep")}
          {placing.keep !== "points" && (
            <>
              <span className="section-label">{t("scan.steps")}</span>
              {choice(t("scan.steps"), ["simple", "normal", "fine"] as const, placing.steps, (steps) => change({ steps }), "scan.steps")}
            </>
          )}
          {placed?.covers !== undefined && <p className={placed.covers < POOR ? "scan-wrong" : "scan-note"}>{fill(placed.covers < POOR ? "scan.poor" : "scan.covers", { p: Math.round(placed.covers * 100) })}</p>}
          {skipped > 0 && <p className="scan-note">{fill("scan.skipped", { n: skipped })}</p>}
        </>
      )}

      {wrong && (
        <p className="scan-wrong" role="alert">
          {wrong}
        </p>
      )}
      <div className="scan-row scan-end">
        {placing && (
          <button className="btn primary" disabled={busy || !placed} onClick={onClose}>
            {t("scan.done")}
          </button>
        )}
        <button className="btn" onClick={() => void cancel()}>
          {t(work ? "scan.stop" : "scan.cancel")}
        </button>
      </div>
    </section>
  );
}
