// Open in RenderCraft: one click, and what happens when RenderCraft isn't here, is too old, or can't be fetched.
import { expect, it, vi } from "vitest";
import { openInRenderCraft } from "../src/rendercraft";

const view = { eye: [1, 2, 3], target: [0, 0, 1], fov: 35 };

function setup(answers: Record<string, (string | Error)[]>, yes = true) {
  const calls: [string, unknown][] = [];
  const said: [string, boolean | undefined][] = [];
  const confirm = vi.fn(async () => yes);
  const invoke = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
    calls.push([cmd, args]);
    const a = answers[cmd]?.shift();
    // (the desktop side's errors arrive as plain strings)
    if (a instanceof Error) throw a.message;
    return a as T;
  };
  return { calls, said, confirm, io: { view, say: (t: string, bad?: boolean) => void said.push([t, bad]), confirm, t: (id: string) => (id === "rc.failed" ? "failed: {why}" : id), invoke } };
}

it("opens the model from the current view, with no questions", async () => {
  const s = setup({ rendercraft_open: ["opened"] });
  await openInRenderCraft(s.io);
  expect(s.calls).toEqual([["rendercraft_open", { view: { name: "rc.view", ...view } }]]);
  expect(s.confirm).not.toHaveBeenCalled();
  expect(s.said).toEqual([["rc.opened", undefined]]);
});

it("says so when the open window takes the new version in", async () => {
  const s = setup({ rendercraft_open: ["updated"] });
  await openInRenderCraft(s.io);
  expect(s.said).toEqual([["rc.updated", undefined]]);
});

it("asks once, gets it and opens it when it isn't here", async () => {
  const s = setup({ rendercraft_open: [new Error("rendercraft-missing"), "opened"], rendercraft_install: ["ok"] });
  await openInRenderCraft(s.io);
  expect(s.confirm).toHaveBeenCalledOnce();
  expect(s.calls.map((c) => c[0])).toEqual(["rendercraft_open", "rendercraft_install", "rendercraft_open"]);
  expect(s.said.map((x) => x[0])).toEqual(["rc.getting", "rc.opened"]);
});

it("fetches nothing when the answer is no", async () => {
  const s = setup({ rendercraft_open: [new Error("rendercraft-missing")] }, false);
  await openInRenderCraft(s.io);
  expect(s.calls).toHaveLength(1);
  expect(s.said).toEqual([]);
});

it("offers the update for an old one, and doesn't ask again when the newest is still too old", async () => {
  const s = setup({ rendercraft_open: [new Error("rendercraft-old"), new Error("rendercraft-old")], rendercraft_install: ["ok"] });
  await openInRenderCraft(s.io);
  expect(s.confirm).toHaveBeenCalledWith("rc.newQ", "rc.newBody", "rc.new");
  expect(s.confirm).toHaveBeenCalledOnce();
  expect(s.said.at(-1)).toEqual(["failed: rc.tooOld", true]);
});

it("shows why when the download fails, and works again afterwards", async () => {
  const s = setup({ rendercraft_open: [new Error("rendercraft-missing"), "opened"], rendercraft_install: [new Error("the download failed: $& offline")] });
  await openInRenderCraft(s.io);
  expect(s.said.at(-1)).toEqual(["failed: the download failed: $& offline", true]);
  await openInRenderCraft(s.io);
  expect(s.said.at(-1)).toEqual(["rc.opened", undefined]);
});
