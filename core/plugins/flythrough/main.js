// Flythrough (#615): key the camera, so a video moves through the model.
//
// "Flythrough: through saved views…" keys the camera at saved views (scenes), in the order picked, so many seconds
// apart. The curves are smooth: it sets off and stops gently and glides through the views between, or rests at each.
//
// "Flythrough: along a path…" takes a picked path (a chain of edges, open or closed) and moves the camera along it at an
// even speed, at eye height above it, corners rounded, looking ahead or at what is picked (or the model's middle).
//
// "Flythrough: sample" builds a little courtyard with three saved views and flies through them.
//
// The camera's earlier keys are replaced; objects keep theirs. Play on the time bar looks through the camera, and
// Render… › Render video… makes the .mp4.

const FPS = 24;
const SLOTS = 12; // most views in one flight
const NONE = "(none)";
const AHEAD = "Ahead, along the path";
const AT_PICK = "At what is picked";
const AT_MODEL = "At the middle of the model";
const MAX_POINTS = 4000;
const MAX_KEYS = 400;
const MAX_SECONDS = 3600;

const dist = (a, b) => Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
const lerp = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
const num = (v, lo, hi, d) => (Number.isFinite(Number(v)) && v !== "" && v != null ? Math.min(hi, Math.max(lo, Number(v))) : d);
const round1 = (n) => +n.toFixed(1);
const ordinal = (n) => n + (n % 10 === 1 && n !== 11 ? "st" : n % 10 === 2 && n !== 12 ? "nd" : n % 10 === 3 && n !== 13 ? "rd" : "th");

const lengthFormatter = (units) => (m) => {
  if (units === "ft" || units === "in") {
    const i = Math.round((m / 0.0254) * 8) / 8;
    return `${Math.floor(i / 12)}' ${+(i % 12).toFixed(3)}"`;
  }
  return units === "m" ? `${+m.toFixed(3)} m` : `${Math.round(m * 1000)} mm`;
};

/** ctx.run, but an engine's "no" is an error */
const strict = (ctx) => async (cmd) => {
  const r = await ctx.run(cmd);
  if (!r || r.ok === false) throw new Error((r && r.error) || cmd.cmd);
  return r;
};

/** the range covers the flight, and any object that moves for longer */
async function setRange(run, end, loop) {
  const info = await run({ cmd: "anim_info" });
  let last = end;
  for (const tr of info.tracks || []) for (const ks of Object.values(tr.channels)) for (const k of ks) last = Math.max(last, k.t);
  // a loop's last frame is its first again: stop one short so a looped video doesn't stutter
  await run({ cmd: "anim_range", fps: info.fps || FPS, start: 0, end: last > end ? last : loop ? end - 1 / (info.fps || FPS) : end });
}

const HOW = "Play on the time bar looks through the camera; Render… › Render video… makes the .mp4.";

// ---- through saved views -----------------------------------------------------------------------------------------

/** key the camera at `views` (names, in order), `seconds` from one to the next, resting `hold` seconds at each */
async function fly(ctx, views, { seconds, hold }) {
  const run = strict(ctx);
  await run({ cmd: "anim_clear", camera: true });
  let t = 0;
  for (const [i, view] of views.entries()) {
    if (i) t += seconds;
    await run({ cmd: "anim_key", camera: true, view, time: t, interp: "auto", ease: "none" });
    if (hold > 0) {
      t += hold;
      await run({ cmd: "anim_key", camera: true, view, time: t, interp: "auto", ease: "none" });
    }
  }
  await setRange(run, t, false);
  return t;
}

const saidViews = (n, end, o) => `The camera moves through ${n} views in ${round1(end)} s${o.hold > 0 ? `, resting ${round1(o.hold)} s at each` : ""}. ${HOW}`;

sketchcraft.command("flythrough-views", async (ctx) => {
  const names = ((await ctx.run({ cmd: "info" })) || {}).views || [];
  if (names.length < 2) return ctx.toast(`Save two or more views first (Views › Save view): ${names.length ? "there is only one" : "there are none yet"}.`);
  const slots = Math.min(SLOTS, names.length + 1);
  const a = await ctx.ask({
    title: "Flythrough: through saved views",
    text: `The camera glides from one saved view to the next.${names.length > SLOTS ? ` Pick up to ${SLOTS} of your ${names.length}.` : ""} The same view twice is fine, to come back to where it began.`,
    ok: "Fly",
    fields: [
      ...Array.from({ length: slots }, (_, i) => ({ id: `view${i + 1}`, label: `${ordinal(i + 1)} view`, type: "choice", options: i < 2 ? names : [NONE, ...names], value: names[i] ?? NONE })),
      { id: "seconds", label: "Seconds from one to the next", type: "number", value: 4, min: 0.2, max: 120 },
      { id: "hold", label: "Seconds to rest at each", type: "number", value: 0, min: 0, max: 60, hint: "0 glides through" },
    ],
  });
  if (!a) return;
  const views = Array.from({ length: slots }, (_, i) => a[`view${i + 1}`]).filter((v) => names.includes(v));
  if (views.length < 2) return ctx.toast("Pick two or more views.");
  const o = { seconds: num(a.seconds, 0.2, 120, 4), hold: num(a.hold, 0, 60, 0) };
  try {
    ctx.toast(saidViews(views.length, await fly(ctx, views, o), o));
  } catch (e) {
    ctx.toast("Couldn't key the camera: " + e.message);
  }
});

// ---- along a path ------------------------------------------------------------------------------------------------

/** a path's points, with each one's distance along it, and its length (closed: the last joins the first) */
function measure(points, closed) {
  const pts = closed ? [...points, points[0]] : points;
  const at = [0];
  for (let i = 1; i < pts.length; i++) at.push(at[i - 1] + dist(pts[i - 1], pts[i]));
  return { pts, at, length: at[at.length - 1], closed };
}

/** where the path is `d` along it: round again on a loop; straight on past the ends of an open one */
function along(path, d) {
  const { pts, at, length, closed } = path;
  if (closed) d = ((d % length) + length) % length;
  let i = 0;
  while (i < pts.length - 2 && at[i + 1] <= d) i++;
  return lerp(pts[i], pts[i + 1], (d - at[i]) / Math.max(1e-9, at[i + 1] - at[i]));
}

/** the same with the corners rounded: the middle of what lies within `r` either side */
function smooth(path, d, r) {
  if (!path.closed) r = Math.min(r, d, path.length - d);
  if (r < 1e-6) return along(path, d);
  const n = 12;
  const sum = [0, 0, 0];
  for (let k = 0; k < n; k++) along(path, d + r * ((2 * k + 1) / n - 1)).forEach((v, i) => (sum[i] += v / n));
  return sum;
}

/** the camera's keys: [{ t, eye, target }], at an even speed, `height` above the path */
function walk(path, { speed, height, at }) {
  const corner = Math.min(path.length / 8, Math.max(0.5, speed * 0.8));
  const ahead = Math.min(path.length / 4, Math.max(1.5, speed * 1.5));
  const up = (p) => [p[0], p[1], p[2] + height];
  // a key every half second, fewer on a long way
  const n = Math.min(MAX_KEYS, Math.max(4, Math.ceil(path.length / speed / 0.5)));
  return Array.from({ length: n + 1 }, (_, i) => {
    const d = (path.length * i) / n;
    const eye = up(smooth(path, d, corner));
    // near an open path's end there is nothing ahead to round: look straight on
    const next = path.closed || d + ahead <= path.length ? smooth(path, d + ahead, corner) : along(path, d + ahead);
    return { t: d / speed, eye, target: at || up(next) };
  });
}

/** the middle of what these ids are, or of the whole model */
async function middle(ctx, picked) {
  if (picked.length) {
    const r = (await ctx.run({ cmd: "check" })) || {};
    const boxes = [...(r.groups || []), ...(r.instances || [])].filter((g) => picked.includes(g.id) && g.min && g.max);
    if (boxes.length) return [0, 1, 2].map((i) => (Math.min(...boxes.map((b) => b.min[i])) + Math.max(...boxes.map((b) => b.max[i]))) / 2);
  }
  const b = ((await ctx.run({ cmd: "info" })) || {}).bounds;
  return b ? lerp(b.min, b.max, 0.5) : [0, 0, 0];
}

sketchcraft.command("flythrough-path", async (ctx) => {
  const fmt = lengthFormatter(ctx.units);
  const sel = ctx.selection || {};
  if (!(sel.edges || []).length) return ctx.toast("Pick the path first: a chain of edges (and, with it, something to look at if you like).");
  const raw = await ctx.run({ cmd: "path_points", path: sel.edges });
  if (!raw || raw.ok === false || (raw.points || []).length < 2) return ctx.toast("Those edges aren't one path: pick a single chain of connected edges.");
  if (raw.points.length > MAX_POINTS) return ctx.toast(`That path has ${raw.points.length} points; the most is ${MAX_POINTS}. Draw it with fewer segments.`);
  const there = measure(raw.points, raw.closed);
  if (there.length < 0.5) return ctx.toast("That path is too short to fly along.");
  const picked = [...(sel.groups || []), ...(sel.instances || [])];
  const looks = [AHEAD, ...(picked.length ? [AT_PICK] : []), AT_MODEL];
  const a = await ctx.ask({
    title: "Flythrough: along a path",
    text: `The camera follows the ${fmt(there.length)} ${raw.closed ? "loop" : "path"}, its corners rounded.`,
    ok: "Fly",
    fields: [
      { id: "look", label: "It looks", type: "choice", options: looks, value: picked.length ? AT_PICK : AHEAD },
      { id: "height", label: "Height above the path", type: "length", value: 1.6, min: 0, max: 1000 },
      { id: "speed", label: "Speed (m/s)", type: "number", value: 1.4, min: 0.05, max: 100, hint: "1.4 is a stroll, 5 a slow drone" },
      { id: "fov", label: "Field of view (°)", type: "number", value: 50, min: 10, max: 120 },
      { id: "back", label: "Go the other way", type: "check", value: false },
    ],
  });
  if (!a) return;
  const o = { speed: num(a.speed, 0.05, 100, 1.4), height: num(a.height, 0, 1000, 1.6), fov: num(a.fov, 10, 120, 50), at: null };
  if (there.length / o.speed > MAX_SECONDS) return ctx.toast("That would take over an hour: go faster.");
  try {
    const run = strict(ctx);
    if (a.look === AT_PICK) o.at = await middle(ctx, picked);
    if (a.look === AT_MODEL) o.at = await middle(ctx, []);
    ctx.progress("Keying the camera…");
    const keys = walk(a.back ? measure([...raw.points].reverse(), raw.closed) : there, o);
    await run({ cmd: "anim_clear", camera: true });
    for (const k of keys) await run({ cmd: "anim_key", camera: true, time: k.t, eye: k.eye, target: k.target, fov: o.fov, interp: "linear", ease: "none" });
    const end = keys[keys.length - 1].t;
    await setRange(run, end, raw.closed);
    ctx.toast(`The camera follows the ${fmt(there.length)} ${raw.closed ? "loop" : "path"} in ${round1(end)} s. ${HOW}`);
  } catch (e) {
    ctx.toast("Couldn't key the camera: " + e.message);
  }
});

// ---- the sample --------------------------------------------------------------------------------------------------

// a box's faces (outward) from corner a to corner b
const box = ([x0, y0, z0], [x1, y1, z1]) => [
  [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
  [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
  [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
  [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
  [[x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]],
  [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
];

sketchcraft.command("flythrough-sample", async (ctx) => {
  const run = strict(ctx);
  const part = async (name, color, boxes) => {
    const g = await run({ cmd: "begin_group", name });
    await run({ cmd: "polygons", exact: true, items: boxes.flatMap(([a, b]) => box(a, b)) });
    await run({ cmd: "end_group" });
    await run({ cmd: "material", name: `Courtyard ${name.toLowerCase()}`, color, roughness: 0.9, metalness: 0 });
    await run({ cmd: "paint", ids: [g.group], material: `Courtyard ${name.toLowerCase()}` });
  };
  try {
    await part("Paving", [0.62, 0.58, 0.5], [[[-7, -7, -0.2], [7, 7, 0]]]);
    // walls round three sides, the near one with a gateway in it
    await part("Walls", [0.9, 0.85, 0.74], [
      [[-7, 6.6, 0], [7, 7, 3]],
      [[-7, -6.6, 0], [-6.6, 6.6, 3]],
      [[6.6, -6.6, 0], [7, 6.6, 3]],
      [[-7, -7, 0], [-1.5, -6.6, 3]],
      [[1.5, -7, 0], [7, -6.6, 3]],
      [[-1.5, -7, 2.4], [1.5, -6.6, 3]],
    ]);
    await part("Plinth", [0.45, 0.46, 0.5], [[[-1, -1, 0], [1, 1, 0.6]]]);
    await part("Sculpture", [0.72, 0.3, 0.2], [[[-0.6, -0.25, 0.6], [-0.2, 0.25, 2.6]], [[0.2, -0.25, 0.6], [0.6, 0.25, 2.6]], [[-0.6, -0.25, 2.6], [0.6, 0.25, 3]]]);
    await part("Benches", [0.5, 0.34, 0.2], [[[-5.6, -2, 0], [-5, 2, 0.45]], [[5, -2, 0], [5.6, 2, 0.45]]]);
    const views = [
      { name: "Flythrough 1: the gate", eye: [0, -15, 2], target: [0, 0, 1.6], fov: 45 },
      { name: "Flythrough 2: inside", eye: [4.4, -4.6, 1.7], target: [0, 0, 1.6], fov: 55 },
      { name: "Flythrough 3: from above", eye: [9, 5, 9], target: [0, 0, 0.8], fov: 45 },
    ];
    for (const v of views) await run({ cmd: "save_view", ...v, camera_only: true });
    const o = { seconds: 4, hold: 0 };
    const end = await fly(ctx, views.map((v) => v.name), o);
    await run({ cmd: "anim_show", time: 0 });
    ctx.toast(saidViews(views.length, end, o));
  } catch (e) {
    ctx.toast("Couldn't build the sample: " + e.message);
  }
});
