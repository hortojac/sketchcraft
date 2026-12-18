// The warehouse (#688): free CC0 models on trysketchcraft.com, category > pack > model, each in a few sizes. The engine
// reads the site's index (warehouse: kept for offline), hands the pictures over as data: URLs, and fetches a model only
// when it is inserted (warehouse_get: the download must match the index's size and fingerprint). Here: the engine's
// answer cleaned again before React sees it (the index is from the web), search, sizes in the person's units, insert.
import { exec } from "./engine";
import { cleanLabel, cleanText } from "./pluginclean";
import { pictureData, pictureQueue, type PictureRequest } from "./picturequeue";
import { formatLength, type Units } from "./units";

export interface Variant {
  /** the variant's id ("default", "small", "long") */
  id: string;
  /** width, depth and height in meters */
  size: [number, number, number];
  faces: number;
}
export interface WarehouseModel {
  id: string;
  name: string;
  description: string;
  /** who made it, for a model someone shared (#298) */
  by?: string;
  tags: string[];
  variants: Variant[];
}
export interface Pack {
  id: string;
  name: string;
  models: WarehouseModel[];
}
export interface Category {
  id: string;
  name: string;
  packs: Pack[];
}
export interface Warehouse {
  categories: Category[];
  /** shown from the copy kept the last time the warehouse was reached */
  offline: boolean;
  /** why it couldn't be reached (null: it was) */
  error: string | null;
}

/** The variant a card shows first. */
export const DEFAULT_VARIANT = "default";
const MAX_TAGS = 12;
const MAX_VARIANTS = 12;
const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const list = (v: unknown): Record<string, unknown>[] => (Array.isArray(v) ? v.filter(isRecord) : []);

function cleanVariant(v: Record<string, unknown>): Variant | null {
  const id = cleanLabel(v.variant, 40);
  const s = v.size;
  if (!id || !Array.isArray(s) || s.length !== 3 || !s.every((n) => typeof n === "number" && Number.isFinite(n) && n > 0)) return null;
  return { id, size: [s[0], s[1], s[2]], faces: typeof v.faces === "number" && v.faces > 0 ? Math.floor(v.faces) : 0 };
}

function cleanModel(v: Record<string, unknown>): WarehouseModel | null {
  const id = cleanLabel(v.id, 60);
  const name = cleanLabel(v.name, 80);
  const variants = list(v.variants).map(cleanVariant).filter((x): x is Variant => x != null).slice(0, MAX_VARIANTS);
  if (!id || !name || !variants.length) return null;
  const tags = Array.isArray(v.tags) ? v.tags.map((t) => cleanLabel(t, 30)).filter(Boolean).slice(0, MAX_TAGS) : [];
  // the default size comes first
  variants.sort((a, b) => Number(b.id === DEFAULT_VARIANT) - Number(a.id === DEFAULT_VARIANT));
  const by = cleanLabel(v.by, 80);
  return { id, name, description: cleanText(v.description, 400), ...(by ? { by } : {}), tags, variants };
}

/** The engine's index, cleaned: only whole models, packs and categories are kept. */
export function cleanCategories(raw: unknown): Category[] {
  return list(raw)
    .map((c): Category | null => {
      const packs = list(c.packs)
        .map((p): Pack | null => {
          const models = list(p.models).map(cleanModel).filter((m): m is WarehouseModel => m != null);
          const id = cleanLabel(p.id, 60);
          const name = cleanLabel(p.name, 60);
          return id && name && models.length ? { id, name, models } : null;
        })
        .filter((p): p is Pack => p != null);
      const id = cleanLabel(c.id, 60);
      const name = cleanLabel(c.name, 60);
      return id && name && packs.length ? { id, name, packs } : null;
    })
    .filter((c): c is Category => c != null);
}

export async function loadWarehouse(): Promise<Warehouse> {
  const r = await exec({ cmd: "warehouse" });
  if (!r.ok) return { categories: [], offline: true, error: cleanLabel(r.error, 300) || "unreachable" };
  return { categories: cleanCategories(r.categories), offline: r.offline === true, error: r.error == null ? null : cleanLabel(r.error, 300) };
}

/** The models that match: every word of the query in a model's name, tags or builder's name (or its pack's name). */
export function filterModels(pack: Pack, query: string): WarehouseModel[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return pack.models.filter((m) => {
    const hay = [m.name, pack.name, m.by ?? "", ...m.tags].join(" ").toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}

/** The packs of a category (or of all, with null) that have a model matching the query, each cut down to the matches. */
export function visiblePacks(cats: readonly Category[], category: string | null, query: string): { category: Category; pack: Pack; models: WarehouseModel[] }[] {
  return cats
    .filter((c) => !category || c.id === category)
    .flatMap((c) => c.packs.map((pack) => ({ category: c, pack, models: filterModels(pack, query) })))
    .filter((x) => x.models.length > 0);
}

const METRIC: readonly string[] = ["m", "cm", "mm"];

/** "40 × 40 × 70 cm", or in feet and inches when the model is set to them, with the metric size after. */
export function sizeText(size: readonly number[], units: Units | string): string {
  const dims = (u: string) => {
    const parts = size.map((n) => formatLength(n, u));
    // metric units are written once, at the end
    return METRIC.includes(u) ? `${parts.map((p) => p.replace(/ (cm|mm|m)$/, "")).join(" × ")} ${u}` : parts.join(" × ");
  };
  const metric = METRIC.includes(units) ? units : Math.max(...size) >= 1 ? "m" : "cm";
  return METRIC.includes(units) ? dims(metric) : `${dims(units)} (${dims(metric)})`;
}

// pictures come from the engine as data: URLs (the app only shows its own pictures), in turn (picturequeue.ts), each fetched once per run
export const pictureOf = (model: string, variant: string): PictureRequest => pictureQueue.request(`warehouse#${model}#${variant}`, () => exec({ cmd: "warehouse_picture", model, variant }).then(pictureData));

/** Fetch a model variant (downloaded once, checked against the index's fingerprint, kept): the file's path on this machine, or why not. */
export async function fetchModel(model: string, variant: string): Promise<{ path: string } | { error: string }> {
  const r = await exec({ cmd: "warehouse_get", model, variant });
  if (!r.ok || typeof r.path !== "string" || !r.path) return { error: cleanLabel(r.error, 300) || "unreachable" };
  return { path: r.path };
}
