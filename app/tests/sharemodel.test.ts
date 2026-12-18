// Share a model: signing in to GitHub waits for the person, and can be called off at any moment.
import { describe, expect, it, vi } from "vitest";
vi.mock("../src/engine", () => ({ exec: async () => ({ ok: false }), inTauri: false, onMobileApp: false }));
import { signIn, type Call } from "../src/sharemodel";

function setup(answers: ({ login?: string; slower?: number } | string)[]) {
  const slept: number[] = [];
  const call = (async (cmd: string) => {
    if (cmd === "community_signin") return { code: "AB-12", every: 5, lasts: 900 };
    const a = answers.shift() ?? { slower: 0 };
    if (typeof a === "string") throw a;
    return a;
  }) as Call;
  return { slept, call, sleep: async (s: number) => void slept.push(s) };
}

describe("signing in", () => {
  it("shows the code, and asks no faster than GitHub allows", async () => {
    const s = setup([{ slower: 0 }, { slower: 5 }, { login: "pat" }]);
    const codes: string[] = [];
    expect(await signIn((c) => codes.push(c), () => true, s.call, s.sleep)).toBe("pat");
    expect(codes).toEqual(["AB-12"]);
    expect(s.slept).toEqual([5, 5, 10]);
  });
  it("stops when it is called off, even with the answer just in", async () => {
    let wanted = true;
    const s = setup([{ login: "pat" }]);
    expect(await signIn(() => {}, () => wanted, s.call, async () => void (wanted = false))).toBeNull();
    let looks = 0;
    expect(await signIn(() => {}, () => ++looks < 3, setup([{ login: "pat" }]).call, s.sleep)).toBeNull();
  });
  it("says why GitHub said no, and doesn't ask for ever", async () => {
    const no = setup(["it was cancelled on GitHub"]);
    await expect(signIn(() => {}, () => true, no.call, no.sleep)).rejects.toBe("it was cancelled on GitHub");
    const never = setup([]);
    await expect(signIn(() => {}, () => true, never.call, never.sleep)).rejects.toThrow(/ran out/);
    expect(never.slept.length).toBeLessThan(200);
  });
});
