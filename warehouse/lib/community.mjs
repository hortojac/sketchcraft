// Models people shared with File > Share a model (#298): each a folder warehouse/community/<id>/ holding model.sketchcraft
// and submission.json, merged after the pull request's check and a person's look. Read again here before they are listed,
// since the folder can be edited after: names and sizes as the app's sharing allows, the file must match its fingerprint.
import { createHash } from "node:crypto";
import { existsSync, lstatSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { WAREHOUSE } from "./catalog.mjs";

export const COMMUNITY = join(WAREHOUSE, "community");
export const CATEGORY = "Community";
export const PACK = "Shared by builders";
/** the most a shared model may be (core/src/community.rs MAX_BYTES) */
export const MAX_BYTES = 4 << 20;
const ID = /^[a-z0-9][a-z0-9-]{0,59}$/;
const LICENSE = "CC0-1.0";
// nothing hidden or that turns text around (as the app's own cleaning)
const HIDDEN = /[\u0000-\u001f\u007f-\u009f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/;

/** a stranger's text: trimmed, one line unless `lines`, at most `max` characters, nothing hidden; null when not that */
function text(v, max, lines = false) {
  if (typeof v !== "string") return null;
  const t = v.trim();
  const bad = lines ? HIDDEN.test(t.replace(/\n/g, "")) : HIDDEN.test(t);
  return t && t.length <= max && !bad ? t : null;
}

/** a file's SHA-256, as submission.json gives it */
export const fingerprint = (data) => createHash("sha256").update(data).digest("hex");

/** One submission folder: {id, title, by, description, text} or {id, problems}. */
export function readSubmission(root, id) {
  const problems = [];
  if (!ID.test(id)) return { id, problems: ["the folder's name isn't a plain id"] };
  const dir = join(root, id), file = join(dir, "model.sketchcraft"), about = join(dir, "submission.json");
  for (const p of [dir, file, about]) {
    const st = lstatSync(p, { throwIfNoEntry: false });
    if (!st) return { id, problems: [`${p.slice(root.length + 1)} is missing`] };
    if (st.isSymbolicLink()) return { id, problems: [`${p.slice(root.length + 1)} is a link`] };
  }
  const extra = readdirSync(dir).filter((f) => f !== "model.sketchcraft" && f !== "submission.json");
  if (extra.length) problems.push(`other files in it: ${extra.join(", ")}`);
  if (lstatSync(file).size > MAX_BYTES) return { id, problems: [`the model is over ${MAX_BYTES >> 20} MB`] };
  const bytes = readFileSync(file);
  let s;
  try {
    s = JSON.parse(readFileSync(about, "utf8"));
  } catch {
    return { id, problems: ["submission.json isn't JSON"] };
  }
  const title = text(s.title, 80), by = text(s.by, 80);
  const description = s.description == null || s.description === "" ? "" : text(s.description, 400, true);
  if (s.version !== 1) problems.push("submission.json is of another version");
  if (!title) problems.push("no usable title");
  if (!by) problems.push("no usable name to credit");
  if (description == null) problems.push("the description is too long or has hidden characters");
  if (s.license !== LICENSE) problems.push(`the license isn't ${LICENSE}`);
  if (typeof s.consent !== "string" || !s.consent.includes("public domain")) problems.push("no consent to the public domain");
  if (s.sha256 !== fingerprint(bytes)) problems.push("the model doesn't match its fingerprint");
  return problems.length ? { id, problems } : { id, title, by, description, text: bytes.toString("utf8") };
}

/** Every submission, in name order. */
export function loadCommunity(root = COMMUNITY) {
  if (!existsSync(root)) return [];
  return readdirSync(root).filter((f) => !f.startsWith(".")).sort().map((id) => {
    try {
      return readSubmission(root, id);
    } catch (e) {
      // (a plain file where a folder belongs, or one that can't be read: left out, the rest stand)
      return { id, problems: [`couldn't be read (${e.code ?? e.message})`] };
    }
  });
}
