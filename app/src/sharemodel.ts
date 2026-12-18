// Offering a model to the Warehouse (#298): what would be sent, signing in to GitHub, and sending. The desktop side does
// the talking to GitHub and keeps the key it gives (core/src/community_send.rs); this page never sees it.
import { invoke } from "@tauri-apps/api/core";
import { exec, inTauri, onMobileApp } from "./engine";

export type Call = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

// a stand-in for the desktop side, for the browser story (tools/ui-tests/share-model.mjs); not in a built app
const standIn = (): Call | undefined => (import.meta.env.DEV && typeof window !== "undefined" ? (window as unknown as { __sketchcraftShare?: Call }).__sketchcraftShare : undefined);
export const shareCall: Call = (cmd, args) => (standIn() ?? invoke)(cmd, args);

/** Is there a way to send one from here? Not in a browser or on a phone, nor in a version with no GitHub app. */
export async function canShareModel(): Promise<boolean> {
  if (!standIn() && (!inTauri || onMobileApp)) return false;
  return shareCall<{ ready: boolean }>("community_status").then((s) => s.ready === true, () => false);
}

/** What the desktop side says when GitHub no longer knows the person, and when the model isn't what was looked at. */
export const SIGNED_OUT = "signed-out";
export const CHANGED = "changed";
export const reasonOf = (e: unknown) => (e instanceof Error ? e.message : String(e)).replace(/\s+/g, " ").trim();

export const LEFT_KINDS = ["hidden", "pictures", "notes", "scenes", "sheets", "scans"] as const;

export interface Preview {
  picture: string;
  faces: number;
  size: number[];
  consent: string;
  sha256: string;
  /** every name in it: they are published with it */
  names: string[];
  left: [(typeof LEFT_KINDS)[number], number][];
}

/** The model (or these groups and components of it) as it would be sent, or why it can't be. */
export async function previewShare(ids: number[]): Promise<Preview | { error: string }> {
  const r = await exec({ cmd: "community_preview", ids });
  if (!r.ok) return { error: String(r.error ?? "") };
  const left = (r.left_out ?? {}) as Record<string, number>;
  return { picture: String(r.picture), faces: Number(r.faces), size: r.size as number[], consent: String(r.consent), sha256: String(r.sha256), names: (r.names ?? []) as string[], left: LEFT_KINDS.filter((k) => left[k] > 0).map((k) => [k, left[k]]) };
}

interface Started {
  code: string;
  every: number;
  lasts: number;
}

/** Sign in: `show` gets the code to type on GitHub, then GitHub is asked as often as it allows. The person's name there,
 *  or null when `wanted` says it was called off. */
export async function signIn(show: (code: string) => void, wanted: () => boolean, call: Call = shareCall, sleep = (s: number) => new Promise<void>((r) => setTimeout(r, s * 1000))): Promise<string | null> {
  const s = await call<Started>("community_signin");
  if (!wanted()) return null;
  show(s.code);
  let every = s.every;
  // (GitHub itself says when the code has run out; this is for when it doesn't)
  for (let waited = 0; waited <= s.lasts + 60; waited += every) {
    await sleep(every);
    if (!wanted()) return null;
    const r = await call<{ login?: string; slower?: number }>("community_signin_check");
    if (!wanted()) return null;
    if (r.login) return r.login;
    every += r.slower ?? 0;
  }
  throw new Error("the code ran out; start again for a new one");
}
