// SketchCraft's engine as WebAssembly (web/, the /try page), driven the way the desktop app drives the bridge:
// `exec` a command, read the `scene`. It runs in a worker (wasmworker.ts); the Node smoke test loads it too.
//
// In a browser the engine can't catch its own crash: a bug in one command stops the whole module. So every command
// that changed the model is kept, and after a crash a fresh engine replays them; the model is as it was before the
// command that crashed, which answers with an error like any other.
//
// Saves and exports write into /downloads in the in-memory file system (wasi.ts); each reply carries what was written
// there, and the page downloads it.

import { MemFs, wasi } from "./wasi.ts";

export interface Out {
  name: string;
  data: Uint8Array;
}
export type WasmReply = Record<string, unknown> & { ok?: boolean; error?: string; rev?: number; downloads?: Out[] };

/** where a save or an export writes (files.ts gives this folder in a browser) */
export const DOWNLOADS = "/downloads";
const HOME = "/home/sketchcraft";

export class WasmEngine {
  private x!: WebAssembly.Exports & {
    memory: WebAssembly.Memory;
    sc_alloc: (n: number) => number;
    sc_free: (p: number, n: number) => void;
    sc_exec: (p: number, n: number) => bigint;
    sc_scene: () => bigint;
    sc_scene_bin: () => bigint;
    sc_scene_bin_since: (since: bigint) => bigint;
    sc_version: () => bigint;
    _initialize?: () => void;
  };
  private fs = new MemFs();
  /** commands that changed the model, to replay after a crash */
  private log: Record<string, unknown>[] = [];
  private rev = -1;
  private lines: string[] = [];
  private enc = new TextEncoder();
  private dec = new TextDecoder();
  restarts = 0;

  private module: WebAssembly.Module;
  private onLine: (l: string) => void;
  private constructor(module: WebAssembly.Module, onLine: (l: string) => void) {
    this.module = module;
    this.onLine = onLine;
  }

  static async create(module: WebAssembly.Module, onLine: (l: string) => void = () => {}): Promise<WasmEngine> {
    const e = new WasmEngine(module, onLine);
    await e.start();
    return e;
  }

  private async start() {
    this.fs.mkdirs(DOWNLOADS);
    this.fs.mkdirs(`${HOME}/Documents`);
    const w = wasi(this.fs, { HOME, USER: "sketchcraft", SKETCHCRAFT_WEB: "1" }, (l) => {
      this.lines.push(l);
      if (this.lines.length > 40) this.lines.shift();
      this.onLine(l);
    });
    const inst = await WebAssembly.instantiate(this.module, { wasi_snapshot_preview1: w.imports });
    this.x = inst.exports as typeof this.x;
    w.setMemory(this.x.memory);
    this.x._initialize?.();
  }

  private read(packed: bigint): unknown {
    const v = BigInt.asUintN(64, packed);
    const p = Number(v >> 32n), n = Number(v & 0xffffffffn);
    const s = this.dec.decode(new Uint8Array(this.x.memory.buffer, p, n));
    this.x.sc_free(p, n);
    return JSON.parse(s);
  }

  private raw(req: unknown): WasmReply {
    const b = this.enc.encode(JSON.stringify(req));
    const p = this.x.sc_alloc(b.length);
    new Uint8Array(this.x.memory.buffer, p, b.length).set(b);
    return this.read(this.x.sc_exec(p, b.length)) as WasmReply;
  }

  /** Run a command. `as`: "ui" for the person, "plugin" for plugin code (`plugin` names it). */
  async exec(cmd: Record<string, unknown>, as: "ui" | "plugin" = "ui", plugin: string | null = null): Promise<WasmReply> {
    const before = new Set(this.fs.files(DOWNLOADS).map((f) => `${f.path}@${f.mtime}`));
    let reply: WasmReply;
    try {
      reply = this.raw({ cmd, as, plugin });
    } catch (e) {
      const why = this.lines.filter((l) => /panicked|error/i.test(l)).slice(-2).join(" ") || String(e);
      await this.recover();
      return { ok: false, error: `SketchCraft hit a bug running that, so it was undone (${why.slice(0, 300)}).` };
    }
    if (reply.ok && typeof reply.rev === "number" && reply.rev !== this.rev) this.log.push({ cmd, as, plugin });
    if (typeof reply.rev === "number") this.rev = reply.rev;
    // what a save or an export wrote, to download (its own name: install_plugin, for one, answers with a "files" of its own)
    const files = this.fs.files(DOWNLOADS).filter((f) => !before.has(`${f.path}@${f.mtime}`));
    if (files.length) {
      reply.downloads = files.map((f) => ({ name: f.path.slice(DOWNLOADS.length + 1), data: f.data.slice() }));
      for (const f of files) this.fs.remove(f.path);
    }
    return reply;
  }

  /** The model as a .sketchcraft file's text, for the tab's own autosave (#521): saved to a scratch file in the
   *  engine's memory (not Downloads, so nothing is downloaded), read and removed. null when it couldn't be saved. */
  async snapshot(): Promise<string | null> {
    const path = `${HOME}/Documents/.autosave.sketchcraft`;
    const r = this.raw({ cmd: { cmd: "save", path }, as: "ui", plugin: null });
    const data = r.ok ? this.fs.read(path) : null;
    this.fs.remove(path);
    return data ? this.dec.decode(data) : null;
  }

  /** what the view draws */
  scene(): unknown {
    try {
      return this.read(this.x.sc_scene());
    } catch {
      return { faces: [], edges: [], error: "SketchCraft couldn't draw this model." };
    }
  }

  /** what the view draws, as bytes (see `decodeScene` in engine.ts); copied out of the module's memory so it can be handed to the page */
  sceneBytes(since = 0): ArrayBuffer {
    try {
      const v = BigInt.asUintN(64, this.x.sc_scene_bin_since ? this.x.sc_scene_bin_since(BigInt(since)) : this.x.sc_scene_bin());
      const p = Number(v >> 32n), n = Number(v & 0xffffffffn);
      const out = new Uint8Array(this.x.memory.buffer, p, n).slice().buffer;
      this.x.sc_free(p, n);
      return out;
    } catch {
      const enc = new TextEncoder().encode(JSON.stringify({ scene: { faces: [], edges: [], error: "SketchCraft couldn't draw this model." }, arrays: [] }));
      const out = new Uint8Array(8 + enc.length);
      out.set([0x53, 0x43, 0x4e, 0x31]);
      new DataView(out.buffer).setUint32(4, enc.length, true);
      out.set(enc, 8);
      return out.buffer;
    }
  }

  version(): string {
    return this.read(this.x.sc_version()) as string;
  }

  /** A fresh engine with the same model: replay what changed it (files the engine kept, like backups, stay). */
  private async recover() {
    this.restarts++;
    const log = this.log;
    this.log = [];
    this.rev = -1;
    await this.start();
    for (const r of log) {
      try {
        const out = this.raw(r);
        if (out.ok) this.log.push(r);
        if (typeof out.rev === "number") this.rev = out.rev;
      } catch {
        // a step that crashes again is left out
        await this.start();
      }
    }
  }
}
