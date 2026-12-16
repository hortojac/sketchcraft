// #34: the page's half of a scene delta: the ops on the lists
import { describe, expect, it } from "vitest";
import type { Scene } from "../src/engine";
import { decodeScene } from "../src/scenecodec";
import { spliceList } from "../src/scenedelta";

const f = (...x: number[]) => new Float32Array(x);

describe("spliceList", () => {
  it("replaces like for like in place", () => {
    const base = f(1, 2, 3, 4, 5, 6);
    const out = spliceList(base, 2, [[1, 1, 1]], f(9, 9));
    expect(out).toBe(base);
    expect([...out]).toEqual([1, 2, 9, 9, 5, 6]);
  });
  it("takes entries out and puts new ones at the end", () => {
    const out = spliceList(f(1, 2, 3, 4, 5, 6), 2, [[0, 1, 0], [2, 0, 1]], f(7, 8));
    expect([...out]).toEqual([3, 4, 5, 6, 7, 8]);
  });
  it("does ops in order on what the ops before them left", () => {
    // [a b c d] -> remove b -> [a c d] -> remove d (now at 2) -> [a c] -> append e f
    const out = spliceList(f(1, 2, 3, 4), 1, [[1, 1, 0], [2, 1, 0], [2, 0, 2]], f(5, 6));
    expect([...out]).toEqual([1, 3, 5, 6]);
  });
  it("matches doing each op on a plain array", () => {
    const ops: [number, number, number][] = [[3, 2, 0], [0, 1, 1], [5, 0, 2], [1, 1, 0]];
    const add = f(100, 101, 102);
    const want = [...Array(8).keys()];
    let k = 0;
    for (const [at, rem, ins] of ops) {
      want.splice(at, rem, ...[...add].slice(k, k + ins));
      k += ins;
    }
    expect([...spliceList(f(...Array(8).keys()), 1, ops, add)]).toEqual(want);
  });
});

/** a scene as the engine sends it: the header, then the lists */
function encoded(scene: Record<string, unknown>): ArrayBuffer {
  const head = new TextEncoder().encode(JSON.stringify({ scene, arrays: [], materials: [], drafts: [] }));
  const buf = new ArrayBuffer(Math.ceil((8 + head.length) / 8) * 8);
  const dv = new DataView(buf);
  dv.setUint32(0, 0x53434e31, false);
  dv.setUint32(4, head.length, true);
  new Uint8Array(buf, 8).set(head);
  return buf;
}

describe("a scene that draws the same as the one before", () => {
  it("doesn't leave its mark on the next one, which draws something else", () => {
    const empty = { positions: f(), colors: f(), backColors: f(), pbr: f(), triFace: new Uint32Array(), triTex: new Int32Array(), edges: f(), edgeIds: new Uint32Array(), softEdges: f() };
    const first = { srev: 5, faces: [], edgeList: [], groups: [], ...empty } as unknown as Scene;
    const same = decodeScene(encoded({ srev: 6, same: true, base: 5 }), first);
    expect([same.same, same.sameBase]).toEqual([true, 5]);
    // a viewport still showing 5 takes `same` with `sameBase` 5 as "nothing to draw"
    const next = decodeScene(encoded({ srev: 7, delta: { base: 6, tris: [], edges: [], soft: [], removeFaces: [], removeEdges: [] }, ...Object.fromEntries(Object.keys(empty).map((k) => [k, []])) }), same);
    expect(next.srev).toBe(7);
    expect(next.same).toBeUndefined();
    expect(next.sameBase).toBeUndefined();
  });
});
