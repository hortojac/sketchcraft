#!/usr/bin/env node
// Smoke test for the /try page's engine: the WebAssembly engine with the page's own wrapper (app/src/wasmengine.ts,
// app/src/wasi.ts), in Node. Builds a box, saves and exports into the in-memory /downloads, opens what it saved, and
// survives a crash.
//   node --experimental-strip-types tools/web/smoke.mjs target-wasm/wasm32-wasip1/release/sketchcraft_web.wasm
import fs from 'node:fs';
import { WasmEngine } from '../../app/src/wasmengine.ts';

const file = process.argv[2];
let failed = 0;
const check = (ok, what, more = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${more ? ` (${more})` : ''}`);
  if (!ok) failed++;
};
const t = performance.now();
const e = await WasmEngine.create(await WebAssembly.compile(fs.readFileSync(file)));
check(true, `loaded in ${Math.round(performance.now() - t)} ms`, e.version());
const r = await e.exec({ cmd: 'rect', from: [0, 0, 0], to: [4, 3, 0] });
check(r.ok, 'a rectangle', JSON.stringify(r).slice(0, 120));
let s = e.scene();
const face = s.faces?.[0]?.id;
check(s.faces?.length === 1, 'the scene has its face', `${s.faces?.length}`);
const p = await e.exec({ cmd: 'pushpull', face, distance: 2.5 });
check(p.ok, 'pushed up 2.5 m', JSON.stringify(p).slice(0, 120));
s = e.scene();
check(s.faces?.length === 6, 'a box: six faces', `${s.faces?.length}`);
check(Math.abs(Math.max(...s.positions.filter((_, i) => i % 3 === 2)) - 2.5) < 1e-6, 'its top is at 2.5 m');
check((await e.exec({ cmd: 'undo' })).ok && e.scene().faces.length === 1, 'undo takes the push back');
check((await e.exec({ cmd: 'redo' })).ok && e.scene().faces.length === 6, 'redo puts it back');
const pic = await e.exec({ cmd: 'render', width: 64, height: 48, samples: 2 });
check(pic.ok !== false, 'a small render (the clock and the work split)', JSON.stringify(pic).slice(0, 80));

// saving and exporting write into /downloads, and come back with the reply
const save = await e.exec({ cmd: 'save', path: '/downloads/Box.sketchcraft' });
const saved = save.downloads?.find((f) => f.name === 'Box.sketchcraft');
check(save.ok && saved && saved.data.length > 100, 'Save writes the model, handed back to download', `${save.error ?? ''} ${saved?.data.length} bytes`);
for (const [cmd, name] of [['export_glb', 'Box.glb'], ['export_stl', 'Box.stl'], ['export_obj', 'Box.obj'], ['export_dxf', 'Box.dxf'], ['export_skp', 'Box.skp']]) {
  const x = await e.exec({ cmd, path: `/downloads/${name}` });
  const got = x.downloads?.find((f) => f.name === name);
  check(x.ok && got && got.data.length > 50, `${cmd} gives ${name}`, `${x.error ?? ''} ${got?.data.length} bytes, ${x.downloads?.length} file(s)`);
  if (cmd === 'export_skp' && got) {
    const clean = await e.exec({ cmd: 'skp_export_report' });
    check(clean.ok && Object.values(clean.report).every((group) => !Object.keys(group).length), 'plain box needs no SKP warning');
    const copy = await WasmEngine.create(await WebAssembly.compile(fs.readFileSync(file)));
    const opened = await copy.exec({ cmd: 'import_skp', name: 'Box', top_level: true, data: Buffer.from(got.data).toString('base64') });
    check(opened.ok && opened.faces === 6, 'SKP reopens as six editable faces', opened.error);
    await copy.exec({ cmd: 'stairs', at: [6, 0, 0], rise: 2.7, width: 1 });
    const warning = await copy.exec({ cmd: 'skp_export_report' });
    check(warning.ok && warning.report.geometry.stairs === 1 && !warning.downloads, 'SKP preview counts a staircase without writing');
  }
  if (cmd === 'export_glb' && got) {
    const imported = await e.exec({ cmd: 'import_gltf', name: 'Box', data: Buffer.from(got.data).toString('base64') });
    check(imported.ok && imported.faces === 12, 'GLB opens as twelve triangles', imported.error);
    check((await e.exec({ cmd: 'undo' })).ok && !e.scene().instances.length, 'one undo removes the imported box');
  }
}
const pdf = await e.exec({ cmd: 'export_pdf', path: '/downloads/Box.pdf', width: 400, height: 300 });
check(pdf.ok && pdf.downloads?.[0]?.data.length > 100, 'a PDF', `${pdf.error ?? ''}`);

// open what was saved
await e.exec({ cmd: 'new' });
check(e.scene().faces.filter((f) => f).length <= 1, 'New empties the model');
const o = await e.exec({ cmd: 'open', data: new TextDecoder().decode(saved.data) });
check(o.ok && e.scene().faces.length === 6, 'Open brings the saved box back', `${o.error ?? ''} ${e.scene().faces.length}`);

// a wrong command is an error
const bad = await e.exec({ cmd: 'nonsense' });
check(bad.ok === false, 'a wrong command is an error, not a crash', bad.error?.slice(0, 60));
// plugins can't touch files
const pl = await e.exec({ cmd: 'save', path: '/downloads/x.sketchcraft' }, 'plugin', 'test');
check(pl.ok === false, 'a plugin may not save', pl.error?.slice(0, 80));
console.log(failed ? `${failed} check(s) failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
