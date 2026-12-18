// #601: picking something must not move the 3D view. In the layouts that dock the workspace strip above the model
// (Classic, Desktop) the strip filled with a selection's actions wrapped to a second row and pushed the model down a row
// ("the whole view jumps"). The strip stays one row high; what doesn't fit scrolls sideways.
//   SKETCHCRAFT_ENGINE=wasm SKETCHCRAFT_DEV_PORT=8091 node tools/ui-tests/strip-steady.mjs  (or through run.mjs with the bridge)
import { IN_PAGE_ENGINE, launch, PAGE, pageExec } from "../demos/lib.mjs";

// narrow enough that a selection's actions are more than the row holds even where the fonts are narrower (Linux), and
// still wider than the phone layouts (700 px and below)
const NARROW = { width: 800, height: 760 };

let failed = 0;
const check = (ok, what, more = "") => {
  console.log(
    `${ok ? "ok  " : "FAIL"} ${what}${ok || !more ? "" : `: ${more}`}`,
  );
  if (!ok) failed++;
};

const browser = await launch();
for (const layout of ["classic", "desktop"]) {
  // a narrow window, so a selection's actions are more than one row's worth
  const ctx = await browser.newContext({ viewport: NARROW });
  await ctx.addInitScript((layout) => {
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("sketchcraft.layout", layout);
    localStorage.setItem("sketchcraft.workspace", "model");
    localStorage.setItem("sketchcraft.onboarded", "1");
  }, layout);
  const p = await ctx.newPage();
  await p.goto(PAGE);
  await p.waitForSelector(".viewport canvas");
  if (IN_PAGE_ENGINE)
    await p.waitForFunction(
      () => typeof window.__sketchcraftRun === "function",
    );
  // (an empty model: the suite before this one may have left a group open)
  await pageExec(p, { cmd: "new" });
  for (const [name, x] of [
    ["A", 0],
    ["B", 1.5],
  ]) {
    await pageExec(p, { cmd: "begin_group", name });
    const f = (
      await pageExec(p, { cmd: "rect", from: [x, 0, 0], to: [x + 2, 2, 0] })
    ).face;
    await pageExec(p, { cmd: "pushpull", face: f, distance: 2 });
    await pageExec(p, { cmd: "end_group" });
  }
  await p.waitForTimeout(800);
  const strip = p.locator(".ws-strip");
  const top = () =>
    p.locator(".viewport").evaluate((v) => v.getBoundingClientRect().top);
  const before = await top();
  const stripBefore = (await strip.boundingBox())?.height;
  // select both boxes: the strip fills with their solid actions
  await p.keyboard.press(
    process.platform === "darwin" ? "Meta+a" : "Control+a",
  );
  await p.waitForTimeout(600);
  const buttons = await strip.locator("button").count();
  const after = await top();
  const stripAfter = (await strip.boundingBox())?.height;
  const scrolls = await strip.evaluate((s) => s.scrollWidth > s.clientWidth);
  check(
    buttons >= 4,
    `${layout}: selecting two solids fills the strip with their actions (${buttons})`,
  );
  check(
    after === before && stripAfter === stripBefore,
    `${layout}: the model does not move when something is picked`,
    `view top ${before} -> ${after}, strip ${stripBefore} -> ${stripAfter}`,
  );
  check(
    scrolls,
    `${layout}: in a narrow window the actions are more than the row holds (so it scrolls)`,
    `scroll width ${await strip.evaluate((s) => s.scrollWidth)} vs ${await strip.evaluate((s) => s.clientWidth)} visible`,
  );
  // what doesn't fit is a turn of the mouse wheel away (the strip has no scroll bar)
  const box = await strip.boundingBox();
  await p.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await p.mouse.wheel(0, 400);
  await p.waitForTimeout(300);
  check(
    (await strip.evaluate((s) => s.scrollLeft)) > 0,
    `${layout}: the mouse wheel scrolls the strip sideways`,
  );
  check((await top()) === before, `${layout}: and the model stays put`);
  await p.screenshot({
    path: `${process.env.SHOT_DIR ?? "/tmp"}/strip-steady-${layout}.png`,
  });
  await ctx.close();
}
await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
