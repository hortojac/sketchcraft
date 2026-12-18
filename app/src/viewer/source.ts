// Where the hosted viewer (shell.ts) takes a model from: an https link or a file on this device. Both are someone else's data
// shown under our domain, so everything here is untrusted input, and nothing here runs: the model is JSON, read with `readPage`
// (the one validator the exported page uses too), and drawn. No script is fetched, nothing from the model opens a link.
import { PageFormatError, readPage, type PageData } from "./page";

/** the most a model file may weigh (a base picture may be 192 MB of drawing, page.rs `MAX_BASE_PICTURE_BYTES`, before base64) */
export const MAX_MODEL_BYTES = 128 << 20;
/** how long a link gets to answer and send its whole body */
export const FETCH_TIMEOUT_MS = 30_000;
/** `URL.port` of a link that names the https port (443) or none: a model sits on a normal https site, and refusing other ports keeps the viewer from probing other services */
const DEFAULT_PORT = "";
/** how a link names its source in the page's address: `#src=<https link>` */
export const SRC_PARAM = "src=";

/** Why a model was not shown. The person is told only the kind, in general words; `reason` is for tests and developers. */
export type SourceFailure = "blocked" | "format" | "load";
export class ModelSourceError extends Error {
  constructor(
    readonly kind: SourceFailure,
    readonly reason: string,
  ) {
    super(reason);
  }
}
const refuse = (reason: string): never => {
  throw new ModelSourceError("blocked", reason);
};

/** Where a loaded model came from, as the page shows it. */
/** SketchCraft's own Warehouse (free CC0 models): a model from exactly here is ours, so the source line says so. */
export const WAREHOUSE_ORIGIN = "https://trysketchcraft.com";
export const WAREHOUSE_PATH = "/warehouse/";
export type ModelSource = { kind: "url"; host: string; warehouse: boolean } | { kind: "file" };

/** Is `url` (already checked and normalised by `URL`, so no `..` is left in its path) a file in SketchCraft's Warehouse? */
export const isWarehouseUrl = (url: URL): boolean => url.origin === WAREHOUSE_ORIGIN && url.pathname.startsWith(WAREHOUSE_PATH);
export interface LoadedModel {
  page: PageData;
  source: ModelSource;
}

// What a link may not reach. A link must not be able to point the viewer at the person's own machine or network.
// DNS rebinding (a public name that later answers with a private address) cannot be fully stopped in the browser, which sees
// only names; the browser's Private Network Access / Local Network Access checks add a second wall for requests from a public page.

/** names that are the machine or a private network by convention (a name with no dot is refused too) */
const PRIVATE_SUFFIXES = ["localhost", "local", "localdomain", "internal", "intranet", "lan", "home", "corp", "home.arpa"];

/** IPv4 ranges that are not the public internet: [first address, prefix length] */
const BLOCKED_V4: readonly (readonly [string, number])[] = [
  ["0.0.0.0", 8],
  ["10.0.0.0", 8],
  ["100.64.0.0", 10],
  ["127.0.0.0", 8],
  ["169.254.0.0", 16],
  ["172.16.0.0", 12],
  ["192.0.0.0", 24],
  ["192.0.2.0", 24],
  ["192.168.0.0", 16],
  ["198.18.0.0", 15],
  ["198.51.100.0", 24],
  ["203.0.113.0", 24],
  ["224.0.0.0", 4],
  ["240.0.0.0", 4],
];

const v4Number = (a: string): number => a.split(".").reduce((n, part) => n * 256 + Number(part), 0);
const inRange = (n: number, [base, bits]: readonly [string, number]) => Math.floor(n / 2 ** (32 - bits)) === Math.floor(v4Number(base) / 2 ** (32 - bits));
const isDottedQuad = (h: string) => /^\d{1,3}(\.\d{1,3}){3}$/.test(h);

/** An IPv6 address (without brackets, as `URL.hostname` writes it) as eight 16-bit groups, or null when it is not one. */
export function ipv6Groups(text: string): number[] | null {
  let t = text;
  // a dotted IPv4 tail (::ffff:127.0.0.1) is two groups
  const dotted = /^(.*:)(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(t);
  if (dotted) {
    const [a, b, c, d] = dotted.slice(2).map(Number);
    if ([a, b, c, d].some((n) => n > 255)) return null;
    t = `${dotted[1]}${(a * 256 + b).toString(16)}:${(c * 256 + d).toString(16)}`;
  }
  if (!/^[0-9a-f:]+$/i.test(t)) return null;
  const halves = t.split("::");
  if (halves.length > 2) return null;
  const groupsOf = (s: string) => (s ? s.split(":") : []);
  const head = groupsOf(halves[0]);
  const tail = halves.length === 2 ? groupsOf(halves[1]) : [];
  const missing = 8 - head.length - tail.length;
  if (halves.length === 2 ? missing < 1 : missing !== 0) return null;
  const all = [...head, ...new Array<string>(halves.length === 2 ? missing : 0).fill("0"), ...tail];
  return all.every((g) => /^[0-9a-f]{1,4}$/i.test(g)) ? all.map((g) => parseInt(g, 16)) : null;
}

/** Only global unicast addresses (2000::/3) are the public internet, less the ranges that name an IPv4 address (6to4, Teredo) or are for documentation. */
function publicV6(g: number[]): boolean {
  const first = g[0];
  if (first < 0x2000 || first > 0x3fff) return false;
  if (first === 0x2002) return false; // 6to4 carries an IPv4 address
  if (first === 0x2001 && (g[1] < 0x200 || g[1] === 0xdb8)) return false; // IETF protocol (Teredo...) and documentation
  if (first === 0x3fff && g[1] < 0x1000) return false; // documentation
  return true;
}

/** Is `hostname` (as `URL.hostname` writes it: lower case, IPv4 in dotted form whatever the link said, IPv6 in brackets) a public address or a public-looking name? */
export function isPublicHost(hostname: string): boolean {
  let host = hostname.toLowerCase();
  if (host.startsWith("[") && host.endsWith("]")) {
    const groups = ipv6Groups(host.slice(1, -1));
    return !!groups && publicV6(groups);
  }
  if (host.endsWith(".")) host = host.slice(0, -1);
  if (!host) return false;
  if (isDottedQuad(host)) {
    const parts = host.split(".").map(Number);
    return parts.every((p) => p <= 255) && !BLOCKED_V4.some((range) => inRange(v4Number(host), range));
  }
  // a bare name has no dot: the person's own network answers to it
  if (!host.includes(".") || host.split(".").some((label) => !label)) return false;
  if (PRIVATE_SUFFIXES.some((s) => host === s || host.endsWith(`.${s}`))) return false;
  // a last label that is all digits would be an address in a form the URL parser did not take
  return !/^\d+$/.test(host.slice(host.lastIndexOf(".") + 1));
}

/** The link as a URL when the viewer may fetch it: https, a public host, the normal port, no name or password in it. */
export function checkSourceUrl(link: string): URL {
  let url: URL;
  try {
    url = new URL(link);
  } catch {
    return refuse("not a link");
  }
  if (url.protocol !== "https:") refuse("not https");
  if (url.username || url.password) refuse("credentials in the link");
  if (url.port !== DEFAULT_PORT) refuse("not the https port");
  // `new URL` has already turned 2130706433, 0x7f.1 and 017700000001 into 127.0.0.1
  if (!isPublicHost(url.hostname)) refuse("not a public host");
  return url;
}

/** the flag after the link that asks for the small page for an iframe: `#src=<link>&embed=1`. It only trims the page's chrome. */
const EMBED_TAIL = "&embed=1";

/** What the page's address asks for: the link after `#src=` (null when it names none) and whether the small, embedded page is wanted.
 *  Only a closing `&embed=1` is the flag, so a link keeps whatever query it has. A link given percent-encoded is decoded. */
export function readHash(hash: string): { src: string | null; embed: boolean } {
  const text = hash.startsWith("#") ? hash.slice(1) : hash;
  if (!text.startsWith(SRC_PARAM)) return { src: null, embed: false };
  const rest = text.slice(SRC_PARAM.length);
  const embed = rest.endsWith(EMBED_TAIL);
  const value = embed ? rest.slice(0, -EMBED_TAIL.length) : rest;
  try {
    return { src: /^[a-z][a-z0-9+.-]*%3a/i.test(value) ? decodeURIComponent(value) : value, embed };
  } catch {
    return { src: value, embed };
  }
}

/** The body, read as a stream and cut off the moment it passes `max`: a header's Content-Length is the sender's word, not a limit. */
export async function readCapped(body: ReadableStream<Uint8Array> | null, max: number): Promise<Uint8Array> {
  if (!body) throw new ModelSourceError("load", "no body");
  const reader = body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > max) {
      await reader.cancel().catch(() => undefined);
      throw new ModelSourceError("load", "too large");
    }
    chunks.push(value);
  }
  const out = new Uint8Array(total);
  let at = 0;
  for (const c of chunks) {
    out.set(c, at);
    at += c.byteLength;
  }
  return out;
}

/** Model text to the page's data, through `readPage`: the viewer's one validator. */
export function readModelBytes(bytes: Uint8Array): PageData {
  let raw: unknown;
  try {
    raw = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch {
    throw new ModelSourceError("load", "not JSON");
  }
  try {
    return readPage(raw);
  } catch (e) {
    throw new ModelSourceError(e instanceof PageFormatError ? "format" : "load", "not a model this viewer reads");
  }
}

/** A script, a page or markup is not a model, whatever it is called. (GitHub's raw links say text/plain, so JSON is not demanded.) */
const NOT_DATA = /html|javascript|ecmascript|xml|wasm/i;

export interface FetchOptions {
  fetch?: typeof fetch;
  timeoutMs?: number;
  maxBytes?: number;
}

/** Fetch the model at `link` and read it. Refuses with a `ModelSourceError`; the person sees only its `kind`. */
export async function loadModelFromUrl(link: string, { fetch: fetcher = fetch, timeoutMs = FETCH_TIMEOUT_MS, maxBytes = MAX_MODEL_BYTES }: FetchOptions = {}): Promise<LoadedModel> {
  const url = checkSourceUrl(link);
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), timeoutMs);
  try {
    // `redirect: "error"` so the one GET goes to the link we have already checked and nowhere else: a 3xx
    // rejects here instead of being followed. The browser cannot show a cross-origin redirect's target before
    // it follows it, so checking after the fact (as this once did) means the request to an unchecked host has
    // already left — exactly what a redirect to a private service would want. Refusing redirects outright keeps
    // the only request on the checked host; a host that answers with one reads as any other failed load. (#817)
    const response = await fetcher(url.href, {
      method: "GET",
      credentials: "omit",
      redirect: "error",
      referrerPolicy: "no-referrer",
      cache: "no-store",
      mode: "cors",
      signal: abort.signal,
    }).catch(() => {
      throw new ModelSourceError("load", abort.signal.aborted ? "timed out" : "request failed");
    });
    if (!response.ok) throw new ModelSourceError("load", `status ${response.status}`);
    if (NOT_DATA.test(response.headers.get("content-type") ?? "")) throw new ModelSourceError("load", "not data");
    const bytes = await readCapped(response.body, maxBytes).catch((e: unknown) => {
      if (e instanceof ModelSourceError) throw e;
      throw new ModelSourceError("load", abort.signal.aborted ? "timed out" : "read failed");
    });
    return { page: readModelBytes(bytes), source: { kind: "url", host: url.hostname, warehouse: isWarehouseUrl(url) } };
  } finally {
    clearTimeout(timer);
  }
}

/** Read a model from a file the person chose or dropped: in this browser, never sent anywhere. */
export async function loadModelFromFile(file: Pick<File, "size" | "stream">, maxBytes = MAX_MODEL_BYTES): Promise<LoadedModel> {
  if (file.size > maxBytes) throw new ModelSourceError("load", "too large");
  return { page: readModelBytes(await readCapped(file.stream() as ReadableStream<Uint8Array>, maxBytes)), source: { kind: "file" } };
}
