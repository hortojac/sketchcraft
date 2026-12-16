// Match Photo: drag two red and two green lines along edges in the photo,
// and the yellow dot onto the spot that should be the model's origin. The
// engine works out the camera from where each pair of lines meets.
// One size you know (the purple line) sets the scale, and then every blue line
// reads its own (#357). The sizes shown are viewmath's, the same the engine makes.

import { useEffect, useRef, useState } from "react";
import { useLocale } from "./locale";
import { formatLength, parseLength } from "./units";
import { PHOTO_FACES, photoSizes, type PhotoFace, type PhotoSize } from "./viewmath";

type Seg = [number, number, number, number];

export interface PhotoMatch {
  red: [Seg, Seg];
  green: [Seg, Seg];
  blue: [Seg, Seg] | null;
  origin: [number, number];
  distance: number;
  name: string;
  known: (PhotoSize & { length: number }) | null;
  measure: PhotoSize[];
}

const RED = "#e5484d";
const GREEN = "#30a46c";
const BLUE = "#3e63dd";
const KNOWN = "#8e4ec6";
const SIZE = "#0797b9";

/** Where two lines meet (null if parallel). */
function meet(a: Seg, b: Seg): [number, number] | null {
  const [px, py, rx, ry] = [a[0], a[1], a[2] - a[0], a[3] - a[1]];
  const [qx, qy, sx, sy] = [b[0], b[1], b[2] - b[0], b[3] - b[1]];
  const den = rx * sy - ry * sx;
  if (Math.abs(den) < 1e-9) return null;
  const t = ((qx - px) * sy - (qy - py) * sx) / den;
  return [px + rx * t, py + ry * t];
}

/** The photo around what is being dragged, four times its size, beside the pointer: a pixel off is easy to see there. */
function Magnifier({ src, width, height, at, on, k }: { src: string; width: number; height: number; at: [number, number]; on: [number, number]; k: number }) {
  const R = 64;
  const z = Math.max(4 * k, 2);
  // above the pointer, or below it near the top
  const [cx, cy] = [on[0], on[1] < 2 * R + 40 ? on[1] + R + 34 : on[1] - R - 34];
  return (
    <g className="mp-loupe" pointerEvents="none">
      <clipPath id="mp-loupe">
        <circle cx={cx} cy={cy} r={R} />
      </clipPath>
      <circle cx={cx} cy={cy} r={R} fill="#1c1e26" />
      <image href={src} x={cx - at[0] * z} y={cy - at[1] * z} width={width * z} height={height * z} preserveAspectRatio="none" clipPath="url(#mp-loupe)" />
      <path d={`M${cx - R} ${cy}H${cx - 5}M${cx + 5} ${cy}H${cx + R}M${cx} ${cy - R}V${cy - 5}M${cx} ${cy + 5}V${cy + R}`} stroke="#fff" strokeWidth={1} />
      <path d={`M${cx - R} ${cy}H${cx - 5}M${cx + 5} ${cy}H${cx + R}M${cx} ${cy - R}V${cy - 5}M${cx} ${cy + 5}V${cy + R}`} stroke="#1c1e26" strokeWidth={1} strokeDasharray="3 3" />
      <circle cx={cx} cy={cy} r={R} fill="none" stroke="#fff" strokeWidth={3} />
    </g>
  );
}

export function MatchPhoto({ src, width, height, onDone, onCancel, defaultName, units }: { units: string; src: string; width: number; height: number; onDone: (m: PhotoMatch) => void; onCancel: () => void; defaultName: string }) {
  const { t } = useLocale();
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 800, h: 600 });
  const [name, setName] = useState(defaultName);
  const [distance, setDistance] = useState("15");
  // in photo pixels; the first line of each pair is drawn toward +axis
  const [red, setRed] = useState<[Seg, Seg]>([
    [0.47 * width, 0.8 * height, 0.12 * width, 0.66 * height],
    [0.47 * width, 0.36 * height, 0.12 * width, 0.33 * height],
  ]);
  const [green, setGreen] = useState<[Seg, Seg]>([
    [0.53 * width, 0.8 * height, 0.88 * width, 0.66 * height],
    [0.53 * width, 0.36 * height, 0.88 * width, 0.33 * height],
  ]);
  // along upright edges: not needed, but about twice as exact
  const [blue, setBlue] = useState<[Seg, Seg] | null>(null);
  const addBlue = () =>
    setBlue([
      // clear of the other handles, so each can be taken hold of
      [0.5 * width, 0.72 * height, 0.5 * width, 0.44 * height],
      [0.16 * width, 0.6 * height, 0.16 * width, 0.4 * height],
    ]);
  // while something is dragged: where, in photo pixels, for the magnifier
  const [held, setHeld] = useState<[number, number] | null>(null);
  const [origin, setOrigin] = useState<[number, number]>([0.5 * width, 0.81 * height]);
  // the size you know, and the ones to find
  const [known, setKnown] = useState<PhotoSize>({ line: [0.47 * width, 0.58 * height, 0.2 * width, 0.51 * height], face: "front" });
  const [knownText, setKnownText] = useState("");
  const [sizes, setSizes] = useState<PhotoSize[]>([]);
  const length = parseLength(knownText, units);
  const ref = length > 0 ? { ...known, length } : null;
  const typed = knownText.trim() !== "";
  const found = photoSizes({ width, height, red, green, blue, origin, distance: parseFloat(distance) || 15, known: ref }, sizes);
  const drag = useRef<{ kind: "red" | "green" | "blue" | "origin" | "known" | "size"; line: number; end: number } | null>(null);
  const addSize = () =>
    setSizes((s) => {
      // each new one a little lower than the last, so they don't lie on each other
      const y = (0.45 + 0.05 * (s.length % 6)) * height;
      return [...s, { line: [0.42 * width, y, 0.25 * width, y - 0.04 * height], face: "front" }];
    });

  useEffect(() => {
    const el = box.current!;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && onCancel();
    window.addEventListener("keydown", esc);
    return () => {
      ro.disconnect();
      window.removeEventListener("keydown", esc);
    };
  }, [onCancel]);

  // photo fitted into the box, beside the instructions panel
  const side = 310;
  const k = Math.min((size.w - side) / width, size.h / height) * 0.96;
  const ox = side + (size.w - side - width * k) / 2;
  const oy = (size.h - height * k) / 2;
  const toScreen = (x: number, y: number): [number, number] => [ox + x * k, oy + y * k];
  const toPhoto = (x: number, y: number): [number, number] => [(x - ox) / k, (y - oy) / k];

  const move = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    const r = box.current!.getBoundingClientRect();
    const [x, y] = toPhoto(e.clientX - r.left, e.clientY - r.top);
    setHeld([x, y]);
    if (d.kind === "origin") return setOrigin([x, y]);
    if (d.kind === "known" || d.kind === "size") {
      const to = (s: PhotoSize): PhotoSize => ({ ...s, line: (d.end ? [s.line[0], s.line[1], x, y] : [x, y, s.line[2], s.line[3]]) as Seg });
      return d.kind === "known" ? setKnown(to) : setSizes((all) => all.map((s, i) => (i === d.line ? to(s) : s)));
    }
    const set = (d.kind === "red" ? setRed : d.kind === "green" ? setGreen : setBlue) as React.Dispatch<React.SetStateAction<[Seg, Seg]>>;
    set((pair) => {
      const next = pair.map((s) => [...s] as Seg) as [Seg, Seg];
      next[d.line][d.end * 2] = x;
      next[d.line][d.end * 2 + 1] = y;
      return next;
    });
  };

  const pair = (kind: "red" | "green" | "blue", segs: [Seg, Seg], color: string) => {
    const vp = meet(segs[0], segs[1]);
    return (
      <g key={kind}>
        {segs.map((s, i) => {
          const [ax, ay] = toScreen(s[0], s[1]);
          const [bx, by] = toScreen(s[2], s[3]);
          // dashed guide on toward the vanishing point (or far along the line)
          const far = vp ? toScreen(vp[0], vp[1]) : [bx + (bx - ax) * 20, by + (by - ay) * 20];
          return (
            <g key={i}>
              <line x1={ax} y1={ay} x2={far[0]} y2={far[1]} stroke={color} strokeOpacity={0.5} strokeDasharray="6 5" strokeWidth={1.2} />
              <line x1={ax} y1={ay} x2={bx} y2={by} stroke={color} strokeWidth={2.5} />
              {[0, 1].map((end) => {
                const [cx, cy] = end ? [bx, by] : [ax, ay];
                return (
                  <circle
                    key={end}
                    cx={cx}
                    cy={cy}
                    r={7}
                    fill="#fff"
                    stroke={color}
                    strokeWidth={2.5}
                    style={{ cursor: "grab" }}
                    onPointerDown={(e) => {
                      (e.target as Element).setPointerCapture(e.pointerId);
                      drag.current = { kind, line: i, end };
                    }}
                  />
                );
              })}
            </g>
          );
        })}
      </g>
    );
  };

  const measured = (i: number) => (typeof found === "string" || !found.lengths[i] || !ref ? null : formatLength(found.lengths[i], units));
  /** a size on the photo: its line with a handle at each end, and what it says */
  const sizeLine = (s: PhotoSize, color: string, label: string, kind: "known" | "size", line: number) => {
    const [ax, ay] = toScreen(s.line[0], s.line[1]);
    const [bx, by] = toScreen(s.line[2], s.line[3]);
    return (
      <g key={`${kind}${line}`} data-size={kind === "known" ? "known" : line}>
        <line x1={ax} y1={ay} x2={bx} y2={by} stroke="#fff" strokeWidth={5} strokeOpacity={0.7} />
        <line x1={ax} y1={ay} x2={bx} y2={by} stroke={color} strokeWidth={3} />
        {[0, 1].map((end) => (
          <circle
            key={end}
            cx={end ? bx : ax}
            cy={end ? by : ay}
            r={7}
            fill={color}
            stroke="#fff"
            strokeWidth={2}
            style={{ cursor: "grab" }}
            onPointerDown={(e) => {
              (e.target as Element).setPointerCapture(e.pointerId);
              drag.current = { kind, line, end };
            }}
          />
        ))}
        <text className="mp-size" x={(ax + bx) / 2} y={(ay + by) / 2 - 10} textAnchor="middle" stroke={color} fill="#fff">
          {label}
        </text>
      </g>
    );
  };
  const facePick = (s: PhotoSize, set: (f: PhotoFace) => void, what: string) => (
    <select value={s.face} aria-label={`${t("matchphoto.face")}: ${what}`} title={`${t("matchphoto.faceTip")}: ${PHOTO_FACES.map((f) => t(`matchphoto.face.${f}`)).join(" · ")}`} onChange={(e) => set(e.target.value as PhotoFace)}>
      {PHOTO_FACES.map((f) => (
        <option key={f} value={f}>
          {/* which colors run in it is in the tooltip: there is no room for that here */}
          {t(`matchphoto.face.${f}`).split(/\s*[(（]/)[0]}
        </option>
      ))}
    </select>
  );
  const letter = (i: number) => (i < 26 ? String.fromCharCode(65 + i) : String(i + 1));
  const [gx, gy] = toScreen(origin[0], origin[1]);
  return (
    <div className="matchphoto" ref={box}>
      <svg onPointerMove={move} onPointerUp={() => ((drag.current = null), setHeld(null))}>
        <image href={src} x={ox} y={oy} width={width * k} height={height * k} preserveAspectRatio="none" />
        {pair("red", red, RED)}
        {pair("green", green, GREEN)}
        {blue && pair("blue", blue, BLUE)}
        {sizeLine(known, KNOWN, ref ? formatLength(length, units) : "?", "known", 0)}
        {sizes.map((s, i) => sizeLine(s, SIZE, `${letter(i)}${measured(i) ? `  ${measured(i)}` : ""}`, "size", i))}
        <circle
          cx={gx}
          cy={gy}
          r={8}
          fill="#f5d90a"
          stroke="#1c1e26"
          strokeWidth={2}
          style={{ cursor: "grab" }}
          onPointerDown={(e) => {
            (e.target as Element).setPointerCapture(e.pointerId);
            drag.current = { kind: "origin", line: 0, end: 0 };
          }}
        />
        {held && <Magnifier src={src} width={width} height={height} at={held} on={toScreen(...held)} k={k} />}
      </svg>
      <div className="mp-panel">
        <div className="section-title">{t("matchphoto.title")}</div>
        <p>
          <span className="mp-key" style={{ background: RED }} />
          {t("matchphoto.red")}
        </p>
        <p>
          <span className="mp-key" style={{ background: GREEN }} />
          {t("matchphoto.green")}
        </p>
        {blue ? (
          <p>
            <span className="mp-key" style={{ background: BLUE }} />
            {t("matchphoto.blue")}{" "}
            <button className="link" onClick={() => setBlue(null)}>
              {t("matchphoto.removeBlue")}
            </button>
          </p>
        ) : (
          <button className="btn small ghost mp-blue" title={t("matchphoto.blueTip")} onClick={addBlue}>
            + {t("matchphoto.addBlue")}
          </button>
        )}
        <p>
          <span className="mp-key" style={{ background: "#f5d90a" }} />
          {t("matchphoto.origin")}
        </p>
        <label className="field">
          <span>{t("matchphoto.sceneName")}</span>
          <input value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <p className="mp-known">
          <span className="mp-key" style={{ background: KNOWN }} />
          {t("matchphoto.known")}
        </p>
        <div className="mp-row">
          <input value={knownText} placeholder={formatLength(units === "ft" || units === "in" ? 0.9144 : 0.9, units)} aria-label={t("matchphoto.knownLabel")} aria-invalid={typed && !ref} onChange={(e) => setKnownText(e.target.value)} />
          {facePick(known, (face) => setKnown((s) => ({ ...s, face })), t("matchphoto.knownLabel"))}
        </div>
        {ref ? (
          <>
            {sizes.map((s, i) => (
              <div key={i} className="mp-row" data-size-row={letter(i)}>
                <b style={{ color: SIZE }}>{letter(i)}</b>
                <output>{measured(i) ?? "—"}</output>
                {facePick(s, (face) => setSizes((all) => all.map((x, j) => (j === i ? { ...x, face } : x))), letter(i))}
                <button className="icon-btn" aria-label={`${t("matchphoto.removeSize")} ${letter(i)}`} onClick={() => setSizes((all) => all.filter((_, j) => j !== i))}>
                  ×
                </button>
              </div>
            ))}
            <button className="btn small ghost mp-add" onClick={addSize}>
              + {t("matchphoto.addSize")}
            </button>
            {sizes.length > 0 && <p className="mp-note">{t("matchphoto.sizesNote")}</p>}
          </>
        ) : (
          <label className="field">
            <span>{t("matchphoto.distance")}</span>
            <input value={distance} onChange={(e) => setDistance(e.target.value)} title={t("matchphoto.distanceTip")} />
          </label>
        )}
        {typeof found === "string" && <p className="mp-wrong">{t(`matchphoto.wrong.${found}`)}</p>}
        <div className="row gap" style={{ marginTop: 10 }}>
          <button className="btn small" disabled={typeof found === "string" || (!!ref && sizes.some((_, i) => !measured(i)))} onClick={() => onDone({ red, green, blue, origin, distance: parseFloat(distance) || 15, name: name.trim() || defaultName, known: ref, measure: ref ? sizes : [] })}>
            {t("pos.done")}
          </button>
          <button className="btn small ghost" onClick={onCancel}>
            {t("dialog.cancel")}
          </button>
        </div>
      </div>
    </div>
  );
}
