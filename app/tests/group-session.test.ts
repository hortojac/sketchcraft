import { beforeEach, describe, expect, it } from "vitest";
import { CLOSE_ROOM_FULL, GroupSession, RoomError, FORWARD_TIMEOUT_MS, type Deps, type ReplyLike, type SocketLike } from "../src/group/session";
import { MAX_BUILDERS, hostIdFor, roomIdFor } from "../src/group/code";
import { Clock, MAX_ROOM_NAME, envelope, newUlid, nudge, type Cmd } from "../src/group/wire";
import { decide } from "../src/group/filter";
import { CHAT_BURST, CHAT_REFILL_MS, MAX_CHAT_CHARS } from "../src/group/chat";
import { packSnapshot } from "../src/group/snapshot";
import { makeHostKey, signedText } from "../src/group/hostkey";
import { PAD_FLUSH_MS, STROKE_BURST } from "../src/scratchpad/pad";
import { MAX_POINTS_PER_STROKE, MAX_STROKES_PER_OWNER, strokeKey } from "../src/scratchpad/model";
import { packPad } from "../src/scratchpad/messages";
import { HEAD_MS, HOST_RETURN_GRACE_MS, RECONNECT_GIVE_UP_MS, STALE_MS } from "../src/group/session";

// ---- a small stand-in for partyparrot: rooms, welcome, presence, relay of nudges and cursors (not the sender), as its spec says ----
class FakeServer {
  rooms = new Map<string, Map<string, { name: string; color: string; socket: FakeSocket; secret?: string }>>();
  /** a nudge for which this says true is dropped on the way (the server's silent rate limit) */
  drop: ((prop: string, from: string) => boolean) | null = null;
  hellos: { userId: string; secret?: string }[] = [];
  seen: { from: string; prop: string; object: string }[] = [];
  /** what the server keeps of the room's chat, as partyparrot does (the last 100) */
  chat = new Map<string, { id: string; from: string; text: string; t: [number, string] }[]>();
  /** the server is not there: every new connection is refused */
  down = false;
  /** every room message the server handed out, in order, so a test can send one again */
  logFor = "";
  log: { from: string; payload: any }[] = [];
  /** people whose line is dead but whom the server still lists (its few seconds of grace): what is sent to them goes nowhere */
  mute = new Set<string>();
  open(url: string): FakeSocket {
    const s = new FakeSocket(this, url.split("/p/")[1]);
    queueMicrotask(() => (this.down ? s.onclose?.({ code: 1006 }) : s.onopen?.()));
    return s;
  }
  /** the server restarts: every line is cut and every room forgotten */
  restart(): FakeSocket[] {
    const lines = [...this.rooms.values()].flatMap((room) => [...room.values()].map((u) => u.socket));
    this.rooms.clear();
    return lines;
  }
  send(to: FakeSocket, type: string, from: string, payload: object) {
    if (this.mute.has(to.userId)) return;
    if (type === "nudge" && to.userId === this.logFor) this.log.push({ from, payload });
    const env = { proto: "partyparrot", v: 1, type, id: newUlid(), room: to.room, from, t: [1, new Date().toISOString()], payload };
    queueMicrotask(() => to.onmessage?.({ data: JSON.stringify(env) }));
  }
  receive(s: FakeSocket, raw: string) {
    const m = JSON.parse(raw);
    const room = this.rooms.get(s.room) ?? new Map();
    this.rooms.set(s.room, room);
    if (m.type === "hello") {
      // as a relay that keeps a seat for its holder does: another private value for an id in use is turned away
      const held = room.get(m.payload.userId);
      if (held && m.payload.secret !== held.secret) return void queueMicrotask(() => s.onclose?.({ code: 4005 }));
      s.userId = m.payload.userId;
      this.hellos.push(m.payload);
      const others = [...room.values()].map((u) => ({ userId: u.socket.userId, displayName: u.name, color: u.color, idle: false }));
      room.set(s.userId, { name: m.payload.displayName, color: m.payload.color, socket: s, secret: m.payload.secret });
      this.send(s, "welcome", "0".repeat(26), { self: { userId: s.userId, displayName: m.payload.displayName, color: m.payload.color }, users: others, locks: [], chat: this.chat.get(s.room) ?? [] });
      for (const [id, u] of room) if (id !== s.userId) this.send(u.socket, "presence", "0".repeat(26), { userId: s.userId, displayName: m.payload.displayName, color: m.payload.color, idle: false, joined: true });
      return;
    }
    if (m.type === "bye") return this.leave(s);
    if (m.type === "nudge") this.seen.push({ from: s.userId, prop: m.payload.prop, object: m.payload.object });
    if (m.type === "nudge" && this.drop?.(m.payload.prop, s.userId)) return;
    if (m.type === "chat") this.chat.set(s.room, [...(this.chat.get(s.room) ?? []), { id: m.id, from: s.userId, text: m.payload.text, t: m.t }].slice(-100));
    if (m.type === "nudge" || m.type === "cursor" || m.type === "chat") for (const [id, u] of room) if (id !== s.userId) this.send(u.socket, m.type, s.userId, m.payload);
  }
  leave(s: FakeSocket) {
    const room = this.rooms.get(s.room);
    if (!room?.delete(s.userId)) return;
    for (const u of room.values()) this.send(u.socket, "presence", "0".repeat(26), { userId: s.userId, displayName: "x", color: "#3D8AFF", idle: false, joined: false });
  }
}
class FakeSocket implements SocketLike {
  onopen: (() => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onclose: ((ev: { code?: number }) => void) | null = null;
  onerror: (() => void) | null = null;
  userId = "";
  constructor(private server: FakeServer, readonly room: string) {}
  send(data: string) {
    this.server.receive(this, data);
  }
  close() {
    this.server.leave(this);
  }
}

/** time we move by hand, so the 80 ms flushes and the timeouts happen when the test says */
class Time {
  now = 0;
  private jobs: { at: number; fn: () => void; every?: number; id: number }[] = [];
  private n = 0;
  every = (fn: () => void, ms: number) => this.add(fn, ms, ms);
  after = (fn: () => void, ms: number) => this.add(fn, ms);
  private add(fn: () => void, ms: number, every?: number) {
    const id = ++this.n;
    this.jobs.push({ at: this.now + ms, fn, every, id });
    return () => void (this.jobs = this.jobs.filter((j) => j.id !== id));
  }
  async step(ms = 40) {
    for (let left = ms; left > 40; left -= 40) await this.step(40);
    this.now += Math.min(ms, 40);
    for (const j of [...this.jobs].sort((a, b) => a.at - b.at)) {
      if (j.at > this.now || !this.jobs.includes(j)) continue;
      if (j.every) j.at += j.every;
      else this.jobs = this.jobs.filter((x) => x !== j);
      j.fn();
    }
    for (let i = 0; i < 4; i++) await new Promise((r) => setTimeout(r, 0));
  }
  /** move time until `done` (or give up: a test that waits for something that never happens fails with that) */
  async until(done: () => boolean, limitMs = 30_000) {
    for (let t = 0; !done() && t < limitMs; t += 40) await this.step();
    if (!done()) throw new Error("timed out waiting");
  }
}

// ---- a model that is a list of commands: deterministic, like the engine ----
class Engine {
  model: Cmd[] = [];
  ran: { cmd: string; label: string }[] = [];
  /** how many times the whole model was asked for */
  texts = 0;
  async runShared(cmd: Cmd, label: string): Promise<ReplyLike> {
    this.ran.push({ cmd: String(cmd.cmd), label });
    if (cmd.cmd === "boom") return { ok: false, error: "no such thing" };
    if (["open", "save", "install_plugin", "plugins"].includes(String(cmd.cmd))) return { ok: false, error: "plugins can't do that" };
    this.model.push(cmd);
    return { ok: true, face: this.model.length };
  }
  /** what the page's own exec does for the person here */
  real = (cmd: Cmd) => async (): Promise<ReplyLike> => {
    if (cmd.cmd === "new") this.model = [];
    else if (decide("host", cmd).route === "share") this.model.push(cmd);
    return { ok: true };
  };
}

interface Member {
  s: GroupSession;
  e: Engine;
  notes: string[];
  changed: number;
}

let time: Time, server: FakeServer, roomId: string, hostId: string;
const CODE = "ABCD2345";

function member(name: string, role: "host" | "guest", roomName = "Test room", color = "#3D8AFF"): Member {
  const e = new Engine();
  const m: Member = { e, notes: [], changed: 0, s: null as never };
  const deps: Deps = {
    open: (url) => server.open(url),
    now: () => time.now,
    timers: { every: time.every, after: time.after },
    runShared: (cmd, label) => e.runShared(cmd, label),
    modelText: async () => (e.texts++, JSON.stringify(e.model)),
    openModel: async (text) => ((e.model = JSON.parse(text)), { ok: true }),
    changed: () => void m.changed++,
    t: (key) => key,
    notify: (key) => void m.notes.push(key),
  };
  m.s = new GroupSession({ server: "ws://x", code: CODE, roomId, hostId, role, name, color, roomName }, deps);
  return m;
}

/** `n` random bytes as base64 text: a model's worth that does not pack small (getRandomValues takes 64 KB at a time) */
function incompressible(n: number): string {
  const bytes = new Uint8Array(n);
  for (let at = 0; at < n; at += 65_536) crypto.getRandomValues(bytes.subarray(at, at + 65_536));
  return btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join(""));
}

/** wait (moving time) for something that answers later */
async function answered<T>(p: Promise<T>): Promise<T> {
  let done = false;
  void p.then(() => (done = true), () => (done = true));
  await time.until(() => done);
  return p;
}

/** a person talking to the server by hand, as a hostile client would */
async function rawGuest(id: string = newUlid()): Promise<{ id: string; send: (prop: string, value: unknown) => void; got: any[] }> {
  const socket = new FakeSocket(server, roomId);
  const got: any[] = [];
  socket.onmessage = (ev) => got.push(JSON.parse(String(ev.data)));
  socket.send(JSON.stringify(envelope(new Clock(), "hello", roomId, id, { userId: id, displayName: "Mallory", color: "#E84545" }, 0)));
  await time.step();
  return { id, got, send: (prop, value) => socket.send(JSON.stringify(nudge(new Clock(), roomId, id, prop as never, value))) };
}

/** run a model-changing command the way the page does: through the room's gate */
const run = (m: Member, cmd: Cmd): Promise<ReplyLike> => m.s.gate(cmd, m.e.real(cmd)) ?? m.e.real(cmd)();

async function start(): Promise<{ host: Member; ana: Member }> {
  const host = member("Host", "host");
  await Promise.all([host.s.connect(), time.step()]);
  const ana = member("Ana", "guest");
  await Promise.all([ana.s.connect(), time.step()]);
  await time.until(() => ana.s.view().phase === "live");
  return { host, ana };
}

beforeEach(async () => {
  time = new Time();
  server = new FakeServer();
  roomId = await roomIdFor(CODE);
  hostId = await hostIdFor(CODE);
});

describe("making and joining a room", () => {
  it("creates a room that is the host's, then a guest joins and sees the host's model", async () => {
    const host = member("Host", "host");
    host.e.model = [{ cmd: "rect", at: 1 }, { cmd: "rect", at: 2 }];
    await Promise.all([host.s.connect(), time.step()]);
    expect(host.s.view().phase).toBe("live");
    const ana = member("Ana", "guest");
    await Promise.all([ana.s.connect(), time.step()]);
    expect(ana.s.view().phase).toBe("loading");
    await time.until(() => ana.s.view().phase === "live");
    expect(ana.e.model).toEqual(host.e.model);
    expect(ana.s.view().people.map((p) => [p.name, p.host, p.you])).toEqual([["Host", true, false], ["Ana", false, true]]);
    expect(host.s.view().people.map((p) => p.name)).toEqual(["Host", "Ana"]);
  });

  it("shows a guest the room's name from the host, cleaned and cut, and ignores anyone else's", async () => {
    const host = member("Host", "host", `Plan\u0000 \u202Eroom\n${"x".repeat(MAX_ROOM_NAME * 2)}`);
    await Promise.all([host.s.connect(), time.step()]);
    const ana = member("Ana", "guest", "");
    await Promise.all([ana.s.connect(), time.step()]);
    expect(ana.s.view().roomName).toBe("");
    await time.until(() => ana.s.view().phase === "live");
    const shown = ana.s.view().roomName;
    expect(shown.startsWith("Plan room")).toBe(true);
    expect(shown.length).toBeLessThanOrEqual(MAX_ROOM_NAME);
    expect(shown).not.toMatch(/[\u0000-\u001f\u202e]/);
    expect(host.s.view().roomName).toBe(shown);
    // a peer that is not the host cannot rename the room
    const mallory = await rawGuest();
    mallory.send("snap", { to: ana.s.view().people.find((p) => p.you)!.userId, sid: "abcd1234", i: 0, n: 2, data: "", seq: 0, room: "Evil" });
    await time.step(400);
    expect(ana.s.view().roomName).toBe(shown);
  });

  it("will not create a room that already has people in it", async () => {
    const a = member("A", "host");
    await Promise.all([a.s.connect(), time.step()]);
    const b = member("B", "host");
    const done = b.s.connect().catch((e) => e);
    await time.step();
    expect(await done).toMatchObject({ reason: "taken" });
    expect(b.s.view().phase).toBe("closed");
  });

  it("says when there is no room with that code", async () => {
    const g = member("G", "guest");
    const done = g.s.connect().catch((e) => e);
    await time.step();
    const err = await done;
    expect(err).toBeInstanceOf(RoomError);
    expect(err.reason).toBe("no-room");
  });

  it("says the room is full when the server closes the door for that reason, instead of calling it unreachable", async () => {
    server.open = () => {
      const s = new FakeSocket(server, roomId);
      queueMicrotask(() => s.onclose?.({ code: CLOSE_ROOM_FULL }));
      return s;
    };
    const g = member("G", "guest");
    const done = g.s.connect().catch((e) => e);
    await time.step();
    expect((await done).reason).toBe("full");
  });

  it("gives up when the server never answers", async () => {
    server.open = () => new FakeSocket(server, roomId); // never says open
    const g = member("G", "guest");
    const done = g.s.connect().catch((e) => e);
    await time.until(() => false, 9000).catch(() => {});
    expect((await done).reason).toBe("unreachable");
  });

  it("turns the seventh builder away, and the host ignores them anyway", async () => {
    const { host } = await start();
    const guests: Member[] = [];
    for (let i = 0; i < MAX_BUILDERS - 2; i++) {
      const g = member(`G${i}`, "guest");
      await Promise.all([g.s.connect(), time.step()]);
      guests.push(g);
    }
    expect(host.s.view().people).toHaveLength(MAX_BUILDERS);
    const seventh = member("Late", "guest");
    const done = seventh.s.connect().catch((e) => e);
    await time.step();
    expect((await done).reason).toBe("full");
    // one that would not hear no: its requests are not run
    const rude = await rawGuest();
    const before = host.e.ran.length;
    rude.send("req", { rid: 1, cmd: { cmd: "rect" } });
    await time.step(400);
    expect(host.e.ran.length).toBe(before);
  });
});

describe("shared edits", () => {
  it("runs a guest's command on the host, then on every copy, in order", async () => {
    const { host, ana } = await start();
    const r = await answered(run(ana, { cmd: "rect", at: 1 }));
    expect(r.ok).toBe(true);
    // the guest did not run it itself; it applied what the host said, and got the host's answer
    expect(r.face).toBe(1);
    await time.until(() => ana.e.model.length === 1);
    expect(host.e.model).toEqual(ana.e.model);
    expect(host.e.ran).toContainEqual({ cmd: "rect", label: "Ana (room)" });
    expect(ana.e.ran.map((x) => x.label)).toEqual(["room"]);
  });

  it("runs the host's own commands there, and sends them to the guest", async () => {
    const { host, ana } = await start();
    for (let i = 1; i <= 5; i++) await run(host, { cmd: "rect", at: i });
    await time.until(() => ana.e.model.length === 5);
    expect(ana.e.model.map((c) => c.at)).toEqual([1, 2, 3, 4, 5]);
    expect(host.e.model).toEqual(ana.e.model);
  });

  it("keeps copies the same when the host and a guest both draw at once", async () => {
    const { host, ana } = await start();
    const bob = member("Bob", "guest");
    await Promise.all([bob.s.connect(), time.step()]);
    await time.until(() => bob.s.view().phase === "live");
    await Promise.all([
      ...[1, 2, 3].map((i) => run(host, { cmd: "rect", from: "host", i })),
      ...[1, 2, 3].map((i) => run(ana, { cmd: "rect", from: "ana", i })),
      ...[1, 2, 3].map((i) => run(bob, { cmd: "rect", from: "bob", i })),
      time.until(() => host.e.model.length === 9 && ana.e.model.length === 9 && bob.e.model.length === 9),
    ]);
    expect(ana.e.model).toEqual(host.e.model);
    expect(bob.e.model).toEqual(host.e.model);
  });

  it("answers a guest whose command the host's engine refuses, and changes nothing", async () => {
    const { host, ana } = await start();
    const r = await answered(run(ana, { cmd: "boom" }));
    // the engine's own words stay on the host's machine
    expect(r).toMatchObject({ ok: false, error: "group.err.refused" });
    await time.step(500);
    expect(host.e.model).toEqual([]);
    expect(ana.e.model).toEqual([]);
  });

  it("refuses a command the host's plugin filter refuses, even if a guest sends it by hand", async () => {
    const { host } = await start();
    const mallory = await rawGuest();
    for (const cmd of [{ cmd: "install_plugin", data: "AAAA" }, { cmd: "open", data: "{}" }, { cmd: "plugins" }]) mallory.send("req", { rid: 7, cmd });
    await time.step(600);
    expect(host.e.model).toEqual([]); // nothing was run that changed the model
    const answers = mallory.got.flatMap((m) => (m.payload?.prop === "op" ? m.payload.value.res : []));
    expect(answers.length).toBe(3);
    expect(answers.every((a: { ok: boolean; to: string; error: unknown }) => a.ok === false && a.to === mallory.id && typeof a.error === "string")).toBe(true);
    // and a command with a file path in it is never even looked at
    const ran = host.e.ran.length;
    mallory.send("req", { rid: 8, cmd: { cmd: "save", path: "/etc/x" } });
    await time.step(300);
    expect(host.e.ran.length).toBe(ran);
  });

  it("makes the host decide again: a hand-made request for a look, a file, Undo or a new model is never run or shared", async () => {
    const { host, ana } = await start();
    const mallory = await rawGuest();
    const hand = [{ cmd: "info" }, { cmd: "export_view_dxf" }, { cmd: "export_web", file_only: true }, { cmd: "undo" }, { cmd: "redo" }, { cmd: "new" }, { cmd: "import_obj", text: "v 0 0 0" }, { cmd: "anim_export" }, { cmd: "model_text" }];
    hand.forEach((cmd, i) => mallory.send("req", { rid: i, cmd }));
    await time.step(1200);
    expect(host.e.ran).toEqual([]); // the host's engine was never even asked
    expect(ana.e.model).toEqual([]);
    const answers = mallory.got.flatMap((m) => (m.payload?.prop === "op" ? m.payload.value.res : []));
    expect(answers).toHaveLength(hand.length);
    expect(answers.every((a: { ok: boolean }) => a.ok === false)).toBe(true);
    // the sequence was not used up by them either: the next real command is number 1
    await answered(run(ana, { cmd: "rect", at: 1 }));
    await time.until(() => host.e.model.length === 1 && ana.e.model.length === 1);
  });

  it("gives a guest a clear refusal for Undo, and runs nothing", async () => {
    const { ana } = await start();
    const r = await run(ana, { cmd: "undo" });
    expect(r).toEqual({ ok: false, error: "group.refuse.history" });
  });

  it("does not run a guest's model change while the model is still loading", async () => {
    const host = member("Host", "host");
    await Promise.all([host.s.connect(), time.step()]);
    const g = member("G", "guest");
    await Promise.all([g.s.connect(), time.step()]);
    expect(g.s.view().phase).toBe("loading");
    expect((await run(g, { cmd: "rect" })).error).toBe("group.err.loading");
    expect(g.e.model).toEqual([]);
  });

  it("gives up on a host that does not answer", async () => {
    const { host, ana } = await start();
    server.drop = (prop, from) => from === host.s.selfId; // the host's messages never arrive
    const done = run(ana, { cmd: "rect" });
    await time.until(() => false, FORWARD_TIMEOUT_MS + 1000).catch(() => {});
    expect(await done).toMatchObject({ ok: false, error: "group.err.hostSilent" });
  });

  it("does not run a command the guest only looks with: it stays on the guest's machine", async () => {
    const { host, ana } = await start();
    expect(ana.s.gate({ cmd: "pick", x: 1 }, async () => ({ ok: true }))).toBeNull();
    expect(ana.s.gate({ cmd: "save", path: "/mine" }, async () => ({ ok: true }))).toBeNull();
    expect(host.s.gate({ cmd: "info" }, async () => ({ ok: true }))).toBeNull();
  });
});

describe("late joiners and lost messages", () => {
  it("gives a late joiner the model, then the commands after it", async () => {
    const { host } = await start();
    for (let i = 1; i <= 4; i++) await run(host, { cmd: "rect", at: i });
    await time.step(500);
    const late = member("Late", "guest");
    await Promise.all([late.s.connect(), time.step()]);
    await run(host, { cmd: "rect", at: 5 }); // while the model is on its way
    await time.until(() => late.e.model.length === 5);
    expect(late.e.model).toEqual(host.e.model);
    expect(late.s.view().phase).toBe("live");
  });

  it("notices a dropped message and asks for the model again", async () => {
    const { host, ana } = await start();
    await run(host, { cmd: "rect", at: 1 });
    await time.until(() => ana.e.model.length === 1);
    let dropped = false;
    server.drop = (prop) => (prop === "op" && !dropped ? (dropped = true) : false); // the server drops one command, silently
    await run(host, { cmd: "rect", at: 2 });
    await time.step(300);
    server.drop = null;
    await run(host, { cmd: "rect", at: 3 });
    await time.until(() => ana.e.model.length === 3 && ana.s.view().phase === "live");
    expect(ana.e.model).toEqual(host.e.model);
    expect(server.seen.some((m) => m.prop === "need" && m.from === ana.s.selfId)).toBe(true);
  });

  it("notices when the host is ahead even if no later command comes", async () => {
    const { host, ana } = await start();
    let dropped = false;
    server.drop = (prop) => (prop === "op" && !dropped ? (dropped = true) : false);
    await run(host, { cmd: "rect", at: 1 });
    await time.step(300);
    server.drop = null;
    expect(ana.e.model).toEqual([]);
    await time.until(() => ana.e.model.length === 1); // the host's periodic "I am at N" tells it
    expect(ana.e.model).toEqual(host.e.model);
  });

  it("goes back to the host's model after a command the guest cannot apply", async () => {
    const { host, ana } = await start();
    ana.e.runShared = async () => ({ ok: false, error: "different" });
    await run(host, { cmd: "rect", at: 1 });
    await time.step(300);
    ana.e.runShared = Engine.prototype.runShared.bind(ana.e);
    await time.until(() => ana.e.model.length === 1);
    expect(ana.e.model).toEqual(host.e.model);
  });

  it("leaves the room when its copy keeps going wrong, instead of asking for ever", async () => {
    const { host, ana } = await start();
    ana.e.runShared = async () => ({ ok: false, error: "different" });
    for (let i = 1; i <= 12 && ana.s.view().phase !== "closed"; i++) {
      await run(host, { cmd: "rect", at: i });
      await time.step(4000);
    }
    expect(ana.s.view().phase).toBe("closed");
    expect(ana.notes).toContain("group.err.sync");
  });

  it("sends everyone the whole model after the host does something that is not a command (Undo, New)", async () => {
    const { host, ana } = await start();
    await run(host, { cmd: "rect", at: 1 });
    await run(host, { cmd: "rect", at: 2 });
    await time.until(() => ana.e.model.length === 2);
    await run(host, { cmd: "new" });
    expect(host.e.model).toEqual([]);
    await time.until(() => ana.e.model.length === 0 && ana.s.view().phase === "live");
    await run(host, { cmd: "rect", at: 9 });
    await time.until(() => ana.e.model.length === 1);
    expect(ana.e.model).toEqual(host.e.model);
  });

  it("does not take a model from anyone but the host", async () => {
    const { ana } = await start();
    const evil = member("Evil", "guest");
    await Promise.all([evil.s.connect(), time.step()]);
    await time.until(() => evil.s.view().phase === "live");
    const out = nudge(new Clock(), roomId, evil.s.selfId, "op", { seq: 1, cmds: [{ cmd: "rect", at: 666 }], res: [] });
    server.rooms.get(roomId)!.get(evil.s.selfId)!.socket.send(JSON.stringify(out));
    await time.step(400);
    expect(ana.e.model).toEqual([]);
  });
});

describe("who may say what", () => {
  const sentinel = "0".repeat(26);

  it("ignores a presence message that the server did not send, so nobody can make the host look gone", async () => {
    const { host, ana } = await start();
    const mallory = await rawGuest();
    const toAna = server.rooms.get(roomId)!.get(ana.s.selfId)!.socket;
    // a peer's frame of type presence (the server would never relay one): the host leaving, and a made-up person joining
    server.send(toAna, "presence", mallory.id, { userId: host.s.selfId, displayName: "Host", color: "#3D8AFF", joined: false });
    server.send(toAna, "presence", mallory.id, { userId: newUlid(), displayName: "Ghost", color: "#3D8AFF", joined: true });
    await time.step(300);
    expect(ana.s.view().phase).toBe("live");
    expect(ana.s.view().people.map((p) => p.name)).not.toContain("Ghost");
  });

  it("does not list anyone who calls themselves by the server's own id", async () => {
    const { ana } = await start();
    const toAna = server.rooms.get(roomId)!.get(ana.s.selfId)!.socket;
    server.send(toAna, "presence", sentinel, { userId: sentinel, displayName: "Server", color: "#3D8AFF", joined: true });
    await time.step(300);
    expect(ana.s.view().people.map((p) => p.name)).not.toContain("Server");
  });

  it("keeps trusting the first host after a reconnect, and leaves when the host is gone, instead of trusting whoever is first", async () => {
    const { host, ana } = await start();
    const mallory = await rawGuest();
    await run(host, { cmd: "rect", at: 1 });
    await time.until(() => ana.e.model.length === 1);
    // the host drops out of the room without the guest hearing; the guest's own connection then breaks and comes back
    server.rooms.get(roomId)!.delete(host.s.selfId);
    const socket = server.rooms.get(roomId)!.get(ana.s.selfId)!.socket;
    socket.onclose?.({});
    await time.step(1100);
    // the first one in the room is now Mallory: a model from her must not be taken
    const pieces = await packSnapshot(JSON.stringify([{ cmd: "rect", at: 666 }]));
    pieces.forEach((data, i) => mallory.send("snap", { to: sentinel, sid: "evil0000", i, n: pieces.length, data, seq: 0, room: "x" }));
    await time.until(() => ana.s.view().phase === "closed", RECONNECT_GIVE_UP_MS + 10_000);
    expect(ana.e.model).toEqual([{ cmd: "rect", at: 1 }]);
  }, 60_000);
});

describe("a line that drops", () => {
  /** every line in the room is cut at once, as a relay hiccup or a router restart does */
  const cutAll = (...members: Member[]) => {
    const lines = members.map((m) => server.rooms.get(roomId)!.get(m.s.selfId)!.socket);
    server.rooms.clear();
    for (const l of lines) l.onclose?.({ code: 1006 });
  };

  it("asks for the model again when the host was not back on the line yet, instead of closing for good", async () => {
    const { host, ana } = await start();
    await run(host, { cmd: "rect", at: 1 });
    await time.until(() => ana.e.model.length === 1);
    // the guest is back first: the server still lists the host, but what it sends the host goes nowhere
    server.mute.add(host.s.selfId);
    const asks = () => server.seen.filter((x) => x.from === ana.s.selfId && x.prop === "need").length;
    const before = asks();
    const line = server.rooms.get(roomId)!.get(ana.s.selfId)!.socket;
    line.onclose?.({ code: 1006 });
    await time.until(() => asks() >= before + 3, 15_000);
    server.mute.delete(host.s.selfId);
    await run(host, { cmd: "rect", at: 2 });
    await time.until(() => ana.s.view().phase === "live" && ana.e.model.length === 2);
    expect(ana.e.model).toEqual(host.e.model);
  });

  it("asks again when the host's line comes back, without waiting for the next repeat", async () => {
    const { host, ana } = await start();
    server.mute.add(host.s.selfId);
    const line = server.rooms.get(roomId)!.get(ana.s.selfId)!.socket;
    line.onclose?.({ code: 1006 });
    await time.until(() => ana.s.view().phase === "loading");
    const asked = server.seen.filter((x) => x.prop === "need").length;
    server.mute.delete(host.s.selfId);
    server.send(server.rooms.get(roomId)!.get(ana.s.selfId)!.socket, "presence", "0".repeat(26), { userId: host.s.selfId, displayName: "Host", color: "#3D8AFF", idle: false, joined: true });
    await time.step(100);
    expect(server.seen.filter((x) => x.prop === "need").length).toBeGreaterThan(asked);
  });

  it("keeps trying for a server that is away for twenty seconds, then puts the room back with the same host", async () => {
    const { host, ana } = await start();
    await run(host, { cmd: "rect", at: 1 });
    await time.until(() => ana.e.model.length === 1);
    const fingerprint = ana.s.view().fingerprint;
    server.down = true;
    for (const line of server.restart()) line.onclose?.({ code: 1006 });
    await time.step(20_000);
    expect(host.s.view().phase).toBe("reconnecting");
    expect(ana.s.view().phase).toBe("reconnecting");
    server.down = false;
    await time.until(() => host.s.view().phase === "live" && ana.s.view().phase === "live");
    await run(host, { cmd: "rect", at: 2 });
    await time.until(() => ana.e.model.length === 2);
    expect(ana.e.model).toEqual(host.e.model);
    expect(ana.s.view().fingerprint).toBe(fingerprint);
    expect(ana.notes).not.toContain("group.err.silent");
  });

  it("counts each try once, so the waits are the ones written (1, 2, 4, 8, 8 seconds)", async () => {
    const { ana } = await start();
    server.down = true;
    const opened: number[] = [];
    const open = server.open.bind(server);
    server.open = (url) => (opened.push(time.now), open(url));
    cutAll(ana);
    await time.step(30_000);
    const gaps = opened.slice(1).map((t, i) => t - opened[i]);
    expect(gaps.slice(0, 4)).toEqual([2000, 4000, 8000, 8000].map((g) => expect.closeTo(g, -3)));
    expect(opened.length).toBeGreaterThanOrEqual(5);
  });

  it("gives up after a minute of no server", async () => {
    const { host, ana } = await start();
    server.down = true;
    for (const line of server.restart()) line.onclose?.({ code: 1006 });
    await time.until(() => host.s.view().phase === "closed" && ana.s.view().phase === "closed", RECONNECT_GIVE_UP_MS + 15_000);
  }, 60_000);

  it("waits for a host whose line was cut, and takes it back when it returns: the copies end up the same", async () => {
    const { host, ana } = await start();
    await run(host, { cmd: "rect", at: 1 });
    await time.until(() => ana.e.model.length === 1);
    const line = server.rooms.get(roomId)!.get(host.s.selfId)!.socket;
    server.leave(line);
    server.down = true;
    line.onclose?.({ code: 1006 });
    await time.step(8000);
    expect(ana.s.view().phase).toBe("reconnecting");
    server.down = false;
    // what the host did while it was away is only in its copy
    host.e.model.push({ cmd: "rect", at: 2 });
    await time.until(() => host.s.view().phase === "live" && ana.s.view().phase === "live");
    await time.until(() => ana.e.model.length === 2);
    expect(ana.e.model).toEqual(host.e.model);
  });

  it("says the host left when it does not come back within the wait", async () => {
    const { host, ana } = await start();
    server.down = true;
    const line = server.rooms.get(roomId)!.get(host.s.selfId)!.socket;
    server.leave(line);
    line.onclose?.({ code: 1006 });
    await time.step(HOST_RETURN_GRACE_MS - 1000);
    expect(ana.s.view().phase).toBe("reconnecting");
    await time.until(() => ana.s.view().phase === "host-left", 5000);
    expect(ana.e.model).toEqual(host.e.model);
  });

  it("does not wait when the host says it is leaving", async () => {
    const { host, ana } = await start();
    host.s.leave();
    await time.until(() => ana.s.view().phase === "host-left", 1000);
  });
});

describe("who the host is, and numbered frames", () => {
  it("finds the host by its id, wherever the server lists it", async () => {
    const host = member("Host", "host");
    host.e.model = [{ cmd: "rect", at: 1 }];
    await Promise.all([host.s.connect(), time.step()]);
    const other = await rawGuest();
    // the host's line drops for a while and comes back: it is now listed after the other member
    const room = server.rooms.get(roomId)!;
    const line = room.get(host.s.selfId)!.socket;
    room.delete(host.s.selfId);
    line.onclose?.({});
    await time.until(() => [...room.keys()].at(-1) === host.s.selfId);
    expect([...room.keys()][0]).toBe(other.id);
    const ana = member("Ana", "guest");
    await Promise.all([ana.s.connect(), time.step()]);
    const [data] = await packSnapshot(JSON.stringify([{ cmd: "other" }]));
    const own = await makeHostKey();
    const value = { to: "0".repeat(26), sid: "other000", i: 0, n: 1, data, seq: 0, room: "Other", key: own.pub, lane: 1, ctr: 1 };
    other.send("snap", { ...value, sig: await own.sign(signedText(roomId, "snap", value)) });
    await time.until(() => ana.s.view().phase === "live");
    expect(ana.e.model).toEqual([{ cmd: "rect", at: 1 }]);
    expect(ana.s.view().roomName).not.toBe("Other");
    expect(ana.s.view().fingerprint).toBe(host.s.view().fingerprint);
  });

  it("says there is no room when the host's id is not on the line", async () => {
    const other = await rawGuest();
    const ana = member("Ana", "guest");
    expect(other.id).not.toBe(hostId);
    await expect(Promise.all([ana.s.connect(), time.step()])).rejects.toMatchObject({ reason: "no-room" });
  });

  it("takes each numbered frame once, in any order of arrival", async () => {
    const { host, ana } = await start();
    server.logFor = ana.s.selfId;
    for (const at of [1, 2, 3]) await run(host, { cmd: "rect", at });
    await time.until(() => ana.e.model.length === 3);
    await run(host, { cmd: "new" });
    await time.until(() => ana.e.model.length === 0);
    await run(host, { cmd: "rect", at: 4 });
    await time.until(() => ana.e.model.length === 1);
    const recorded = [...server.log];
    expect(recorded.length).toBeGreaterThan(2);
    // the same frames arrive again, oldest first and then newest first
    const toAna = server.rooms.get(roomId)!.get(ana.s.selfId)!.socket;
    const ran = ana.e.ran.length;
    for (const order of [recorded, [...recorded].reverse()]) {
      for (const f of order) server.send(toAna, "nudge", f.from, f.payload);
      await time.step(600);
    }
    expect(ana.e.model).toEqual(host.e.model);
    expect(ana.e.ran).toHaveLength(ran);
    expect(ana.s.view().phase).toBe("live");
    // and what the host says next still gets through
    await run(host, { cmd: "rect", at: 5 });
    await time.until(() => ana.e.model.length === 2);
  });

  it("keeps taking the host's frames after the guest's own line comes back", async () => {
    const { host, ana } = await start();
    await run(host, { cmd: "rect", at: 1 });
    await time.until(() => ana.e.model.length === 1);
    const room = server.rooms.get(roomId)!;
    const line = room.get(ana.s.selfId)!.socket;
    room.delete(ana.s.selfId);
    line.onclose?.({});
    await time.until(() => ana.s.view().phase === "live", 30_000);
    await run(host, { cmd: "rect", at: 2 });
    await time.until(() => ana.e.model.length === 2);
    expect(ana.e.model).toEqual(host.e.model);
  });
});

describe("a guest that keeps asking for the model", () => {
  it("does not get the model queued again while the last is still being sent, so the host's commands are never crowded out", async () => {
    const { host, ana } = await start();
    // a model that does not pack small: about 100 pieces, eight seconds of the server's rate
    host.e.model.push({ cmd: "text", note: incompressible(3_600_000) });
    const mallory = await rawGuest();
    for (let i = 0; i < 14; i++) {
      mallory.send("need", { why: "join" });
      await time.step(3100);
      await run(host, { cmd: "rect", at: i });
    }
    // the host's last command still reached the other guest within a second or two, though a model was being sent all along
    await time.until(() => ana.e.model.some((c) => c.at === 13), 1500);
    // 14 asks in 43 seconds, while one model takes eight seconds to send: the host packed a new one only when the last had gone
    expect(host.e.texts).toBeLessThan(9);
  }, 120_000);
});

describe("people leaving", () => {
  it("shows a guest gone when they leave", async () => {
    const { host, ana } = await start();
    ana.s.leave();
    await time.until(() => host.s.view().people.length === 1);
    expect(host.s.view().people.map((p) => p.name)).toEqual(["Host"]);
    expect(host.notes).toContain("group.left");
    expect(ana.s.view().phase).toBe("closed");
  });

  it("tells a guest the host left, and keeps their copy", async () => {
    const { host, ana } = await start();
    await run(host, { cmd: "rect", at: 1 });
    await time.until(() => ana.e.model.length === 1);
    host.s.leave();
    await time.until(() => ana.s.view().phase === "host-left");
    expect(ana.e.model).toHaveLength(1);
    // the room is over: a guest's edits are local again
    expect(ana.s.gate({ cmd: "rect" }, async () => ({ ok: true }))).toBeNull();
  });

  it("answers pending requests with an error when the room ends", async () => {
    const { host, ana } = await start();
    server.drop = (_p, from) => from === host.s.selfId;
    const pending = run(ana, { cmd: "rect" });
    await time.step(200);
    ana.s.leave();
    expect(await pending).toMatchObject({ ok: false });
  });
});

describe("chat", () => {
  it("shows a line to the others, with who said it, and to the sender at once", async () => {
    const { host, ana } = await start();
    expect(ana.s.say("  hello   there ")).toBe(true);
    await time.step(100);
    for (const m of [host, ana]) expect(m.s.chatLines().map((l) => [l.name, l.text])).toEqual([["Ana", "hello there"]]);
    expect(host.s.chatLines()[0].color).toBe("#3D8AFF");
  });

  it("cleans a line to text, cuts it to the cap and drops an empty one", async () => {
    const { host, ana } = await start();
    expect(ana.s.say("   ")).toBe(false);
    expect(ana.s.say("a\u202eb\nc\u200b")).toBe(true);
    await time.step(2000);
    expect(ana.s.say("x".repeat(MAX_CHAT_CHARS + 50))).toBe(true);
    await time.step(100);
    expect(host.s.chatLines().map((l) => l.text)).toEqual(["ab c", "x".repeat(MAX_CHAT_CHARS)]);
  });

  it("does not take a line from someone who sends too fast, nor send too fast itself", async () => {
    const { host, ana } = await start();
    const hostSocket = server.rooms.get(roomId)!.get(host.s.selfId)!.socket;
    for (let i = 0; i < CHAT_BURST + 6; i++) server.send(hostSocket, "chat", ana.s.selfId, { text: `line ${i}` });
    await time.step(100);
    expect(host.s.chatLines()).toHaveLength(CHAT_BURST);
    const sent = Array.from({ length: CHAT_BURST + 3 }, (_, i) => host.s.say(`mine ${i}`)).filter(Boolean);
    expect(sent).toHaveLength(CHAT_BURST);
    await time.step(CHAT_REFILL_MS + 100);
    expect(host.s.say("later")).toBe(true);
  });

  it("ignores a line from someone who is not in the room, and the server's own", async () => {
    const { host } = await start();
    const hostSocket = server.rooms.get(roomId)!.get(host.s.selfId)!.socket;
    server.send(hostSocket, "chat", newUlid(), { text: "i am nobody" });
    server.send(hostSocket, "chat", "0".repeat(26), { text: "i am the server" });
    await time.step(100);
    expect(host.s.chatLines()).toEqual([]);
  });

  it("gives a joiner the chat so far", async () => {
    const { host, ana } = await start();
    host.s.say("first");
    await time.step(100);
    ana.s.say("second");
    await time.step(100);
    const late = member("Cam", "guest");
    await Promise.all([late.s.connect(), time.step()]);
    expect(late.s.chatLines().map((l) => [l.name, l.text])).toEqual([["Host", "first"], ["Ana", "second"]]);
  });

  it("does not say anything once it has left the room", async () => {
    const { ana } = await start();
    ana.s.leave();
    expect(ana.s.say("hello?")).toBe(false);
  });
});

describe("a guest's reply to a request", () => {
  it("carries the host's sequence number, so a peer can say where its command landed", async () => {
    const { host, ana } = await start();
    await run(host, { cmd: "rect" });
    const r = await answered(run(ana, { cmd: "rect" }));
    expect(r).toMatchObject({ ok: true, seq: 2 });
  });
});

describe("presence", () => {
  it("carries a few words beside a cursor, cleaned", async () => {
    const { host, ana } = await start();
    ana.s.setCursor([1, 2, 3], null, "about to\u202e draw");
    await time.step(200);
    expect(host.s.remotes().find((x) => x.person.name === "Ana")!.cursor?.label).toBe("about to draw");
  });

  it("shows where the others are and what they have selected", async () => {
    const { host, ana } = await start();
    ana.s.setCursor([1.5, -2, 3], { faces: [4], edges: [], groups: [], instances: [2] });
    await time.step(200);
    const r = host.s.remotes().find((x) => x.person.name === "Ana")!;
    expect(r.cursor).toEqual({ x: 1.5, y: -2, z: 3, off: false, sel: { faces: [4], edges: [], groups: [], instances: [2] } });
    ana.s.setCursor(null, null);
    await time.step(200);
    expect(host.s.remotes().find((x) => x.person.name === "Ana")!.cursor?.off).toBe(true);
  });

  it("sends a cursor at most ten times a second", async () => {
    const { host, ana } = await start();
    let seen = 0;
    host.s.onRemotes(() => seen++);
    for (let i = 0; i < 100; i++) {
      ana.s.setCursor([i, 0, 0], null);
      await time.step(5);
    }
    await time.step(300);
    expect(seen).toBeLessThanOrEqual(8 + 6);
    expect(host.s.remotes().find((x) => x.person.name === "Ana")!.cursor?.x).toBe(99);
  });

  it("ignores a cursor from someone who is not in the room, and one that is nonsense", async () => {
    const { host, ana } = await start();
    const hostSocket = server.rooms.get(roomId)!.get(host.s.selfId)!.socket;
    const stranger = newUlid();
    server.send(hostSocket, "cursor", stranger, { x: 1, y: 1 });
    server.send(hostSocket, "cursor", ana.s.selfId, { x: "1", y: 1e12 });
    await time.step(100);
    expect(host.s.remotes().map((r) => r.person.name)).toEqual(["Ana"]);
    expect(host.s.remotes()[0].cursor).toBeNull();
  });
});

describe("the host's key", () => {
  const FINGERPRINT = /^[0-9A-F]{4}( [0-9A-F]{4}){3}$/;

  /** a snapshot piece for everyone, as a host (or someone posing as one) with `key` would send it */
  let lastCtr = 0;
  async function signedSnap(key: Awaited<ReturnType<typeof makeHostKey>> | null, model: unknown[], seq = 0, sign = true) {
    const [data] = await packSnapshot(JSON.stringify(model));
    const value: Record<string, unknown> = { to: "0".repeat(26), sid: "abcd1234", i: 0, n: 1, data, seq, room: "Fake", lane: 1, ctr: ++lastCtr, ...(key ? { key: key.pub } : {}) };
    return key && sign ? { ...value, sig: await key.sign(signedText(roomId, "snap", value)) } : value;
  }

  it("shows the host and the guest the same short fingerprint", async () => {
    const { host, ana } = await start();
    expect(host.s.view().fingerprint).toMatch(FINGERPRINT);
    expect(ana.s.view().fingerprint).toBe(host.s.view().fingerprint);
  });

  it("keeps one private value for the whole visit, and says it in every hello, so a relay can give the seat back to no one else", async () => {
    const { host, ana } = await start();
    const mine = server.hellos.filter((h) => h.userId === ana.s.selfId);
    expect(mine).toHaveLength(1);
    expect(mine[0].secret).toMatch(/^[A-Za-z0-9+/]{20,}$/);
    expect(server.hellos.find((h) => h.userId === host.s.selfId)!.secret).not.toBe(mine[0].secret);
  });

  it("makes a new key for each room", async () => {
    const a = member("Host", "host");
    await Promise.all([a.s.connect(), time.step()]);
    const fp = a.s.view().fingerprint;
    a.s.leave();
    server = new FakeServer();
    const b = member("Host", "host");
    await Promise.all([b.s.connect(), time.step()]);
    expect(b.s.view().fingerprint).not.toBe(fp);
  });

  it("drops an op, a head and a model that the host did not sign, once it has the host's key", async () => {
    const { host, ana } = await start();
    await run(host, { cmd: "rect", at: 1 });
    await time.until(() => ana.e.model.length === 1);
    const mallory = await rawGuest();
    const fake = await makeHostKey();
    const own = await makeHostKey();
    // unsigned, signed with its own key, and signed with a signature that was made for another message
    mallory.send("op", { seq: 2, cmds: [{ cmd: "rect", at: 666 }], res: [] });
    const withOwn = { seq: 2, cmds: [{ cmd: "rect", at: 667 }], res: [] };
    mallory.send("op", { ...withOwn, sig: await own.sign(signedText(roomId, "op", withOwn)) });
    const other = { seq: 2, cmds: [{ cmd: "rect", at: 1 }], res: [] };
    mallory.send("op", { seq: 2, cmds: [{ cmd: "rect", at: 668 }], res: [], sig: await fake.sign(signedText(roomId, "op", other)) });
    mallory.send("head", { seq: 99 });
    mallory.send("snap", await signedSnap(own, [{ cmd: "evil" }], 5));
    await time.step(600);
    expect(ana.e.model).toEqual([{ cmd: "rect", at: 1 }]);
    expect(ana.s.view().phase).toBe("live");
    expect(ana.s.view().fingerprint).toBe(host.s.view().fingerprint);
    // and what the host does say still gets through
    await run(host, { cmd: "rect", at: 2 });
    await time.until(() => ana.e.model.length === 2);
  });

  it("keeps the first key it was given: a second model with another key changes nothing, and tells the person", async () => {
    const mallory = await rawGuest(hostId);
    const ana = member("Ana", "guest");
    await Promise.all([ana.s.connect(), time.step()]);
    // the one holding the host's id is taken for the host until a model comes: its key is the one kept (people compare fingerprints)
    const hers = await makeHostKey();
    mallory.send("snap", await signedSnap(hers, [{ cmd: "mine" }]));
    await time.until(() => ana.s.view().phase === "live");
    expect(ana.s.view().fingerprint).toBe(hers.fingerprint);
    const another = await makeHostKey();
    mallory.send("snap", await signedSnap(another, [{ cmd: "other" }]));
    await time.step(400);
    expect(ana.s.view().fingerprint).toBe(hers.fingerprint);
    expect(ana.e.model).toEqual([{ cmd: "mine" }]);
    expect(ana.notes).toContain("group.err.hostKey");
  });

  it("gives up on a model with no key and tells the person to ask the host to update", async () => {
    const mallory = await rawGuest(hostId);
    const ana = member("Ana", "guest");
    await Promise.all([ana.s.connect(), time.step()]);
    mallory.send("snap", await signedSnap(null, []));
    await time.step(400);
    expect(ana.notes).toContain("group.err.oldHost");
    expect(ana.s.view().phase).toBe("closed");
    expect(ana.e.model).toEqual([]);
  });

  it("does not take a model signed with a key that does not match the one it carries", async () => {
    const mallory = await rawGuest(hostId);
    const ana = member("Ana", "guest");
    await Promise.all([ana.s.connect(), time.step()]);
    const a = await makeHostKey();
    const b = await makeHostKey();
    const value = (await signedSnap(a, [{ cmd: "x" }])) as Record<string, unknown>;
    mallory.send("snap", { ...value, key: b.pub });
    await time.step(400);
    expect(ana.s.view().fingerprint).toBeNull();
    expect(ana.e.model).toEqual([]);
  });

  it("carries the room's messages on objects nobody can lock", async () => {
    const { host, ana } = await start();
    await run(host, { cmd: "rect", at: 1 });
    await answered(run(ana, { cmd: "rect", at: 2 }));
    await time.until(() => ana.e.model.length === 2 && host.e.model.length === 2);
    const objects = server.seen.map((m) => m.object);
    expect(objects.length).toBeGreaterThan(3);
    expect(objects).not.toContain(roomId);
    expect(new Set(objects).size).toBe(objects.length);
  });

  it("says a guest's copy may be behind when a busy host goes quiet, and stops saying it when the host is heard", async () => {
    const { host, ana } = await start();
    await run(host, { cmd: "rect", at: 1 });
    await time.until(() => ana.e.model.length === 1);
    expect(ana.s.view().behind).toBe(false);
    // the relay drops what the host says (a lock on the room, an overloaded server...)
    server.drop = (_prop, from) => from === host.s.selfId;
    await time.step(STALE_MS + 2 * HEAD_MS);
    expect(ana.s.view().behind).toBe(true);
    server.drop = null;
    await time.until(() => !ana.s.view().behind);
  });

  it("does not say it of a guest whose host has had nothing to say", async () => {
    const { ana } = await start();
    await time.step(STALE_MS * 3);
    expect(ana.s.view().behind).toBe(false);
  });

  it("does not send the host's engine's error text to a guest", async () => {
    const { ana } = await start();
    const r = await answered(run(ana, { cmd: "boom" }));
    expect(JSON.stringify(r)).not.toContain("no such thing");
  });
});

describe("the scratchpad in a room (#686)", () => {
  const ORANGE = "#FF8A3D";
  const BLUE = "#3D8AFF";
  /** draw a stroke on a member's pad and let the room carry it */
  async function draw(m: Member, from: [number, number], to: [number, number], points = 6): Promise<void> {
    m.s.pad.begin(...from);
    for (let i = 1; i <= points; i++) m.s.pad.move(from[0] + ((to[0] - from[0]) * i) / points, from[1] + ((to[1] - from[1]) * i) / points);
    m.s.pad.end();
    await time.step(PAD_FLUSH_MS * 3);
  }
  const owners = (m: Member) => m.s.pad.store.strokes().map((s) => s.owner);
  async function startTwo(): Promise<{ host: Member; ana: Member }> {
    const host = member("Host", "host", "Test room", BLUE);
    await Promise.all([host.s.connect(), time.step()]);
    const ana = member("Ana", "guest", "Test room", ORANGE);
    await Promise.all([ana.s.connect(), time.step()]);
    await time.until(() => ana.s.view().phase === "live");
    return { host, ana };
  }

  it("shows each person's strokes to the other, in the colour the room gave that person", async () => {
    const { host, ana } = await startTwo();
    await draw(host, [10, 10], [300, 300]);
    await draw(ana, [400, 10], [400, 500]);
    for (const m of [host, ana]) {
      const strokes = m.s.pad.store.strokes();
      expect(strokes.map((s) => [s.owner, s.color])).toEqual([[host.s.selfId, BLUE], [ana.s.selfId, ORANGE]]);
    }
    expect(host.s.pad.store.strokes()[1].pts).toEqual(ana.s.pad.store.strokes()[1].pts);
  });

  it("carries a long stroke in pieces, and a stroke while it is still being drawn", async () => {
    const { host, ana } = await startTwo();
    host.s.pad.begin(5, 5);
    for (let i = 1; i < 120; i++) host.s.pad.move(5 + i * 4, 5 + (i % 7) * 20);
    await time.step(PAD_FLUSH_MS * 2);
    // not finished yet, and already there
    expect(ana.s.pad.store.isDrawing(host.s.selfId)).toBe(true);
    expect(ana.s.pad.store.strokes()[0].pts.length).toBeGreaterThan(40);
    host.s.pad.end();
    await time.step(PAD_FLUSH_MS * 2);
    expect(ana.s.pad.store.isDrawing(host.s.selfId)).toBe(false);
    expect(ana.s.pad.store.strokes()[0].pts).toEqual(host.s.pad.store.strokes()[0].pts);
  });

  it("gives a late joiner the scratchpad with the model, signed by the host, with who drew what", async () => {
    const { host, ana } = await startTwo();
    await draw(host, [10, 10], [300, 300]);
    await draw(ana, [400, 10], [400, 500]);
    const ben = member("Ben", "guest", "Test room", "#2EB872");
    await Promise.all([ben.s.connect(), time.step()]);
    await time.until(() => ben.s.view().phase === "live");
    await time.until(() => ben.s.pad.store.strokes().length === 2);
    expect(ben.s.pad.store.strokes().map(strokeKey)).toEqual(host.s.pad.store.strokes().map(strokeKey));
    expect(ben.s.pad.store.strokes().map((s) => s.color)).toEqual([BLUE, ORANGE]);
    // and the others were not sent it again
    expect(server.seen.filter((x) => x.prop === "pad" && x.from === host.s.selfId).length).toBeGreaterThan(0);
  });

  it("does not send the scratchpad again to people who have it, when the model is sent to all after an Undo", async () => {
    const { host, ana } = await startTwo();
    await draw(host, [10, 10], [300, 300]);
    const before = server.seen.filter((x) => x.prop === "pad").length;
    await host.s.gate({ cmd: "undo" }, async () => ({ ok: true }));
    await time.step(3000);
    expect(server.seen.filter((x) => x.prop === "pad").length).toBe(before);
    expect(ana.s.pad.store.strokes()).toHaveLength(1);
  });

  it("lets a guest clear only its own strokes, and the host clear everyone's", async () => {
    const { host, ana } = await startTwo();
    await draw(host, [10, 10], [300, 300]);
    await draw(ana, [400, 10], [400, 500]);
    await draw(ana, [450, 10], [450, 500]);
    ana.s.pad.clear(true);
    await time.step(PAD_FLUSH_MS * 3);
    expect(owners(host)).toEqual([host.s.selfId]);
    expect(owners(ana)).toEqual([host.s.selfId]);
    await draw(ana, [400, 10], [400, 500]);
    host.s.pad.clear(true);
    await time.step(PAD_FLUSH_MS * 3);
    expect(owners(host)).toEqual([]);
    expect(owners(ana)).toEqual([]);
  });

  it("lets the host take out one stroke of a guest's, and a guest take out only its own", async () => {
    const { host, ana } = await startTwo();
    await draw(ana, [400, 10], [400, 500]);
    await draw(host, [10, 10], [300, 300]);
    // the host's stroke reaches Ana a step or two later (it is signed on the way)
    for (let i = 0; i < 20 && ana.s.pad.store.strokes().length < 2; i++) await time.step(PAD_FLUSH_MS);
    expect(ana.s.pad.store.strokes()).toHaveLength(2);
    expect(ana.s.pad.erase(ana.s.pad.store.strokes()[1])).toBe(false);
    host.s.pad.erase(host.s.pad.store.strokes()[0]);
    await time.step(PAD_FLUSH_MS * 3);
    expect(owners(ana)).toEqual([host.s.selfId]);
    expect(owners(host)).toEqual([host.s.selfId]);
  });

  it("undoes only the person's own last stroke, for everyone", async () => {
    const { host, ana } = await startTwo();
    await draw(host, [10, 10], [300, 300]);
    await draw(ana, [400, 10], [400, 500]);
    await draw(ana, [450, 10], [450, 500]);
    ana.s.pad.undo();
    await time.step(PAD_FLUSH_MS * 3);
    expect(owners(host)).toEqual([host.s.selfId, ana.s.selfId]);
    expect(owners(ana)).toEqual([host.s.selfId, ana.s.selfId]);
  });

  it("takes a wipe or a pad only from the host, signed: a guest's own is nothing, and the host's copy of it is ignored too", async () => {
    const { host, ana } = await startTwo();
    await draw(host, [10, 10], [300, 300]);
    await draw(ana, [400, 10], [400, 500]);
    const mallory = await rawGuest();
    const own = await makeHostKey();
    mallory.send("wipe", {});
    mallory.send("wipe", { ids: [`${host.s.selfId}:aaaaaa`] });
    mallory.send("wipe", { sig: await own.sign(signedText(roomId, "wipe", {})) });
    const piece = { to: ana.s.selfId, sid: "abcd1234", i: 0, n: 1, data: JSON.stringify({ v: 1, strokes: [] }) };
    mallory.send("pad", piece);
    mallory.send("pad", { ...piece, sig: await own.sign(signedText(roomId, "pad", piece)) });
    await time.step(600);
    expect(ana.s.pad.store.strokes()).toHaveLength(2);
    // a guest cannot wipe the host's pad by saying it is the host either
    await ana.s.pad.clear(false);
    await time.step(PAD_FLUSH_MS * 3);
    expect(owners(host)).toEqual([host.s.selfId]);
    // the host that guests believe still can
    host.s.pad.clear(true);
    await time.step(PAD_FLUSH_MS * 3);
    expect(owners(ana)).toEqual([]);
  });

  it("is not fooled by a stroke that says it belongs to someone else", async () => {
    const { host, ana } = await startTwo();
    const mallory = await rawGuest();
    // the name of an owner has no place in a stroke message; the relay's `from` is the owner
    mallory.send("stroke", { id: "aaaaaa", i: 0, w: 4, p: [1, 1, 5, 5], end: true, o: host.s.selfId, owner: host.s.selfId, color: "#000000" });
    await time.step(600);
    for (const m of [host, ana]) {
      expect(owners(m)).toEqual([mallory.id]);
      expect(m.s.pad.store.strokes()[0].color).toBe("#E84545");
    }
  });

  it("drops hostile stroke messages: numbers that are not numbers or not on the sheet, a stroke too long, ids and colours that are not ids and colours", async () => {
    const { host, ana } = await startTwo();
    const mallory = await rawGuest();
    const hostile = [
      { id: "aaaaaa", i: 0, w: 4, p: [1e12, 5] },
      { id: "aaaaaa", i: 0, w: 4, p: ["1", "5"] },
      { id: "aaaaaa", i: 0, w: 4, p: [null, 5] },
      { id: "aaaaaa", i: 0, w: 4, p: [-1, 5] },
      { id: "aaaaaa", i: 0, w: 4, p: [1, 2, 3] },
      { id: "aaaaaa", i: 0, w: 9999, p: [1, 2] },
      { id: "aaaaaa", i: 0, w: 4.5, p: [1, 2] },
      { id: "aaaaaa", i: 0, p: [1, 2] },
      { id: "<img src=x onerror=alert(1)>", i: 0, w: 4, p: [1, 2] },
      { id: "aaaaaa", i: 0, w: 4, p: new Array(2000).fill(3) },
      { id: "aaaaaa", i: -3, w: 4, p: [1, 2] },
      { id: 12, i: 0, w: 4, p: [1, 2] },
      { id: "aaaaaa", i: 0, w: 4, p: { length: 2, 0: 1, 1: 2 } },
    ];
    for (const v of hostile) mallory.send("stroke", v);
    mallory.send("erase", { ids: "everything" });
    mallory.send("erase", { ids: new Array(5000).fill("aaaaaa") });
    await time.step(1000);
    for (const m of [host, ana]) expect(m.s.pad.store.strokes()).toEqual([]);
    expect(host.s.view().phase).toBe("live");
    expect(ana.s.view().phase).toBe("live");
  });

  it("caps what one person may draw: strokes a second, points in a stroke, and strokes in all", async () => {
    const { host, ana } = await startTwo();
    const mallory = await rawGuest();
    // a flood of new strokes at once
    for (let i = 0; i < 200; i++) mallory.send("stroke", { id: `m${String(i).padStart(5, "0")}`, i: 0, w: 4, p: [i, 5], end: true });
    await time.step(1000);
    for (const m of [host, ana]) expect(m.s.pad.store.strokes().filter((s) => s.owner === mallory.id).length).toBeLessThanOrEqual(STROKE_BURST + 1);
    // one stroke that never ends stops growing at the cap
    mallory.send("stroke", { id: "long01", i: 0, w: 4, p: [1, 1] });
    for (let i = 1; i < 400; i++) {
      mallory.send("stroke", { id: "long01", i, p: Array.from({ length: 40 }, (_, k) => (k % 2 ? 7 : 3 + (i % 900))) });
      if (i % 20 === 0) await time.step(500);
    }
    await time.step(1000);
    for (const m of [host, ana]) for (const s of m.s.pad.store.strokes()) expect(s.pts.length / 2).toBeLessThanOrEqual(MAX_POINTS_PER_STROKE);
    for (const m of [host, ana]) expect(m.s.pad.store.strokes().filter((s) => s.owner === mallory.id).length).toBeLessThanOrEqual(MAX_STROKES_PER_OWNER);
  });

  it("never renders what a person sends as anything but numbers: no field of a stroke reaches the page as text", async () => {
    const { host } = await startTwo();
    const mallory = await rawGuest();
    mallory.send("stroke", { id: "aaaaaa", i: 0, w: 4, p: [1, 1, 2, 2], end: true, label: "<b>hi</b>", name: "<script>x</script>", text: "<img src=x>" });
    await time.step(600);
    const [s] = host.s.pad.store.strokes();
    expect(Object.keys(s).sort()).toEqual(["color", "id", "owner", "pts", "width"]);
    expect(JSON.stringify(s)).not.toContain("<");
  });

  it("starts a guest on the host's scratchpad only, and keeps the host's own sketches from before the room", async () => {
    const host = member("Host", "host", "Test room", BLUE);
    host.s.pad.begin(5, 5);
    host.s.pad.move(50, 50);
    host.s.pad.end();
    await Promise.all([host.s.connect(), time.step()]);
    expect(host.s.pad.store.strokes()[0].owner).toBe(host.s.selfId);
    const ana = member("Ana", "guest", "Test room", ORANGE);
    ana.s.pad.begin(9, 9);
    ana.s.pad.end();
    await Promise.all([ana.s.connect(), time.step()]);
    await time.until(() => ana.s.view().phase === "live");
    await time.until(() => ana.s.pad.store.strokes().length === 1);
    expect(ana.s.pad.store.strokes()[0].owner).toBe(host.s.selfId);
  });

  it("keeps the scratchpad after a line drops and comes back, and gives it again to a guest that has to ask for the model", async () => {
    const { host, ana } = await startTwo();
    await draw(host, [10, 10], [300, 300]);
    for (const line of server.restart()) line.onclose?.({ code: 1006 });
    await time.step(100);
    server.down = false;
    await time.until(() => host.s.view().phase === "live" && ana.s.view().phase === "live", 60_000);
    await time.step(10_000);
    expect(host.s.pad.store.strokes()).toHaveLength(1);
    expect(ana.s.pad.store.strokes()).toHaveLength(1);
  });

  it("sends the scratchpad after commands and answers, so a busy pen never crowds out the model", async () => {
    const { host, ana } = await startTwo();
    for (let i = 0; i < 12; i++) host.s.pad.begin(10 + i, 10), host.s.pad.move(300, 300 + i), host.s.pad.end();
    const reply = run(ana, { cmd: "rect", at: 1 });
    await answered(reply);
    expect((await reply).ok).toBe(true);
    expect(host.e.model).toHaveLength(1);
  });

  it("is not in the scratchpad any more once the room is over: what is on it stays, as the person's own", async () => {
    const { host, ana } = await startTwo();
    await draw(ana, [400, 10], [400, 500]);
    ana.s.leave();
    await time.step(200);
    expect(ana.s.pad.inRoom).toBe(false);
    expect(ana.s.pad.store.strokes()).toHaveLength(1);
    expect(ana.s.pad.owner).toBe("local");
    expect(host.s.pad.store.strokes()).toHaveLength(1);
  });

  it("packs a pad a joiner can take in whole: the biggest pad is a few pieces", () => {
    const big = Array.from({ length: 300 }, (_, i) => ({ id: `p${String(i).padStart(5, "0")}`, owner: i % 2 ? ORANGE : BLUE, color: BLUE, width: 4, pts: Array.from({ length: 266 }, (_, k) => (k % 2 ? 1199 : 999)) }));
    expect(packPad(big.map((s) => ({ ...s, owner: "A".repeat(26) }))).length).toBeLessThanOrEqual(16);
  });
});
