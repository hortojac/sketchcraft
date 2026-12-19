// The hosted viewer's way in (viewer/source.ts): which links it will fetch, how it fetches, and what it will read. Every guard
// rail of #652 has its test here; the page it feeds is covered by webpage.test.ts and tools/ui-tests/online-viewer.mjs.
import { describe, expect, it, vi } from "vitest";
import { PAGE_FORMAT } from "../src/viewer/page";
import { checkSourceUrl, FETCH_TIMEOUT_MS, ipv6Groups, isPublicHost, loadModelFromFile, isWarehouseUrl, loadModelFromUrl, MAX_MODEL_BYTES, ModelSourceError, readCapped, readHash, type SourceFailure } from "../src/viewer/source";

const camera = { eye: [1, 2, 3], target: [0, 0, 0], fov: 35 };
const model = (over: Record<string, unknown> = {}) => ({ format: PAGE_FORMAT, title: "Hut", style: {}, scenes: [{ name: "A", camera, picture: 0 }], pictures: ["AAAA"], ...over });
const LINK = "https://my-bucket.s3.amazonaws.com/hut.json";

/** a Response-like answer from a fetch, as the browser gives it */
function answer(text: string | Uint8Array | ReadableStream<Uint8Array>, init: { status?: number; type?: string; url?: string; redirected?: boolean } = {}) {
  const payload = typeof text === "string" ? text : text instanceof Uint8Array ? new Blob([text as BlobPart]) : text;
  const r = new Response(payload, { status: init.status ?? 200, headers: { "content-type": init.type ?? "application/json" } });
  Object.defineProperty(r, "url", { value: init.url ?? LINK });
  Object.defineProperty(r, "redirected", { value: init.redirected ?? false });
  return r;
}
const fetching = (r: Response | (() => Promise<Response>)) => vi.fn(async (_url: string, _init?: RequestInit) => (typeof r === "function" ? r() : r)) as unknown as typeof fetch & ReturnType<typeof vi.fn>;
const kindOf = async (p: Promise<unknown>): Promise<SourceFailure | "ok" | "other"> => p.then(() => "ok" as const, (e) => (e instanceof ModelSourceError ? e.kind : "other"));
const reasonOf = async (p: Promise<unknown>): Promise<string> => p.then(() => "ok", (e) => (e as ModelSourceError).reason);

describe("hosts a link may not name", () => {
  const refused = [
    "https://localhost/m.json", "https://LOCALHOST/m.json", "https://localhost./m.json", "https://app.localhost/m.json", "https://a.b.localhost/m.json",
    "https://127.0.0.1/m.json", "https://127.255.255.254/m.json", "https://10.0.0.1/m.json", "https://10.255.1.1/m.json", "https://172.16.0.1/m.json",
    "https://172.31.255.255/m.json", "https://192.168.1.1/m.json", "https://169.254.169.254/latest/meta-data", "https://0.0.0.0/m.json", "https://100.64.0.1/m.json",
    "https://224.0.0.1/m.json", "https://255.255.255.255/m.json", "https://198.18.0.1/m.json", "https://192.0.2.1/m.json",
    "https://[::1]/m.json", "https://[::]/m.json", "https://[fe80::1]/m.json", "https://[fc00::1]/m.json", "https://[fd12:3456::1]/m.json", "https://[febf::1]/m.json",
    "https://[::ffff:127.0.0.1]/m.json", "https://[::ffff:7f00:1]/m.json", "https://[::ffff:10.0.0.1]/m.json", "https://[::ffff:8.8.8.8]/m.json", "https://[64:ff9b::7f00:1]/m.json",
    "https://[2002:7f00:1::]/m.json", "https://[2001:db8::1]/m.json", "https://[ff02::1]/m.json", "https://[::127.0.0.1]/m.json",
    // the same addresses written the other ways a link can
    "https://2130706433/m.json", "https://0x7f000001/m.json", "https://0x7f.0.0.1/m.json", "https://017700000001/m.json", "https://0177.0.0.1/m.json", "https://127.1/m.json", "https://127.0.1/m.json",
    "https://3232235777/m.json", "https://0xa.1/m.json", "https://167772161/m.json", "https://2852039166/m.json", "https://127.0.0.1./m.json",
    // names with no dot, and names that are the local network by convention
    "https://intranet/m.json", "https://printer/m.json", "https://nas.local/m.json", "https://db.internal/m.json", "https://router.lan/m.json", "https://x.home.arpa/m.json", "https://host.localdomain/m.json", "https://x/m.json",
  ];
  it.each(refused)("refuses %s", (link) => {
    expect(() => checkSourceUrl(link)).toThrow(ModelSourceError);
  });

  const allowed = ["https://raw.githubusercontent.com/me/repo/main/hut.json", LINK, "https://pub-abc.r2.dev/hut.json", "https://8.8.8.8/m.json", "https://[2606:4700:4700::1111]/m.json", "https://172.15.0.1/m.json", "https://172.32.0.1/m.json", "https://11.0.0.1/m.json", "https://example.com/a%20b.json?x=1&y=2", "https://xn--bcher-kva.example/m.json"];
  it.each(allowed)("allows %s", (link) => {
    expect(checkSourceUrl(link).protocol).toBe("https:");
  });

  it("names a look-alike host in the form that cannot pass for another (punycode)", () => {
    expect(checkSourceUrl("https://\u0435xample.com/m.json").hostname).toBe("xn--xample-2of.com");
  });

  it("refuses everything but https, credentials in the link and other ports", () => {
    for (const link of ["http://example.com/m.json", "ftp://example.com/m.json", "file:///etc/passwd", "javascript:alert(1)", "data:application/json,{}", "blob:https://example.com/x", "//example.com/m.json", "example.com/m.json", "", "https://", "https://user:pw@example.com/m.json", "https://user@example.com/m.json", "https://example.com:8443/m.json", "https://example.com:80/m.json"]) {
      expect(() => checkSourceUrl(link), link).toThrow(ModelSourceError);
    }
    expect(checkSourceUrl("https://example.com:443/m.json").hostname).toBe("example.com");
  });

  it("tells a public address from a private one directly", () => {
    expect(isPublicHost("example.com")).toBe(true);
    expect(isPublicHost("1.1.1.1")).toBe(true);
    expect(isPublicHost("10.1.1.1")).toBe(false);
    expect(isPublicHost("[::1]")).toBe(false);
    expect(isPublicHost("")).toBe(false);
    expect(isPublicHost("example.123")).toBe(false);
    expect(isPublicHost("a..b")).toBe(false);
  });

  it("reads IPv6 in every form and nothing else", () => {
    expect(ipv6Groups("::1")).toEqual([0, 0, 0, 0, 0, 0, 0, 1]);
    expect(ipv6Groups("::")).toEqual([0, 0, 0, 0, 0, 0, 0, 0]);
    expect(ipv6Groups("::ffff:127.0.0.1")).toEqual([0, 0, 0, 0, 0, 0xffff, 0x7f00, 1]);
    expect(ipv6Groups("2001:db8:0:0:0:0:0:1")).toEqual([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]);
    for (const bad of ["", ":::", "1::2::3", "1:2:3:4:5:6:7", "1:2:3:4:5:6:7:8:9", "g::1", "::1.2.3.256", "12345::", ":1::"]) expect(ipv6Groups(bad), bad).toBeNull();
  });
});

describe("the link in the page's address", () => {
  const src = (hash: string) => readHash(hash).src;
  it("is what follows #src=, kept whole when it has its own query", () => {
    expect(src("#src=https://example.com/m.json?a=1&b=2")).toBe("https://example.com/m.json?a=1&b=2");
    expect(src("#src=https%3A%2F%2Fexample.com%2Fm.json")).toBe("https://example.com/m.json");
    expect(src("#src=http://example.com/m.json")).toBe("http://example.com/m.json");
    expect(src("")).toBeNull();
    expect(src("#other=1")).toBeNull();
    expect(src("#src=https%3A%2F%2F%E0%A4%A")).toBe("https%3A%2F%2F%E0%A4%A");
  });

  it("is embedded only by a closing &embed=1, and the link is the same either way", () => {
    expect(readHash("#src=https%3A%2F%2Fexample.com%2Fm.json&embed=1")).toEqual({ src: "https://example.com/m.json", embed: true });
    expect(readHash("#src=https://example.com/m.json?a=1&embed=1")).toEqual({ src: "https://example.com/m.json?a=1", embed: true });
    expect(readHash("#src=https://example.com/m.json")).toEqual({ src: "https://example.com/m.json", embed: false });
    expect(readHash("#src=https://example.com/m.json&embed=10").embed).toBe(false);
    expect(readHash("#embed=1")).toEqual({ src: null, embed: false });
  });

  it("does not let the flag move a link past the checks", () => {
    for (const hash of ["#src=http://example.com/m.json&embed=1", "#src=https%3A%2F%2Flocalhost%2Fm.json&embed=1"]) {
      expect(() => checkSourceUrl(readHash(hash).src!)).toThrow(ModelSourceError);
    }
  });
});

describe("how the viewer fetches", () => {
  it("asks for data only: no credentials, no referrer, no cache, redirects refused", async () => {
    const f = fetching(answer(JSON.stringify(model())));
    const { page, source } = await loadModelFromUrl(LINK, { fetch: f });
    expect(page.title).toBe("Hut");
    expect(source).toEqual({ kind: "url", host: "my-bucket.s3.amazonaws.com", warehouse: false });
    const [url, init] = f.mock.calls[0] as [string, RequestInit];
    expect(url).toBe(LINK);
    expect(init).toMatchObject({ method: "GET", credentials: "omit", redirect: "error", referrerPolicy: "no-referrer", mode: "cors", cache: "no-store" });
    expect(init.signal).toBeInstanceOf(AbortSignal);
  });

  it("never fetches a refused link", async () => {
    const f = fetching(answer("{}"));
    expect(await kindOf(loadModelFromUrl("http://example.com/m.json", { fetch: f }))).toBe("blocked");
    expect(await kindOf(loadModelFromUrl("https://127.0.0.1/m.json", { fetch: f }))).toBe("blocked");
    expect(f).not.toHaveBeenCalled();
  });

  it("refuses a host that answers with a redirect, and says only that it could not be loaded", async () => {
    // redirect: "error" makes the browser reject a 3xx instead of following it, so the one request stays on the
    // checked link and the viewer never reaches — or even learns — where a redirect pointed (#817).
    const f = fetching(() => Promise.reject(new TypeError("redirect")));
    expect(await kindOf(loadModelFromUrl(LINK, { fetch: f }))).toBe("load");
  });

  it("names the data by the link it fetched, the only host it reaches", async () => {
    const loaded = await loadModelFromUrl(LINK, { fetch: fetching(answer(JSON.stringify(model()))) });
    expect(loaded.source).toEqual({ kind: "url", host: "my-bucket.s3.amazonaws.com", warehouse: false });
  });

  it("says a model is from SketchCraft's Warehouse only when it really came from there", async () => {
    const wh = "https://trysketchcraft.com/warehouse/urban/street/traffic-cone.view.json";
    expect((await loadModelFromUrl(wh, { fetch: fetching(answer(JSON.stringify(model()), { url: wh })) })).source).toEqual({ kind: "url", host: "trysketchcraft.com", warehouse: true });
    for (const [link, ok] of [
      [wh, true],
      ["https://trysketchcraft.com/warehouse/../view/x.json", false],
      ["https://trysketchcraft.com/warehousex/a.json", false],
      ["https://trysketchcraft.com/x/warehouse/a.json", false],
      ["https://trysketchcraft.com.evil.example/warehouse/a.json", false],
      ["https://evil.example/warehouse/a.json", false],
      ["https://www.trysketchcraft.com/warehouse/a.json", false],
    ] as const) expect(isWarehouseUrl(new URL(link)), link).toBe(ok);
  });

  it("refuses a body past the cap without trusting Content-Length", async () => {
    const chunk = new Uint8Array(1000).fill(32);
    let sent = 0;
    const stream = new ReadableStream<Uint8Array>({
      pull(c) {
        sent += chunk.length;
        c.enqueue(chunk);
      },
    });
    const r = answer(stream);
    expect(await reasonOf(loadModelFromUrl(LINK, { fetch: fetching(r), maxBytes: 10_000 }))).toBe("too large");
    // it stopped reading soon after the cap, and let go of the rest
    expect(sent).toBeLessThan(10_000 + 5 * chunk.length);
    // a header that says the body is small does not make it so
    const lying = answer(new Uint8Array(20_000).fill(32));
    lying.headers.set("content-length", "5");
    expect(await reasonOf(loadModelFromUrl(LINK, { fetch: fetching(lying), maxBytes: 10_000 }))).toBe("too large");
  });

  it("keeps a body of exactly the cap", async () => {
    const text = JSON.stringify(model());
    const size = new TextEncoder().encode(text).length;
    expect((await loadModelFromUrl(LINK, { fetch: fetching(answer(text)), maxBytes: size })).page.title).toBe("Hut");
    expect(await kindOf(loadModelFromUrl(LINK, { fetch: fetching(answer(text)), maxBytes: size - 1 }))).toBe("load");
  });

  it("gives up after the timeout, in the request or in the body", async () => {
    vi.useFakeTimers();
    try {
      const hangs = vi.fn((_u: string, init?: RequestInit) => new Promise<Response>((_, reject) => init?.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError"))))) as unknown as typeof fetch;
      const first = reasonOf(loadModelFromUrl(LINK, { fetch: hangs, timeoutMs: FETCH_TIMEOUT_MS }));
      await vi.advanceTimersByTimeAsync(FETCH_TIMEOUT_MS + 1);
      expect(await first).toBe("timed out");

      // the headers come, the body never does
      const stalled = vi.fn(async (_u: string, init?: RequestInit) => {
        const stream = new ReadableStream<Uint8Array>({ start: (c) => init?.signal?.addEventListener("abort", () => c.error(new DOMException("aborted", "AbortError"))) });
        return answer(stream);
      }) as unknown as typeof fetch;
      const second = reasonOf(loadModelFromUrl(LINK, { fetch: stalled, timeoutMs: 1000 }));
      await vi.advanceTimersByTimeAsync(1001);
      expect(await second).toBe("timed out");
    } finally {
      vi.useRealTimers();
    }
  });

  it("says only 'load' for a network failure, an error status or a missing body", async () => {
    expect(await kindOf(loadModelFromUrl(LINK, { fetch: fetching(() => Promise.reject(new TypeError("Failed to fetch"))) }))).toBe("load");
    expect(await kindOf(loadModelFromUrl(LINK, { fetch: fetching(answer("not found", { status: 404 })) }))).toBe("load");
    expect(await kindOf(loadModelFromUrl(LINK, { fetch: fetching(answer("server", { status: 500 })) }))).toBe("load");
    expect(await kindOf(readCapped(null, 10))).toBe("load");
  });

  it("refuses what is not data, whatever it is called", async () => {
    for (const type of ["text/html", "text/html; charset=utf-8", "application/javascript", "text/javascript", "application/xml", "application/wasm", "image/svg+xml;x=xml"]) {
      expect(await reasonOf(loadModelFromUrl(LINK, { fetch: fetching(answer(JSON.stringify(model()), { type })) })), type).toBe("not data");
    }
    // GitHub's raw links say text/plain: that is fine, the body must still be a model
    expect((await loadModelFromUrl(LINK, { fetch: fetching(answer(JSON.stringify(model()), { type: "text/plain; charset=utf-8" })) })).page.title).toBe("Hut");
    for (const text of ["window.SKETCHCRAFT_PAGE={};", "<!doctype html><script>alert(1)</script>", "", "{", "alert(1)"]) {
      expect(await kindOf(loadModelFromUrl(LINK, { fetch: fetching(answer(text, { type: "text/plain" })) })), text).toBe("load");
    }
    // JSON that is not a model at all is a format the viewer does not know
    for (const text of ["[1,2]", "null", "\"x\"", "7"]) expect(await kindOf(loadModelFromUrl(LINK, { fetch: fetching(answer(text)) })), text).toBe("format");
    expect(await reasonOf(loadModelFromUrl(LINK, { fetch: fetching(answer(new Uint8Array([0xff, 0xfe, 0x7b, 0x7d]))) }))).toBe("not JSON");
  });

  it("names a format it does not know, and nothing else about it", async () => {
    for (const format of [1, 3, 99, "2", null, undefined, -1]) {
      expect(await kindOf(loadModelFromUrl(LINK, { fetch: fetching(answer(JSON.stringify(model({ format }))) ) })), String(format)).toBe("format");
    }
    expect(await kindOf(loadModelFromUrl(LINK, { fetch: fetching(answer(JSON.stringify({ hello: 1 }))) }))).toBe("format");
    // a format it knows with nothing to show is not a format problem
    expect(await kindOf(loadModelFromUrl(LINK, { fetch: fetching(answer(JSON.stringify(model({ pictures: [] })))) }))).toBe("load");
  });

  it("does not let the model's text say anything but what the viewer shows: errors carry no words from the link or the model", async () => {
    const e = await loadModelFromUrl("https://127.0.0.1/<script>alert(1)</script>", { fetch: fetching(answer("{}")) }).catch((x: ModelSourceError) => x);
    expect((e as ModelSourceError).kind).toBe("blocked");
    expect(Object.keys(e as object).sort()).toEqual(["kind", "reason"]);
  });
});

describe("what is read is checked as untrusted, by the exported page's own reader", () => {
  it("keeps only known, finite values", async () => {
    const hostile = model({
      title: "<img src=x onerror=alert(1)>",
      background: "javascript:alert(1)",
      style: { face: "<script>", edges: "yes", live: true },
      camera: { eye: [1, 2, "x"], target: [0, 0, 0] },
      scenes: [{ name: "A", camera, picture: 0 }, { name: "B", camera: { eye: [1e999, 0, 0], target: [0, 0, 0] } }, { name: 7, camera }, null],
      controls: ["iso", "<b>", "run"],
      sections: [{ name: "S", origin: [0, 0, 0], normal: [0, 0, 0] }],
      plans: [{ level: "high", origin: [0, 0, 0], normal: [0, 0, 1] }],
      href: "https://evil.example/",
    });
    const { page } = await loadModelFromUrl(LINK, { fetch: fetching(answer(JSON.stringify(hostile))) });
    expect(page.background).toBeNull();
    expect(page.style).toEqual({});
    expect(page.camera).toBeNull();
    expect(page.scenes.map((s) => s.name)).toEqual(["A"]);
    expect(page.controls).toEqual(["iso"]);
    expect(page.sections).toEqual([]);
    expect(page.plans).toEqual([]);
    expect(Object.keys(page)).not.toContain("href");
  });

  it("carries no link a person could click: the page's data has no field for one", async () => {
    const { page } = await loadModelFromUrl(LINK, { fetch: fetching(answer(JSON.stringify(model({ url: "https://evil.example", link: "https://evil.example", scenes: [{ name: "A", camera, picture: 0, href: "https://evil.example" }] })))) });
    expect(JSON.stringify(page)).not.toContain("evil.example");
  });
});

describe("a file from this device", () => {
  const file = (text: string) => new Blob([text]) as unknown as Pick<File, "size" | "stream">;
  it("is read in the browser through the same reader", async () => {
    const loaded = await loadModelFromFile(file(JSON.stringify(model())));
    expect(loaded.source).toEqual({ kind: "file" });
    expect(loaded.page.title).toBe("Hut");
  });
  it("is refused when too big, unknown or not JSON", async () => {
    expect(await kindOf(loadModelFromFile(file(JSON.stringify(model())), 10))).toBe("load");
    expect(await kindOf(loadModelFromFile(file(JSON.stringify(model({ format: 9 })))))).toBe("format");
    expect(await kindOf(loadModelFromFile(file("window.x=1")))).toBe("load");
  });
  it("is capped at a named size", () => {
    expect(MAX_MODEL_BYTES).toBe(128 << 20);
  });
});
